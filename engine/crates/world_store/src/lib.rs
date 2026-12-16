//! Zero-tick-stall persistence and lock-free distributed per-zone actors for
//! **Fate of the Future (World of Veldris)**.
//!
//! - [`wal`]: Crash-safe async write-behind NDJSON WAL (`WriteAheadStore`) with
//!   FNV-1a checksums, atomic snapshot compaction, and torn-tail recovery (`recover_from_dir`).
//! - [`actor`]: Lock-free per-zone Tokio actors (`ZoneActorHub`) communicating over
//!   bounded `mpsc::Sender<ZoneCommand>` channels with atomic rollback-safe border handoffs.

pub mod actor;
pub mod wal;

pub use actor::{
    ZoneActorError, ZoneActorHub, ZoneCommand, ZoneHubConfig, ZonePlayerState,
    ZonePopulationSnapshot, DEFAULT_ZONE_CHANNEL_CAPACITY,
};
pub use wal::{
    compute_crc32_fnv, recover_from_dir, CastleOwnershipRecord, CheckpointReport,
    EstateSafeRecord, PersistMutation, PlayerProgressRecord, PlayerStatsSnapshot, RecoveryReport,
    TavernEloRecord, WalError, WalMetrics, WalMetricsSnapshot, WalRecord, WorldSnapshot,
    WriteAheadConfig, WriteAheadStore, ZoneId, DEFAULT_WAL_CHANNEL_CAPACITY, SNAPSHOT_FILE_NAME,
    SNAPSHOT_TMP_FILE_NAME, WAL_FILE_NAME,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Instant;
    use tokio::sync::{mpsc, oneshot};

    static TEST_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let seq = TEST_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "veldris_world_store_{label}_{}_{}",
                std::process::id(),
                seq
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp test dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn sample_stats(strength: u32, intelligence: u32) -> PlayerStatsSnapshot {
        PlayerStatsSnapshot {
            strength,
            dexterity: 12,
            constitution: 14,
            intelligence,
            wisdom: 11,
            focus: 10,
            unspent_points: 2,
        }
    }

    fn sample_player_mutation(player_id: &str, gold: u64, zone: ZoneId) -> PersistMutation {
        PersistMutation::PlayerProgress {
            player_id: player_id.to_string(),
            stats: sample_stats(18, 10),
            karma: 0,
            level: 12,
            gold,
            zone,
        }
    }

    #[test]
    fn wal_checksum_determinism_and_all_mutation_variants_roundtrip() {
        let mutations = vec![
            PersistMutation::PlayerProgress {
                player_id: "aria".to_string(),
                stats: sample_stats(16, 11),
                karma: 250,
                level: 14,
                gold: 1_250,
                zone: 1,
            },
            PersistMutation::EstateSafeUpdate {
                estate_id: "valenford_manor_07".to_string(),
                owner_id: "aria".to_string(),
                stored_gold: 420_000,
                item_count: 37,
            },
            PersistMutation::CastleOwnershipChange {
                castle_id: "valenford_citadel".to_string(),
                previous_guild_id: Some("iron_oath".to_string()),
                new_guild_id: Some("silver_dawn".to_string()),
                tax_rate_percent: 12,
                treasury_gold: 95_000,
            },
            PersistMutation::TavernEloUpdate {
                player_id: "aria".to_string(),
                elo: 1640,
                wins: 19,
                losses: 5,
            },
        ];

        for (idx, mutation) in mutations.into_iter().enumerate() {
            let seq = (idx as u64) + 1;
            let rec = WalRecord::new(seq, mutation.clone()).expect("build WAL record");
            rec.verify().expect("fresh record checksum must verify");

            let line = serde_json::to_string(&rec).expect("serialize NDJSON line");
            let decoded: WalRecord = serde_json::from_str(&line).expect("deserialize NDJSON line");
            decoded.verify().expect("decoded checksum must verify");
            assert_eq!(decoded, rec);

            // Checksum must detect sequence tampering.
            let mut tampered_seq = decoded.clone();
            tampered_seq.seq += 1;
            assert!(matches!(
                tampered_seq.verify(),
                Err(WalError::ChecksumMismatch { .. })
            ));
        }

        let c1 = compute_crc32_fnv(7, b"{\"a\":1}");
        let c2 = compute_crc32_fnv(7, b"{\"a\":2}");
        assert_ne!(c1, c2);
    }

    #[tokio::test]
    async fn wal_recovers_all_four_mutation_domains_after_async_flush() {
        let dir = TempDirGuard::new("recover_all_domains");
        let store = WriteAheadStore::open(dir.path()).expect("open WAL store");

        store
            .try_record(PersistMutation::PlayerProgress {
                player_id: "kael".to_string(),
                stats: sample_stats(22, 9),
                karma: 400,
                level: 25,
                gold: 8_800,
                zone: 3,
            })
            .unwrap();
        store
            .try_record(PersistMutation::EstateSafeUpdate {
                estate_id: "redridge_keep_safe".to_string(),
                owner_id: "kael".to_string(),
                stored_gold: 1_500_000,
                item_count: 112,
            })
            .unwrap();
        store
            .try_record(PersistMutation::CastleOwnershipChange {
                castle_id: "ironspire_castle".to_string(),
                previous_guild_id: None,
                new_guild_id: Some("dawn_breakers".to_string()),
                tax_rate_percent: 10,
                treasury_gold: 50_000,
            })
            .unwrap();
        store
            .try_record(PersistMutation::TavernEloUpdate {
                player_id: "kael".to_string(),
                elo: 1812,
                wins: 31,
                losses: 9,
            })
            .unwrap();

        let flushed_seq = store.flush().await.expect("flush succeeds");
        assert_eq!(flushed_seq, 4);
        assert_eq!(store.shutdown().await.expect("shutdown succeeds"), 4);

        let report = recover_from_dir(dir.path()).expect("recovery succeeds");
        assert!(!report.snapshot_loaded);
        assert_eq!(report.wal_records_replayed, 4);
        assert_eq!(report.truncated_tail_bytes, 0);
        assert_eq!(report.last_seq, 4);

        let kael = &report.snapshot.players["kael"];
        assert_eq!(kael.gold, 8_800);
        assert_eq!(kael.karma, 400);
        assert_eq!(kael.zone, 3);
        assert_eq!(kael.stats.strength, 22);

        let safe = &report.snapshot.estate_safes["redridge_keep_safe"];
        assert_eq!(safe.stored_gold, 1_500_000);
        assert_eq!(safe.item_count, 112);

        let castle = &report.snapshot.castles["ironspire_castle"];
        assert_eq!(castle.new_guild_id.as_deref(), Some("dawn_breakers"));
        assert_eq!(castle.tax_rate_percent, 10);

        let elo = &report.snapshot.tavern_elos["kael"];
        assert_eq!(elo.elo, 1812);
        assert_eq!(elo.wins, 31);
    }

    #[tokio::test]
    async fn wal_truncated_tail_resilience_and_clean_reopen() {
        let dir = TempDirGuard::new("truncated_tail");
        let store = WriteAheadStore::open(dir.path()).expect("open WAL");

        for seq_idx in 1..=5u64 {
            store
                .try_record(sample_player_mutation("durn", seq_idx * 100, 0))
                .unwrap();
        }
        assert_eq!(store.shutdown().await.unwrap(), 5);

        // Simulate abrupt power loss mid-write: partial JSON without newline + trailing NULs.
        let wal_path = dir.path().join(WAL_FILE_NAME);
        let partial_fragment = b"{\"seq\":6,\"crc32_fnv\":999,\"mutation\":{\"kind\":\"PlayerPro\0\0";
        {
            let mut f = OpenOptions::new().append(true).open(&wal_path).unwrap();
            f.write_all(partial_fragment).unwrap();
            f.flush().unwrap();
        }

        let report = recover_from_dir(dir.path()).expect("truncated tail must be ignored cleanly");
        assert_eq!(report.wal_records_replayed, 5);
        assert_eq!(report.last_seq, 5);
        assert_eq!(report.truncated_tail_bytes, partial_fragment.len());
        assert_eq!(report.snapshot.players["durn"].gold, 500);

        // Reopen store on repaired WAL, append seq 6, and verify seq 6 is not corrupted by old tail.
        let reopened = WriteAheadStore::open(dir.path()).expect("reopen trims partial tail");
        reopened
            .try_record(sample_player_mutation("durn", 999, 2))
            .unwrap();
        assert_eq!(reopened.shutdown().await.unwrap(), 6);

        let post_report = recover_from_dir(dir.path()).expect("post-repair recovery succeeds");
        assert_eq!(post_report.wal_records_replayed, 6);
        assert_eq!(post_report.truncated_tail_bytes, 0);
        assert_eq!(post_report.last_seq, 6);
        assert_eq!(post_report.snapshot.players["durn"].gold, 999);
        assert_eq!(post_report.snapshot.players["durn"].zone, 2);
    }

    #[test]
    fn wal_detects_checksum_tampering_and_mid_file_corruption() {
        let dir = TempDirGuard::new("corrupt_detection");
        let wal_path = dir.path().join(WAL_FILE_NAME);

        let rec1 = WalRecord::new(1, sample_player_mutation("lyra", 100, 0)).unwrap();
        let mut rec2 = WalRecord::new(2, sample_player_mutation("lyra", 200, 0)).unwrap();
        // Keep valid JSON with newline, but tamper gold after checksum was computed.
        if let PersistMutation::PlayerProgress { ref mut gold, .. } = rec2.mutation {
            *gold = 999_999;
        }
        let rec3 = WalRecord::new(3, sample_player_mutation("lyra", 300, 0)).unwrap();

        let content = format!(
            "{}\n{}\n{}\n",
            serde_json::to_string(&rec1).unwrap(),
            serde_json::to_string(&rec2).unwrap(),
            serde_json::to_string(&rec3).unwrap(),
        );
        fs::write(&wal_path, content).unwrap();

        let err = recover_from_dir(dir.path()).expect_err("tampered checksum must error");
        assert!(matches!(err, WalError::ChecksumMismatch { seq: 2, .. }));

        // Now place unparseable JSON on line 1 while line 2 is valid -> must reject mid-file corruption.
        let mid_corrupt = format!(
            "{{corrupt_mid_line}}\n{}\n",
            serde_json::to_string(&rec1).unwrap()
        );
        fs::write(&wal_path, mid_corrupt).unwrap();
        let err = recover_from_dir(dir.path()).expect_err("mid-file corrupt line must error");
        assert!(matches!(err, WalError::CorruptRecord { line: 1, .. }));
    }

    #[tokio::test]
    async fn wal_atomic_snapshot_compaction_and_post_checkpoint_replay() {
        let dir = TempDirGuard::new("atomic_checkpoint");
        let store = WriteAheadStore::open(dir.path()).expect("open WAL");

        for step in 1..=10u64 {
            store
                .try_record(sample_player_mutation("elena", step * 50, (step % 3) as u16))
                .unwrap();
        }
        store
            .try_record(PersistMutation::CastleOwnershipChange {
                castle_id: "durnwick_keep".to_string(),
                previous_guild_id: Some("old_guard".to_string()),
                new_guild_id: Some("crimson_banner".to_string()),
                tax_rate_percent: 15,
                treasury_gold: 250_000,
            })
            .unwrap();
        store
            .try_record(PersistMutation::TavernEloUpdate {
                player_id: "elena".to_string(),
                elo: 1525,
                wins: 11,
                losses: 4,
            })
            .unwrap();

        let cp = store.checkpoint().await.expect("checkpoint succeeds");
        assert_eq!(cp.checkpoint_seq, 12);
        assert_eq!(cp.compacted_records, 12);

        assert!(dir.path().join(SNAPSHOT_FILE_NAME).exists());
        assert!(!dir.path().join(SNAPSHOT_TMP_FILE_NAME).exists());
        assert_eq!(
            fs::metadata(dir.path().join(WAL_FILE_NAME))
                .expect("wal metadata")
                .len(),
            0
        );

        // Write 4 post-checkpoint mutations before shutting down.
        for gold in [600u64, 700, 800, 950] {
            store
                .try_record(sample_player_mutation("elena", gold, 2))
                .unwrap();
        }
        assert_eq!(store.shutdown().await.unwrap(), 16);

        let recovered = recover_from_dir(dir.path()).expect("recover snapshot + delta WAL");
        assert!(recovered.snapshot_loaded);
        assert_eq!(recovered.snapshot.checkpoint_seq, 12);
        assert_eq!(recovered.wal_records_replayed, 4);
        assert_eq!(recovered.last_seq, 16);
        assert_eq!(recovered.snapshot.players["elena"].gold, 950);
        assert_eq!(recovered.snapshot.players["elena"].zone, 2);
        assert_eq!(
            recovered.snapshot.castles["durnwick_keep"]
                .new_guild_id
                .as_deref(),
            Some("crimson_banner")
        );
        assert_eq!(recovered.snapshot.tavern_elos["elena"].elo, 1525);
    }

    #[test]
    fn wal_recovers_after_crash_between_snapshot_rename_and_wal_truncate() {
        let dir = TempDirGuard::new("crash_mid_compaction");

        // Snapshot was atomically renamed at seq=3, then crash happened BEFORE WAL truncation.
        let mut snap = WorldSnapshot {
            checkpoint_seq: 3,
            ..WorldSnapshot::default()
        };
        snap.apply_mutation(3, sample_player_mutation("soren", 300, 1));
        fs::write(
            dir.path().join(SNAPSHOT_FILE_NAME),
            serde_json::to_vec_pretty(&snap).unwrap(),
        )
        .unwrap();

        // Stale snapshot.json.tmp left from an earlier aborted attempt must be harmless.
        fs::write(dir.path().join(SNAPSHOT_TMP_FILE_NAME), b"{incomplete_tmp").unwrap();

        // WAL still holds seq 1..=5, plus a half-written seq 6 tail.
        let mut wal_bytes = Vec::new();
        for seq in 1..=5u64 {
            let rec = WalRecord::new(seq, sample_player_mutation("soren", seq * 100, 1)).unwrap();
            wal_bytes.extend_from_slice(&serde_json::to_vec(&rec).unwrap());
            wal_bytes.push(b'\n');
        }
        wal_bytes.extend_from_slice(b"{\"seq\":6,\"crc32_fnv\":");
        fs::write(dir.path().join(WAL_FILE_NAME), wal_bytes).unwrap();

        let report = recover_from_dir(dir.path()).expect("recovery must be idempotent");
        assert!(report.snapshot_loaded);
        assert_eq!(report.wal_records_skipped_below_checkpoint, 3);
        assert_eq!(report.wal_records_replayed, 2);
        assert_eq!(report.last_seq, 5);
        assert!(report.truncated_tail_bytes > 0);
        assert_eq!(report.snapshot.players["soren"].gold, 500);
    }

    #[tokio::test]
    async fn wal_non_blocking_tick_enqueue_and_closed_worker_error() {
        let dir = TempDirGuard::new("nonblocking_tick");
        let cfg = WriteAheadConfig {
            channel_capacity: 2048,
            sync_on_flush: false,
            auto_checkpoint_every: None,
        };
        let store = WriteAheadStore::open_with_config(dir.path(), cfg).expect("open WAL");

        let start = Instant::now();
        for tick in 1..=1_000u64 {
            store
                .try_record(sample_player_mutation(
                    &format!("bot_{}", tick % 25),
                    tick * 10,
                    (tick % 4) as u16,
                ))
                .expect("bounded queue has room");
        }
        let enqueue_elapsed = start.elapsed();
        assert!(
            enqueue_elapsed.as_secs_f64() < 1.0,
            "synchronous try_record enqueue stalled unexpectedly: {enqueue_elapsed:?}"
        );

        let flushed = store.flush().await.expect("flush drains all 1000 records");
        assert_eq!(flushed, 1_000);
        let metrics = store.metrics();
        assert_eq!(metrics.enqueued_records, 1_000);
        assert_eq!(metrics.persisted_records, 1_000);
        assert_eq!(metrics.last_persisted_seq, 1_000);

        store.shutdown().await.unwrap();
        assert!(matches!(
            store.try_record(sample_player_mutation("after_close", 1, 0)),
            Err(WalError::WorkerClosed)
        ));

        let recovered = recover_from_dir(dir.path()).expect("all 1000 records durable");
        assert_eq!(recovered.wal_records_replayed, 1_000);
        assert_eq!(recovered.snapshot.players.len(), 25);
    }

    #[tokio::test]
    async fn actor_direct_zone_commands_and_error_guards() {
        let hub = ZoneActorHub::new([0, 1]);
        assert_eq!(hub.zone_ids(), vec![0, 1]);

        let z0_tx: mpsc::Sender<ZoneCommand> = hub.sender(0).expect("zone 0 sender");

        // EnterPlayer via direct ZoneCommand
        let (tx, rx) = oneshot::channel();
        z0_tx
            .send(ZoneCommand::EnterPlayer {
                player: ZonePlayerState::new("aria", 0, [5.0, 0.0, 2.0]),
                reply: tx,
            })
            .await
            .unwrap();
        rx.await.unwrap().expect("aria enters zone 0");

        // Duplicate EnterPlayer rejected
        assert_eq!(
            hub.enter_player(0, ZonePlayerState::new("aria", 0, [5.0, 0.0, 2.0]))
                .await
                .unwrap_err(),
            ZoneActorError::PlayerAlreadyExists {
                zone_id: 0,
                player_id: "aria".to_string()
            }
        );

        // MovePlayer via direct ZoneCommand
        let (tx, rx) = oneshot::channel();
        z0_tx
            .send(ZoneCommand::MovePlayer {
                player_id: "aria".to_string(),
                position: [25.5, 0.0, -3.0],
                yaw: 1.5,
                reply: tx,
            })
            .await
            .unwrap();
        rx.await.unwrap().expect("move succeeds");

        // QueryPopulation via direct ZoneCommand
        let (tx, rx) = oneshot::channel();
        z0_tx
            .send(ZoneCommand::QueryPopulation { reply: tx })
            .await
            .unwrap();
        let pop0 = rx.await.unwrap();
        assert_eq!(pop0.player_count, 1);
        assert_eq!(pop0.player_ids, vec!["aria".to_string()]);
        assert_eq!(pop0.admissions, 1);

        // LeavePlayer via direct ZoneCommand returns moved coordinates
        let (tx, rx) = oneshot::channel();
        z0_tx
            .send(ZoneCommand::LeavePlayer {
                player_id: "aria".to_string(),
                reply: tx,
            })
            .await
            .unwrap();
        let left = rx.await.unwrap().expect("leave succeeds");
        assert_eq!(left.position, [25.5, 0.0, -3.0]);
        assert_eq!(left.yaw, 1.5);

        assert_eq!(
            hub.query_population(0).await.unwrap().player_count,
            0
        );
        assert!(matches!(
            hub.sender(99),
            Err(ZoneActorError::ZoneNotFound(99))
        ));

        hub.shutdown().await;
    }

    #[tokio::test]
    async fn actor_atomic_border_handoff_and_rollback_preserves_player() {
        let hub = ZoneActorHub::new([0, 1]);

        let mut aria = ZonePlayerState::new("aria", 0, [25.9, 0.0, 0.0]);
        aria.gold = 777;
        aria.level = 9;
        hub.enter_player(0, aria.clone()).await.unwrap();

        // Handoff to nonexistent zone 42 must fail cleanly without losing aria in Zone 0.
        let err = hub.handoff_player(0, 42, aria.clone()).await.unwrap_err();
        assert_eq!(err, ZoneActorError::ZoneNotFound(42));
        assert_eq!(hub.query_population(0).await.unwrap().player_count, 1);

        // Collision: put a conflicting "aria" in Zone 1, attempt handoff -> must roll back to Zone 0!
        hub.enter_player(1, ZonePlayerState::new("aria", 1, [30.0, 0.0, 0.0]))
            .await
            .unwrap();
        let rollback_err = hub.handoff_player(0, 1, aria.clone()).await.unwrap_err();
        assert!(matches!(
            rollback_err,
            ZoneActorError::HandoffRolledBack {
                from_zone: 0,
                to_zone: 1,
                ..
            }
        ));
        // Aria is still safely in Zone 0 after rollback.
        let pop0 = hub.query_population(0).await.unwrap();
        assert_eq!(pop0.player_ids, vec!["aria".to_string()]);

        // Clear collision and perform legitimate border handoff 0 -> 1.
        hub.leave_player(1, "aria").await.unwrap();
        let mut border_state = aria;
        border_state.position = [26.5, 0.0, 1.0];
        let arrived = hub.handoff_player(0, 1, border_state).await.unwrap();
        assert_eq!(arrived.zone_id, 1);
        assert_eq!(arrived.gold, 777);
        assert_eq!(arrived.position, [26.5, 0.0, 1.0]);

        assert_eq!(hub.query_population(0).await.unwrap().player_count, 0);
        let pop1 = hub.query_population(1).await.unwrap();
        assert_eq!(pop1.player_count, 1);
        assert_eq!(pop1.player_ids, vec!["aria".to_string()]);

        hub.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn actor_concurrent_multi_zone_handoffs_zero_lost_or_duplicated_players() {
        const ZONE_COUNT: u16 = 4;
        const PLAYERS_PER_ZONE: usize = 50;
        const TOTAL_PLAYERS: usize = (ZONE_COUNT as usize) * PLAYERS_PER_ZONE;
        const HOPS_PER_PLAYER: u16 = 5;

        let hub = ZoneActorHub::new(0..ZONE_COUNT);
        let mut expected_ids = BTreeSet::new();
        let mut handles = Vec::with_capacity(TOTAL_PLAYERS);

        for z in 0..ZONE_COUNT {
            for i in 0..PLAYERS_PER_ZONE {
                let player_id = format!("player_z{z}_{i:03}");
                expected_ids.insert(player_id.clone());
                let state = ZonePlayerState::new(player_id, z, [i as f32, 0.0, z as f32]);
                hub.enter_player(z, state).await.unwrap();
            }
        }

        // Launch concurrent ring-handoff tasks across all 4 zones simultaneously.
        for z in 0..ZONE_COUNT {
            for i in 0..PLAYERS_PER_ZONE {
                let hub_clone = hub.clone();
                let player_id = format!("player_z{z}_{i:03}");
                handles.push(tokio::spawn(async move {
                    let mut cur_zone = z;
                    for hop in 1..=HOPS_PER_PLAYER {
                        let next_zone = (cur_zone + 1) % ZONE_COUNT;
                        let mut next_state = ZonePlayerState::new(
                            player_id.clone(),
                            cur_zone,
                            [26.0 + hop as f32, 0.0, i as f32],
                        );
                        next_state.level = u32::from(hop) + 1;
                        let arrived = hub_clone
                            .handoff_player(cur_zone, next_zone, next_state)
                            .await
                            .expect("concurrent handoff must succeed");
                        assert_eq!(arrived.zone_id, next_zone);
                        cur_zone = next_zone;
                    }
                    cur_zone
                }));
            }
        }

        for h in handles {
            h.await.expect("handoff task joined");
        }

        let mut observed_ids = BTreeSet::new();
        let mut observed_total = 0usize;
        for z in 0..ZONE_COUNT {
            let pop = hub.query_population(z).await.unwrap();
            observed_total += pop.player_count;
            for pid in pop.player_ids {
                assert!(
                    observed_ids.insert(pid.clone()),
                    "duplicate player {pid} found across zones"
                );
            }
        }

        assert_eq!(observed_total, TOTAL_PLAYERS);
        assert_eq!(observed_ids, expected_ids);
        assert_eq!(hub.total_population().await.unwrap(), TOTAL_PLAYERS);

        hub.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn actor_siege_load_in_zone0_leaves_zone1_isolated_and_responsive() {
        let hub = ZoneActorHub::with_config(
            [0, 1],
            ZoneHubConfig {
                channel_capacity: 8192,
            },
        );

        // Populate 500 siege combatants in Zone 0 and 10 crafters in Zone 1.
        for i in 0..500usize {
            hub.enter_player(
                0,
                ZonePlayerState::new(format!("siege_{i:03}"), 0, [i as f32, 0.0, 0.0]),
            )
            .await
            .unwrap();
        }
        for i in 0..10usize {
            hub.enter_player(
                1,
                ZonePlayerState::new(format!("crafter_{i:02}"), 1, [40.0 + i as f32, 0.0, 5.0]),
            )
            .await
            .unwrap();
        }

        let hub_z0 = hub.clone();
        let z0_storm = tokio::spawn(async move {
            for tick in 0..20u32 {
                for i in 0..500usize {
                    let (tx, _rx) = oneshot::channel();
                    hub_z0
                        .sender(0)
                        .unwrap()
                        .send(ZoneCommand::MovePlayer {
                            player_id: format!("siege_{i:03}"),
                            position: [i as f32 + tick as f32 * 0.1, 0.0, 1.0],
                            yaw: 0.5,
                            reply: tx,
                        })
                        .await
                        .unwrap();
                }
            }
        });

        let hub_z1 = hub.clone();
        let z1_work = tokio::spawn(async move {
            for step in 0..50u32 {
                hub_z1
                    .move_player(1, "crafter_00", [42.0 + step as f32 * 0.1, 0.0, 6.0], 0.25)
                    .await
                    .unwrap();
            }
            hub_z1.query_population(1).await.unwrap()
        });

        let ((), pop1) = tokio::join!(async { z0_storm.await.unwrap() }, async {
            z1_work.await.unwrap()
        });
        assert_eq!(pop1.player_count, 10);

        let pop0 = hub.query_population(0).await.unwrap();
        assert_eq!(pop0.player_count, 500);
        assert!(pop0.commands_processed >= 10_500);

        hub.shutdown().await;
    }

    #[tokio::test]
    async fn actor_and_wal_integration_persists_handoffs_across_restart() {
        let dir = TempDirGuard::new("actor_wal_integration");
        let wal = WriteAheadStore::open(dir.path()).expect("open integrated WAL");
        let hub = ZoneActorHub::with_wal([0, 1, 2], ZoneHubConfig::default(), wal.clone());

        let mut hero = ZonePlayerState::new("hero_valen", 0, [10.0, 0.0, 4.0]);
        hero.gold = 2_450;
        hero.level = 17;
        hero.karma = 120;
        hub.enter_player(0, hero.clone()).await.unwrap();

        hero.position = [27.5, 0.0, 4.0];
        hero.gold = 3_100;
        let in_z1 = hub.handoff_player(0, 1, hero).await.unwrap();
        assert_eq!(in_z1.zone_id, 1);

        let mut final_hero = in_z1;
        final_hero.position = [88.0, 0.0, 12.0];
        final_hero.level = 18;
        let in_z2 = hub.handoff_player(1, 2, final_hero).await.unwrap();
        assert_eq!(in_z2.zone_id, 2);

        hub.shutdown().await;
        wal.flush().await.unwrap();
        wal.shutdown().await.unwrap();

        let report = recover_from_dir(dir.path()).expect("recover integrated WAL");
        let recovered_hero = &report.snapshot.players["hero_valen"];
        assert_eq!(recovered_hero.zone, 2);
        assert_eq!(recovered_hero.level, 18);
        assert_eq!(recovered_hero.gold, 3_100);
        assert_eq!(recovered_hero.karma, 120);
    }
}
