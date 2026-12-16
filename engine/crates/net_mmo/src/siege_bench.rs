//! Real 500-Player Stacked Castle Gate Siege Benchmark (`50 m` Radius).
//!
//! Exercises the converged Round 2 production architecture under worst-case spatial
//! density — 500 active combatants + 20 Castle Guard NPCs stacked tightly within a
//! `50 m` radius around Highspire Castle's main gate (`(0, 0, 0)`):
//! - Deterministic `SimWorld` movement & synchronized siege ability casts every tick (20 Hz).
//! - `net_proto::ViewerReplicator` enforcing 96-actor rank-tiered replication
//!   (`32@20Hz / 32@5Hz / 32@2Hz`), pre-baseline hidden-guard redaction, and per-client
//!   `24 KiB/s` (`4 KiB` burst) shedding, including 25 throttled slow readers.
//! - Real `net_proto::codec::BinaryServerPacket::WorldDeltaBatch` compact binary delta
//!   encoding into reusable per-viewer byte buffers.
//! - Live `world_store::WriteAheadStore` recording Class A checkpoints and async Class B
//!   siege combat/tax commits off the 20 Hz tick thread.
//! - Separate per-phase instrumentation (simulation, selection, binary encode, WAL enqueue)
//!   and exact `avg / p50 / p95 / p99 / max` latency verification against the `p99 <= 35 ms` gate.

use crate::SpatialGrid;
use core_ecs::{EntityId, SpatialPosition};
use glam::Vec3;
use net_proto::{
    AuthoritativeEntitySnapshot, BinaryServerPacket, CompactEntityDelta, PackedEntityState,
    ProfessionUniform as ProtoUniform, PvpFlagState as ProtoPvpFlag, StarterSkill as ProtoSkill,
    ViewerPermissions, ViewerReplicator, MAX_REPLICATED_ACTORS, REDACTED_GUARD_LABEL,
};
use serde::{Deserialize, Serialize};
use sim_kernel::{CharacterSheet, SimWorld};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Barrier, RwLock};
use std::time::Instant;
use world_schema::{BaseArchetype, PvpFlagState, StarterSkill, ZoneKind, ZoneVolume};
use world_store::{PersistMutation, PlayerStatsSnapshot, WriteAheadConfig, WriteAheadStore};

/// Default Highspire Castle main gate siege player count.
pub const DEFAULT_SIEGE_PLAYERS: usize = 500;
/// Number of Highspire Castle Guard NPCs patrolling inside the gate arena.
pub const SIEGE_CASTLE_GUARD_NPCS: usize = 20;
/// Default benchmark tick count (`200` ticks = 10 seconds at 20 Hz).
pub const DEFAULT_SIEGE_TICKS: u32 = 200;
/// Stacked siege arena radius around Highspire Castle's main gate (`50 m`).
pub const SIEGE_GATE_RADIUS_M: f32 = 50.0;
/// Authoritative 20 Hz tick budget (`50 ms`) and converged Round 2 `p99` gate (`35 ms`).
pub const SIEGE_P99_GATE_MS: f64 = 35.0;
/// Number of simulated slow/stalled TCP readers to prove healthy client isolation.
pub const DEFAULT_THROTTLED_CLIENTS: usize = 25;

const HIGHSPIRE_ESTATE_ID: u64 = 7_700;
const HIGHSPIRE_ZONE_ID: u16 = 2;
const TICK_DT_SECS: f32 = 0.05;
const TICK_DT_MS: u64 = 50;

static BENCH_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempWalDir {
    path: PathBuf,
}

impl TempWalDir {
    fn new(label: &str) -> Self {
        let seq = BENCH_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "veldris_siege_bench_{label}_{}_{}",
            std::process::id(),
            seq
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp siege bench WAL dir");
        Self { path }
    }
}

