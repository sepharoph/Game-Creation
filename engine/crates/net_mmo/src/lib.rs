//! Zone-Aware Authoritative MMO Server & Seamless Multi-Zone Handoff Engine (`net_mmo`).
//!
//! Designed from day one for 25,000+ concurrent player realms via:
//!   - Seamless border handoffs between independent regional Zone Workers (zero loading screens)
//!   - Spatial Interest Management (preventing O(N^2) Castle Siege packet explosions)
//!   - Authoritative server-side combat, Safe Town enforcement, L2 Flag/Karma & Miner's Outfit rules
//!   - $0 local multi-zone & headless bot-swarm stress testing right on a single PC

pub mod siege_bench;
pub mod unified;

use core_ecs::{EntityId, SpatialPosition};
use glam::Vec3;
use net_proto::codec::{
    BinaryClientPacket, BinaryServerPacket, CompactEntityDelta, PackedEntityState,
    ProfessionUniform as ProtoProfessionUniform, PvpFlagState as ProtoPvpFlagState,
    StarterSkill as ProtoStarterSkill, ENTITY_DELTA_RECORD_BYTES, FRAME_HEADER_LEN,
    MAX_DELTA_METERS, MAX_FRAME_BYTES, MAX_PAYLOAD_BYTES, PROTOCOL_MAGIC_VERSION,
    WORLD_DELTA_HEADER_BYTES,
};
use net_proto::{MoveSample, MovementRejection, MovementValidator, TokenBucketRateLimiter};
use serde::{Deserialize, Serialize};
use sim_kernel::{CharacterSheet, CombatOutcome, PhysicalSafe, SimWorld};
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{interval, Duration, MissedTickBehavior};
use world_schema::{BaseArchetype, ProfessionUniform, PvpFlagState, StarterSkill, ZoneKind};

/// Logical Zone Worker ID (in production each Zone runs on its own dedicated server process).
pub type ZoneId = u16;

pub const ZONE_VALENFORD_TOWN: ZoneId = 0;
pub const ZONE_REDRIDGE_MINE: ZoneId = 1;
/// X-axis seam separating Valenford Safe Town (Zone 0) from Redridge Contested Mine (Zone 1).
pub const ZONE_BORDER_X: f32 = 26.0;
/// Maximum byte length allowed for a single NDJSON client frame before closing the connection.
pub const MAX_JSON_LINE_BYTES: usize = 16_384;
/// Authoritative server-side global cooldown between successful combat skill casts (`1.2s`).
pub const SKILL_GCD_MS: u64 = 1_200;
/// Valenford Safe Town `PlayerStart` anchor used for UE 5.9 clients.
pub const VALENFORD_PLAYER_START: Vec3 = Vec3::new(-22.0, 0.99, 0.0);
/// Safe symmetric coordinate ceiling for `SpatialGrid` cell indices (prevents `i32` overflow).
const MAX_SPATIAL_CELL_COORD: i32 = 1_000_000;
/// Opt-in environment variable allowing local dev clients to invoke `ClientMessage::AdvanceClock`.
const ALLOW_CLIENT_CLOCK_ADVANCE_ENV: &str = "VELDRIS_ALLOW_CLIENT_CLOCK_ADVANCE";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZoneDescriptor {
    pub id: ZoneId,
    pub name: String,
    pub is_safe_town: bool,
}

