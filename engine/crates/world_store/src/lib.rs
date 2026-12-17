//! Zero-tick-stall Two-Class WAL persistence, crash-safe cross-zone handoffs, and
//! lock-free distributed zone + domain actors for **Fate of the Future (World of Veldris)**.
//!
//! - [`wal`]: Two-Class WAL (`PersistClass::Checkpointed` vs `PersistClass::DurablyCommitted`),
//!   account-scoped idempotency ledger (`op_id` + payload hash), consistent-cut snapshots
//!   (`ConsistentCutSnapshot` anchored to `wal_seq`), FNV-1a checksums, and torn-tail recovery.
//! - [`handoff`]: Minimal crash-safe cross-zone handoff state machine (`HandoffCoordinator`)
//!   with 64-slot bounded destination staging pools, `±5 m` signed border hysteresis + 2s
//!   cooldown, epoch fencing, and WAL-backed Commit/Abort mutual exclusion.
//! - [`domains`]: 4 independent domain actors (`EconomyActor`, `CastleGuildActor`,
//!   `CompetitiveActor`, `HousingEstatesActor`) orchestrated via lock-free [`RealmDomainHub`].
//! - [`actor`]: Lock-free per-zone Tokio actors (`ZoneActorHub`) communicating over
//!   bounded `mpsc::Sender<ZoneCommand>` channels with atomic rollback-safe border handoffs.

pub mod actor;
pub mod domains;
pub mod handoff;
pub mod wal;

