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
use serde::{Deserialize, Serialize};
use sim_kernel::{CharacterSheet, CombatOutcome, PhysicalSafe, SimWorld};
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{interval, Duration};
use world_schema::{BaseArchetype, ProfessionUniform, PvpFlagState, StarterSkill, ZoneKind};

/// Logical Zone Worker ID (in production each Zone runs on its own dedicated server process).
pub type ZoneId = u16;

pub const ZONE_VALENFORD_TOWN: ZoneId = 0;
pub const ZONE_REDRIDGE_MINE: ZoneId = 1;
/// X-axis seam separating Valenford Safe Town (Zone 0) from Redridge Contested Mine (Zone 1).
pub const ZONE_BORDER_X: f32 = 26.0;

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
    pub fn cell_coords(&self, pos: Vec3) -> (i32, i32) {
        (
            (pos.x / self.cell_size).floor() as i32,
            (pos.z / self.cell_size).floor() as i32,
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
        let r_sq = radius * radius;
        let cx_pos = center.x;
        let cz_pos = center.z;
        let (min_cx, max_cx, min_cz, max_cz) = if radius <= self.cell_size {
            let (cx, cz) = self.cell_coords(center);
            (cx - 1, cx + 1, cz - 1, cz + 1)
        } else {
            (
                ((cx_pos - radius) / self.cell_size).floor() as i32,
                ((cx_pos + radius) / self.cell_size).floor() as i32,
                ((cz_pos - radius) / self.cell_size).floor() as i32,
                ((cz_pos + radius) / self.cell_size).floor() as i32,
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
        let r_sq = radius * radius;
        let cx_pos = center.x;
        let cz_pos = center.z;
        let (min_cx, max_cx, min_cz, max_cz) = if radius <= self.cell_size {
            let (cx, cz) = self.cell_coords(center);
            (cx - 1, cx + 1, cz - 1, cz + 1)
        } else {
            (
                ((cx_pos - radius) / self.cell_size).floor() as i32,
                ((cx_pos + radius) / self.cell_size).floor() as i32,
                ((cz_pos - radius) / self.cell_size).floor() as i32,
                ((cz_pos + radius) / self.cell_size).floor() as i32,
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
    pub spatial_grid: SpatialGrid,
    pub total_zone_handoffs: u64,
}

impl MultiZoneCluster {
    pub fn new(world: Arc<Mutex<SimWorld>>, interest_radius: f32) -> Self {
        let mut cluster = Self {
            world,
            interest_radius,
            player_zones: FastMap::default(),
            spatial_grid: SpatialGrid::new(interest_radius.max(1.0)),
            total_zone_handoffs: 0,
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
        let entity = {
            let mut world = self.world.lock().expect("world lock");
            world.spawn_player(name, archetype, spawn_pos)
        };
        let zone_id = Self::zone_id_for_position(spawn_pos);
        self.player_zones.insert(entity.id, zone_id);
        self.spatial_grid.upsert(entity, spawn_pos, 0.0);
        (entity, Self::zone_descriptor(zone_id))
    }

    pub fn leave_player(&mut self, entity: EntityId) {
        self.player_zones.remove(&entity.id);
        self.spatial_grid.remove(entity);
        let mut world = self.world.lock().expect("world lock");
        world.despawn_entity(entity);
    }

    /// Update player position authoritatively and check for seamless Multi-Zone Handoff.
    pub fn update_player_movement(
        &mut self,
        entity: EntityId,
        position: Vec3,
        yaw: f32,
    ) -> Option<(ZoneDescriptor, ZoneDescriptor)> {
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

    /// Execute an authoritative Fighter/Mage starter skill (auto-selecting nearest target if omitted).
    pub fn handle_combat_cast(
        &self,
        attacker: EntityId,
        explicit_target: Option<EntityId>,
        skill: StarterSkill,
    ) -> Result<CombatOutcome, String> {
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

        world
            .cast_starter_skill(attacker, target, skill, false)
            .map_err(|e| e.to_string())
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

/// Start the local authoritative Multi-Zone MMO Gateway server on `addr` (e.g. `127.0.0.1:8000`).
pub async fn serve_mmo_gateway(
    cluster: Arc<Mutex<MultiZoneCluster>>,
    addr: &str,
) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    log::info!("Authoritative Multi-Zone MMO Gateway listening on tcp://{}", addr);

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
    let (reader, mut writer) = socket.into_split();
    let mut lines = BufReader::new(reader).lines();
    let mut player_entity: Option<EntityId> = None;
    let mut sync_tick = interval(Duration::from_millis(100));
    let mut send_buf: Vec<u8> = Vec::with_capacity(2048);

    loop {
        tokio::select! {
            maybe_line = lines.next_line() => {
                let Some(line) = maybe_line? else {
                    break;
                };
                if line.trim().is_empty() {
                    continue;
                }
                let Ok(msg) = serde_json::from_str::<ClientMessage>(&line) else {
                    continue;
                };

                let outgoing: Option<ServerMessage> = match msg {
                    ClientMessage::Join { player_name, archetype } => {
                        let spawn_pos = Vec3::new(0.0, 0.9, 8.0);
                        let (entity, zone) = {
                            let mut c = cluster.lock().expect("cluster lock");
                            c.join_player(player_name, archetype, spawn_pos)
                        };
                        player_entity = Some(entity);
                        Some(ServerMessage::Welcome { entity, zone })
                    }
                    ClientMessage::MoveInput { position, yaw } => {
                        if let Some(e) = player_entity {
                            let mut c = cluster.lock().expect("cluster lock");
                            c.update_player_movement(e, position, yaw)
                                .map(|(from_zone, to_zone)| ServerMessage::ZoneHandoff {
                                    from_zone,
                                    to_zone,
                                })
                        } else {
                            None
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
                        let world = cluster.lock().expect("cluster lock").world.clone();
                        let mut w = world.lock().expect("world lock");
                        w.world_hour = (w.world_hour + hours).rem_euclid(24.0);
                        Some(ServerMessage::ActionNotice {
                            ok: true,
                            message: format!("World clock advanced to {:.1}h", w.world_hour),
                        })
                    }
                    ClientMessage::DepositSafe { gold } => {
                        let world = cluster.lock().expect("cluster lock").world.clone();
                        let mut w = world.lock().expect("world lock");
                        let safe_id = w.ecs.iter_component::<PhysicalSafe>().first().map(|(e, _)| *e);
                        if let Some(sid) = safe_id {
                            let _ = w.deposit_into_safe(sid, gold);
                            Some(ServerMessage::ActionNotice {
                                ok: true,
                                message: format!("Deposited {}g into Guild Treasury Safe", gold),
                            })
                        } else {
                            None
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
}