impl Drop for TempWalDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Instrumented metrics report produced by the 500-player stacked castle gate benchmark.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiegeGateBenchmarkReport {
    pub players: usize,
    pub npcs: usize,
    pub ticks: u32,
    pub avg_tick_ms: f64,
    pub p50_tick_ms: f64,
    pub p95_tick_ms: f64,
    pub p99_tick_ms: f64,
    pub max_tick_ms: f64,
    pub avg_sim_ms: f64,
    pub avg_selection_ms: f64,
    pub avg_encode_ms: f64,
    pub avg_wal_enqueue_ms: f64,
    pub total_binary_bytes: u64,
    pub avg_client_kib_per_sec: f64,
    pub throttled_disconnects: usize,
    pub healthy_max_queue_age_ms: u64,
    pub redacted_guard_checks: u64,
    pub wal_records_persisted: u64,
    pub passed_35ms_p99_gate: bool,
}

struct ViewerBenchSlot {
    is_throttled: bool,
    connected: bool,
    position: [f32; 3],
    perms: ViewerPermissions,
    replicator: ViewerReplicator,
    delta_buf: Vec<CompactEntityDelta>,
    wire_buf: Vec<u8>,
    last_ordered_bytes_sent: u64,
}

#[derive(Default)]
struct ShardTickSummary {
    binary_bytes: u64,
    active_viewer_ticks: u64,
    throttled_disconnects: usize,
    healthy_max_queue_age_ms: u64,
    redacted_guard_checks: u64,
}

#[derive(Default)]
struct SharedTickFrame {
    tick: u64,
    now_ms: u64,
    world_hour: f32,
    combat_hit_bytes: Vec<u8>,
}

fn percentile_sorted(sorted: &[f64], pct: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f64) * pct).ceil() as usize;
    let clamped = idx.saturating_sub(1).min(sorted.len() - 1);
    sorted[clamped]
}

#[inline]
fn to_proto_pvp(state: PvpFlagState) -> ProtoPvpFlag {
    match state {
        PvpFlagState::Neutral => ProtoPvpFlag::Neutral,
        PvpFlagState::Flagged { .. } => ProtoPvpFlag::Flagged,
        PvpFlagState::Chaotic { .. } => ProtoPvpFlag::Chaotic,
    }
}

/// Synchronously runs the Highspire Castle stacked siege gate benchmark by creating a local
/// Tokio runtime for the background `WriteAheadStore` worker.
pub fn run_siege_gate_benchmark(player_count: usize, ticks: u32) -> SiegeGateBenchmarkReport {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("build benchmark tokio runtime");
    rt.block_on(run_siege_gate_benchmark_async(player_count, ticks))
}