pub use actor::{
    ZoneActorError, ZoneActorHub, ZoneCommand, ZoneHubConfig, ZonePlayerState,
    ZonePopulationSnapshot, DEFAULT_ZONE_CHANNEL_CAPACITY,
};
pub use domains::{
    compute_patron_castle_tax, guard_snapshot_for_viewer, AllianceRecord, AuctionListing,
    AuctionListingReceipt, AuctionSettlementReceipt, CastleBeneficiaryState, CastleDomainRecord,
    CastleGuildActor, CastleGuildCommand, CompetitiveActor, CompetitiveCommand, CustodyItem,
    DomainError, EconomyActor, EconomyCommand, EconomyError, EconomyStats, EstateDomainRecord,
    GuardTier, GuildRecord, HiddenTierGuard, HousingEstatesActor, HousingEstatesCommand,
    OlympiadBoutReport, OlympiadContenderRecord, OlympiadWinnerRecord, PublicGuardView,
    RealmDomainConfig, RealmDomainHub, SiegeFlipOutcome, TavernMatchEloReport, TavernPlayerRating,
    TownBankerAccount, DEFAULT_DOMAIN_CHANNEL_CAPACITY, MAX_CASTLE_TAX_RATE_PERCENT,
    OLYMPIAD_MIN_LEVEL, OLYMPIAD_MIN_WINS_FOR_HERO, OLYMPIAD_STARTING_POINTS,
    RATING_SKIN_MILESTONES, TAVERN_STARTING_ELO, TOWN_BANKER_GOLD_CAP, TOWN_BANKER_SLOT_CAP,
};
pub use handoff::{
    evaluate_border_hysteresis, freeze_zone_player, thaw_zone_player, BorderHysteresisDecision,
    HandoffCoordinator, HandoffError, HandoffRecoverySummary, HandoffState, PlayerHandoffRecord,
    HANDOFF_COOLDOWN_MS, HANDOFF_ENTER_DISTANCE_M, MAX_INFLIGHT_HANDOFFS_PER_ZONE,
};
pub use wal::{
    compute_crc32_fnv, compute_payload_hash_fnv64, hash_serializable_payload, recover_from_dir,
    AllianceSnapshotRecord, AuctionListingRecord, CastleBeneficiaryRecord, CastleOwnershipRecord,
    CheckpointReport, ConsistentCutSnapshot, DurableCommitAck, EstateGuardSnapshotRecord,
    EstateSafeRecord, FrozenPlayerSnapshot, GuildSnapshotRecord, IdempotencyEntry,
    IdempotencyLedger, IdempotencyLookup, IdempotencyStamp, ItemCustodyOwner, ItemCustodyRecord,
    OlympiadContenderSnapshotRecord, OlympiadWinnerSnapshotRecord, PersistClass, PersistMutation,
    PlayerProgressRecord, PlayerStatsSnapshot, RecoveryReport, TavernEloRecord,
    TownBankerSnapshotRecord, TransferJournalRecord, TransferJournalStatus, WalError, WalMetrics,
    WalMetricsSnapshot, WalRecord, WorldSnapshot, WriteAheadConfig, WriteAheadStore, ZoneId,
    DEFAULT_WAL_CHANNEL_CAPACITY, SNAPSHOT_FILE_NAME, SNAPSHOT_TMP_FILE_NAME, WAL_FILE_NAME,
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

    // ========================================================================
    // Round 2 Production Specs: Two-Class WAL, Crash-Safe Handoff, 4 Domain Actors
    // ========================================================================

    fn sample_frozen_player(player_id: &str, zone_id: ZoneId, epoch: u64, gold: u64) -> FrozenPlayerSnapshot {
        FrozenPlayerSnapshot::new(
            player_id,
            zone_id,
            epoch,
            [12.5, 0.0, -4.25],
            1.25,
            24,
            gold,
            50,
            sample_stats(19, 14),
        )
    }

    #[test]
    fn wal_new_durable_mutation_variants_roundtrip_and_checksum() {
        let frozen = sample_frozen_player("aria", 1, 3, 4_200);
        assert_eq!(frozen.position(), [12.5, 0.0, -4.25]);
        assert_eq!(frozen.yaw(), 1.25);

        let mutations = vec![
            PersistMutation::TransferIntent {
                transfer_id: "tx_001".to_string(),
                player_id: "aria".to_string(),
                from_zone: 1,
                to_zone: 2,
                epoch: 3,
                frozen_state: frozen,
            },
            PersistMutation::TransferCommitted {
                transfer_id: "tx_001".to_string(),
                player_id: "aria".to_string(),
                from_zone: 1,
                new_zone: 2,
                new_epoch: 4,
            },
            PersistMutation::TransferAborted {
                transfer_id: "tx_002".to_string(),
                player_id: "kael".to_string(),
                restored_zone: 1,
                epoch: 1,
                reason: "crash_recovery".to_string(),
            },
            PersistMutation::AtomicAuctionListed {
                listing_id: "auc_101".to_string(),
                seller_id: "aria".to_string(),
                item_id: "mythril_blade_01".to_string(),
                item_name: "Mythril Blade".to_string(),
                price_gold: 1_000,
                castle_id: "valenford_citadel".to_string(),
            },
            PersistMutation::AtomicAuctionSettled {
                listing_id: "auc_101".to_string(),
                buyer_id: "kael".to_string(),
                seller_id: "aria".to_string(),
                item_id: "mythril_blade_01".to_string(),
                gross_price_gold: 1_000,
                castle_id: "valenford_citadel".to_string(),
                beneficiary_guild_id: Some("silver_dawn".to_string()),
                castle_tax_gold: 120,
                seller_net_gold: 1_000,
            },
            PersistMutation::CastleBeneficiaryUpdated {
                castle_id: "valenford_citadel".to_string(),
                beneficiary_guild_id: Some("iron_oath".to_string()),
                tax_rate_percent: 12,
                epoch: 2,
            },
        ];

        assert_eq!(
            sample_player_mutation("bot", 10, 0).persist_class(),
            PersistClass::Checkpointed
        );

        for (idx, mutation) in mutations.into_iter().enumerate() {
            assert_eq!(mutation.persist_class(), PersistClass::DurablyCommitted);
            let seq = (idx as u64) + 10;
            let rec = WalRecord::new_classified(seq, mutation, PersistClass::DurablyCommitted, None)
                .expect("build durable WAL record");
            rec.verify().expect("durable record checksum verifies");
            let json = serde_json::to_string(&rec).expect("serialize");
            let decoded: WalRecord = serde_json::from_str(&json).expect("deserialize");
            decoded.verify().expect("decoded checksum verifies");
            assert_eq!(decoded, rec);
        }
    }

    #[tokio::test]
    async fn wal_two_class_durability_idempotency_conflict_and_consistent_cut() {
        let dir = TempDirGuard::new("two_class_idempotency_cut");
        let cfg = WriteAheadConfig {
            channel_capacity: 128,
            sync_on_flush: false, // Class A skips fsync; Class B MUST still fsync!
            auto_checkpoint_every: None,
        };
        let store = WriteAheadStore::open_with_config(dir.path(), cfg).expect("open WAL");

        // Class A: fast non-blocking write-behind.
        store
            .try_record(sample_player_mutation("aria", 500, 0))
            .expect("class A enqueue");

        // Class B: durable commit with account-scoped idempotency ledger.
        let m1 = PersistMutation::CastleBeneficiaryUpdated {
            castle_id: "valenford_citadel".to_string(),
            beneficiary_guild_id: Some("silver_dawn".to_string()),
            tax_rate_percent: 10,
            epoch: 1,
        };
        let ack1 = store
            .commit_idempotent("acct_aria", "op_beneficiary_1", m1.clone(), Some("ok_v1".into()))
            .await
            .expect("first durable commit succeeds");
        assert_eq!(ack1.class, PersistClass::DurablyCommitted);
        assert!(!ack1.deduplicated);
        assert_eq!(ack1.result_payload.as_deref(), Some("ok_v1"));

        // Exact retry with same (account, op_id) and identical payload returns cached original ack.
        let ack_retry = store
            .commit_idempotent("acct_aria", "op_beneficiary_1", m1, Some("ignored_new".into()))
            .await
            .expect("identical retry returns cached result");
        assert!(ack_retry.deduplicated);
        assert_eq!(ack_retry.seq, ack1.seq);
        assert_eq!(ack_retry.result_payload.as_deref(), Some("ok_v1"));

        // Different payload under same (account, op_id) MUST return IdempotencyConflict!
        let m_conflicting = PersistMutation::CastleBeneficiaryUpdated {
            castle_id: "valenford_citadel".to_string(),
            beneficiary_guild_id: Some("rogue_guild".to_string()),
            tax_rate_percent: 15,
            epoch: 1,
        };
        let conflict = store
            .commit_idempotent("acct_aria", "op_beneficiary_1", m_conflicting, None)
            .await
            .expect_err("different payload must trigger IdempotencyConflict");
        assert!(matches!(
            conflict,
            WalError::IdempotencyConflict {
                ref account_id,
                ref op_id,
                ..
            } if account_id == "acct_aria" && op_id == "op_beneficiary_1"
        ));

        // Capture a ConsistentCutSnapshot at exact wal_seq, checkpoint, then append 1 newer record.
        let cut = store.consistent_cut_snapshot().await.expect("capture cut");
        assert_eq!(cut.wal_seq, ack1.seq);
        assert!(!cut.should_replay(ack1.seq));
        assert!(cut.should_replay(ack1.seq + 1));

        let cp = store.checkpoint().await.expect("checkpoint cut");
        assert_eq!(cp.checkpoint_seq, ack1.seq);

        let ack_post = store
            .commit_durable(PersistMutation::TavernEloUpdate {
                player_id: "aria".to_string(),
                elo: 5_240,
                wins: 6,
                losses: 2,
            })
            .await
            .expect("post-checkpoint durable commit");
        assert_eq!(ack_post.seq, cp.checkpoint_seq + 1);

        let metrics = store.metrics();
        assert_eq!(metrics.durable_commits, 2);
        assert_eq!(metrics.idempotent_replays, 1);

        store.shutdown().await.unwrap();

        // Recovery replays strictly > wal_seq (only the 1 post-checkpoint record) and retains ledger.
        let recovered = recover_from_dir(dir.path()).expect("recover consistent cut + delta");
        assert!(recovered.snapshot_loaded);
        assert_eq!(recovered.snapshot.checkpoint_seq, cp.checkpoint_seq);
        assert_eq!(recovered.wal_records_replayed, 1);
        assert_eq!(recovered.last_seq, ack_post.seq);
        assert_eq!(recovered.snapshot.tavern_elos["aria"].elo, 5_240);
        assert_eq!(recovered.snapshot.idempotency_ledger.len(), 1);
    }

    #[tokio::test]
    async fn handoff_crash_between_intent_and_commit_appends_explicit_abort_zero_duplicates() {
        let dir = TempDirGuard::new("handoff_crash_intent_abort");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");

        let mut coord = HandoffCoordinator::default();
        let aria_snap = sample_frozen_player("aria", 0, 1, 7_500);
        coord.admit_player(aria_snap.clone()).unwrap();

        // Step 1: Durably freeze aria in Zone 0 and write TransferIntent(0 -> 1).
        let intent = coord
            .begin_transfer_intent("tx_crash_1", "aria", 0, 1, 1, aria_snap, 10_000, &wal)
            .await
            .expect("TransferIntent commits durably");
        assert!(matches!(
            intent,
            HandoffState::TransferIntent {
                from_zone: 0,
                to_zone: 1,
                epoch: 1,
                ..
            }
        ));
        // While frozen in TransferIntent, Zone 0 cannot silently mutate aria.
        assert!(matches!(
            coord.validate_zone_command("aria", 0, 1),
            Err(HandoffError::PlayerFrozenInTransfer { .. })
        ));

        // SIMULATE CRASH BEFORE TransferCommitted: drop coordinator and shutdown/reopen WAL.
        drop(coord);
        wal.shutdown().await.unwrap();

        let wal_restarted = WriteAheadStore::open(dir.path()).expect("reopen WAL after crash");
        // Startup recovery runs BEFORE admitting sessions and appends explicit TransferAborted!
        let (mut recovered_coord, summary) =
            HandoffCoordinator::recover_from_wal(dir.path(), &wal_restarted)
                .await
                .expect("startup recovery resolves unresolved TransferIntent");

        assert!(recovered_coord.sessions_admitted());
        assert_eq!(summary.aborted_intents, vec!["tx_crash_1".to_string()]);
        assert!(summary.committed_transfers.is_empty());

        // Aria is restored strictly in Zone 0 at epoch 1 from frozen_state; Zone 1 has ZERO copies!
        assert_eq!(
            recovered_coord.player_state("aria"),
            Some(&HandoffState::TransferAborted {
                transfer_id: "tx_crash_1".to_string(),
                restored_zone: 0,
                epoch: 1,
            })
        );
        assert_eq!(recovered_coord.authoritative_route("aria"), Some((0, 1)));
        assert_eq!(recovered_coord.owners_in_zone(0), vec!["aria".to_string()]);
        assert!(recovered_coord.owners_in_zone(1).is_empty());
        assert_eq!(recovered_coord.ownership_count("aria"), 1);
        assert_eq!(recovered_coord.player_record("aria").unwrap().snapshot.gold, 7_500);

        // Mutually exclusive: attempting to commit the aborted transfer MUST fail!
        assert!(matches!(
            recovered_coord
                .commit_transfer("tx_crash_1", 12_000, &wal_restarted)
                .await,
            Err(HandoffError::AlreadyAborted {
                restored_zone: 0,
                epoch: 1,
                ..
            })
        ));

        // Verify explicit TransferAborted was durably persisted to WAL on disk.
        wal_restarted.shutdown().await.unwrap();
        let disk_report = recover_from_dir(dir.path()).expect("re-read WAL");
        assert!(matches!(
            disk_report.snapshot.transfers["tx_crash_1"].status,
            TransferJournalStatus::Aborted {
                restored_zone: 0,
                epoch: 1,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn handoff_crash_after_commit_routes_strictly_to_zone_b_and_rejects_stale_a() {
        let dir = TempDirGuard::new("handoff_crash_after_commit");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");

        let mut coord = HandoffCoordinator::default();
        let kael_snap = sample_frozen_player("kael", 0, 5, 12_000);
        coord.admit_player(kael_snap.clone()).unwrap();

        coord
            .begin_transfer_intent("tx_commit_9", "kael", 0, 1, 5, kael_snap, 5_000, &wal)
            .await
            .unwrap();
        let committed = coord
            .commit_transfer("tx_commit_9", 5_050, &wal)
            .await
            .unwrap();
        assert_eq!(
            committed,
            HandoffState::TransferCommitted {
                transfer_id: "tx_commit_9".to_string(),
                new_zone: 1,
                new_epoch: 6,
            }
        );

        // SIMULATE CRASH AFTER TransferCommitted before Zone 0 cleaned up memory!
        drop(coord);
        wal.shutdown().await.unwrap();

        let wal_restarted = WriteAheadStore::open(dir.path()).expect("reopen WAL");
        let (recovered_coord, summary) =
            HandoffCoordinator::recover_from_wal(dir.path(), &wal_restarted)
                .await
                .expect("recover committed transfer");

        assert!(summary.aborted_intents.is_empty());
        assert_eq!(summary.committed_transfers, vec!["tx_commit_9".to_string()]);
        assert_eq!(recovered_coord.authoritative_route("kael"), Some((1, 6)));
        assert!(recovered_coord.owners_in_zone(0).is_empty());
        assert_eq!(recovered_coord.owners_in_zone(1), vec!["kael".to_string()]);

        // Stale-epoch commands from Zone 0 (epoch 5) or wrong epoch on Zone 1 MUST be rejected!
        assert!(matches!(
            recovered_coord.validate_zone_command("kael", 0, 5),
            Err(HandoffError::StaleEpoch {
                expected_zone: 1,
                expected_epoch: 6,
                got_zone: 0,
                got_epoch: 5,
                ..
            })
        ));
        assert!(matches!(
            recovered_coord.validate_zone_command("kael", 1, 5),
            Err(HandoffError::StaleEpoch {
                expected_zone: 1,
                expected_epoch: 6,
                got_zone: 1,
                got_epoch: 5,
                ..
            })
        ));
        // Valid (Zone 1, epoch 6) command succeeds!
        recovered_coord
            .validate_zone_command("kael", 1, 6)
            .expect("valid post-commit zone and epoch accepted");

        wal_restarted.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn handoff_bounded_64_slot_staging_pool_rejects_65th_cleanly() {
        let dir = TempDirGuard::new("handoff_64_cap");
        let cfg = WriteAheadConfig {
            channel_capacity: 512,
            sync_on_flush: false,
            auto_checkpoint_every: None,
        };
        let wal = WriteAheadStore::open_with_config(dir.path(), cfg).expect("open WAL");
        let mut coord = HandoffCoordinator::default();
        assert_eq!(coord.max_inflight_per_zone(), MAX_INFLIGHT_HANDOFFS_PER_ZONE);
        assert_eq!(MAX_INFLIGHT_HANDOFFS_PER_ZONE, 64);

        // Admit 65 players in Zone 0 and start 64 concurrent in-flight transfers into Zone 1.
        for i in 0..65usize {
            let pid = format!("raider_{i:02}");
            let snap = sample_frozen_player(&pid, 0, 1, 100);
            coord.admit_player(snap.clone()).unwrap();
            if i < 64 {
                coord
                    .begin_transfer_intent(
                        format!("tx_{i:02}"),
                        pid,
                        0,
                        1,
                        1,
                        snap,
                        1_000,
                        &wal,
                    )
                    .await
                    .expect("slots 1..=64 succeed");
            }
        }
        assert_eq!(coord.inflight_count_for_zone(1), 64);

        // 65th transfer MUST be refused cleanly BEFORE freezing; raider_64 stays Active in Zone 0!
        let snap64 = sample_frozen_player("raider_64", 0, 1, 100);
        let err = coord
            .begin_transfer_intent("tx_64", "raider_64", 0, 1, 1, snap64.clone(), 1_000, &wal)
            .await
            .expect_err("65th transfer must be rejected by 64-slot pool");
        assert!(matches!(
            err,
            HandoffError::DestinationStagingPoolFull {
                to_zone: 1,
                in_flight: 64,
                capacity: 64,
                ..
            }
        ));
        assert_eq!(
            coord.player_state("raider_64"),
            Some(&HandoffState::Active { zone: 0, epoch: 1 })
        );
        coord
            .validate_zone_command("raider_64", 0, 1)
            .expect("rejected 65th player stays active in Zone 0");

        // Completing 1 in-flight handoff frees a slot so the 65th now succeeds cleanly.
        coord.commit_transfer("tx_00", 1_100, &wal).await.unwrap();
        assert_eq!(coord.inflight_count_for_zone(1), 63);
        coord
            .begin_transfer_intent("tx_64", "raider_64", 0, 1, 1, snap64, 1_100, &wal)
            .await
            .expect("65th succeeds once staging slot frees");
        assert_eq!(coord.inflight_count_for_zone(1), 64);

        wal.shutdown().await.unwrap();
    }

    #[test]
    fn handoff_signed_border_hysteresis_and_cooldown_prevents_ping_pong() {
        assert_eq!(HANDOFF_ENTER_DISTANCE_M, 5.0);
        assert_eq!(HANDOFF_COOLDOWN_MS, 2_000);

        // In Zone 0 (negative side): oscillating inside (-5, +5) never triggers A -> B.
        for d in [-6.0_f32, -1.0, 0.0, 2.5, 4.99] {
            assert_eq!(
                evaluate_border_hysteresis(0, 0, 1, d, 10_000, None),
                BorderHysteresisDecision::Stay
            );
        }

        // Crossing d >= +5.0 triggers 0 -> 1.
        assert_eq!(
            evaluate_border_hysteresis(0, 0, 1, 5.0, 10_000, None),
            BorderHysteresisDecision::TriggerHandoff {
                from_zone: 0,
                to_zone: 1
            }
        );

        // Now in Zone 1: stepping back across 0.0 to -4.99 stays in Zone 1 (hysteresis deadband!).
        for d in [5.5_f32, 1.0, 0.0, -2.0, -4.99] {
            assert_eq!(
                evaluate_border_hysteresis(1, 0, 1, d, 15_000, Some(10_000)),
                BorderHysteresisDecision::Stay
            );
        }

        // Immediately rushing to d = -6.0 within 2,000 ms cooldown is suppressed!
        assert_eq!(
            evaluate_border_hysteresis(1, 0, 1, -6.0, 11_250, Some(10_000)),
            BorderHysteresisDecision::CooldownSuppressed { remaining_ms: 750 }
        );

        // After 2,000 ms cooldown elapses, d <= -5.0 triggers 1 -> 0 cleanly.
        assert_eq!(
            evaluate_border_hysteresis(1, 0, 1, -5.0, 12_000, Some(10_000)),
            BorderHysteresisDecision::TriggerHandoff {
                from_zone: 1,
                to_zone: 0
            }
        );
    }

    #[tokio::test]
    async fn handoff_commit_abort_mutual_exclusion_and_pre_recovery_gate() {
        let dir = TempDirGuard::new("handoff_mutual_excl");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");

        // Pre-recovery coordinator refuses session admission until recovery completes.
        let mut locked = HandoffCoordinator::new_pre_recovery(64);
        assert!(matches!(
            locked.admit_player(sample_frozen_player("locked_p", 0, 0, 50)),
            Err(HandoffError::SessionsNotAdmitted)
        ));

        let mut coord = HandoffCoordinator::default();
        let snap = sample_frozen_player("durn", 0, 2, 900);
        coord.admit_player(snap.clone()).unwrap();

        coord
            .begin_transfer_intent("tx_me_1", "durn", 0, 1, 2, snap, 3_000, &wal)
            .await
            .unwrap();
        coord.commit_transfer("tx_me_1", 3_100, &wal).await.unwrap();

        // Cannot abort an already committed transfer!
        assert!(matches!(
            coord.abort_transfer("tx_me_1", "late_timeout", &wal).await,
            Err(HandoffError::AlreadyCommitted {
                new_zone: 1,
                new_epoch: 3,
                ..
            })
        ));

        // Cooldown guard prevents immediate bounce back within 2,000 ms.
        let snap_b = sample_frozen_player("durn", 1, 3, 900);
        assert!(matches!(
            coord
                .begin_transfer_intent("tx_me_2", "durn", 1, 0, 3, snap_b, 4_000, &wal)
                .await,
            Err(HandoffError::CooldownActive {
                remaining_ms: 1_100,
                ..
            })
        ));

        wal.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn economy_actor_single_custody_atomic_settlement_patron_tax_and_restart_idempotency() {
        let dir = TempDirGuard::new("economy_auction_restart_idempotency");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");
        let hub = RealmDomainHub::with_wal(wal.clone(), RealmDomainConfig::default());

        // Set up Valenford Citadel beneficiary (12% patron-paid castle tax to guild "silver_dawn").
        hub.update_castle_beneficiary(
            "valenford_citadel",
            Some("silver_dawn".to_string()),
            12,
            1,
        )
        .await
        .unwrap();

        // Seed buyer gold (2,000g) and register seller's unequipped item in authoritative custody.
        hub.credit_gold("buyer_kael", "seed_kael_gold", 2_000)
            .await
            .unwrap();
        hub.credit_gold("seller_aria", "seed_aria_gold", 500)
            .await
            .unwrap();
        hub.register_item(
            "seller_aria",
            "mint_blade_1",
            "solar_greatsword_77",
            "Solar Greatsword",
        )
        .await
        .unwrap();

        // 1. Atomic list_item moves custody Player(seller_aria) -> AuctionEscrow in 1 WAL record.
        let list_receipt = hub
            .list_item(
                "seller_aria",
                "op_list_77",
                "listing_77",
                "solar_greatsword_77",
                1_000,
                "valenford_citadel",
            )
            .await
            .expect("list_item succeeds");
        assert!(!list_receipt.deduplicated);
        assert_eq!(
            hub.query_item_custody("solar_greatsword_77")
                .await
                .unwrap()
                .unwrap()
                .owner,
            ItemCustodyOwner::AuctionEscrow {
                listing_id: "listing_77".to_string(),
                seller_id: "seller_aria".to_string(),
            }
        );

        // Single-authoritative custody blocks double-listing the escrowed item!
        assert!(matches!(
            hub.list_item(
                "seller_aria",
                "op_list_77_dup",
                "listing_77_dup",
                "solar_greatsword_77",
                1_000,
                "valenford_citadel",
            )
            .await,
            Err(DomainError::ItemNotOwned { .. })
        ));

        // 2. Atomic settle_auction in 1 WAL record:
        //    sale_price = 1,000g, 12% patron-paid castle tax = 120g -> buyer pays 1,120g,
        //    seller keeps 100% (1,000g), silver_dawn treasury receives 120g, custody -> buyer!
        let settle = hub
            .settle_auction("buyer_kael", "op_buy_77", "listing_77")
            .await
            .expect("settle_auction succeeds");
        assert!(!settle.deduplicated);
        assert_eq!(settle.sale_price_gold, 1_000);
        assert_eq!(settle.castle_tax_gold, 120);
        assert_eq!(settle.total_patron_paid, 1_120);
        assert_eq!(settle.seller_net_gold, 1_000);
        assert_eq!(settle.beneficiary_guild_id.as_deref(), Some("silver_dawn"));

        assert_eq!(hub.query_balance("buyer_kael").await.unwrap(), 880);
        assert_eq!(hub.query_balance("seller_aria").await.unwrap(), 1_500);
        assert_eq!(
            hub.query_balance("guild_treasury:silver_dawn").await.unwrap(),
            120
        );
        assert_eq!(
            hub.query_castle_beneficiary("valenford_citadel")
                .await
                .unwrap()
                .unwrap()
                .treasury_gold,
            120
        );
        assert_eq!(
            hub.query_item_custody("solar_greatsword_77")
                .await
                .unwrap()
                .unwrap()
                .owner,
            ItemCustodyOwner::Player("buyer_kael".to_string())
        );
        assert!(!hub.query_listing("listing_77").await.unwrap().unwrap().active);

        // 3. Live retry with same (buyer_kael, op_buy_77) returns cached receipt, ZERO double debit!
        let retry_live = hub
            .settle_auction("buyer_kael", "op_buy_77", "listing_77")
            .await
            .expect("live idempotent retry succeeds");
        assert!(retry_live.deduplicated);
        assert_eq!(retry_live.wal_seq, settle.wal_seq);
        assert_eq!(hub.query_balance("buyer_kael").await.unwrap(), 880);
        assert_eq!(hub.query_balance("seller_aria").await.unwrap(), 1_500);

        // 4. Same op_id with DIFFERENT listing_id payload MUST fail with IdempotencyConflict!
        assert!(matches!(
            hub.settle_auction("buyer_kael", "op_buy_77", "listing_other")
                .await,
            Err(DomainError::IdempotencyConflict { .. })
        ));

        // 5. FULL RESTART: shutdown hub & WAL, recover from disk, retry op_buy_77 -> ZERO duplication!
        hub.shutdown().await;
        wal.shutdown().await.unwrap();

        let wal_restarted = WriteAheadStore::open(dir.path()).expect("reopen WAL");
        let hub_restarted = RealmDomainHub::recover_from_dir(
            dir.path(),
            wal_restarted.clone(),
            RealmDomainConfig::default(),
        )
        .expect("recover domain hub from WAL");

        let retry_after_restart = hub_restarted
            .settle_auction("buyer_kael", "op_buy_77", "listing_77")
            .await
            .expect("post-restart idempotent retry returns cached original receipt");
        assert!(retry_after_restart.deduplicated);
        assert_eq!(retry_after_restart.sale_price_gold, 1_000);
        assert_eq!(retry_after_restart.castle_tax_gold, 120);
        assert_eq!(hub_restarted.query_balance("buyer_kael").await.unwrap(), 880);
        assert_eq!(hub_restarted.query_balance("seller_aria").await.unwrap(), 1_500);
        assert_eq!(
            hub_restarted
                .query_balance("guild_treasury:silver_dawn")
                .await
                .unwrap(),
            120
        );
        assert_eq!(
            hub_restarted
                .query_item_custody("solar_greatsword_77")
                .await
                .unwrap()
                .unwrap()
                .owner,
            ItemCustodyOwner::Player("buyer_kael".to_string())
        );

        hub_restarted.shutdown().await;
        wal_restarted.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn castle_guild_actor_enforces_one_castle_cap_alliances_and_emits_beneficiary() {
        let dir = TempDirGuard::new("castle_guild_beneficiary");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");
        let hub = RealmDomainHub::with_wal(wal.clone(), RealmDomainConfig::default());

        hub.register_guild("iron_oath", "Iron Oath").await.unwrap();
        hub.register_guild("silver_dawn", "Silver Dawn").await.unwrap();
        hub.register_guild("oath_vanguard", "Oath Vanguard")
            .await
            .unwrap();
        hub.register_guild("crimson_fang", "Crimson Fang").await.unwrap();
        hub.create_alliance(
            "northern_pact",
            "Northern Pact",
            vec![
                "iron_oath".into(),
                "silver_dawn".into(),
                "oath_vanguard".into(),
            ],
        )
        .await
        .unwrap();

        hub.register_castle("valenford_citadel", Some("iron_oath".into()), 10)
            .await
            .unwrap();
        hub.register_castle("ironspire_castle", Some("silver_dawn".into()), 8)
            .await
            .unwrap();

        // Allied unlanded guild cannot siege its own alliance partner's castle!
        assert!(matches!(
            hub.flip_castle_siege("valenford_citadel", "oath_vanguard", 12)
                .await,
            Err(DomainError::AllyCannotSiegeAlly {
                ref alliance_id,
                ..
            }) if alliance_id == "northern_pact"
        ));

        // Crimson Fang captures Valenford Citadel -> EconomyActor beneficiary updates in same stream!
        let flip = hub
            .flip_castle_siege("valenford_citadel", "crimson_fang", 15)
            .await
            .expect("siege flip succeeds");
        assert!(flip.economy_beneficiary_synced);
        assert_eq!(flip.previous_guild_id.as_deref(), Some("iron_oath"));
        assert_eq!(flip.new_guild_id, "crimson_fang");
        assert_eq!(flip.tax_rate_percent, 15);

        // 1-castle-per-guild hard cap: Crimson Fang cannot capture a second castle!
        assert!(matches!(
            hub.flip_castle_siege("ironspire_castle", "crimson_fang", 10)
                .await,
            Err(DomainError::GuildAlreadyHoldsCastle {
                ref existing_castle_id,
                ref attempted_castle_id,
                ..
            }) if existing_castle_id == "valenford_citadel" && attempted_castle_id == "ironspire_castle"
        ));

        // Verify EconomyActor routes subsequent Valenford auction tax to Crimson Fang at 15%!
        let beneficiary = hub
            .query_castle_beneficiary("valenford_citadel")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            beneficiary.beneficiary_guild_id.as_deref(),
            Some("crimson_fang")
        );
        assert_eq!(beneficiary.tax_rate_percent, 15);

        hub.credit_gold("patron_1", "op_p1", 5_000).await.unwrap();
        hub.register_item("merchant_1", "op_m1", "runed_helm", "Runed Helm")
            .await
            .unwrap();
        hub.list_item(
            "merchant_1",
            "op_l1",
            "list_helm",
            "runed_helm",
            2_000,
            "valenford_citadel",
        )
        .await
        .unwrap();
        let settled = hub
            .settle_auction("patron_1", "op_s1", "list_helm")
            .await
            .unwrap();
        assert_eq!(settled.castle_tax_gold, 300); // 15% of 2,000
        assert_eq!(
            settled.beneficiary_guild_id.as_deref(),
            Some("crimson_fang")
        );
        assert_eq!(
            hub.query_balance("guild_treasury:crimson_fang")
                .await
                .unwrap(),
            300
        );

        hub.shutdown().await;
        wal.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn competitive_actor_5000_elo_rating_skins_and_olympiad_bouts() {
        let dir = TempDirGuard::new("competitive_actor");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");
        let hub = RealmDomainHub::with_wal(wal.clone(), RealmDomainConfig::default());

        // Tavern ELO starts strictly at 5,000.
        let initial = hub.query_tavern_rating("lyra").await.unwrap();
        assert_eq!(initial.elo, TAVERN_STARTING_ELO);
        assert_eq!(initial.elo, 5_000);
        assert!(initial.unlocked_skins.is_empty());

        // Climb Chess-style ELO past 5,500 by defeating peer-ranked rivals, unlocking Silver Crest skin.
        for round in 0..8usize {
            let rival = format!("grandmaster_{round}");
            for k in 0..10usize {
                hub.record_tavern_match(&rival, format!("seed_{round}_{k}"))
                    .await
                    .unwrap();
            }
            for _ in 0..6usize {
                hub.record_tavern_match("lyra", &rival).await.unwrap();
            }
        }
        let rated = hub.query_tavern_rating("lyra").await.unwrap();
        assert!(rated.elo >= 5_500, "expected >= 5500, got {}", rated.elo);
        assert!(rated.unlocked_skins.contains("silver_crest_cardback"));

        // Olympiad enforces strict Level 60 eligibility.
        assert!(matches!(
            hub.register_olympiad_contender("novice_59", "solar_pyromancer", 59)
                .await,
            Err(DomainError::OlympiadLevelTooLow {
                level: 59,
                min_level: 60,
                ..
            })
        ));
        hub.register_olympiad_contender("hero_lyra", "tideweaver", 60)
            .await
            .unwrap();
        hub.register_olympiad_contender("rival_durn", "iron_colossus", 60)
            .await
            .unwrap();
        let bout = hub
            .record_olympiad_bout("hero_lyra", "rival_durn")
            .await
            .unwrap();
        assert!(bout.points_transferred >= 1);
        assert!(bout.winner_points > OLYMPIAD_STARTING_POINTS);

        hub.shutdown().await;
        wal.shutdown().await.unwrap();

        let report = recover_from_dir(dir.path()).expect("recover competitive ELO");
        assert_eq!(report.snapshot.tavern_elos["lyra"].elo, rated.elo);
    }

    #[tokio::test]
    async fn housing_estates_actor_banker_caps_safes_and_hidden_tier_guards() {
        let dir = TempDirGuard::new("housing_estates_actor");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");
        let hub = RealmDomainHub::with_wal(wal.clone(), RealmDomainConfig::default());

        // Safe-zone Town Banker enforces strict 10,000 gold cap.
        assert_eq!(hub.banker_deposit_gold("soren", 6_000).await.unwrap(), 6_000);
        assert!(matches!(
            hub.banker_deposit_gold("soren", 4_001).await,
            Err(DomainError::BankerGoldCapExceeded { cap: 10_000, .. })
        ));
        assert_eq!(hub.banker_deposit_gold("soren", 4_000).await.unwrap(), 10_000);

        // Safe-zone Town Banker enforces strict 40 item slot cap.
        for i in 0..40usize {
            assert_eq!(
                hub.banker_deposit_item("soren", format!("ingot_{i}"))
                    .await
                    .unwrap(),
                i + 1
            );
        }
        assert!(matches!(
            hub.banker_deposit_item("soren", "ingot_40").await,
            Err(DomainError::BankerItemSlotCapExceeded { cap: 40, .. })
        ));

        // Estate Physical Safe has unlimited gold capacity & persists to WAL.
        hub.register_estate("valenford_manor_01", "soren")
            .await
            .unwrap();
        let safe = hub
            .deposit_estate_safe("valenford_manor_01", 2_500_000, 120)
            .await
            .unwrap();
        assert_eq!(safe.safe_gold, 2_500_000);

        // Hidden-tier guards conceal their true tier until combat reveal!
        let hired_view = hub
            .hire_estate_guard("valenford_manor_01", "g_01", GuardTier::ShadowBaneElite)
            .await
            .unwrap();
        assert_eq!(hired_view.display_name, "Estate Guard");
        assert_eq!(hired_view.revealed_tier, None);

        let scouted = hub.scout_estate_guards("valenford_manor_01").await.unwrap();
        assert_eq!(scouted.len(), 1);
        assert_eq!(scouted[0].revealed_tier, None);

        let revealed = hub
            .reveal_guard_in_combat("valenford_manor_01", "g_01")
            .await
            .unwrap();
        assert_eq!(revealed.revealed_tier, Some(GuardTier::ShadowBaneElite));

        hub.shutdown().await;
        wal.shutdown().await.unwrap();

        let report = recover_from_dir(dir.path()).expect("recover estate safe");
        assert_eq!(
            report.snapshot.estate_safes["valenford_manor_01"].stored_gold,
            2_500_000
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn realm_domain_hub_500_player_siege_never_blocks_economy_or_competitive() {
        let hub = RealmDomainHub::new();
        hub.register_guild("defenders", "Defenders").await.unwrap();
        hub.register_castle("durnwick_keep", Some("defenders".into()), 10)
            .await
            .unwrap();

        // Seed economy actors for concurrent auction trades during siege storm.
        hub.credit_gold("storm_buyer", "seed_sb", 100_000)
            .await
            .unwrap();
        for i in 0..20usize {
            hub.register_item(
                "storm_seller",
                format!("seed_item_{i}"),
                format!("storm_item_{i}"),
                format!("Storm Blade #{i}"),
            )
            .await
            .unwrap();
            hub.list_item(
                "storm_seller",
                format!("list_op_{i}"),
                format!("storm_listing_{i}"),
                format!("storm_item_{i}"),
                100,
                "durnwick_keep",
            )
            .await
            .unwrap();
        }

        // Flood CastleGuildActor with 500-player siege load across 10 ticks (5,000 siege events).
        let castle_tx = hub.castle_guild_sender();
        let siege_storm = tokio::spawn(async move {
            let mut total = 0u64;
            for _tick in 0..10u32 {
                for _player in 0..500u32 {
                    let (tx, rx) = oneshot::channel();
                    castle_tx
                        .send(CastleGuildCommand::ProcessSiegeTick {
                            castle_id: "durnwick_keep".to_string(),
                            combatants: 1,
                            reply: tx,
                        })
                        .await
                        .unwrap();
                    total = rx.await.unwrap().unwrap();
                }
            }
            total
        });

        // Concurrently run 20 atomic auction settlements in EconomyActor.
        let hub_econ = hub.clone();
        let econ_work = tokio::spawn(async move {
            for i in 0..20usize {
                let res = hub_econ
                    .settle_auction(
                        "storm_buyer",
                        format!("buy_storm_{i}"),
                        format!("storm_listing_{i}"),
                    )
                    .await
                    .expect("economy settlement must remain unblocked during siege");
                assert_eq!(res.castle_tax_gold, 10);
            }
            hub_econ.query_economy_stats().await.unwrap()
        });

        // Concurrently run 25 Tavern ELO matches in CompetitiveActor.
        let hub_comp = hub.clone();
        let comp_work = tokio::spawn(async move {
            for i in 0..25usize {
                hub_comp
                    .record_tavern_match("tavern_ace", format!("opp_{i}"))
                    .await
                    .expect("competitive ELO must remain unblocked during siege");
            }
            hub_comp.query_tavern_rating("tavern_ace").await.unwrap()
        });

        let (siege_total, econ_stats, ace_rating) = tokio::join!(
            async { siege_storm.await.unwrap() },
            async { econ_work.await.unwrap() },
            async { comp_work.await.unwrap() },
        );

        assert_eq!(siege_total, 5_000);
        assert_eq!(econ_stats.settled_listings, 20);
        assert_eq!(econ_stats.active_listings, 0);
        assert_eq!(ace_rating.wins, 25);
        assert!(ace_rating.elo > TAVERN_STARTING_ELO);

        hub.shutdown().await;
    }

    // ========================================================================
    // Security & Persistence Regression Tests (CRITICAL-R2, HIGH-R7, R10, R11)
    // ========================================================================

    #[tokio::test]
    async fn critical_r2_player_progress_zero_gold_never_wipes_economy_gold_on_replay() {
        let dir = TempDirGuard::new("critical_r2_gold_wipe");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");
        let hub = RealmDomainHub::with_wal(wal.clone(), RealmDomainConfig::default());

        // 1. Authoritatively credit 5,000g in EconomyActor.
        let credited = hub
            .credit_gold("aria", "op_credit_5000", 5_000)
            .await
            .expect("credit 5000g");
        assert_eq!(credited, 5_000);

        // 2. Simulate UnifiedRealmServer emitting Class A PlayerProgress { gold: 0 } on movement!
        wal.try_record(PersistMutation::PlayerProgress {
            player_id: "aria".to_string(),
            stats: sample_stats(12, 12),
            karma: 0,
            level: 10,
            gold: 0,
            zone: 1,
        })
        .expect("enqueue PlayerProgress");

        hub.shutdown().await;
        wal.flush().await.unwrap();
        wal.shutdown().await.unwrap();

        // 3. Replay WAL and rehydrate RealmDomainHub -> aria MUST STILL have 5,000g!
        let report = recover_from_dir(dir.path()).expect("recover WAL");
        assert_eq!(
            report.snapshot.account_gold.get("aria").copied(),
            Some(5_000),
            "PlayerProgress {{ gold: 0 }} must NEVER wipe authoritative account_gold!"
        );

        let wal2 = WriteAheadStore::open(dir.path()).expect("reopen WAL");
        let hub2 = RealmDomainHub::recover_from_dir(
            dir.path(),
            wal2.clone(),
            RealmDomainConfig::default(),
        )
        .expect("recover hub");
        assert_eq!(hub2.query_balance("aria").await.unwrap(), 5_000);

        hub2.shutdown().await;
        wal2.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn high_r7_domain_actors_full_wal_crash_recovery_all_state() {
        let dir = TempDirGuard::new("high_r7_full_recovery");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");
        let hub = RealmDomainHub::with_wal(wal.clone(), RealmDomainConfig::default());

        // Castle / Guild / Alliance ownership
        hub.register_guild("iron_oath", "Iron Oath").await.unwrap();
        hub.register_guild("silver_dawn", "Silver Dawn").await.unwrap();
        hub.register_guild("crimson_fang", "Crimson Fang").await.unwrap();
        hub.create_alliance(
            "northern_pact",
            "Northern Pact",
            vec!["iron_oath".into(), "silver_dawn".into()],
        )
        .await
        .unwrap();
        hub.register_castle("valenford_citadel", Some("iron_oath".into()), 10)
            .await
            .unwrap();
        hub.flip_castle_siege("valenford_citadel", "crimson_fang", 14)
            .await
            .unwrap();

        // Town Banker gold/items deposits & withdrawals
        hub.banker_deposit_gold("soren", 8_000).await.unwrap();
        hub.banker_withdraw_gold("soren", 2_500).await.unwrap();
        hub.banker_deposit_item("soren", "mythril_ingot_1").await.unwrap();
        hub.banker_deposit_item("soren", "mythril_ingot_2").await.unwrap();
        hub.banker_withdraw_item("soren", "mythril_ingot_1").await.unwrap();

        // Estate Physical Safe + Hidden Guard roster + per-viewer combat reveal
        hub.register_estate("soren_manor", "soren").await.unwrap();
        hub.deposit_estate_safe("soren_manor", 900_000, 15).await.unwrap();
        hub.withdraw_estate_safe("soren_manor", 100_000, 3).await.unwrap();
        hub.hire_estate_guard("soren_manor", "gate_01", GuardTier::ShadowBaneElite)
            .await
            .unwrap();
        hub.trigger_guard_combat_for_viewer("soren_manor", "gate_01", 77)
            .await
            .unwrap();

        // Competitive ELO peak_elo + unlocked skins + games_played + Olympiad winners
        hub.record_tavern_match_with_reward("lyra", "novice_a", 300)
            .await
            .unwrap();
        let lyra_peak = hub.query_tavern_rating("lyra").await.unwrap().peak_elo;
        // Now lyra loses a match so current elo drops below peak_elo — peak & skins must survive!
        hub.record_tavern_match("novice_a", "lyra").await.unwrap();
        let lyra_before = hub.query_tavern_rating("lyra").await.unwrap();
        assert_eq!(lyra_before.peak_elo, lyra_peak);
        assert_eq!(lyra_before.games_played, 2);
        assert!(lyra_before.unlocked_skins.contains("silver_crest_cardback"));

        hub.register_olympiad_contender("hero_kael", "solar_knight", 60)
            .await
            .unwrap();
        hub.register_olympiad_contender("foe_durn", "iron_colossus", 60)
            .await
            .unwrap();
        for _ in 0..OLYMPIAD_MIN_WINS_FOR_HERO {
            hub.record_olympiad_bout("hero_kael", "foe_durn")
                .await
                .unwrap();
        }
        let crowned = hub
            .crown_olympiad_winner(1, "solar_knight", "hero_kael")
            .await
            .expect("hero eligible after 9 wins");
        assert_eq!(crowned.player_id, "hero_kael");

        // Crash & restart!
        hub.shutdown().await;
        wal.shutdown().await.unwrap();

        let wal2 = WriteAheadStore::open(dir.path()).expect("reopen WAL");
        let hub2 = RealmDomainHub::recover_from_dir(
            dir.path(),
            wal2.clone(),
            RealmDomainConfig::default(),
        )
        .expect("recover hub");

        // Verify Castle & Guild ownership + 1-castle cap persisted!
        let castle = hub2.query_castle("valenford_citadel").await.unwrap().unwrap();
        assert_eq!(castle.owner_guild_id.as_deref(), Some("crimson_fang"));
        assert_eq!(castle.tax_rate_percent, 14);
        let cf = hub2.query_guild("crimson_fang").await.unwrap().unwrap();
        assert_eq!(cf.held_castle_id.as_deref(), Some("valenford_citadel"));
        assert!(matches!(
            hub2.register_castle("second_keep", Some("crimson_fang".into()), 5).await,
            Err(DomainError::GuildAlreadyHoldsCastle { .. })
        ));

        // Verify Town Banker persisted!
        let banker = hub2.query_banker("soren").await.unwrap();
        assert_eq!(banker.gold, 5_500);
        assert_eq!(banker.items, vec!["mythril_ingot_2".to_string()]);

        // Verify Estate Safe + Hidden Guard roster + per-viewer reveal persisted!
        let estate = hub2.query_estate("soren_manor").await.unwrap().unwrap();
        assert_eq!(estate.safe_gold, 800_000);
        assert_eq!(estate.safe_item_count, 12);
        assert_eq!(
            hub2.guard_snapshot_for_viewer("soren_manor", "gate_01", 77)
                .await
                .unwrap()
                .revealed_tier,
            Some(GuardTier::ShadowBaneElite)
        );
        assert_eq!(
            hub2.guard_snapshot_for_viewer("soren_manor", "gate_01", 88)
                .await
                .unwrap()
                .revealed_tier,
            None
        );

        // Verify Tavern ELO peak_elo, games_played, unlocked_skins & gold reward persisted!
        let lyra_after = hub2.query_tavern_rating("lyra").await.unwrap();
        assert_eq!(lyra_after.elo, lyra_before.elo);
        assert_eq!(lyra_after.peak_elo, lyra_before.peak_elo);
        assert_eq!(lyra_after.games_played, 2);
        assert!(lyra_after.unlocked_skins.contains("silver_crest_cardback"));
        assert_eq!(hub2.query_balance("lyra").await.unwrap(), 300);

        // Verify Olympiad contenders & winners persisted!
        let contender = hub2
            .query_olympiad_contender("hero_kael")
            .await
            .unwrap()
            .expect("olympiad contender persisted");
        assert!(contender.hero_eligible);
        assert_eq!(contender.wins, OLYMPIAD_MIN_WINS_FOR_HERO);
        let winners = hub2.query_olympiad_winners().await.unwrap();
        assert_eq!(winners.len(), 1);
        assert_eq!(winners[0].player_id, "hero_kael");
        assert_eq!(winners[0].class_id, "solar_knight");

        hub2.shutdown().await;
        wal2.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn high_r7_economy_overflow_guards_and_custody_vault_anti_minting() {
        let dir = TempDirGuard::new("high_r7_overflow_anti_mint");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");
        let hub = RealmDomainHub::with_wal(wal.clone(), RealmDomainConfig::strict_custody());

        // 1. EconomyActor credit overflow must return EconomyError::Overflow (no saturation!).
        hub.credit_gold("whale", "op_max", u64::MAX - 10)
            .await
            .unwrap();
        assert!(matches!(
            hub.credit_gold("whale", "op_overflow", 11).await,
            Err(EconomyError::Overflow(_))
        ));
        assert_eq!(hub.query_balance("whale").await.unwrap(), u64::MAX - 10);

        // 2. Auction settlement seller overflow must fail cleanly with Overflow (no += panic!).
        hub.credit_gold("rich_buyer", "op_buyer_seed", 5_000)
            .await
            .unwrap();
        hub.register_item("whale", "op_reg_relic", "relic_1", "Ancient Relic")
            .await
            .unwrap();
        hub.list_item("whale", "op_list_relic", "list_relic", "relic_1", 100, "citadel")
            .await
            .unwrap();
        assert!(matches!(
            hub.settle_auction("rich_buyer", "op_buy_relic", "list_relic").await,
            Err(EconomyError::Overflow(_))
        ));
        assert_eq!(hub.query_balance("rich_buyer").await.unwrap(), 5_000);

        // 3. Custody-wired Town Banker & Physical Safe deposits MUST NEVER mint gold out of thin air!
        assert!(matches!(
            hub.banker_deposit_gold_from_custody("broke_bob", "op_mint_bank", 1_000)
                .await,
            Err(DomainError::InsufficientGold { .. })
        ));
        assert_eq!(hub.query_banker("broke_bob").await.unwrap().gold, 0);

        // strict_custody config also guards legacy banker_deposit_gold / deposit_estate_safe!
        assert!(matches!(
            hub.banker_deposit_gold("broke_bob", 500).await,
            Err(DomainError::InsufficientGold { .. })
        ));
        hub.register_estate("bob_manor", "broke_bob").await.unwrap();
        assert!(matches!(
            hub.deposit_estate_safe_from_custody("bob_manor", "broke_bob", "op_mint_safe", 500, 0)
                .await,
            Err(DomainError::InsufficientGold { .. })
        ));
        assert_eq!(
            hub.query_estate("bob_manor").await.unwrap().unwrap().safe_gold,
            0
        );

        // 4. Legitimate custody-wired transfers strictly conserve total gold across economy/banker/safe!
        hub.credit_gold("merchant", "op_m_seed", 15_000).await.unwrap();
        hub.register_estate("merchant_manor", "merchant").await.unwrap();
        hub.banker_deposit_gold_from_custody("merchant", "op_b_dep", 6_000)
            .await
            .unwrap();
        hub.deposit_estate_safe_from_custody("merchant_manor", "merchant", "op_s_dep", 4_000, 2)
            .await
            .unwrap();
        assert_eq!(hub.query_balance("merchant").await.unwrap(), 5_000);
        assert_eq!(hub.query_banker("merchant").await.unwrap().gold, 6_000);
        assert_eq!(
            hub.query_estate("merchant_manor").await.unwrap().unwrap().safe_gold,
            4_000
        );

        hub.banker_withdraw_gold_to_custody("merchant", "op_b_wd", 2_000)
            .await
            .unwrap();
        hub.withdraw_estate_safe_to_custody("merchant_manor", "merchant", "op_s_wd", 1_500, 1)
            .await
            .unwrap();
        let econ = hub.query_balance("merchant").await.unwrap();
        let bank = hub.query_banker("merchant").await.unwrap().gold;
        let safe = hub.query_estate("merchant_manor").await.unwrap().unwrap().safe_gold;
        assert_eq!(econ, 8_500);
        assert_eq!(bank, 4_000);
        assert_eq!(safe, 2_500);
        assert_eq!(econ + bank + safe, 15_000);

        hub.shutdown().await;
        wal.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn high_r7_atomic_tavern_elo_gold_single_wal_record_no_farm_floor_and_skin_milestones() {
        // Unified skin ELO milestones match tavern_games::skins (5000 / 5400 / 5800 / 6200).
        let thresholds: Vec<u32> = RATING_SKIN_MILESTONES.iter().map(|&(t, _)| t).collect();
        assert_eq!(thresholds, vec![5_000, 5_400, 5_800, 6_200]);

        let dir = TempDirGuard::new("high_r7_atomic_elo");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");
        let hub = RealmDomainHub::with_wal(wal.clone(), RealmDomainConfig::default());

        // Fresh 0-game player at 5000 ELO must NOT receive free 5000-tier skins!
        let fresh = hub.query_tavern_rating("fresh_player").await.unwrap();
        assert_eq!(fresh.elo, 5_000);
        assert_eq!(fresh.games_played, 0);
        assert!(fresh.unlocked_skins.is_empty());

        // ONE Tavern match with gold reward must emit STRICTLY ONE atomic WAL record!
        let report = hub
            .record_tavern_match_with_reward("fresh_player", "rival_01", 500)
            .await
            .unwrap();
        assert_eq!(report.winner_new_elo, 5_020);
        assert_eq!(report.loser_new_elo, 4_980);
        assert!(report
            .newly_unlocked_winner_skins
            .contains(&"silver_crest_cardback".to_string()));
        assert_eq!(hub.query_balance("fresh_player").await.unwrap(), 500);

        hub.shutdown().await;
        wal.shutdown().await.unwrap();

        let disk = recover_from_dir(dir.path()).expect("recover single atomic match record");
        assert_eq!(
            disk.wal_records_replayed, 1,
            "Winner ELO + Loser ELO + Gold reward must persist in ONE single atomic WAL record!"
        );
        assert_eq!(disk.snapshot.tavern_elos["fresh_player"].elo, 5_020);
        assert_eq!(disk.snapshot.tavern_elos["fresh_player"].games_played, 1);
        assert_eq!(disk.snapshot.tavern_elos["rival_01"].elo, 4_980);
        assert_eq!(disk.snapshot.account_gold["fresh_player"], 500);

        // Verify extreme ELO mismatch yields 0 ELO gain (no `.max(1.0)` infinite farm floor!).
        let dir2 = TempDirGuard::new("high_r7_no_farm_floor");
        let wal2 = WriteAheadStore::open(dir2.path()).expect("open WAL");
        // Seed extreme mismatch directly in WAL: grandmaster 6400 vs alt 5000 (1400 ELO gap).
        wal2.commit_durable(PersistMutation::TavernEloUpdate {
            player_id: "gm".to_string(),
            elo: 6_400,
            wins: 50,
            losses: 0,
        })
        .await
        .unwrap();
        let hub2 = RealmDomainHub::recover_from_dir(
            dir2.path(),
            wal2.clone(),
            RealmDomainConfig::default(),
        )
        .expect("recover mismatch hub");
        let farm_res = hub2.record_tavern_match("gm", "fresh_alt").await.unwrap();
        assert_eq!(
            farm_res.winner_new_elo, 6_400,
            "1400-ELO mismatch must yield +0 ELO (no .max(1.0) infinite ELO farm floor)"
        );
        assert_eq!(farm_res.loser_new_elo, 5_000);

        hub2.shutdown().await;
        wal2.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn high_r10_per_viewer_hidden_guard_combat_reveal_and_owner_access() {
        let dir = TempDirGuard::new("high_r10_per_viewer_guard");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");
        let hub = RealmDomainHub::with_wal(wal.clone(), RealmDomainConfig::default());

        hub.register_estate("manor_secret", "owner_a").await.unwrap();
        let mut co_owners = BTreeSet::new();
        co_owners.insert(11u64);
        hub.set_estate_viewer_access("manor_secret", Some(10), co_owners)
            .await
            .unwrap();
        hub.hire_estate_guard("manor_secret", "shadow_01", GuardTier::ShadowBaneElite)
            .await
            .unwrap();

        // Owner (10) & Co-owner (11) always see true tier.
        assert_eq!(
            hub.guard_snapshot_for_viewer("manor_secret", "shadow_01", 10)
                .await
                .unwrap()
                .revealed_tier,
            Some(GuardTier::ShadowBaneElite)
        );
        assert_eq!(
            hub.guard_snapshot_for_viewer("manor_secret", "shadow_01", 11)
                .await
                .unwrap()
                .revealed_tier,
            Some(GuardTier::ShadowBaneElite)
        );

        // Both Player B (20) and Player C (30) initially see ONLY "Estate Guard".
        for viewer in [20u64, 30u64] {
            let view = hub
                .guard_snapshot_for_viewer("manor_secret", "shadow_01", viewer)
                .await
                .unwrap();
            assert_eq!(view.display_name, "Estate Guard");
            assert_eq!(view.revealed_tier, None);
        }

        // Player B (20) attacks the ShadowBaneElite guard -> revealed ONLY to Player B!
        let b_combat = hub
            .trigger_guard_combat_for_viewer("manor_secret", "shadow_01", 20)
            .await
            .unwrap();
        assert_eq!(b_combat.display_name, "ShadowBaneElite");
        assert_eq!(b_combat.revealed_tier, Some(GuardTier::ShadowBaneElite));

        // Player B sees true tier, while Player C STILL strictly sees "Estate Guard"!
        let b_view = hub
            .guard_snapshot_for_viewer("manor_secret", "shadow_01", 20)
            .await
            .unwrap();
        assert_eq!(b_view.revealed_tier, Some(GuardTier::ShadowBaneElite));

        let c_view = hub
            .guard_snapshot_for_viewer("manor_secret", "shadow_01", 30)
            .await
            .unwrap();
        assert_eq!(c_view.display_name, "Estate Guard");
        assert_eq!(c_view.revealed_tier, None);

        // Public unauthenticated scout also STILL sees "Estate Guard"!
        let public_scout = hub.scout_estate_guards("manor_secret").await.unwrap();
        assert_eq!(public_scout[0].display_name, "Estate Guard");
        assert_eq!(public_scout[0].revealed_tier, None);

        hub.shutdown().await;
        wal.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn high_r11_wal_checkpoint_error_preserves_writer_and_symmetric_tail_recovery() {
        let dir = TempDirGuard::new("high_r11_writer_and_tail");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");

        wal.commit_durable(sample_player_mutation("kane", 100, 0))
            .await
            .unwrap();

        // Force Stage 2 rename failure by placing a non-empty directory at snapshot.json!
        let snap_blocker = dir.path().join(SNAPSHOT_FILE_NAME);
        fs::create_dir_all(snap_blocker.join("blocker_sub")).unwrap();
        assert!(
            wal.checkpoint().await.is_err(),
            "checkpoint must report error when snapshot.json target is blocked"
        );

        // Remove blocker and verify wal_writer was NOT lost: subsequent writes & checkpoint succeed!
        fs::remove_dir_all(&snap_blocker).unwrap();
        let ack = wal
            .commit_durable(sample_player_mutation("kane", 250, 1))
            .await
            .expect("wal_writer must remain intact after failed checkpoint");
        assert_eq!(ack.seq, 2);

        let cp = wal.checkpoint().await.expect("subsequent checkpoint succeeds");
        assert_eq!(cp.checkpoint_seq, 2);
        wal.shutdown().await.unwrap();

        // Symmetric corrupt/NUL tail test: valid record + corrupt line + trailing NUL lines.
        let dir_tail = TempDirGuard::new("high_r11_symmetric_tail");
        let rec1 = WalRecord::new(1, sample_player_mutation("tara", 400, 0)).unwrap();
        let mut raw = serde_json::to_vec(&rec1).unwrap();
        raw.extend_from_slice(b"\n{torn_corrupt_tail\n\0\0\0\n\0\0");
        fs::write(dir_tail.path().join(WAL_FILE_NAME), &raw).unwrap();

        let recovered = recover_from_dir(dir_tail.path())
            .expect("symmetric tail recovery trims corrupt+NUL tail cleanly");
        assert_eq!(recovered.wal_records_replayed, 1);
        assert!(recovered.truncated_tail_bytes > 0);
        assert_eq!(recovered.snapshot.players["tara"].gold, 400);
    }

    #[tokio::test]
    async fn high_r11_handoff_recovery_seq_guard_never_rolls_back_newer_player_progress() {
        let dir = TempDirGuard::new("high_r11_handoff_seq_guard");
        let wal = WriteAheadStore::open(dir.path()).expect("open WAL");

        let mut coord = HandoffCoordinator::default();
        let snap = sample_frozen_player("aria", 0, 1, 500);
        coord.admit_player(snap.clone()).unwrap();

        // Older handoff commits aria from Zone 0 -> Zone 1 at epoch 2.
        coord
            .begin_transfer_intent("tx_old_1", "aria", 0, 1, 1, snap, 1_000, &wal)
            .await
            .unwrap();
        coord.commit_transfer("tx_old_1", 1_050, &wal).await.unwrap();

        // Later (higher WAL seq), PlayerProgress advances aria to Zone 2, level 30!
        wal.commit_durable(PersistMutation::PlayerProgress {
            player_id: "aria".to_string(),
            stats: sample_stats(30, 20),
            karma: 500,
            level: 30,
            gold: 900,
            zone: 2,
        })
        .await
        .unwrap();

        drop(coord);
        wal.shutdown().await.unwrap();

        let wal2 = WriteAheadStore::open(dir.path()).expect("reopen WAL");
        let (recovered, summary) = HandoffCoordinator::recover_from_wal(dir.path(), &wal2)
            .await
            .expect("recover handoff coordinator");

        assert_eq!(summary.committed_transfers, vec!["tx_old_1".to_string()]);
        // Older TransferCommitted (Zone 1) MUST NOT roll back newer PlayerProgress (Zone 2, Lv.30)!
        assert_eq!(recovered.authoritative_route("aria"), Some((2, 2)));
        let rec = recovered.player_record("aria").expect("aria present");
        assert_eq!(rec.snapshot.zone_id, 2);
        assert_eq!(rec.snapshot.level, 30);

        wal2.shutdown().await.unwrap();
    }
}
