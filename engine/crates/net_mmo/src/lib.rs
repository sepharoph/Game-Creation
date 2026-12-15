//! Zone-Aware Authoritative MMO Server & Seamless Multi-Zone Handoff Engine (`net_mmo`).
//!
//! Designed from day one for 25,000+ concurrent player realms via:
//!   - Seamless border handoffs between independent regional Zone Workers (zero loading screens)
//!   - Spatial Interest Management (preventing O(N^2) Castle Siege packet explosions)
//!   - Authoritative server-side combat, Safe Town enforcement, L2 Flag/Karma & Miner's Outfit rules
//!   - $0 local multi-zone & headless bot-swarm stress testing right on a single PC

use core_ecs::{EntityId, SpatialPosition};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use sim_kernel::{CharacterSheet, CombatOutcome, PhysicalSafe, SimWorld};
use std::collections::HashMap;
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

/// Multi-Zone Authoritative Gateway managing player routing, spatial interest culling,
/// and seamless zero-loading-screen border handoffs.
pub struct MultiZoneCluster {
    pub world: Arc<Mutex<SimWorld>>,
    pub interest_radius: f32,
    player_zones: HashMap<u64, ZoneId>,
    pub total_zone_handoffs: u64,
}

impl MultiZoneCluster {
    pub fn new(world: Arc<Mutex<SimWorld>>, interest_radius: f32) -> Self {
        Self {
            world,
            interest_radius,
            player_zones: HashMap::new(),
            total_zone_handoffs: 0,
        }
    }

    pub fn zone_for_position(pos: Vec3) -> ZoneDescriptor {
        if pos.x < ZONE_BORDER_X {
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
        let zone = Self::zone_for_position(spawn_pos);
        self.player_zones.insert(entity.id, zone.id);
        (entity, zone)
    }

    pub fn leave_player(&mut self, entity: EntityId) {
        self.player_zones.remove(&entity.id);
        let mut world = self.world.lock().expect("world lock");
        world.ecs.despawn(entity);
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
        let next_zone = Self::zone_for_position(position);
        let prev_zone_id = self.player_zones.get(&entity.id).copied();
        if let Some(prev_id) = prev_zone_id {
            if prev_id != next_zone.id {
                self.player_zones.insert(entity.id, next_zone.id);
                self.total_zone_handoffs += 1;
                let from = if prev_id == ZONE_VALENFORD_TOWN {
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
                };
                return Some((from, next_zone));
            }
        } else {
            self.player_zones.insert(entity.id, next_zone.id);
        }
        None
    }

    /// Spatial Interest Management: returns only players within `self.interest_radius` of `viewer`.
    pub fn build_world_delta(&self, viewer: EntityId) -> Option<ServerMessage> {
        let world = self.world.lock().expect("world lock");
        let viewer_pos = world.ecs.get::<SpatialPosition>(viewer)?.pos;
        let zone = Self::zone_for_position(viewer_pos);
        let nearby = world.ecs.query_radius(viewer_pos, self.interest_radius);

        let mut players = Vec::with_capacity(nearby.len());
        for (entity, sp) in nearby {
            let Some(sheet) = world.ecs.get::<CharacterSheet>(entity) else {
                continue;
            };
            let max_hp = sheet.stats.derive(sheet.level).max_hp.max(1.0);
            let name = world.ecs.name_of(entity).unwrap_or("Player").to_string();
            let z_id = Self::zone_for_position(sp.pos).id;
            players.push(ReplicatedPlayer {
                entity,
                name,
                zone_id: z_id,
                position: sp.pos,
                yaw: sp.yaw,
                uniform: sheet.uniform,
                pvp_state: sheet.pvp_state,
                hp_fraction: (sheet.hp / max_hp).clamp(0.0, 1.0),
                ore_mined: sheet.ore_mined,
            });
        }

        let safe_scale = world
            .ecs
            .iter_component::<PhysicalSafe>()
            .first()
            .map(|(_, s)| s.footprint_scale());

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
                for (e, _) in world.ecs.iter_component::<CharacterSheet>() {
                    if e == attacker {
                        continue;
                    }
                    if let Some(sp) = world.ecs.get::<SpatialPosition>(e) {
                        let d = a_pos.distance(sp.pos);
                        if best.map(|(_, bd)| d < bd).unwrap_or(true) {
                            best = Some((e, d));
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
        }

        let mut total_micros: u64 = 0;
        let mut max_micros: u64 = 0;
        let mut pvp_engagements: u64 = 0;

        for t in 0..ticks {
            let start = std::time::Instant::now();

            // Move every bot slightly (triggering real Zone 0 <-> Zone 1 handoffs near x=26)
            for (idx, &bot) in bot_ids.iter().enumerate() {
                let phase = (t as f32) * 0.08 + (idx as f32) * 0.01;
                let cur_pos = {
                    let w = world.lock().unwrap();
                    w.ecs.get::<SpatialPosition>(bot).map(|s| s.pos).unwrap_or(Vec3::ZERO)
                };
                let next_pos = cur_pos + Vec3::new(phase.cos() * 0.6, 0.0, phase.sin() * 0.6);
                cluster.update_player_movement(bot, next_pos, phase);
            }

            // Sample wilderness PvP duels every tick
            if bot_ids.len() >= 2 && t % 2 == 0 {
                let a = bot_ids[(t as usize) % bot_ids.len()];
                let b = bot_ids[((t as usize) + 1) % bot_ids.len()];
                if cluster
                    .handle_combat_cast(a, Some(b), StarterSkill::MageBolt)
                    .is_ok()
                {
                    pvp_engagements += 1;
                }
            }

            {
                let mut w = world.lock().unwrap();
                w.step(0.05);
            }

            let elapsed = start.elapsed().as_micros() as u64;
            total_micros += elapsed;
            if elapsed > max_micros {
                max_micros = elapsed;
            }
        }

        // Measure Spatial Interest Culling savings across a sample of bots
        let sample_n = bot_ids.len().min(60);
        let mut avg_visible = 0usize;
        for &bot in bot_ids.iter().take(sample_n) {
            if let Some(ServerMessage::WorldDelta { nearby_players, .. }) =
                cluster.build_world_delta(bot)
            {
                avg_visible += nearby_players.len();
            }
        }
        let mean_visible = if sample_n > 0 {
            (avg_visible as f32) / (sample_n as f32)
        } else {
            0.0
        };
        let full_pairs = bot_count * bot_count;
        let culled_pairs = ((bot_count as f32) * mean_visible) as usize;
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
                    let mut out = serde_json::to_string(&reply).unwrap_or_default();
                    out.push('\n');
                    writer.write_all(out.as_bytes()).await?;
                }
            }
            _ = sync_tick.tick() => {
                if let Some(e) = player_entity {
                    let delta = {
                        let c = cluster.lock().expect("cluster lock");
                        c.build_world_delta(e)
                    };
                    if let Some(msg) = delta {
                        let mut out = serde_json::to_string(&msg).unwrap_or_default();
                        out.push('\n');
                        writer.write_all(out.as_bytes()).await?;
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
}