/// Asynchronously runs the Highspire Castle stacked siege gate benchmark inside an active
/// Tokio runtime, returning the full instrumented [`SiegeGateBenchmarkReport`].
pub async fn run_siege_gate_benchmark_async(
    player_count: usize,
    ticks: u32,
) -> SiegeGateBenchmarkReport {
    let player_count = player_count.max(4);
    let ticks = ticks.max(1);
    let npc_count = SIEGE_CASTLE_GUARD_NPCS;
    let throttled_count = DEFAULT_THROTTLED_CLIENTS.min(player_count / 4).max(1);

    // 1. Live WriteAheadStore in a clean temporary directory (Class A checkpoints + async Class B commits).
    let wal_dir = TempWalDir::new("highspire_gate");
    let wal = WriteAheadStore::open_with_config(
        &wal_dir.path,
        WriteAheadConfig {
            channel_capacity: 16_384,
            sync_on_flush: false,
            auto_checkpoint_every: None,
        },
    )
    .expect("open siege bench WriteAheadStore");

    // 2. Authoritative SimWorld + SpatialGrid centered at Highspire Castle Main Gate (0, 0, 0).
    let mut sim = SimWorld::new();
    sim.zones.push(ZoneVolume {
        name: "Highspire Castle Main Gate".into(),
        kind: ZoneKind::CastleSiegeGround,
        center: Vec3::ZERO,
        radius: SIEGE_GATE_RADIUS_M,
        controlling_castle: Some("Highspire Citadel".into()),
        tax_rate_percent: 10.0,
    });
    let mut spatial_grid = SpatialGrid::new(SIEGE_GATE_RADIUS_M);

    let mut player_entities: Vec<EntityId> = Vec::with_capacity(player_count);
    let mut player_positions: Vec<Vec3> = Vec::with_capacity(player_count);
    let mut player_radii: Vec<f32> = Vec::with_capacity(player_count);
    let mut player_angles: Vec<f32> = Vec::with_capacity(player_count);
    let mut snapshots: Vec<AuthoritativeEntitySnapshot> =
        Vec::with_capacity(player_count + npc_count);

    // Spawn `player_count` combatants densely inside a 50 m radius using golden-angle pairs
    // so adjacent `(2k, 2k+1)` opponents clash within melee/spell range around the castle gate.
    for i in 0..player_count {
        let pair_idx = i / 2;
        let pair_count = (player_count / 2).max(1);
        let base_angle = (pair_idx as f32) * 2.399_963_1;
        let frac = ((pair_idx as f32) + 0.5) / (pair_count as f32);
        let base_radius = 4.0 + frac.sqrt() * (SIEGE_GATE_RADIUS_M - 6.0);
        let side_offset = if i % 2 == 0 { -0.9 } else { 0.9 };
        let radius = (base_radius + side_offset).clamp(2.5, SIEGE_GATE_RADIUS_M - 0.5);
        let angle = base_angle + if i % 2 == 0 { 0.0 } else { 0.02 };
        let pos = Vec3::new(angle.cos() * radius, 0.9, angle.sin() * radius);
        let arch = if i % 2 == 0 {
            BaseArchetype::Fighter
        } else {
            BaseArchetype::Mage
        };
        let entity = sim.spawn_player(format!("SiegeFighter_{i:04}"), arch, pos);
        spatial_grid.insert(entity, pos, angle);

        player_entities.push(entity);
        player_positions.push(pos);
        player_radii.push(radius);
        player_angles.push(angle);

        snapshots.push(AuthoritativeEntitySnapshot {
            entity_id: entity.id,
            position: [pos.x, pos.y, pos.z],
            yaw: angle,
            state: PackedEntityState {
                pvp_flag: ProtoPvpFlag::Neutral,
                uniform: ProtoUniform::CombatArmor,
                is_jumping: false,
                hp_byte: 255,
            },
            zone_id: HIGHSPIRE_ZONE_ID,
            display_label: format!("SiegeFighter_{i:04}"),
            is_estate_guard: false,
            estate_id: None,
            hidden_guard_tier: None,
        });
    }

    // Spawn 20 Highspire Castle Guard NPCs with concealed ShadowBaneElite tiers right at the gate.
    let guard_base_id = 100_000u64;
    let mut guard_entity_ids = Vec::with_capacity(npc_count);
    for g in 0..npc_count {
        let guard_id = guard_base_id + g as u64;
        guard_entity_ids.push(guard_id);
        let angle = (g as f32) * (std::f32::consts::TAU / npc_count as f32);
        let radius = 8.0 + (g % 3) as f32 * 3.5;
        let pos = [angle.cos() * radius, 0.9, angle.sin() * radius];
        snapshots.push(AuthoritativeEntitySnapshot {
            entity_id: guard_id,
            position: pos,
            yaw: angle,
            state: PackedEntityState {
                pvp_flag: ProtoPvpFlag::Neutral,
                uniform: ProtoUniform::CombatArmor,
                is_jumping: false,
                hp_byte: 255,
            },
            zone_id: HIGHSPIRE_ZONE_ID,
            display_label: "ShadowBaneElite Gatekeeper".to_string(),
            is_estate_guard: true,
            estate_id: Some(HIGHSPIRE_ESTATE_ID),
            hidden_guard_tier: Some(4),
        });
    }

    // Build per-viewer replicators, permissions, and reusable encoding buffers.
    let mut viewers: Vec<ViewerBenchSlot> = Vec::with_capacity(player_count);
    for (idx, &entity) in player_entities.iter().enumerate() {
        let mut perms = ViewerPermissions::new(entity.id);
        let target_idx = (idx + 1) % player_count;
        perms.direct_interaction_entity = Some(player_entities[target_idx].id);
        perms
            .combat_threat_entities
            .insert(player_entities[(idx + 2) % player_count].id);
        // Only a small vanguard (first 4 healthy players) are in direct combat with Guard 0;
        // all other 496 players must strictly receive pre-baseline redacted "Estate Guard" records.
        if idx >= throttled_count && idx < throttled_count + 4 {
            perms.active_combat_entities.insert(guard_entity_ids[0]);
        }

        let pos = player_positions[idx];
        viewers.push(ViewerBenchSlot {
            is_throttled: idx < throttled_count,
            connected: true,
            position: [pos.x, pos.y, pos.z],
            perms,
            replicator: ViewerReplicator::new(entity.id),
            delta_buf: Vec::with_capacity(MAX_REPLICATED_ACTORS),
            wire_buf: Vec::with_capacity(2_048),
            last_ordered_bytes_sent: 0,
        });
    }

    let worker_count = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 8))
        .unwrap_or(4)
        .min(player_count);

    // Partition viewers into disjoint owned shards for zero-lock parallel selection & binary encode.
    let mut shards: Vec<Vec<ViewerBenchSlot>> = (0..worker_count).map(|_| Vec::new()).collect();
    for (idx, slot) in viewers.into_iter().enumerate() {
        shards[idx % worker_count].push(slot);
    }

    let shared_snapshots = RwLock::new(snapshots);
    let shared_positions = RwLock::new(player_positions);
    let shared_frame = RwLock::new(SharedTickFrame::default());
    let shard_summaries: Vec<RwLock<ShardTickSummary>> = (0..worker_count)
        .map(|_| RwLock::new(ShardTickSummary::default()))
        .collect();

    let barrier_sel_start = Barrier::new(worker_count + 1);
    let barrier_sel_end = Barrier::new(worker_count + 1);
    let barrier_enc_end = Barrier::new(worker_count + 1);

    let rt_handle = tokio::runtime::Handle::current();
    let mut async_class_b_tasks = Vec::new();

    let mut tick_ms_samples: Vec<f64> = Vec::with_capacity(ticks as usize);
    let mut total_sim_ms = 0.0_f64;
    let mut total_selection_ms = 0.0_f64;
    let mut total_encode_ms = 0.0_f64;
    let mut total_wal_enqueue_ms = 0.0_f64;

    let mut combat_hit_scratch: Vec<u8> = Vec::with_capacity(64);
    let default_stats = PlayerStatsSnapshot::default();

    std::thread::scope(|scope| {
        for (shard_idx, mut shard_viewers) in shards.into_iter().enumerate() {
            let snaps_ref = &shared_snapshots;
            let pos_ref = &shared_positions;
            let frame_ref = &shared_frame;
            let summary_ref = &shard_summaries[shard_idx];
            let b_sel_start = &barrier_sel_start;
            let b_sel_end = &barrier_sel_end;
            let b_enc_end = &barrier_enc_end;

            scope.spawn(move || {
                let mut local_summary = ShardTickSummary::default();

                for _ in 0..ticks {
                    b_sel_start.wait();

                    // Phase 2: 96-actor rank-tiered selection, pre-baseline guard redaction & budget shedding.
                    let (tick, now_ms, world_hour) = {
                        let snaps = snaps_ref.read().expect("snapshots read lock");
                        let positions = pos_ref.read().expect("positions read lock");
                        let frame = frame_ref.read().expect("frame read lock");

                        for (local_i, slot) in shard_viewers.iter_mut().enumerate() {
                            if !slot.connected {
                                continue;
                            }
                            let global_idx = local_i * worker_count + shard_idx;
                            let p = positions[global_idx];
                            slot.position = [p.x, p.y, p.z];

                            // Enqueue ordered combat hit event onto every active client every tick.
                            slot.replicator
                                .enqueue_ordered_event(frame.now_ms, frame.combat_hit_bytes.clone());

                            let socket_cap = if slot.is_throttled { 0 } else { usize::MAX };
                            let out = slot.replicator.step_tick_with_socket_cap(
                                frame.tick,
                                frame.now_ms,
                                socket_cap,
                                slot.position,
                                &slot.perms,
                                &snaps,
                            );

                            debug_assert!(out.active_counts.total() <= MAX_REPLICATED_ACTORS);

                            // Verify pre-baseline redaction invariant on every due estate guard record.
                            slot.delta_buf.clear();
                            for upd in &out.transmit_plan.sent_movements {
                                if upd.record.is_estate_guard {
                                    local_summary.redacted_guard_checks += 1;
                                    if !slot.perms.can_see_hidden_guard_tier(
                                        upd.record.estate_id,
                                        upd.record.entity_id,
                                    ) {
                                        debug_assert_eq!(upd.record.hidden_guard_tier, None);
                                        debug_assert_eq!(
                                            upd.record.display_label,
                                            REDACTED_GUARD_LABEL
                                        );
                                    }
                                }
                                slot.delta_buf.push(upd.record.to_compact_delta());
                            }

                            let ordered_bytes: u64 = out
                                .transmit_plan
                                .sent_ordered_events
                                .iter()
                                .map(|ev| ev.payload_bytes.len() as u64)
                                .sum();
                            slot.last_ordered_bytes_sent = ordered_bytes;

                            if slot.is_throttled {
                                if out.transmit_plan.should_disconnect {
                                    slot.connected = false;
                                    local_summary.throttled_disconnects += 1;
                                }
                            } else {
                                local_summary.active_viewer_ticks += 1;
                                local_summary.healthy_max_queue_age_ms = local_summary
                                    .healthy_max_queue_age_ms
                                    .max(out.transmit_plan.oldest_pending_ordered_age_ms);
                            }
                        }

                        (frame.tick, frame.now_ms, frame.world_hour)
                    };

                    b_sel_end.wait();

                    // Phase 3: Compact binary WorldDeltaBatch encoding into reusable byte buffers.
                    let _ = now_ms;
                    for slot in &mut shard_viewers {
                        if !slot.connected || slot.is_throttled {
                            continue;
                        }
                        slot.wire_buf.clear();
                        let pkt = BinaryServerPacket::WorldDeltaBatch {
                            tick,
                            world_hour,
                            zone_id: HIGHSPIRE_ZONE_ID,
                            anchor_pos: slot.position,
                            entities: std::mem::take(&mut slot.delta_buf),
                        };
                        pkt.encode_into(&mut slot.wire_buf)
                            .expect("WorldDeltaBatch binary encode");
                        let BinaryServerPacket::WorldDeltaBatch { entities, .. } = pkt else {
                            unreachable!();
                        };
                        slot.delta_buf = entities;

                        local_summary.binary_bytes +=
                            (slot.wire_buf.len() as u64) + slot.last_ordered_bytes_sent;
                    }

                    b_enc_end.wait();
                }

                *summary_ref.write().expect("summary write lock") = local_summary;
            });
        }

        // Main simulation tick loop (20 Hz authoritative gate skirmish).
        for t in 0..ticks {
            let tick_start = Instant::now();
            let now_ms = u64::from(t) * TICK_DT_MS;

            // --- Phase 1: Simulation (Movement + Synchronized Ability Casts + SimWorld::step) ---
            let sim_start = Instant::now();
            spatial_grid.clear();
            {
                let mut positions = shared_positions.write().expect("positions write lock");
                let mut snaps = shared_snapshots.write().expect("snapshots write lock");

                for i in 0..player_count {
                    let pair_idx = i / 2;
                    let angular_speed = if pair_idx % 2 == 0 { 0.045 } else { -0.045 };
                    player_angles[i] += angular_speed;
                    let r_osc = ((t as f32) * 0.12 + (pair_idx as f32) * 0.07).sin() * 1.25;
                    let r = (player_radii[i] + r_osc).clamp(2.5, SIEGE_GATE_RADIUS_M - 0.5);
                    let next_pos =
                        Vec3::new(player_angles[i].cos() * r, 0.9, player_angles[i].sin() * r);
                    positions[i] = next_pos;

                    let entity = player_entities[i];
                    if let Some(sp) = sim.ecs.get_mut::<SpatialPosition>(entity) {
                        sp.pos = next_pos;
                        sp.yaw = player_angles[i];
                    }
                    spatial_grid.insert(entity, next_pos, player_angles[i]);

                    let snap = &mut snaps[i];
                    snap.position = [next_pos.x, next_pos.y, next_pos.z];
                    snap.yaw = player_angles[i].rem_euclid(std::f32::consts::TAU);
                }

                // Synchronized siege volley: 64 active casts per tick across stacked gate melee/mages.
                let volley_count = 64.min(player_count / 2);
                let base_offset = (t as usize * 17) % player_count;
                let mut last_hit: Option<(u64, u64, f32, u8, bool, ProtoPvpFlag)> = None;

                for v in 0..volley_count {
                    let a_idx = (base_offset + v * 2) % player_count;
                    let b_idx = (a_idx + 1) % player_count;
                    let attacker = player_entities[a_idx];
                    let target = player_entities[b_idx];

                    // Keep siege combatants topped up so sustained volleys execute every tick.
                    if let Some(sheet) = sim.ecs.get_mut::<CharacterSheet>(attacker) {
                        if sheet.mp < 20.0 {
                            sheet.mp = 120.0;
                        }
                    }
                    if let Some(sheet) = sim.ecs.get_mut::<CharacterSheet>(target) {
                        if sheet.hp < 40.0 {
                            sheet.hp = 200.0;
                        }
                    }

                    let skill = if a_idx % 2 == 0 {
                        StarterSkill::FighterStrike
                    } else {
                        StarterSkill::MageBolt
                    };
                    if let Ok(outcome) = sim.cast_starter_skill(attacker, target, skill, false) {
                        let hp_byte = PackedEntityState::hp_byte_from_fraction(
                            (outcome.target_hp_remaining / 200.0).clamp(0.0, 1.0),
                        );
                        let proto_pvp = to_proto_pvp(outcome.attacker_pvp_state);
                        snaps[a_idx].state.pvp_flag = proto_pvp;
                        snaps[b_idx].state.hp_byte = hp_byte;
                        last_hit = Some((
                            attacker.id,
                            target.id,
                            outcome.damage,
                            hp_byte,
                            outcome.lethal_kill,
                            proto_pvp,
                        ));
                    }
                }

                // Patrol the 20 Highspire Castle Guard NPCs along the gate perimeter.
                for g in 0..npc_count {
                    let angle = (g as f32) * (std::f32::consts::TAU / npc_count as f32)
                        + (t as f32) * 0.02;
                    let radius = 8.0 + (g % 3) as f32 * 3.5;
                    let g_snap = &mut snaps[player_count + g];
                    g_snap.position = [angle.cos() * radius, 0.9, angle.sin() * radius];
                    g_snap.yaw = angle.rem_euclid(std::f32::consts::TAU);
                }

                sim.step(TICK_DT_SECS);

                // Encode one real binary CombatHit payload to enqueue on active viewers.
                combat_hit_scratch.clear();
                let (att_id, tgt_id, dmg, hp_b, lethal, pvp) = last_hit.unwrap_or((
                    player_entities[0].id,
                    player_entities[1].id,
                    24.5,
                    185,
                    false,
                    ProtoPvpFlag::Flagged,
                ));
                BinaryServerPacket::CombatHit {
                    attacker_id: att_id,
                    target_id: tgt_id,
                    skill: ProtoSkill::FighterStrike,
                    damage: dmg,
                    target_hp_byte: hp_b,
                    lethal_kill: lethal,
                    attacker_pvp: pvp,
                }
                .encode_into(&mut combat_hit_scratch)
                .expect("encode CombatHit");

                let mut frame = shared_frame.write().expect("frame write lock");
                frame.tick = u64::from(t);
                frame.now_ms = now_ms;
                frame.world_hour = sim.world_hour;
                frame.combat_hit_bytes.clear();
                frame.combat_hit_bytes.extend_from_slice(&combat_hit_scratch);
            }
            let sim_ms = sim_start.elapsed().as_secs_f64() * 1000.0;
            total_sim_ms += sim_ms;

            // --- Phase 2: 96-Actor Selection & Pre-Baseline Guard Redaction ---
            let sel_start = Instant::now();
            barrier_sel_start.wait();
            barrier_sel_end.wait();
            let sel_ms = sel_start.elapsed().as_secs_f64() * 1000.0;
            total_selection_ms += sel_ms;

            // --- Phase 3: Compact Binary WorldDeltaBatch Encoding ---
            let enc_start = Instant::now();
            barrier_enc_end.wait();
            let enc_ms = enc_start.elapsed().as_secs_f64() * 1000.0;
            total_encode_ms += enc_ms;

            // --- Phase 4: Non-Blocking WAL Enqueue (Class A Checkpoints + Async Class B Commits) ---
            let wal_start = Instant::now();
            // Rolling 25-player Class A checkpoint slice per tick (full 500-player sweep every 1s).
            let checkpoint_slice = 25.min(player_count);
            let start_idx = (t as usize * checkpoint_slice) % player_count;
            for offset in 0..checkpoint_slice {
                let idx = (start_idx + offset) % player_count;
                let _ = wal.try_record(PersistMutation::PlayerProgress {
                    player_id: format!("siege_{idx:04}"),
                    stats: default_stats,
                    karma: 0,
                    level: 50,
                    gold: 1_000 + u64::from(t),
                    zone: HIGHSPIRE_ZONE_ID,
                });
            }

            // Periodic Class B durable siege treasury/combat commit dispatched asynchronously off-tick!
            if t % 20 == 0 {
                let wal_bg = wal.clone();
                let treasury = 50_000 + u64::from(t) * 250;
                async_class_b_tasks.push(rt_handle.spawn(async move {
                    let _ = wal_bg
                        .commit_durable(PersistMutation::CastleOwnershipChange {
                            castle_id: "highspire_citadel".to_string(),
                            previous_guild_id: Some("iron_vanguard".to_string()),
                            new_guild_id: Some("iron_vanguard".to_string()),
                            tax_rate_percent: 10,
                            treasury_gold: treasury,
                        })
                        .await;
                }));
            }
            let wal_ms = wal_start.elapsed().as_secs_f64() * 1000.0;
            total_wal_enqueue_ms += wal_ms;

            let tick_ms = tick_start.elapsed().as_secs_f64() * 1000.0;
            tick_ms_samples.push(tick_ms);
        }
    });

    // Wait for async Class B commits & flush WAL cleanly after benchmark ticks finish.
    for task in async_class_b_tasks {
        let _ = task.await;
    }
    let _ = wal.flush().await;
    let wal_records_persisted = wal.metrics().persisted_records;
    let _ = wal.shutdown().await;

    // Aggregate per-shard telemetry.
    let mut total_binary_bytes = 0u64;
    let mut total_active_viewer_ticks = 0u64;
    let mut throttled_disconnects = 0usize;
    let mut healthy_max_queue_age_ms = 0u64;
    let mut redacted_guard_checks = 0u64;

    for s in &shard_summaries {
        let g = s.read().expect("summary read lock");
        total_binary_bytes += g.binary_bytes;
        total_active_viewer_ticks += g.active_viewer_ticks;
        throttled_disconnects += g.throttled_disconnects;
        healthy_max_queue_age_ms = healthy_max_queue_age_ms.max(g.healthy_max_queue_age_ms);
        redacted_guard_checks += g.redacted_guard_checks;
    }

    let avg_tick_ms = tick_ms_samples.iter().sum::<f64>() / (ticks as f64);
    let mut sorted = tick_ms_samples;
    sorted.sort_by(|a, b| a.total_cmp(b));

    let p50_tick_ms = percentile_sorted(&sorted, 0.50);
    let p95_tick_ms = percentile_sorted(&sorted, 0.95);
    let p99_tick_ms = percentile_sorted(&sorted, 0.99);
    let max_tick_ms = *sorted.last().unwrap_or(&0.0);

    let avg_bytes_per_client_tick =
        total_binary_bytes as f64 / total_active_viewer_ticks.max(1) as f64;
    let avg_client_kib_per_sec = (avg_bytes_per_client_tick * 20.0) / 1024.0;

    SiegeGateBenchmarkReport {
        players: player_count,
        npcs: npc_count,
        ticks,
        avg_tick_ms,
        p50_tick_ms,
        p95_tick_ms,
        p99_tick_ms,
        max_tick_ms,
        avg_sim_ms: total_sim_ms / (ticks as f64),
        avg_selection_ms: total_selection_ms / (ticks as f64),
        avg_encode_ms: total_encode_ms / (ticks as f64),
        avg_wal_enqueue_ms: total_wal_enqueue_ms / (ticks as f64),
        total_binary_bytes,
        avg_client_kib_per_sec,
        throttled_disconnects,
        healthy_max_queue_age_ms,
        redacted_guard_checks,
        wal_records_persisted,
        passed_35ms_p99_gate: p99_tick_ms <= SIEGE_P99_GATE_MS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn siege_gate_500_players_50m_radius_meets_p99_gate() {
        // Compact 15-tick run in debug test mode so `cargo test` completes fast while still
        // proving all 500 players + 20 guards, 96-actor cap, pre-baseline redaction,
        // 25 throttled disconnects, healthy queue <= 2 ticks, compact binary encoding, and WAL!
        let report = run_siege_gate_benchmark_async(500, 15).await;

        assert_eq!(report.players, 500);
        assert_eq!(report.npcs, SIEGE_CASTLE_GUARD_NPCS);
        assert_eq!(report.ticks, 15);
        assert_eq!(
            report.throttled_disconnects, DEFAULT_THROTTLED_CLIENTS,
            "all 25 stalled slow readers must disconnect once ordered queue ages > 250ms"
        );
        assert!(
            report.healthy_max_queue_age_ms <= 100,
            "healthy clients' ordered combat queue age must stay <= 2 ticks (100ms), got {}ms",
            report.healthy_max_queue_age_ms
        );
        assert!(report.total_binary_bytes > 0);
        assert!(
            report.avg_client_kib_per_sec > 0.0 && report.avg_client_kib_per_sec <= 24.5,
            "per-client bandwidth must stay within 24 KiB/s budget, got {:.2} KiB/s",
            report.avg_client_kib_per_sec
        );
        assert!(
            report.redacted_guard_checks > 0,
            "pre-baseline estate guard redaction checks must run during siege replication"
        );
        assert!(
            report.wal_records_persisted >= 15 * 25,
            "live WriteAheadStore must persist Class A checkpoints and Class B siege commits"
        );
        // Under release mode `--release`, `passed_35ms_p99_gate` must hold strictly (`p99 <= 35 ms`).
        #[cfg(not(debug_assertions))]
        assert!(
            report.passed_35ms_p99_gate,
            "p99 {:.2}ms exceeded 35ms gate",
            report.p99_tick_ms
        );
    }
}