/// Compact player/entity state sent to clients within spatial interest radius.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReplicatedPlayer {
    pub entity: EntityId,
    pub name: String,
    pub zone_id: ZoneId,
    pub position: Vec3,
    pub yaw: f32,
    pub uniform: ProfessionUniform,
    pub pvp_state: PvpFlagState,
    pub hp_fraction: f32,
    pub ore_mined: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ClientMessage {
    Join {
        player_name: String,
        archetype: BaseArchetype,
    },
    MoveInput {
        position: Vec3,
        yaw: f32,
    },
    EquipUniform {
        uniform: ProfessionUniform,
    },
    AttemptMine,
    CastStarterSkill {
        /// Optional explicit target; if None, server selects nearest hostile/other player in range.
        target: Option<EntityId>,
        skill: StarterSkill,
    },
    AdvanceClock {
        hours: f32,
    },
    DepositSafe {
        gold: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ServerMessage {
    Welcome {
        entity: EntityId,
        zone: ZoneDescriptor,
    },
    ZoneHandoff {
        from_zone: ZoneDescriptor,
        to_zone: ZoneDescriptor,
    },
    WorldDelta {
        tick: u64,
        world_hour: f32,
        zone: ZoneDescriptor,
        safe_scale: Option<Vec3>,
        nearby_players: Vec<ReplicatedPlayer>,
    },
    CombatEvent {
        outcome: CombatOutcome,
    },
    ActionNotice {
        ok: bool,
        message: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StressMetrics {
    pub bot_count: usize,
    pub ticks_run: u32,
    pub avg_tick_micros: f64,
    pub max_tick_micros: u64,
    pub zone_handoffs: u64,
    pub pvp_engagements: u64,
    pub full_broadcast_pairs_per_tick: usize,
    pub culled_pairs_per_tick: usize,
    pub bandwidth_saved_percent: f32,
    pub estimated_zones_for_25k_players: usize,
}

/// Fast non-cryptographic SplitMix64 hasher for internal integer cell keys & EntityIds.
#[derive(Default)]
struct FastU64Hasher(u64);

impl Hasher for FastU64Hasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        for &b in bytes {
            h = (h.rotate_left(5) ^ (b as u64)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        self.0 = h;
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        let mut x = self.0 ^ i;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        self.0 = x ^ (x >> 31);
    }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastU64Hasher>>;

/// Compact entity spatial entry stored inside uniform hash grid cells.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpatialEntry {
    pub entity: EntityId,
    pub position: Vec3,
    pub yaw: f32,
}

#[derive(Default)]
struct CellBucket {
    xs: Vec<f32>,
    zs: Vec<f32>,
    entries: Vec<SpatialEntry>,
    active: bool,
}

impl CellBucket {
    #[inline]
    fn clear(&mut self) {
        self.xs.clear();
        self.zs.clear();
        self.entries.clear();
        self.active = false;
    }

    #[inline]
    fn push(&mut self, entry: SpatialEntry) -> usize {
        let idx = self.entries.len();
        self.xs.push(entry.position.x);
        self.zs.push(entry.position.z);
        self.entries.push(entry);
        idx
    }

    #[inline]
    fn swap_remove(&mut self, idx: usize) -> Option<u64> {
        if idx < self.entries.len() {
            self.xs.swap_remove(idx);
            self.zs.swap_remove(idx);
            self.entries.swap_remove(idx);
            self.entries.get(idx).map(|moved| moved.entity.id)
        } else {
            None
        }
    }
}

/// Reusable O(1) amortized Uniform Spatial Hash Grid for high-density MMO interest culling.
///
/// - Bucket `Vec` allocations are retained and cleared via `.clear()` across ticks.
/// - Queries with `radius <= cell_size` inspect only the 3x3 neighboring cells and filter by
///   exact squared XZ distance (`dx * dx + dz * dz <= r * r`), completely avoiding `sqrt()`.
pub struct SpatialGrid {
    cell_size: f32,
    cells: FastMap<u64, CellBucket>,
    active_cells: Vec<u64>,
    entity_locations: FastMap<u64, (u64, usize)>,
}

impl SpatialGrid {
    pub fn new(cell_size: f32) -> Self {
        Self {
            cell_size: cell_size.max(1.0),
            cells: FastMap::default(),
            active_cells: Vec::new(),
            entity_locations: FastMap::default(),
        }
    }

    #[inline]
    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entity_locations.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entity_locations.is_empty()
    }

    #[inline]
    pub fn allocated_bucket_count(&self) -> usize {
        self.cells.len()
    }

    #[inline]
    fn clamp_cell_coord(v: f32) -> i32 {
        if !v.is_finite() {
            return 0;
        }
        let max_f = MAX_SPATIAL_CELL_COORD as f32;
        v.floor().clamp(-max_f, max_f) as i32
    }

    #[inline]
    pub fn cell_coords(&self, pos: Vec3) -> (i32, i32) {
        (
            Self::clamp_cell_coord(pos.x / self.cell_size),
            Self::clamp_cell_coord(pos.z / self.cell_size),
        )
    }

    #[inline]
    fn pack_cell(cx: i32, cz: i32) -> u64 {
        ((cx as u32 as u64) << 32) | (cz as u32 as u64)
    }

    /// Clear all active cell buckets in place without deallocating their `Vec` buffers.
    pub fn clear(&mut self) {
        for key in self.active_cells.drain(..) {
            if let Some(bucket) = self.cells.get_mut(&key) {
                bucket.clear();
            }
        }
        self.entity_locations.clear();
    }

    /// Insert or update an entity's position in O(1) amortized time.
    /// If the entity stayed in the same cell, updates position/yaw in place with zero hashing.
    pub fn upsert(&mut self, entity: EntityId, position: Vec3, yaw: f32) {
        if !position.x.is_finite() || !position.y.is_finite() || !position.z.is_finite() {
            return;
        }
        let yaw = if yaw.is_finite() { yaw } else { 0.0 };
        let (cx, cz) = self.cell_coords(position);
        let new_key = Self::pack_cell(cx, cz);

        if let Some(&(old_key, old_idx)) = self.entity_locations.get(&entity.id) {
            if old_key == new_key {
                if let Some(bucket) = self.cells.get_mut(&old_key) {
                    if let Some(slot) = bucket.entries.get_mut(old_idx) {
                        slot.entity = entity;
                        slot.position = position;
                        slot.yaw = yaw;
                        bucket.xs[old_idx] = position.x;
                        bucket.zs[old_idx] = position.z;
                        return;
                    }
                }
            }
            if let Some(old_bucket) = self.cells.get_mut(&old_key) {
                if let Some(moved_id) = old_bucket.swap_remove(old_idx) {
                    self.entity_locations.insert(moved_id, (old_key, old_idx));
                }
            }
        }

        let bucket = self.cells.entry(new_key).or_default();
        if !bucket.active {
            bucket.active = true;
            self.active_cells.push(new_key);
        }
        let idx = bucket.push(SpatialEntry {
            entity,
            position,
            yaw,
        });
        self.entity_locations.insert(entity.id, (new_key, idx));
    }

    /// Fast bulk insert used right after `clear()` during per-tick grid rebuilds.
    #[inline]
    pub fn insert(&mut self, entity: EntityId, position: Vec3, yaw: f32) {
        if !position.x.is_finite() || !position.y.is_finite() || !position.z.is_finite() {
            return;
        }
        let yaw = if yaw.is_finite() { yaw } else { 0.0 };
        let (cx, cz) = self.cell_coords(position);
        let key = Self::pack_cell(cx, cz);
        match self.entity_locations.entry(entity.id) {
            Entry::Occupied(_) => {
                self.upsert(entity, position, yaw);
            }
            Entry::Vacant(loc_slot) => {
                let bucket = self.cells.entry(key).or_default();
                if !bucket.active {
                    bucket.active = true;
                    self.active_cells.push(key);
                }
                let idx = bucket.push(SpatialEntry {
                    entity,
                    position,
                    yaw,
                });
                loc_slot.insert((key, idx));
            }
        }
    }

    /// Remove an entity from the grid in O(1) time via swap-remove.
    pub fn remove(&mut self, entity: EntityId) -> bool {
        let Some((key, idx)) = self.entity_locations.remove(&entity.id) else {
            return false;
        };
        if let Some(bucket) = self.cells.get_mut(&key) {
            if let Some(moved_id) = bucket.swap_remove(idx) {
                self.entity_locations.insert(moved_id, (key, idx));
            }
        }
        true
    }

    /// Visit every entity within XZ `radius` of `center`, scanning only the 3x3 neighboring cells
    /// (for `radius <= cell_size`) and filtering by squared distance `dx*dx + dz*dz <= r*r`.
    #[inline]
    pub fn for_each_in_radius<F>(&self, center: Vec3, radius: f32, mut visitor: F)
    where
        F: FnMut(SpatialEntry),
    {
        if !center.x.is_finite() || !center.z.is_finite() || !radius.is_finite() || radius < 0.0 {
            return;
        }
        let r_sq = radius * radius;
        let cx_pos = center.x;
        let cz_pos = center.z;
        let (min_cx, max_cx, min_cz, max_cz) = if radius <= self.cell_size {
            let (cx, cz) = self.cell_coords(center);
            (
                cx.saturating_sub(1),
                cx.saturating_add(1),
                cz.saturating_sub(1),
                cz.saturating_add(1),
            )
        } else {
            (
                Self::clamp_cell_coord((cx_pos - radius) / self.cell_size),
                Self::clamp_cell_coord((cx_pos + radius) / self.cell_size),
                Self::clamp_cell_coord((cz_pos - radius) / self.cell_size),
                Self::clamp_cell_coord((cz_pos + radius) / self.cell_size),
            )
        };

        for cx in min_cx..=max_cx {
            let cx_hi = (cx as u32 as u64) << 32;
            for cz in min_cz..=max_cz {
                let key = cx_hi | (cz as u32 as u64);
                if let Some(bucket) = self.cells.get(&key) {
                    for ((&x, &z), &entry) in bucket
                        .xs
                        .iter()
                        .zip(bucket.zs.iter())
                        .zip(bucket.entries.iter())
                    {
                        let dx = x - cx_pos;
                        let dz = z - cz_pos;
                        if dx * dx + dz * dz <= r_sq {
                            visitor(entry);
                        }
                    }
                }
            }
        }
    }

    /// Count entities within XZ `radius` of `center` without loading full `SpatialEntry` payloads
    /// (cache-dense SoA XZ pass, auto-vectorizable with zero `sqrt()`).
    #[inline]
    pub fn count_in_radius(&self, center: Vec3, radius: f32) -> usize {
        if !center.x.is_finite() || !center.z.is_finite() || !radius.is_finite() || radius < 0.0 {
            return 0;
        }
        let r_sq = radius * radius;
        let cx_pos = center.x;
        let cz_pos = center.z;
        let (min_cx, max_cx, min_cz, max_cz) = if radius <= self.cell_size {
            let (cx, cz) = self.cell_coords(center);
            (
                cx.saturating_sub(1),
                cx.saturating_add(1),
                cz.saturating_sub(1),
                cz.saturating_add(1),
            )
        } else {
            (
                Self::clamp_cell_coord((cx_pos - radius) / self.cell_size),
                Self::clamp_cell_coord((cx_pos + radius) / self.cell_size),
                Self::clamp_cell_coord((cz_pos - radius) / self.cell_size),
                Self::clamp_cell_coord((cz_pos + radius) / self.cell_size),
            )
        };

        let mut count = 0usize;
        for cx in min_cx..=max_cx {
            let cx_hi = (cx as u32 as u64) << 32;
            for cz in min_cz..=max_cz {
                let key = cx_hi | (cz as u32 as u64);
                if let Some(bucket) = self.cells.get(&key) {
                    let xs = bucket.xs.as_slice();
                    let zs = bucket.zs.as_slice();
                    for (&x, &z) in xs.iter().zip(zs.iter()) {
                        let dx = x - cx_pos;
                        let dz = z - cz_pos;
                        count += usize::from(dx * dx + dz * dz <= r_sq);
                    }
                }
            }
        }
        count
    }

    /// Fill a reusable caller-owned buffer with all entries within XZ `radius` of `center`.
    pub fn query_radius_into(&self, center: Vec3, radius: f32, out: &mut Vec<SpatialEntry>) {
        out.clear();
        self.for_each_in_radius(center, radius, |entry| out.push(entry));
    }
}

/// Multi-Zone Authoritative Gateway managing player routing, spatial interest culling,
/// and seamless zero-loading-screen border handoffs.
pub struct MultiZoneCluster {
    pub world: Arc<Mutex<SimWorld>>,
    pub interest_radius: f32,
    player_zones: FastMap<u64, ZoneId>,
    jumping_entities: FastMap<u64, bool>,
    last_skill_cast_ms: Mutex<FastMap<u64, u64>>,
    pub spatial_grid: SpatialGrid,
    pub movement_validator: MovementValidator,
    pub total_zone_handoffs: u64,
    next_handoff_token: u64,
}

impl MultiZoneCluster {
    pub fn new(world: Arc<Mutex<SimWorld>>, interest_radius: f32) -> Self {
        let mut cluster = Self {
            world,
            interest_radius,
            player_zones: FastMap::default(),
            jumping_entities: FastMap::default(),
            last_skill_cast_ms: Mutex::new(FastMap::default()),
            spatial_grid: SpatialGrid::new(interest_radius.max(1.0)),
            movement_validator: MovementValidator::default(),
            total_zone_handoffs: 0,
            next_handoff_token: 1,
        };
        cluster.rebuild_spatial_grid();
        cluster
    }

    #[inline]
    pub fn zone_id_for_position(pos: Vec3) -> ZoneId {
        if pos.x < ZONE_BORDER_X {
            ZONE_VALENFORD_TOWN
        } else {
            ZONE_REDRIDGE_MINE
        }
    }

    #[inline]
    pub fn zone_descriptor(id: ZoneId) -> ZoneDescriptor {
        if id == ZONE_VALENFORD_TOWN {
            ZoneDescriptor {
                id: ZONE_VALENFORD_TOWN,
                name: "Valenford Safe Town (Zone 0)".into(),
                is_safe_town: true,
            }
        } else {
            ZoneDescriptor {
                id: ZONE_REDRIDGE_MINE,
                name: "Redridge Contested Mine & Wilds (Zone 1)".into(),
                is_safe_town: false,
            }
        }
    }

    pub fn zone_for_position(pos: Vec3) -> ZoneDescriptor {
        Self::zone_descriptor(Self::zone_id_for_position(pos))
    }

    /// Rebuild the reusable `SpatialGrid` in O(N) time without reallocating bucket `Vec`s.
    pub fn rebuild_spatial_grid(&mut self) {
        let world = self.world.lock().expect("world lock");
        self.spatial_grid.clear();
        for (entity, _) in world.ecs.iter_component::<CharacterSheet>() {
            if let Some(sp) = world.ecs.get::<SpatialPosition>(entity) {
                self.spatial_grid.insert(entity, sp.pos, sp.yaw);
                self.player_zones
                    .entry(entity.id)
                    .or_insert_with(|| Self::zone_id_for_position(sp.pos));
            }
        }
    }

    pub fn join_player(
        &mut self,
        name: String,
        archetype: BaseArchetype,
        spawn_pos: Vec3,
    ) -> (EntityId, ZoneDescriptor) {
        let spawn_pos = if spawn_pos.x.is_finite()
            && spawn_pos.y.is_finite()
            && spawn_pos.z.is_finite()
        {
            spawn_pos
        } else {
            VALENFORD_PLAYER_START
        };
        let entity = {
            let mut world = self.world.lock().expect("world lock");
            world.spawn_player(name, archetype, spawn_pos)
        };
        let zone_id = Self::zone_id_for_position(spawn_pos);
        self.player_zones.insert(entity.id, zone_id);
        self.spatial_grid.upsert(entity, spawn_pos, 0.0);
        self.movement_validator
            .register_player(entity.id, [spawn_pos.x, spawn_pos.y, spawn_pos.z], 0);
        (entity, Self::zone_descriptor(zone_id))
    }

    pub fn leave_player(&mut self, entity: EntityId) {
        self.player_zones.remove(&entity.id);
        self.jumping_entities.remove(&entity.id);
        self.last_skill_cast_ms
            .lock()
            .expect("gcd lock")
            .remove(&entity.id);
        self.movement_validator.remove_player(entity.id);
        self.spatial_grid.remove(entity);
        let mut world = self.world.lock().expect("world lock");
        world.despawn_entity(entity);
    }

    /// Update player position authoritatively after validating physics & anti-cheat envelopes
    /// via `net_proto::MovementValidator` inside the zone authority.
    ///
    /// Returns `Ok(Some((from_zone, to_zone, handoff_token)))` if the player crossed a zone border.
    pub fn update_player_movement_validated(
        &mut self,
        entity: EntityId,
        position: Vec3,
        yaw: f32,
        timestamp_ms: u64,
        is_sprinting: bool,
        is_jumping: bool,
    ) -> Result<Option<(ZoneDescriptor, ZoneDescriptor, u64)>, MovementRejection> {
        if !position.x.is_finite()
            || !position.y.is_finite()
            || !position.z.is_finite()
            || !yaw.is_finite()
        {
            return Err(MovementRejection::NonFinitePosition);
        }
        self.movement_validator.validate_move(
            entity.id,
            MoveSample {
                position: [position.x, position.y, position.z],
                timestamp_ms,
                is_sprinting,
                is_jumping,
            },
        )?;
        self.jumping_entities.insert(entity.id, is_jumping);
        let handoff = self
            .update_player_movement(entity, position, yaw)
            .map(|(from_zone, to_zone)| {
                let token = self.next_handoff_token;
                self.next_handoff_token = self.next_handoff_token.wrapping_add(1).max(1);
                (from_zone, to_zone, token)
            });
        Ok(handoff)
    }

    /// Update player position authoritatively and check for seamless Multi-Zone Handoff.
    pub fn update_player_movement(
        &mut self,
        entity: EntityId,
        position: Vec3,
        yaw: f32,
    ) -> Option<(ZoneDescriptor, ZoneDescriptor)> {
        if !position.x.is_finite()
            || !position.y.is_finite()
            || !position.z.is_finite()
            || !yaw.is_finite()
        {
            return None;
        }
        {
            let mut world = self.world.lock().expect("world lock");
            if let Some(sp) = world.ecs.get_mut::<SpatialPosition>(entity) {
                sp.pos = position;
                sp.yaw = yaw;
            }
        }
        self.spatial_grid.upsert(entity, position, yaw);
        let next_zone_id = Self::zone_id_for_position(position);
        let prev_zone_id = self.player_zones.get(&entity.id).copied();
        if let Some(prev_id) = prev_zone_id {
            if prev_id != next_zone_id {
                self.player_zones.insert(entity.id, next_zone_id);
                self.total_zone_handoffs += 1;
                return Some((
                    Self::zone_descriptor(prev_id),
                    Self::zone_descriptor(next_zone_id),
                ));
            }
        } else {
            self.player_zones.insert(entity.id, next_zone_id);
        }
        None
    }

    /// Spatial Interest Management: returns only players within `self.interest_radius` of `viewer`
    /// using the O(1) amortized uniform `SpatialGrid` (3x3 cell query, squared distance, zero sort).
    pub fn build_world_delta(&self, viewer: EntityId) -> Option<ServerMessage> {
        let world = self.world.lock().expect("world lock");
        let viewer_pos = world.ecs.get::<SpatialPosition>(viewer)?.pos;
        let zone = Self::zone_for_position(viewer_pos);

        let mut players = Vec::with_capacity(32);
        self.spatial_grid
            .for_each_in_radius(viewer_pos, self.interest_radius, |entry| {
                let Some(sheet) = world.ecs.get::<CharacterSheet>(entry.entity) else {
                    return;
                };
                let max_hp = sheet.stats.derive(sheet.level).max_hp.max(1.0);
                let name = world.ecs.name_of(entry.entity).unwrap_or("Player").to_string();
                let z_id = Self::zone_id_for_position(entry.position);
                players.push(ReplicatedPlayer {
                    entity: entry.entity,
                    name,
                    zone_id: z_id,
                    position: entry.position,
                    yaw: entry.yaw,
                    uniform: sheet.uniform,
                    pvp_state: sheet.pvp_state,
                    hp_fraction: (sheet.hp / max_hp).clamp(0.0, 1.0),
                    ore_mined: sheet.ore_mined,
                });
            });

        let safe_scale = world.primary_safe_scale();

        Some(ServerMessage::WorldDelta {
            tick: world.tick_count,
            world_hour: world.world_hour,
            zone,
            safe_scale,
            nearby_players: players,
        })
    }

    /// Spatial Interest Management for `CompactBinary` sessions: packs visible entities within
    /// `self.interest_radius` into a quantized `BinaryServerPacket::WorldDeltaBatch` using
    /// 2-byte `PackedEntityState` (`PvpFlagState`, `ProfessionUniform`, `is_jumping`, `hp_byte`).
    pub fn build_binary_world_delta(&self, viewer: EntityId) -> Option<BinaryServerPacket> {
        let world = self.world.lock().expect("world lock");
        let viewer_pos = world.ecs.get::<SpatialPosition>(viewer)?.pos;
        let zone_id = Self::zone_id_for_position(viewer_pos);
        let max_records = (MAX_PAYLOAD_BYTES - WORLD_DELTA_HEADER_BYTES) / ENTITY_DELTA_RECORD_BYTES;
        let max_axis_delta = MAX_DELTA_METERS - 1.0;

        let mut entities = Vec::with_capacity(32);
        self.spatial_grid
            .for_each_in_radius(viewer_pos, self.interest_radius, |entry| {
                if entities.len() >= max_records {
                    return;
                }
                if (entry.position.x - viewer_pos.x).abs() > max_axis_delta
                    || (entry.position.y - viewer_pos.y).abs() > max_axis_delta
                    || (entry.position.z - viewer_pos.z).abs() > max_axis_delta
                {
                    return;
                }
                let Some(sheet) = world.ecs.get::<CharacterSheet>(entry.entity) else {
                    return;
                };
                let max_hp = sheet.stats.derive(sheet.level).max_hp.max(1.0);
                let hp_fraction = (sheet.hp / max_hp).clamp(0.0, 1.0);
                let is_jumping = self
                    .jumping_entities
                    .get(&entry.entity.id)
                    .copied()
                    .unwrap_or(false);
                entities.push(CompactEntityDelta {
                    entity_id: entry.entity.id,
                    position: [entry.position.x, entry.position.y, entry.position.z],
                    yaw: entry.yaw,
                    state: PackedEntityState {
                        pvp_flag: proto_pvp_from_schema(sheet.pvp_state),
                        uniform: proto_uniform_from_schema(sheet.uniform),
                        is_jumping,
                        hp_byte: PackedEntityState::hp_byte_from_fraction(hp_fraction),
                    },
                    zone_id: Self::zone_id_for_position(entry.position),
                });
            });

        Some(BinaryServerPacket::WorldDeltaBatch {
            tick: world.tick_count,
            world_hour: world.world_hour,
            zone_id,
            anchor_pos: [viewer_pos.x, viewer_pos.y, viewer_pos.z],
            entities,
        })
    }

    /// Execute an authoritative combat cast triggered by a `CompactBinary` `CastSkill` frame,
    /// returning a `BinaryServerPacket::CombatHit` on hit.
    pub fn handle_binary_combat_cast(
        &self,
        attacker: EntityId,
        explicit_target_id: Option<u64>,
        skill: ProtoStarterSkill,
        aim_yaw: f32,
    ) -> Result<BinaryServerPacket, String> {
        if explicit_target_id == Some(attacker.id) {
            return Err("cannot target self with combat skill".to_string());
        }
        let explicit_target = if let Some(raw_id) = explicit_target_id {
            let world = self.world.lock().expect("world lock");
            let found = world
                .ecs
                .iter_component::<CharacterSheet>()
                .into_iter()
                .find(|(e, _)| e.id == raw_id)
                .map(|(e, _)| e)
                .ok_or_else(|| format!("target entity {} not found", raw_id))?;
            Some(found)
        } else {
            None
        };

        if aim_yaw.is_finite() {
            let mut world = self.world.lock().expect("world lock");
            if let Some(sp) = world.ecs.get_mut::<SpatialPosition>(attacker) {
                sp.yaw = aim_yaw;
            }
        }

        let schema_skill = match skill {
            ProtoStarterSkill::FighterStrike => StarterSkill::FighterStrike,
            ProtoStarterSkill::MageBolt => StarterSkill::MageBolt,
        };

        let outcome = self.handle_combat_cast(attacker, explicit_target, schema_skill)?;
        let target_hp_byte = {
            let world = self.world.lock().expect("world lock");
            let max_hp = world
                .ecs
                .get::<CharacterSheet>(outcome.target)
                .map(|s| s.stats.derive(s.level).max_hp.max(1.0))
                .unwrap_or(100.0);
            PackedEntityState::hp_byte_from_fraction(
                (outcome.target_hp_remaining / max_hp).clamp(0.0, 1.0),
            )
        };

        Ok(BinaryServerPacket::CombatHit {
            attacker_id: outcome.attacker.id,
            target_id: outcome.target.id,
            skill: proto_skill_from_schema(outcome.skill),
            damage: outcome.damage,
            target_hp_byte,
            lethal_kill: outcome.lethal_kill,
            attacker_pvp: proto_pvp_from_schema(outcome.attacker_pvp_state),
        })
    }

    /// Execute an authoritative Fighter/Mage starter skill (auto-selecting nearest target if omitted),
    /// enforcing self-target rejection and the server-side `1.2s` global cooldown (`SKILL_GCD_MS`).
    pub fn handle_combat_cast(
        &self,
        attacker: EntityId,
        explicit_target: Option<EntityId>,
        skill: StarterSkill,
    ) -> Result<CombatOutcome, String> {
        self.handle_combat_cast_at(attacker, explicit_target, skill, current_epoch_ms())
    }

    /// Deterministic-timestamp variant of [`Self::handle_combat_cast`] enforcing self-target
    /// rejection and server-side `SKILL_GCD_MS` (`1.2s`) global cooldown.
    pub fn handle_combat_cast_at(
        &self,
        attacker: EntityId,
        explicit_target: Option<EntityId>,
        skill: StarterSkill,
        now_ms: u64,
    ) -> Result<CombatOutcome, String> {
        if explicit_target == Some(attacker) {
            return Err("cannot target self with combat skill".to_string());
        }

        {
            let cds = self.last_skill_cast_ms.lock().expect("gcd lock");
            if let Some(&last_ms) = cds.get(&attacker.id) {
                let elapsed = now_ms.saturating_sub(last_ms);
                if elapsed < SKILL_GCD_MS {
                    return Err(format!(
                        "skill on global cooldown ({}ms remaining)",
                        SKILL_GCD_MS - elapsed
                    ));
                }
            }
        }

        let mut world = self.world.lock().expect("world lock");
        let target = match explicit_target {
            Some(t) => t,
            None => {
                let a_pos = world
                    .ecs
                    .get::<SpatialPosition>(attacker)
                    .ok_or_else(|| "attacker not found".to_string())?
                    .pos;
                let mut best: Option<(EntityId, f32)> = None;
                self.spatial_grid
                    .for_each_in_radius(a_pos, self.interest_radius, |entry| {
                        if entry.entity == attacker {
                            return;
                        }
                        let d_sq = a_pos.distance_squared(entry.position);
                        if best.map(|(_, bd)| d_sq < bd).unwrap_or(true) {
                            best = Some((entry.entity, d_sq));
                        }
                    });
                if best.is_none() {
                    for (e, _) in world.ecs.iter_component::<CharacterSheet>() {
                        if e == attacker {
                            continue;
                        }
                        if let Some(sp) = world.ecs.get::<SpatialPosition>(e) {
                            let d_sq = a_pos.distance_squared(sp.pos);
                            if best.map(|(_, bd)| d_sq < bd).unwrap_or(true) {
                                best = Some((e, d_sq));
                            }
                        }
                    }
                }
                best.map(|(e, _)| e)
                    .ok_or_else(|| "no other players in world to target".to_string())?
            }
        };

        if target == attacker {
            return Err("cannot target self with combat skill".to_string());
        }

        let outcome = world
            .cast_starter_skill(attacker, target, skill, false)
            .map_err(|e| e.to_string())?;
        self.last_skill_cast_ms
            .lock()
            .expect("gcd lock")
            .insert(attacker.id, now_ms);
        Ok(outcome)
    }

    /// Run a $0 local headless bot-swarm benchmark across our Multi-Zone cluster to prove scaling.
    pub fn run_headless_bot_stress(bot_count: usize, ticks: u32, interest_radius: f32) -> StressMetrics {
        let mut sim = SimWorld::new();
        sim.zones.push(world_schema::ZoneVolume {
            name: "Valenford Safe Town".into(),
            kind: ZoneKind::SafeTown,
            center: Vec3::new(0.0, 0.0, 0.0),
            radius: 25.0,
            controlling_castle: Some("Highspire Citadel".into()),
            tax_rate_percent: 8.0,
        });
        let world = Arc::new(Mutex::new(sim));
        let mut cluster = MultiZoneCluster::new(world.clone(), interest_radius);

        // Spread bots across a 600m x 600m multi-zone continent
        let mut bot_ids = Vec::with_capacity(bot_count);
        let mut bot_positions = Vec::with_capacity(bot_count);
        for i in 0..bot_count {
            let angle = (i as f32) * 2.39996;
            let dist = 10.0 + ((i as f32) / (bot_count.max(1) as f32)) * 280.0;
            let pos = Vec3::new(angle.cos() * dist, 0.9, angle.sin() * dist);
            let arch = if i % 2 == 0 {
                BaseArchetype::Fighter
            } else {
                BaseArchetype::Mage
            };
            let (id, _) = cluster.join_player(format!("Bot_{:04}", i), arch, pos);
            bot_ids.push(id);
            bot_positions.push(pos);
        }

        let mut total_micros: u64 = 0;
        let mut max_micros: u64 = 0;
        let mut pvp_engagements: u64 = 0;
        let mut last_tick_culled_pairs: usize = 0;

        for t in 0..ticks {
            let start = std::time::Instant::now();

            // 1. Authoritative movement batch + seamless Zone 0 <-> Zone 1 handoffs + O(N) reusable SpatialGrid rebuild
            cluster.spatial_grid.clear();
            {
                let mut w = world.lock().unwrap();
                for (idx, &bot) in bot_ids.iter().enumerate() {
                    let phase = (t as f32) * 0.08 + (idx as f32) * 0.01;
                    let next_pos =
                        bot_positions[idx] + Vec3::new(phase.cos() * 0.6, 0.0, phase.sin() * 0.6);
                    bot_positions[idx] = next_pos;
                    if let Some(sp) = w.ecs.get_mut::<SpatialPosition>(bot) {
                        sp.pos = next_pos;
                        sp.yaw = phase;
                    }
                    let next_zone_id = Self::zone_id_for_position(next_pos);
                    if let Some(prev_id) = cluster.player_zones.get_mut(&bot.id) {
                        if *prev_id != next_zone_id {
                            *prev_id = next_zone_id;
                            cluster.total_zone_handoffs += 1;
                        }
                    }
                    cluster.spatial_grid.insert(bot, next_pos, phase);
                }

                // 2. Sample wilderness PvP duels every 2 ticks
                if bot_ids.len() >= 2 && t % 2 == 0 {
                    let a = bot_ids[(t as usize) % bot_ids.len()];
                    let b = bot_ids[((t as usize) + 1) % bot_ids.len()];
                    if w.cast_starter_skill(a, b, StarterSkill::MageBolt, false)
                        .is_ok()
                    {
                        pvp_engagements += 1;
                    }
                }

                // 3. Deterministic SimWorld tick (zero per-tick Vec allocations)
                w.step(0.05);
            }

            // 4. Full-realm O(1) SpatialGrid 3x3 interest culling across every single bot every tick
            let mut visible_pairs_this_tick: usize = 0;
            for &pos in &bot_positions {
                cluster
                    .spatial_grid
                    .for_each_in_radius(pos, interest_radius, |_| {
                        visible_pairs_this_tick += 1;
                    });
            }
            last_tick_culled_pairs = visible_pairs_this_tick;

            let elapsed = start.elapsed().as_micros() as u64;
            total_micros += elapsed;
            if elapsed > max_micros {
                max_micros = elapsed;
            }
        }

        // Verify WorldDelta construction on sample bots (uses SpatialGrid)
        if let Some(&first_bot) = bot_ids.first() {
            debug_assert!(cluster.build_world_delta(first_bot).is_some());
        }

        let full_pairs = bot_count * bot_count;
        let culled_pairs = last_tick_culled_pairs;
        let saved_pct = if full_pairs > 0 {
            ((1.0 - (culled_pairs as f32 / full_pairs as f32)) * 100.0).clamp(0.0, 99.9)
        } else {
            0.0
        };

        // 50ms server tick budget = 20 Hz; compute how many zone workers hold 25,000 players safely
        let avg_tick_micros = total_micros as f64 / ticks.max(1) as f64;
        let per_bot_micros = (avg_tick_micros / bot_count.max(1) as f64).max(0.1);
        let safe_bots_per_zone = ((35_000.0 / per_bot_micros) as usize).clamp(500, 5_000);
        let zones_needed = (25_000 + safe_bots_per_zone - 1) / safe_bots_per_zone;

        StressMetrics {
            bot_count,
            ticks_run: ticks,
            avg_tick_micros,
            max_tick_micros: max_micros,
            zone_handoffs: cluster.total_zone_handoffs,
            pvp_engagements,
            full_broadcast_pairs_per_tick: full_pairs,
            culled_pairs_per_tick: culled_pairs,
            bandwidth_saved_percent: saved_pct,
            estimated_zones_for_25k_players: zones_needed,
        }
    }
}

#[inline]
pub(crate) fn proto_pvp_from_schema(state: PvpFlagState) -> ProtoPvpFlagState {
    match state {
        PvpFlagState::Neutral => ProtoPvpFlagState::Neutral,
        PvpFlagState::Flagged { .. } => ProtoPvpFlagState::Flagged,
        PvpFlagState::Chaotic { .. } => ProtoPvpFlagState::Chaotic,
    }
}

#[inline]
pub(crate) fn proto_uniform_from_schema(uniform: ProfessionUniform) -> ProtoProfessionUniform {
    match uniform {
        ProfessionUniform::CombatArmor => ProtoProfessionUniform::CombatArmor,
        ProfessionUniform::MinersOutfit => ProtoProfessionUniform::MinersOutfit,
        ProfessionUniform::LumberjackGear => ProtoProfessionUniform::LumberjackGear,
        ProfessionUniform::SkinnersGear => ProtoProfessionUniform::SkinnersGear,
        ProfessionUniform::BlacksmithApron => ProtoProfessionUniform::BlacksmithApron,
        ProfessionUniform::WeaversRobes => ProtoProfessionUniform::WeaversRobes,
    }
}

#[inline]
pub(crate) fn proto_skill_from_schema(skill: StarterSkill) -> ProtoStarterSkill {
    match skill {
        StarterSkill::FighterStrike => ProtoStarterSkill::FighterStrike,
        StarterSkill::MageBolt => ProtoStarterSkill::MageBolt,
    }
}

#[inline]
fn allow_client_clock_advance() -> bool {
    matches!(
        std::env::var(ALLOW_CLIENT_CLOCK_ADVANCE_ENV).as_deref(),
        Ok("1") | Ok("true") | Ok("TRUE")
    )
}

#[inline]
fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Start the local authoritative Multi-Zone MMO Gateway server on `addr` (e.g. `127.0.0.1:8000`).
pub async fn serve_mmo_gateway(
    cluster: Arc<Mutex<MultiZoneCluster>>,
    addr: &str,
) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    serve_mmo_gateway_on_listener(cluster, listener).await
}

/// Serve the authoritative Multi-Zone MMO Gateway on a pre-bound `TcpListener` (supports ephemeral
/// `127.0.0.1:0` ports for integration tests). Auto-negotiates `CompactBinary` (`net_proto` `0xA1`)
/// and `JsonNdjson` on the same TCP port.
pub async fn serve_mmo_gateway_on_listener(
    cluster: Arc<Mutex<MultiZoneCluster>>,
    listener: TcpListener,
) -> std::io::Result<()> {
    let local_addr = listener.local_addr()?;
    log::info!(
        "Authoritative Multi-Zone MMO Gateway listening on tcp://{} (Auto-Negotiated CompactBinary net_proto 0x{:02X} + NDJSON)",
        local_addr,
        PROTOCOL_MAGIC_VERSION
    );

    // Authoritative 20 Hz simulation tick loop
    let tick_cluster = cluster.clone();
    tokio::spawn(async move {
        let mut ticker = interval(Duration::from_millis(50));
        loop {
            ticker.tick().await;
            let world = {
                let c = tick_cluster.lock().expect("cluster lock");
                c.world.clone()
            };
            let mut w = world.lock().expect("world lock");
            w.step(0.05);
        }
    });

    loop {
        let (socket, peer) = listener.accept().await?;
        let cluster_ref = cluster.clone();
        tokio::spawn(async move {
            log::info!("Player client connected from {}", peer);
            if let Err(e) = handle_player_session(cluster_ref, socket).await {
                log::info!("Player session {} disconnected: {}", peer, e);
            }
        });
    }
}

async fn handle_player_session(
    cluster: Arc<Mutex<MultiZoneCluster>>,
    socket: TcpStream,
) -> std::io::Result<()> {
    let _ = socket.set_nodelay(true);

    // Single-port auto-negotiation: peek the first byte without consuming it.
    let mut first_byte = [0u8; 1];
    let peeked = socket.peek(&mut first_byte).await?;
    if peeked == 0 {
        return Ok(());
    }

    if first_byte[0] == PROTOCOL_MAGIC_VERSION {
        log::info!(
            "Auto-negotiated CompactBinary (net_proto 0x{:02X}) TCP session",
            PROTOCOL_MAGIC_VERSION
        );
        handle_compact_binary_session(cluster, socket).await
    } else {
        log::info!("Auto-negotiated JsonNdjson TCP session");
        handle_json_ndjson_session(cluster, socket).await
    }
}

async fn handle_compact_binary_session(
    cluster: Arc<Mutex<MultiZoneCluster>>,
    socket: TcpStream,
) -> std::io::Result<()> {
    let peer_port = socket.peer_addr().map(|a| a.port()).unwrap_or(0);
    let (mut reader, mut writer) = socket.into_split();
    let mut player_entity: Option<EntityId> = None;
    let mut last_sprinting = false;
    let mut rate_limiter = TokenBucketRateLimiter::new(60, 40.0);
    let session_start = std::time::Instant::now();
    let mut sync_tick = interval(Duration::from_millis(50)); // 20 Hz WorldDeltaBatch sync
    sync_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    let mut rx_buf: Vec<u8> = Vec::with_capacity(4096);
    let mut read_chunk = [0u8; 4096];
    let mut tx_buf: Vec<u8> = Vec::with_capacity(2048);
    let mut disconnect = false;

    loop {
        if disconnect {
            break;
        }
        tokio::select! {
            read_res = reader.read(&mut read_chunk) => {
                let n = read_res?;
                if n == 0 {
                    break;
                }
                rx_buf.extend_from_slice(&read_chunk[..n]);

                let mut cursor = 0usize;
                while rx_buf.len() - cursor >= FRAME_HEADER_LEN {
                    let hdr = &rx_buf[cursor..cursor + FRAME_HEADER_LEN];
                    let version = hdr[0];
                    if version != PROTOCOL_MAGIC_VERSION {
                        log::warn!(
                            "Closing binary session (port {}): invalid protocol magic/version 0x{:02X}",
                            peer_port,
                            version
                        );
                        disconnect = true;
                        break;
                    }
                    let payload_len = u16::from_le_bytes([hdr[2], hdr[3]]) as usize;
                    if payload_len > MAX_PAYLOAD_BYTES {
                        log::warn!(
                            "Closing binary session (port {}): payload {} bytes exceeds MAX_PAYLOAD_BYTES ({})",
                            peer_port,
                            payload_len,
                            MAX_PAYLOAD_BYTES
                        );
                        disconnect = true;
                        break;
                    }
                    let total_len = FRAME_HEADER_LEN + payload_len;
                    if total_len > MAX_FRAME_BYTES {
                        disconnect = true;
                        break;
                    }
                    if rx_buf.len() - cursor < total_len {
                        break;
                    }

                    let frame = &rx_buf[cursor..cursor + total_len];
                    cursor += total_len;

                    // O(1) ingress rate limiting before decoding or touching cluster authority
                    let now_ms = session_start.elapsed().as_millis() as u64;
                    if !rate_limiter.allow(now_ms) {
                        log::warn!(
                            "Rate-limited CompactBinary packet on port {} (dropped={})",
                            peer_port,
                            rate_limiter.dropped_count()
                        );
                        continue;
                    }

                    let packet = match BinaryClientPacket::decode(frame) {
                        Ok(pkt) => pkt,
                        Err(err) => {
                            log::warn!(
                                "Closing binary session (port {}): decode error: {}",
                                peer_port,
                                err
                            );
                            disconnect = true;
                            break;
                        }
                    };

                    tx_buf.clear();
                    let mut sent_world_delta = false;

                    match packet {
                        BinaryClientPacket::Ping {
                            client_time_ms,
                            nonce,
                        } => {
                            let pong = BinaryServerPacket::Pong {
                                client_time_ms,
                                server_time_ms: current_epoch_ms(),
                                nonce,
                            };
                            let _ = pong.encode_into(&mut tx_buf);
                        }
                        BinaryClientPacket::MoveInput {
                            seq: _,
                            timestamp_ms,
                            position,
                            yaw,
                            is_sprinting,
                        } => {
                            if !position.iter().all(|v| v.is_finite()) || !yaw.is_finite() {
                                log::warn!(
                                    "Rejected non-finite binary MoveInput on port {}",
                                    peer_port
                                );
                                continue;
                            }
                            last_sprinting = is_sprinting;
                            let pos = Vec3::from_array(position);
                            let mut c = cluster.lock().expect("cluster lock");
                            let entity = match player_entity {
                                Some(e) => e,
                                None => {
                                    // Anchor UE 5.9 / binary client spawn to its first valid finite MoveInput
                                    // (e.g. Valenford PlayerStart (-22.0, 0.99, 0.0)) and register baseline
                                    // in MovementValidator so legitimate players are NEVER kicked on connect!
                                    let (e, _zone) = c.join_player(
                                        format!("VeldrisBinary_{}", peer_port),
                                        BaseArchetype::Fighter,
                                        pos,
                                    );
                                    c.movement_validator
                                        .register_player(e.id, position, timestamp_ms);
                                    player_entity = Some(e);
                                    e
                                }
                            };
                            match c.update_player_movement_validated(
                                entity,
                                pos,
                                yaw,
                                timestamp_ms,
                                is_sprinting,
                                false,
                            ) {
                                Ok(handoff) => {
                                    if let Some((from_zone, to_zone, handoff_token)) = handoff {
                                        let pkt = BinaryServerPacket::ZoneHandoff {
                                            entity_id: entity.id,
                                            from_zone: from_zone.id,
                                            to_zone: to_zone.id,
                                            spawn_pos: position,
                                            handoff_token,
                                        };
                                        let _ = pkt.encode_into(&mut tx_buf);
                                    }
                                    if let Some(delta) = c.build_binary_world_delta(entity) {
                                        if delta.encode_into(&mut tx_buf).is_ok() {
                                            sent_world_delta = true;
                                        }
                                    }
                                }
                                Err(rej) => {
                                    log::warn!(
                                        "Rejected binary MoveInput for entity {}: {}",
                                        entity.id,
                                        rej
                                    );
                                    if c.movement_validator.should_kick(entity.id) {
                                        log::warn!(
                                            "Kicking entity {} after repeated movement violations",
                                            entity.id
                                        );
                                        disconnect = true;
                                    }
                                }
                            }
                        }
                        BinaryClientPacket::Jump {
                            seq: _,
                            timestamp_ms,
                            position,
                            yaw,
                        } => {
                            if !position.iter().all(|v| v.is_finite()) || !yaw.is_finite() {
                                log::warn!(
                                    "Rejected non-finite binary Jump on port {}",
                                    peer_port
                                );
                                continue;
                            }
                            let pos = Vec3::from_array(position);
                            let mut c = cluster.lock().expect("cluster lock");
                            let entity = match player_entity {
                                Some(e) => e,
                                None => {
                                    let (e, _zone) = c.join_player(
                                        format!("VeldrisBinary_{}", peer_port),
                                        BaseArchetype::Fighter,
                                        pos,
                                    );
                                    c.movement_validator
                                        .register_player(e.id, position, timestamp_ms);
                                    player_entity = Some(e);
                                    e
                                }
                            };
                            match c.update_player_movement_validated(
                                entity,
                                pos,
                                yaw,
                                timestamp_ms,
                                last_sprinting,
                                true,
                            ) {
                                Ok(handoff) => {
                                    if let Some((from_zone, to_zone, handoff_token)) = handoff {
                                        let pkt = BinaryServerPacket::ZoneHandoff {
                                            entity_id: entity.id,
                                            from_zone: from_zone.id,
                                            to_zone: to_zone.id,
                                            spawn_pos: position,
                                            handoff_token,
                                        };
                                        let _ = pkt.encode_into(&mut tx_buf);
                                    }
                                    if let Some(delta) = c.build_binary_world_delta(entity) {
                                        if delta.encode_into(&mut tx_buf).is_ok() {
                                            sent_world_delta = true;
                                        }
                                    }
                                }
                                Err(rej) => {
                                    log::warn!(
                                        "Rejected binary Jump for entity {}: {}",
                                        entity.id,
                                        rej
                                    );
                                    if c.movement_validator.should_kick(entity.id) {
                                        log::warn!(
                                            "Kicking entity {} after repeated movement violations",
                                            entity.id
                                        );
                                        disconnect = true;
                                    }
                                }
                            }
                        }
                        BinaryClientPacket::CastSkill {
                            skill,
                            target_entity,
                            aim_yaw,
                        } => {
                            let mut c = cluster.lock().expect("cluster lock");
                            let entity = match player_entity {
                                Some(e) => e,
                                None => {
                                    let (e, _zone) = c.join_player(
                                        format!("VeldrisBinary_{}", peer_port),
                                        BaseArchetype::Fighter,
                                        VALENFORD_PLAYER_START,
                                    );
                                    c.movement_validator.register_player(
                                        e.id,
                                        VALENFORD_PLAYER_START.to_array(),
                                        now_ms,
                                    );
                                    player_entity = Some(e);
                                    e
                                }
                            };
                            match c.handle_binary_combat_cast(entity, target_entity, skill, aim_yaw)
                            {
                                Ok(hit) => {
                                    let _ = hit.encode_into(&mut tx_buf);
                                }
                                Err(err) => {
                                    log::debug!(
                                        "Binary CastSkill rejected for entity {}: {}",
                                        entity.id,
                                        err
                                    );
                                }
                            }
                        }
                    }

                    if !tx_buf.is_empty() {
                        writer.write_all(&tx_buf).await?;
                        if sent_world_delta {
                            sync_tick.reset();
                        }
                    }

                    if disconnect {
                        break;
                    }
                }

                if cursor > 0 {
                    rx_buf.drain(..cursor);
                }
                if rx_buf.len() > MAX_FRAME_BYTES {
                    log::warn!(
                        "Closing binary session (port {}): buffered bytes {} exceed MAX_FRAME_BYTES ({})",
                        peer_port,
                        rx_buf.len(),
                        MAX_FRAME_BYTES
                    );
                    break;
                }
            }
            _ = sync_tick.tick() => {
                if let Some(e) = player_entity {
                    let delta = {
                        let c = cluster.lock().expect("cluster lock");
                        c.build_binary_world_delta(e)
                    };
                    if let Some(pkt) = delta {
                        tx_buf.clear();
                        if pkt.encode_into(&mut tx_buf).is_ok() && !tx_buf.is_empty() {
                            writer.write_all(&tx_buf).await?;
                        }
                    }
                }
            }
        }
    }

    if let Some(e) = player_entity {
        let mut c = cluster.lock().expect("cluster lock");
        c.leave_player(e);
    }
    Ok(())
}

async fn handle_json_ndjson_session(
    cluster: Arc<Mutex<MultiZoneCluster>>,
    socket: TcpStream,
) -> std::io::Result<()> {
    let peer_port = socket.peer_addr().map(|a| a.port()).unwrap_or(0);
    let (mut reader, mut writer) = socket.into_split();
    let mut player_entity: Option<EntityId> = None;
    let mut rate_limiter = TokenBucketRateLimiter::new(60, 40.0);
    let session_start = std::time::Instant::now();
    let mut last_move_ts_ms: u64 = 0;
    let mut sync_tick = interval(Duration::from_millis(100));
    sync_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    let mut rx_buf: Vec<u8> = Vec::with_capacity(4096);
    let mut read_chunk = [0u8; 4096];
    let mut send_buf: Vec<u8> = Vec::with_capacity(2048);
    let mut disconnect = false;

    loop {
        if disconnect {
            break;
        }
        tokio::select! {
            read_res = reader.read(&mut read_chunk) => {
                let n = read_res?;
                if n == 0 {
                    break;
                }
                rx_buf.extend_from_slice(&read_chunk[..n]);

                let mut cursor = 0usize;
                while let Some(nl_rel) = rx_buf[cursor..].iter().position(|&b| b == b'\n') {
                    if nl_rel > MAX_JSON_LINE_BYTES {
                        log::warn!(
                            "Closing NDJSON session (port {}): line {} bytes exceeds MAX_JSON_LINE_BYTES ({})",
                            peer_port,
                            nl_rel,
                            MAX_JSON_LINE_BYTES
                        );
                        disconnect = true;
                        break;
                    }
                    let mut line_bytes = &rx_buf[cursor..cursor + nl_rel];
                    cursor += nl_rel + 1;
                    if line_bytes.last() == Some(&b'\r') {
                        line_bytes = &line_bytes[..line_bytes.len() - 1];
                    }
                    let Ok(line) = std::str::from_utf8(line_bytes) else {
                        log::warn!("Closing NDJSON session (port {}): invalid UTF-8 line", peer_port);
                        disconnect = true;
                        break;
                    };
                    if line.trim().is_empty() {
                        continue;
                    }

                    let now_ms = session_start.elapsed().as_millis() as u64;
                    if !rate_limiter.allow(now_ms) {
                        log::warn!(
                            "Rate-limited NDJSON frame on port {} (dropped={})",
                            peer_port,
                            rate_limiter.dropped_count()
                        );
                        continue;
                    }

                    let Ok(msg) = serde_json::from_str::<ClientMessage>(line) else {
                        continue;
                    };

                    let outgoing: Option<ServerMessage> = match msg {
                        ClientMessage::Join { player_name, archetype } => {
                            if player_entity.is_some() {
                                Some(ServerMessage::ActionNotice {
                                    ok: false,
                                    message: "Session already joined; duplicate Join rejected".into(),
                                })
                            } else {
                                let spawn_pos = Vec3::new(0.0, 0.9, 8.0);
                                let (entity, zone) = {
                                    let mut c = cluster.lock().expect("cluster lock");
                                    let (entity, zone) = c.join_player(player_name, archetype, spawn_pos);
                                    c.movement_validator.register_player(
                                        entity.id,
                                        [spawn_pos.x, spawn_pos.y, spawn_pos.z],
                                        now_ms,
                                    );
                                    (entity, zone)
                                };
                                last_move_ts_ms = now_ms;
                                player_entity = Some(entity);
                                Some(ServerMessage::Welcome { entity, zone })
                            }
                        }
                        ClientMessage::MoveInput { position, yaw } => {
                            if let Some(e) = player_entity {
                                if !position.x.is_finite()
                                    || !position.y.is_finite()
                                    || !position.z.is_finite()
                                    || !yaw.is_finite()
                                {
                                    Some(ServerMessage::ActionNotice {
                                        ok: false,
                                        message: "Movement rejected: non-finite coordinates".into(),
                                    })
                                } else {
                                    let ts_ms = now_ms.max(last_move_ts_ms);
                                    let mut c = cluster.lock().expect("cluster lock");
                                    match c.update_player_movement_validated(
                                        e, position, yaw, ts_ms, true, false,
                                    ) {
                                        Ok(handoff) => {
                                            last_move_ts_ms = ts_ms;
                                            handoff.map(|(from_zone, to_zone, _)| {
                                                ServerMessage::ZoneHandoff { from_zone, to_zone }
                                            })
                                        }
                                        Err(rej) => {
                                            log::warn!(
                                                "Rejected NDJSON MoveInput for entity {}: {}",
                                                e.id,
                                                rej
                                            );
                                            if c.movement_validator.should_kick(e.id) {
                                                log::warn!(
                                                    "Kicking NDJSON entity {} after repeated movement violations",
                                                    e.id
                                                );
                                                disconnect = true;
                                            }
                                            Some(ServerMessage::ActionNotice {
                                                ok: false,
                                                message: format!("Movement rejected: {}", rej),
                                            })
                                        }
                                    }
                                }
                            } else {
                                Some(ServerMessage::ActionNotice {
                                    ok: false,
                                    message: "Must join before moving".into(),
                                })
                            }
                        }
                        ClientMessage::EquipUniform { uniform } => {
                            if let Some(e) = player_entity {
                                let world = cluster.lock().expect("cluster lock").world.clone();
                                let mut w = world.lock().expect("world lock");
                                match w.equip_uniform(e, uniform) {
                                    Ok(()) => Some(ServerMessage::ActionNotice {
                                        ok: true,
                                        message: format!("Equipped {:?}", uniform),
                                    }),
                                    Err(err) => Some(ServerMessage::ActionNotice {
                                        ok: false,
                                        message: err.to_string(),
                                    }),
                                }
                            } else {
                                None
                            }
                        }
                        ClientMessage::AttemptMine => {
                            if let Some(e) = player_entity {
                                let world = cluster.lock().expect("cluster lock").world.clone();
                                let mut w = world.lock().expect("world lock");
                                match w.attempt_mine(e) {
                                    Ok(total) => Some(ServerMessage::ActionNotice {
                                        ok: true,
                                        message: format!("Mined ore! Total: {}", total),
                                    }),
                                    Err(err) => Some(ServerMessage::ActionNotice {
                                        ok: false,
                                        message: err.to_string(),
                                    }),
                                }
                            } else {
                                None
                            }
                        }
                        ClientMessage::CastStarterSkill { target, skill } => {
                            if let Some(e) = player_entity {
                                let c = cluster.lock().expect("cluster lock");
                                match c.handle_combat_cast(e, target, skill) {
                                    Ok(outcome) => Some(ServerMessage::CombatEvent { outcome }),
                                    Err(err) => Some(ServerMessage::ActionNotice {
                                        ok: false,
                                        message: err,
                                    }),
                                }
                            } else {
                                None
                            }
                        }
                        ClientMessage::AdvanceClock { hours } => {
                            if !allow_client_clock_advance() {
                                Some(ServerMessage::ActionNotice {
                                    ok: false,
                                    message: "World clock is server-authoritative; AdvanceClock is disabled for public clients".into(),
                                })
                            } else if player_entity.is_none() {
                                Some(ServerMessage::ActionNotice {
                                    ok: false,
                                    message: "Must join before advancing clock".into(),
                                })
                            } else if !hours.is_finite() || hours <= 0.0 || hours > 24.0 {
                                Some(ServerMessage::ActionNotice {
                                    ok: false,
                                    message: "Invalid AdvanceClock hours (must be finite and in (0, 24])".into(),
                                })
                            } else {
                                let world = cluster.lock().expect("cluster lock").world.clone();
                                let mut w = world.lock().expect("world lock");
                                w.world_hour = (w.world_hour + hours).rem_euclid(24.0);
                                Some(ServerMessage::ActionNotice {
                                    ok: true,
                                    message: format!("World clock advanced to {:.1}h", w.world_hour),
                                })
                            }
                        }
                        ClientMessage::DepositSafe { gold } => {
                            if let Some(e) = player_entity {
                                if gold == 0 {
                                    Some(ServerMessage::ActionNotice {
                                        ok: false,
                                        message: "Deposit amount must be greater than 0g".into(),
                                    })
                                } else {
                                    let world = cluster.lock().expect("cluster lock").world.clone();
                                    let mut w = world.lock().expect("world lock");
                                    let safe_id = w
                                        .ecs
                                        .iter_component::<PhysicalSafe>()
                                        .first()
                                        .map(|(e, _)| *e);
                                    if let Some(sid) = safe_id {
                                        let balance = w
                                            .ecs
                                            .get::<CharacterSheet>(e)
                                            .map(|s| s.gold)
                                            .unwrap_or(0);
                                        if balance < gold {
                                            Some(ServerMessage::ActionNotice {
                                                ok: false,
                                                message: format!(
                                                    "Insufficient gold: have {}g, requested {}g",
                                                    balance, gold
                                                ),
                                            })
                                        } else {
                                            if let Some(sheet) = w.ecs.get_mut::<CharacterSheet>(e)
                                            {
                                                sheet.gold -= gold;
                                            }
                                            match w.deposit_into_safe(sid, gold) {
                                                Ok(_) => Some(ServerMessage::ActionNotice {
                                                    ok: true,
                                                    message: format!(
                                                        "Deposited {}g into Guild Treasury Safe",
                                                        gold
                                                    ),
                                                }),
                                                Err(err) => {
                                                    if let Some(sheet) =
                                                        w.ecs.get_mut::<CharacterSheet>(e)
                                                    {
                                                        sheet.gold =
                                                            sheet.gold.saturating_add(gold);
                                                    }
                                                    Some(ServerMessage::ActionNotice {
                                                        ok: false,
                                                        message: err.to_string(),
                                                    })
                                                }
                                            }
                                        }
                                    } else {
                                        Some(ServerMessage::ActionNotice {
                                            ok: false,
                                            message: "No physical safe available".into(),
                                        })
                                    }
                                }
                            } else {
                                Some(ServerMessage::ActionNotice {
                                    ok: false,
                                    message: "Must join before depositing into safe".into(),
                                })
                            }
                        }
                    };

                    if let Some(reply) = outgoing {
                        send_buf.clear();
                        if serde_json::to_writer(&mut send_buf, &reply).is_ok() {
                            send_buf.push(b'\n');
                            writer.write_all(&send_buf).await?;
                        }
                    }

                    if disconnect {
                        break;
                    }
                }

                if cursor > 0 {
                    rx_buf.drain(..cursor);
                }
                if !disconnect && rx_buf.len() > MAX_JSON_LINE_BYTES {
                    log::warn!(
                        "Closing NDJSON session (port {}): buffered unterminated line {} bytes exceeds MAX_JSON_LINE_BYTES ({})",
                        peer_port,
                        rx_buf.len(),
                        MAX_JSON_LINE_BYTES
                    );
                    break;
                }
            }
            _ = sync_tick.tick() => {
                if let Some(e) = player_entity {
                    let delta = {
                        let c = cluster.lock().expect("cluster lock");
                        c.build_world_delta(e)
                    };
                    if let Some(msg) = delta {
                        send_buf.clear();
                        if serde_json::to_writer(&mut send_buf, &msg).is_ok() {
                            send_buf.push(b'\n');
                            writer.write_all(&send_buf).await?;
                        }
                    }
                }
            }
        }
    }

    if let Some(e) = player_entity {
        let mut c = cluster.lock().expect("cluster lock");
        c.leave_player(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, BufReader};

    #[test]
    fn multi_zone_handoff_safe_town_and_pvp_karma() {
        let mut sim = SimWorld::new();
        sim.zones.push(world_schema::ZoneVolume {
            name: "Valenford".into(),
            kind: ZoneKind::SafeTown,
            center: Vec3::ZERO,
            radius: 25.0,
            controlling_castle: Some("Highspire Citadel".into()),
            tax_rate_percent: 8.0,
        });
        let world = Arc::new(Mutex::new(sim));
        let mut cluster = MultiZoneCluster::new(world.clone(), 40.0);

        let (p1, z1) = cluster.join_player("Aldric".into(), BaseArchetype::Fighter, Vec3::new(0.0, 0.9, 0.0));
        let (p2, _) = cluster.join_player("Vex".into(), BaseArchetype::Mage, Vec3::new(3.0, 0.9, 0.0));
        assert_eq!(z1.id, ZONE_VALENFORD_TOWN);

        // PvP strictly blocked inside Valenford Safe Town
        assert!(cluster
            .handle_combat_cast(p1, Some(p2), StarterSkill::FighterStrike)
            .is_err());

        // Walk both players seamlessly across border (x >= 26.0) into Zone 1 (Redridge Mine)
        let handoff = cluster.update_player_movement(p1, Vec3::new(32.0, 0.9, 0.0), 0.0);
        assert!(handoff.is_some());
        let (from, to) = handoff.unwrap();
        assert_eq!(from.id, ZONE_VALENFORD_TOWN);
        assert_eq!(to.id, ZONE_REDRIDGE_MINE);

        cluster.update_player_movement(p2, Vec3::new(34.0, 0.9, 0.0), 0.0);

        // Outside Safe Town, FighterStrike succeeds and flags Aldric Purple!
        let outcome = cluster
            .handle_combat_cast(p1, Some(p2), StarterSkill::FighterStrike)
            .expect("wilderness PvP should succeed");
        assert!(outcome.damage > 0.0);
        assert!(matches!(outcome.attacker_pvp_state, PvpFlagState::Flagged { .. }));

        // Spawn a far player 200m away and verify Spatial Interest Culling filters them out
        let (_far, _) = cluster.join_player("DistantScout".into(), BaseArchetype::Fighter, Vec3::new(250.0, 0.9, 0.0));
        if let Some(ServerMessage::WorldDelta { nearby_players, .. }) = cluster.build_world_delta(p1) {
            assert_eq!(nearby_players.len(), 2);
        } else {
            panic!("expected WorldDelta");
        }
    }

    #[test]
    fn headless_bot_stress_proves_spatial_culling() {
        let metrics = MultiZoneCluster::run_headless_bot_stress(200, 20, 45.0);
        assert_eq!(metrics.bot_count, 200);
        assert!(metrics.bandwidth_saved_percent > 50.0);
        assert!(metrics.estimated_zones_for_25k_players >= 5);
    }

    #[test]
    fn spatial_grid_matches_brute_force_radius_scan_and_reuses_buckets() {
        let radius = 55.0_f32;
        let mut grid = SpatialGrid::new(radius);

        // Deterministic pseudo-random distribution across all 4 quadrants + exact cell boundaries
        let mut entities: Vec<(EntityId, Vec3)> = Vec::with_capacity(500);
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next_f32 = || -> f32 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let bits = ((seed >> 40) as u32) as f32 / (u32::MAX >> 8) as f32;
            bits * 2.0 - 1.0
        };

        for i in 0..480u64 {
            let x = next_f32() * 350.0;
            let y = next_f32() * 25.0; // Varied elevations (hills / castle walls)
            let z = next_f32() * 350.0;
            let e = EntityId::new(i + 1, 1);
            entities.push((e, Vec3::new(x, y, z)));
        }
        // Add tricky exact cell-border & exact-radius pairs
        let border_cases = [
            Vec3::new(0.0, 0.9, 0.0),
            Vec3::new(55.0, 0.9, 0.0),
            Vec3::new(-55.0, 0.9, 0.0),
            Vec3::new(0.0, 0.9, 55.0),
            Vec3::new(0.0, 0.9, -55.0),
            Vec3::new(55.0, 0.9, 55.0),
            Vec3::new(110.0, 0.9, 0.0),
            Vec3::new(54.999, 0.9, -0.001),
            Vec3::new(-54.999, 0.9, 0.001),
            Vec3::new(55.001, 0.9, 0.0),
            Vec3::new(109.999, 0.9, 0.0),
            Vec3::new(-110.0, 0.9, -110.0),
            Vec3::new(26.0, 0.9, 26.0),
            Vec3::new(26.0 + 55.0, 0.9, 26.0),
            Vec3::new(26.0 - 55.0, 0.9, 26.0),
            Vec3::new(38.89, 0.9, 38.89), // ~55.0 diagonal from origin
            Vec3::new(-38.89, 0.9, -38.89),
            Vec3::new(165.0, 0.9, 165.0),
            Vec3::new(220.0, 0.9, 165.0),
            Vec3::new(165.0, 0.9, 220.0),
        ];
        for (offset, &pos) in border_cases.iter().enumerate() {
            let e = EntityId::new(481 + offset as u64, 1);
            entities.push((e, pos));
        }

        // Tick 1: bulk insert
        for &(e, pos) in &entities {
            grid.insert(e, pos, 0.0);
        }
        assert_eq!(grid.len(), entities.len());
        let buckets_after_tick1 = grid.allocated_bucket_count();
        assert!(buckets_after_tick1 > 0);

        // Tick 2: clear() retains allocated buckets without dropping them, then move & re-insert
        grid.clear();
        assert_eq!(grid.len(), 0);
        assert_eq!(grid.allocated_bucket_count(), buckets_after_tick1);

        for (idx, (e, pos)) in entities.iter_mut().enumerate() {
            if idx < 480 {
                pos.x += ((idx % 7) as f32 - 3.0) * 1.7;
                pos.z += ((idx % 5) as f32 - 2.0) * 1.9;
            }
            grid.insert(*e, *pos, 0.25);
        }

        // Tick 3: incremental upsert across cell boundaries + remove a subset
        for idx in 0..50 {
            let (e, pos) = &mut entities[idx];
            pos.x += 62.0; // Force cross-cell transition
            pos.z -= 58.0;
            grid.upsert(*e, *pos, 1.0);
        }
        for _ in 0..20 {
            let (removed_e, _) = entities.pop().unwrap();
            assert!(grid.remove(removed_e));
        }
        assert_eq!(grid.len(), entities.len());

        // Compare SpatialGrid against brute-force O(N) XZ squared-distance scan for EVERY entity!
        let mut grid_buf: Vec<SpatialEntry> = Vec::with_capacity(64);
        let mut grid_ids: Vec<u64> = Vec::with_capacity(64);
        let mut brute_ids: Vec<u64> = Vec::with_capacity(64);

        for &query_radius in &[radius, radius * 0.5, radius * 1.5] {
            let r_sq = query_radius * query_radius;
            for &(_, center) in &entities {
                grid.query_radius_into(center, query_radius, &mut grid_buf);
                grid_ids.clear();
                grid_ids.extend(grid_buf.iter().map(|entry| entry.entity.id));
                grid_ids.sort_unstable();

                brute_ids.clear();
                for &(e, pos) in &entities {
                    let dx = pos.x - center.x;
                    let dz = pos.z - center.z;
                    if dx * dx + dz * dz <= r_sq {
                        brute_ids.push(e.id);
                    }
                }
                brute_ids.sort_unstable();

                assert_eq!(
                    grid_ids, brute_ids,
                    "SpatialGrid mismatch vs brute-force for center {:?}, radius {}",
                    center, query_radius
                );
                assert_eq!(
                    grid.count_in_radius(center, query_radius),
                    brute_ids.len(),
                    "SpatialGrid::count_in_radius mismatch for center {:?}, radius {}",
                    center,
                    query_radius
                );
            }
        }

        // Also verify MultiZoneCluster::build_world_delta matches brute-force neighbor set
        let world = Arc::new(Mutex::new(SimWorld::new()));
        let mut cluster = MultiZoneCluster::new(world, radius);
        let mut cluster_players = Vec::with_capacity(80);
        for (i, &(_, pos)) in entities.iter().take(80).enumerate() {
            let (id, _) = cluster.join_player(format!("P{}", i), BaseArchetype::Fighter, pos);
            cluster_players.push((id, pos));
        }
        let r_sq = radius * radius;
        for &(viewer, vpos) in &cluster_players {
            let Some(ServerMessage::WorldDelta { nearby_players, .. }) =
                cluster.build_world_delta(viewer)
            else {
                panic!("expected WorldDelta");
            };
            let mut got: Vec<u64> = nearby_players.iter().map(|p| p.entity.id).collect();
            got.sort_unstable();
            let mut expected: Vec<u64> = cluster_players
                .iter()
                .filter(|&&(_, pos)| {
                    let dx = pos.x - vpos.x;
                    let dz = pos.z - vpos.z;
                    dx * dx + dz * dz <= r_sq
                })
                .map(|&(id, _)| id.id)
                .collect();
            expected.sort_unstable();
            assert_eq!(got, expected);
        }
    }

    async fn read_next_binary_server_packet(
        stream: &mut TcpStream,
        rx_buf: &mut Vec<u8>,
    ) -> BinaryServerPacket {
        let mut tmp = [0u8; 2048];
        loop {
            if rx_buf.len() >= FRAME_HEADER_LEN {
                let payload_len = u16::from_le_bytes([rx_buf[2], rx_buf[3]]) as usize;
                let total_len = FRAME_HEADER_LEN + payload_len;
                if rx_buf.len() >= total_len {
                    let frame: Vec<u8> = rx_buf.drain(..total_len).collect();
                    return BinaryServerPacket::decode(&frame)
                        .expect("decode BinaryServerPacket from live TCP stream");
                }
            }
            let n = tokio::time::timeout(Duration::from_secs(3), stream.read(&mut tmp))
                .await
                .expect("timed out waiting for binary server frame")
                .expect("TCP read failed");
            assert!(n > 0, "server closed TCP stream unexpectedly");
            rx_buf.extend_from_slice(&tmp[..n]);
        }
    }

    #[tokio::test]
    async fn live_tcp_compact_binary_negotiation_roundtrips_with_mmo_server() {
        let mut sim = SimWorld::new();
        sim.zones.push(world_schema::ZoneVolume {
            name: "Valenford Safe Town".into(),
            kind: ZoneKind::SafeTown,
            center: Vec3::ZERO,
            radius: 25.0,
            controlling_castle: Some("Highspire Citadel".into()),
            tax_rate_percent: 8.0,
        });
        let world = Arc::new(Mutex::new(sim));
        let cluster = Arc::new(Mutex::new(MultiZoneCluster::new(world, 75.0)));

        // Pre-populate a wilderness sparring target in Zone 1 so CastSkill yields a real CombatHit.
        let (target_entity, target_zone) = {
            let mut c = cluster.lock().expect("cluster lock");
            c.join_player(
                "RedridgeScout".into(),
                BaseArchetype::Mage,
                Vec3::new(30.0, 0.9, 8.0),
            )
        };
        assert_eq!(target_zone.id, ZONE_REDRIDGE_MINE);

        // Bind a real live gateway on an ephemeral localhost port (127.0.0.1:0).
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral gateway port");
        let addr = listener.local_addr().expect("local_addr");
        let server_task = tokio::spawn(serve_mmo_gateway_on_listener(cluster.clone(), listener));

        // 1. Connect a real CompactBinary TCP client (first byte = PROTOCOL_MAGIC_VERSION 0xA1).
        let mut bin_stream = TcpStream::connect(addr)
            .await
            .expect("connect CompactBinary TcpStream");
        let mut rx_buf = Vec::with_capacity(4096);

        // 1a. Ping -> Pong
        let ping_frame = BinaryClientPacket::Ping {
            client_time_ms: 123_456,
            nonce: 0xC0DE_BEEF,
        }
        .encode()
        .expect("encode Ping");
        assert_eq!(ping_frame[0], PROTOCOL_MAGIC_VERSION);
        bin_stream.write_all(&ping_frame).await.expect("write Ping");

        let pong = loop {
            match read_next_binary_server_packet(&mut bin_stream, &mut rx_buf).await {
                BinaryServerPacket::Pong {
                    client_time_ms,
                    server_time_ms,
                    nonce,
                } => break (client_time_ms, server_time_ms, nonce),
                BinaryServerPacket::WorldDeltaBatch { .. } => continue,
                other => panic!("unexpected packet while awaiting Pong: {:?}", other),
            }
        };
        assert_eq!(pong.0, 123_456);
        assert!(pong.1 > 0);
        assert_eq!(pong.2, 0xC0DE_BEEF);

        // 1b. MoveInput inside Zone 0 -> WorldDeltaBatch
        let move_frame = BinaryClientPacket::MoveInput {
            seq: 1,
            timestamp_ms: 1_000,
            position: [24.0, 0.9, 8.0],
            yaw: 0.75,
            is_sprinting: true,
        }
        .encode()
        .expect("encode MoveInput");
        bin_stream
            .write_all(&move_frame)
            .await
            .expect("write MoveInput");

        let move_delta = loop {
            match read_next_binary_server_packet(&mut bin_stream, &mut rx_buf).await {
                BinaryServerPacket::WorldDeltaBatch {
                    zone_id,
                    anchor_pos,
                    entities,
                    ..
                } if (anchor_pos[0] - 24.0).abs() <= 0.05 => break (zone_id, anchor_pos, entities),
                BinaryServerPacket::WorldDeltaBatch { .. } => continue,
                other => panic!("unexpected packet after MoveInput: {:?}", other),
            }
        };
        assert_eq!(move_delta.0, ZONE_VALENFORD_TOWN);
        assert!(move_delta.2.len() >= 2, "expected self + RedridgeScout in interest radius");
        let self_id = move_delta
            .2
            .iter()
            .find(|e| e.entity_id != target_entity.id)
            .expect("binary player present in WorldDeltaBatch")
            .entity_id;

        // 1c. Sprint-Jump across ZONE_BORDER_X (26.0) -> ZoneHandoff + WorldDeltaBatch (is_jumping=true)
        let jump_frame = BinaryClientPacket::Jump {
            seq: 2,
            timestamp_ms: 1_300,
            position: [26.5, 1.8, 8.0],
            yaw: 0.75,
        }
        .encode()
        .expect("encode Jump");
        bin_stream.write_all(&jump_frame).await.expect("write Jump");

        let mut saw_handoff = false;
        let mut saw_jumping_delta = false;
        for _ in 0..8 {
            match read_next_binary_server_packet(&mut bin_stream, &mut rx_buf).await {
                BinaryServerPacket::ZoneHandoff {
                    entity_id,
                    from_zone,
                    to_zone,
                    handoff_token,
                    ..
                } => {
                    assert_eq!(entity_id, self_id);
                    assert_eq!(from_zone, ZONE_VALENFORD_TOWN);
                    assert_eq!(to_zone, ZONE_REDRIDGE_MINE);
                    assert!(handoff_token >= 1);
                    saw_handoff = true;
                }
                BinaryServerPacket::WorldDeltaBatch {
                    zone_id, entities, ..
                } if zone_id == ZONE_REDRIDGE_MINE => {
                    if let Some(me) = entities.iter().find(|e| e.entity_id == self_id) {
                        if me.state.is_jumping {
                            assert_eq!(me.state.uniform, ProtoProfessionUniform::CombatArmor);
                            assert_eq!(me.state.hp_byte, 255);
                            saw_jumping_delta = true;
                        }
                    }
                }
                BinaryServerPacket::WorldDeltaBatch { .. } => {}
                other => panic!("unexpected packet after Jump: {:?}", other),
            }
            if saw_handoff && saw_jumping_delta {
                break;
            }
        }
        assert!(saw_handoff, "expected BinaryServerPacket::ZoneHandoff on border crossing");
        assert!(
            saw_jumping_delta,
            "expected BinaryServerPacket::WorldDeltaBatch with is_jumping == true"
        );

        // 1d. CastSkill in wilderness (Zone 1) -> CombatHit
        let cast_frame = BinaryClientPacket::CastSkill {
            skill: ProtoStarterSkill::MageBolt,
            target_entity: Some(target_entity.id),
            aim_yaw: 0.0,
        }
        .encode()
        .expect("encode CastSkill");
        bin_stream
            .write_all(&cast_frame)
            .await
            .expect("write CastSkill");

        let hit = loop {
            match read_next_binary_server_packet(&mut bin_stream, &mut rx_buf).await {
                BinaryServerPacket::CombatHit {
                    attacker_id,
                    target_id,
                    skill,
                    damage,
                    target_hp_byte,
                    attacker_pvp,
                    ..
                } => break (attacker_id, target_id, skill, damage, target_hp_byte, attacker_pvp),
                BinaryServerPacket::WorldDeltaBatch { .. } => continue,
                other => panic!("unexpected packet after CastSkill: {:?}", other),
            }
        };
        assert_eq!(hit.0, self_id);
        assert_eq!(hit.1, target_entity.id);
        assert_eq!(hit.2, ProtoStarterSkill::MageBolt);
        assert!(hit.3 > 0.0);
        assert!(hit.4 < 255);
        assert_eq!(hit.5, ProtoPvpFlagState::Flagged);

        // 2. Prove backwards-compatible NDJSON client auto-negotiates cleanly on the SAME port!
        let json_stream = TcpStream::connect(addr)
            .await
            .expect("connect NDJSON TcpStream");
        let (j_reader, mut j_writer) = json_stream.into_split();
        let mut j_lines = BufReader::new(j_reader).lines();
        let join_json = serde_json::to_string(&ClientMessage::Join {
            player_name: "JsonExplorer".into(),
            archetype: BaseArchetype::Fighter,
        })
        .expect("serialize Join")
            + "\n";
        j_writer
            .write_all(join_json.as_bytes())
            .await
            .expect("write Join JSON");

        let welcome_line = tokio::time::timeout(Duration::from_secs(3), j_lines.next_line())
            .await
            .expect("timed out waiting for NDJSON Welcome")
            .expect("NDJSON read failed")
            .expect("NDJSON EOF before Welcome");
        let welcome: ServerMessage =
            serde_json::from_str(&welcome_line).expect("parse NDJSON ServerMessage::Welcome");
        assert!(matches!(welcome, ServerMessage::Welcome { .. }));

        drop(bin_stream);
        drop(j_writer);
        server_task.abort();
    }

    #[test]
    fn combat_gcd_self_target_and_spatial_grid_extreme_coords() {
        let mut grid = SpatialGrid::new(50.0);
        let e1 = EntityId::new(1, 1);
        let e2 = EntityId::new(2, 1);
        // Extreme / non-finite coordinates must NEVER panic or overflow i32!
        assert_eq!(grid.cell_coords(Vec3::new(f32::MAX, 0.0, -f32::MAX)), (MAX_SPATIAL_CELL_COORD, -MAX_SPATIAL_CELL_COORD));
        assert_eq!(grid.cell_coords(Vec3::new(f32::NAN, 0.0, f32::INFINITY)), (0, 0));
        grid.insert(e1, Vec3::new(f32::NAN, 0.0, 0.0), 0.0);
        assert_eq!(grid.len(), 0);
        grid.insert(e2, Vec3::new(1e20, 0.0, -1e20), 0.0);
        assert_eq!(grid.len(), 1);
        assert_eq!(grid.count_in_radius(Vec3::new(f32::MAX, 0.0, -f32::MAX), 50.0), 0);
        assert_eq!(grid.count_in_radius(Vec3::new(f32::NAN, 0.0, 0.0), 50.0), 0);

        // Combat self-target rejection & 1.2s GCD enforcement
        let world = Arc::new(Mutex::new(SimWorld::new()));
        let mut cluster = MultiZoneCluster::new(world, 75.0);
        let (p1, _) = cluster.join_player("Fighter".into(), BaseArchetype::Fighter, Vec3::new(40.0, 0.9, 0.0));
        let (p2, _) = cluster.join_player("Target".into(), BaseArchetype::Mage, Vec3::new(42.0, 0.9, 0.0));

        // Self-target strictly rejected (and does not consume GCD).
        assert!(cluster
            .handle_combat_cast_at(p1, Some(p1), StarterSkill::FighterStrike, 10_000)
            .is_err());

        // First valid cast succeeds.
        assert!(cluster
            .handle_combat_cast_at(p1, Some(p2), StarterSkill::FighterStrike, 10_000)
            .is_ok());
        // Cast 500ms later rejected by 1.2s GCD.
        assert!(cluster
            .handle_combat_cast_at(p1, Some(p2), StarterSkill::FighterStrike, 10_500)
            .is_err());
        // Cast after 1,200ms succeeds.
        assert!(cluster
            .handle_combat_cast_at(p1, Some(p2), StarterSkill::FighterStrike, 11_200)
            .is_ok());
    }

    #[tokio::test]
    async fn gateway_security_ndjson_bounds_duplicate_join_gold_mint_clock_speedhack_and_ue59_sprint()
    {
        let mut sim = SimWorld::new();
        // Spawn a PhysicalSafe so DepositSafe exercises real balance checks.
        let safe_entity = sim.ecs.spawn("TownSafe");
        sim.ecs.insert(
            safe_entity,
            PhysicalSafe {
                owner_name: "TownVault".into(),
                stored_gold: 5_000,
                lock_difficulty: 3,
            },
        );
        let world = Arc::new(Mutex::new(sim));
        let cluster = Arc::new(Mutex::new(MultiZoneCluster::new(world.clone(), 75.0)));

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server_task = tokio::spawn(serve_mmo_gateway_on_listener(cluster.clone(), listener));

        // 1. Oversized newline-less NDJSON stream (> MAX_JSON_LINE_BYTES) MUST close socket cleanly!
        let mut oom_stream = TcpStream::connect(addr).await.expect("connect oom");
        let junk = vec![b'A'; MAX_JSON_LINE_BYTES + 2_048];
        let _ = oom_stream.write_all(&junk).await;
        let mut probe = [0u8; 16];
        let read_res = tokio::time::timeout(Duration::from_secs(2), oom_stream.read(&mut probe))
            .await
            .expect("server must close oversized stream promptly");
        assert!(
            matches!(read_res, Ok(0) | Err(_)),
            "oversized newline-less NDJSON stream must be closed by server, got {:?}",
            read_res
        );

        // 2. NDJSON session: Join, reject duplicate Join, reject AdvanceClock, reject free gold minting,
        //    and enforce MovementValidator teleport rejection!
        let j_stream = TcpStream::connect(addr).await.expect("connect json");
        let (j_read, mut j_write) = j_stream.into_split();
        let mut j_lines = BufReader::new(j_read).lines();

        async fn read_next_non_delta(
            lines: &mut tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>,
        ) -> ServerMessage {
            loop {
                let raw = tokio::time::timeout(Duration::from_secs(2), lines.next_line())
                    .await
                    .expect("timeout")
                    .expect("io")
                    .expect("eof");
                let msg: ServerMessage = serde_json::from_str(&raw).expect("parse ServerMessage");
                if !matches!(msg, ServerMessage::WorldDelta { .. }) {
                    return msg;
                }
            }
        }

        // First Join succeeds.
        let join_msg = serde_json::to_string(&ClientMessage::Join {
            player_name: "HonestHero".into(),
            archetype: BaseArchetype::Fighter,
        })
        .unwrap()
            + "\n";
        j_write.write_all(join_msg.as_bytes()).await.unwrap();
        assert!(matches!(
            read_next_non_delta(&mut j_lines).await,
            ServerMessage::Welcome { .. }
        ));

        // Duplicate Join rejected (no orphan entity!).
        j_write.write_all(join_msg.as_bytes()).await.unwrap();
        assert!(matches!(
            read_next_non_delta(&mut j_lines).await,
            ServerMessage::ActionNotice { ok: false, .. }
        ));

        // Public AdvanceClock rejected!
        let clock_msg = serde_json::to_string(&ClientMessage::AdvanceClock { hours: 6.0 }).unwrap()
            + "\n";
        j_write.write_all(clock_msg.as_bytes()).await.unwrap();
        assert!(matches!(
            read_next_non_delta(&mut j_lines).await,
            ServerMessage::ActionNotice { ok: false, .. }
        ));

        // Free gold minting rejected (player starts with 100g, tries to deposit 250_000g!).
        let mint_msg =
            serde_json::to_string(&ClientMessage::DepositSafe { gold: 250_000 }).unwrap() + "\n";
        j_write.write_all(mint_msg.as_bytes()).await.unwrap();
        assert!(matches!(
            read_next_non_delta(&mut j_lines).await,
            ServerMessage::ActionNotice { ok: false, .. }
        ));
        {
            let w = world.lock().unwrap();
            assert_eq!(w.ecs.get::<PhysicalSafe>(safe_entity).unwrap().stored_gold, 5_000);
        }

        // Valid DepositSafe within player's 100g balance deducts from player and credits safe!
        let valid_dep =
            serde_json::to_string(&ClientMessage::DepositSafe { gold: 40 }).unwrap() + "\n";
        j_write.write_all(valid_dep.as_bytes()).await.unwrap();
        assert!(matches!(
            read_next_non_delta(&mut j_lines).await,
            ServerMessage::ActionNotice { ok: true, .. }
        ));
        {
            let w = world.lock().unwrap();
            assert_eq!(w.ecs.get::<PhysicalSafe>(safe_entity).unwrap().stored_gold, 5_040);
        }

        // NDJSON illegal 100m teleport rejected by MovementValidator!
        let tp_msg = serde_json::to_string(&ClientMessage::MoveInput {
            position: Vec3::new(100.0, 0.9, 8.0),
            yaw: 0.0,
        })
        .unwrap()
            + "\n";
        j_write.write_all(tp_msg.as_bytes()).await.unwrap();
        assert!(matches!(
            read_next_non_delta(&mut j_lines).await,
            ServerMessage::ActionNotice { ok: false, .. }
        ));

        // 3. UE 5.9 Binary Client: connects at PlayerStart (-22.0, 0.99, 0.0) and sprints at 8.40 m/s
        //    -> ZERO anti-cheat strikes!
        let mut ue_stream = TcpStream::connect(addr).await.expect("connect UE binary");
        let mut rx_buf = Vec::with_capacity(4096);
        let mut x = VALENFORD_PLAYER_START.x;
        let mut ts_ms = 50_000u64; // Simulate client open for 50s before connecting!
        let mut ue_entity_id = None;
        for step in 0..5u32 {
            if step > 0 {
                x += 0.84; // 8.40 m/s over 100ms = exact UE 5.9 LeftShift sprint speed!
                ts_ms += 100;
            }
            let frame = BinaryClientPacket::MoveInput {
                seq: step + 1,
                timestamp_ms: ts_ms,
                position: [x, VALENFORD_PLAYER_START.y, VALENFORD_PLAYER_START.z],
                yaw: 0.0,
                is_sprinting: true,
            }
            .encode()
            .unwrap();
            ue_stream.write_all(&frame).await.unwrap();
            let pkt = read_next_binary_server_packet(&mut ue_stream, &mut rx_buf).await;
            if let BinaryServerPacket::WorldDeltaBatch {
                anchor_pos,
                entities,
                ..
            } = pkt
            {
                assert!((anchor_pos[0] - x).abs() <= 0.05);
                if ue_entity_id.is_none() {
                    ue_entity_id = entities
                        .iter()
                        .find(|e| (e.position[0] - x).abs() <= 0.1)
                        .map(|e| e.entity_id);
                }
            }
        }
        let ue_eid = ue_entity_id.expect("UE player entity id");
        {
            let c = cluster.lock().unwrap();
            assert_eq!(
                c.movement_validator.strikes(ue_eid),
                0,
                "UE 5.9 PlayerStart + 8.40 m/s sprint must accrue 0 anti-cheat strikes"
            );
        }

        drop(j_write);
        drop(ue_stream);
        server_task.abort();
    }
}
