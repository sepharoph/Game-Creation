//! Crash-safe async write-behind Write-Ahead Log (WAL) & atomic snapshot store.
//!
//! Guarantees zero disk I/O blocking on the 20 Hz simulation tick:
//! - Callers enqueue [`PersistMutation`] items into a bounded `tokio::sync::mpsc`
//!   channel via non-blocking [`WriteAheadStore::try_record`].
//! - A dedicated blocking background worker assigns monotonic `seq` numbers,
//!   computes FNV-1a 32-bit checksums (`crc32_fnv`), and appends NDJSON [`WalRecord`]
//!   entries to `wal.ndjson`.
//! - Atomic compaction writes `snapshot.json.tmp`, syncs it to disk, atomically
//!   renames over `snapshot.json`, and truncates `wal.ndjson`.
//! - Crash recovery ([`recover_from_dir`]) tolerates power loss mid-line by cleanly
//!   ignoring truncated trailing bytes while strictly rejecting corrupted committed
//!   records and skipping records already folded into `snapshot.json`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::{mpsc, oneshot, watch};

/// Logical Zone Worker identifier (`0..=u16::MAX`).
pub type ZoneId = u16;

/// WAL file name inside the persistence directory.
pub const WAL_FILE_NAME: &str = "wal.ndjson";
/// Materialized snapshot file name inside the persistence directory.
pub const SNAPSHOT_FILE_NAME: &str = "snapshot.json";
/// Temporary staging file name used for atomic snapshot replacement.
pub const SNAPSHOT_TMP_FILE_NAME: &str = "snapshot.json.tmp";

/// Default bounded write-behind channel capacity.
pub const DEFAULT_WAL_CHANNEL_CAPACITY: usize = 4096;
/// Maximum number of mutations drained in a single background write batch.
const MAX_BATCH_SIZE: usize = 256;

/// Errors raised during WAL initialization, appending, checkpointing, or recovery.
#[derive(Debug, Error)]
pub enum WalError {
    #[error("persistence I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("write-behind WAL queue is full (capacity {capacity})")]
    QueueFull { capacity: usize },
    #[error("write-behind WAL background worker is closed")]
    WorkerClosed,
    #[error("checksum mismatch on WAL seq {seq}: expected {expected:#010x}, got {actual:#010x}")]
    ChecksumMismatch {
        seq: u64,
        expected: u32,
        actual: u32,
    },
    #[error("corrupt WAL record at line {line}: {reason}")]
    CorruptRecord { line: usize, reason: String },
    #[error("non-monotonic WAL sequence: previous {prev}, found {found}")]
    NonMonotonicSequence { prev: u64, found: u64 },
    #[error("corrupt snapshot file '{path}': {reason}")]
    CorruptSnapshot { path: PathBuf, reason: String },
}

/// 6-attribute snapshot persisted for a character in Veldris.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerStatsSnapshot {
    pub strength: u32,
    pub dexterity: u32,
    pub constitution: u32,
    pub intelligence: u32,
    pub wisdom: u32,
    pub focus: u32,
    pub unspent_points: u32,
}

impl Default for PlayerStatsSnapshot {
    fn default() -> Self {
        Self {
            strength: 10,
            dexterity: 10,
            constitution: 10,
            intelligence: 10,
            wisdom: 10,
            focus: 10,
            unspent_points: 5,
        }
    }
}

/// Typed durable state mutations emitted by simulation and zone systems.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data")]
pub enum PersistMutation {
    /// Durable character progression, karma, wealth, and current zone assignment.
    PlayerProgress {
        player_id: String,
        stats: PlayerStatsSnapshot,
        karma: u32,
        level: u32,
        gold: u64,
        zone: ZoneId,
    },
    /// Durable player estate / guild hall / castle vault safe balance & inventory count.
    EstateSafeUpdate {
        estate_id: String,
        owner_id: String,
        stored_gold: u64,
        item_count: u32,
    },
    /// Durable castle siege / sovereignty transition and regional tax state.
    CastleOwnershipChange {
        castle_id: String,
        previous_guild_id: Option<String>,
        new_guild_id: Option<String>,
        tax_rate_percent: u8,
        treasury_gold: u64,
    },
    /// Durable Chronicles of Veldris tavern card tournament Elo rating update.
    TavernEloUpdate {
        player_id: String,
        elo: u32,
        wins: u32,
        losses: u32,
    },
}

/// Single checksummed NDJSON WAL record persisted on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalRecord {
    pub seq: u64,
    pub crc32_fnv: u32,
    pub mutation: PersistMutation,
}

impl WalRecord {
    /// Constructs a new [`WalRecord`] and computes its `crc32_fnv` checksum.
    pub fn new(seq: u64, mutation: PersistMutation) -> Result<Self, WalError> {
        let payload = serde_json::to_vec(&mutation)?;
        let crc32_fnv = compute_crc32_fnv(seq, &payload);
        Ok(Self {
            seq,
            crc32_fnv,
            mutation,
        })
    }

    /// Recomputes and verifies the checksum against the canonical JSON of `self.mutation`.
    pub fn verify(&self) -> Result<(), WalError> {
        let payload = serde_json::to_vec(&self.mutation)?;
        let actual = compute_crc32_fnv(self.seq, &payload);
        if actual != self.crc32_fnv {
            return Err(WalError::ChecksumMismatch {
                seq: self.seq,
                expected: self.crc32_fnv,
                actual,
            });
        }
        Ok(())
    }
}

/// Computes a deterministic 32-bit FNV-1a checksum over `(seq, mutation_json)`.
pub fn compute_crc32_fnv(seq: u64, mutation_json: &[u8]) -> u32 {
    const FNV_OFFSET_BASIS: u32 = 0x811c_9dc5;
    const FNV_PRIME: u32 = 0x0100_0193;

    let mut hash = FNV_OFFSET_BASIS;
    for byte in seq.to_le_bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash ^= 0xff;
    hash = hash.wrapping_mul(FNV_PRIME);
    for &byte in mutation_json {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Materialized player state inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerProgressRecord {
    pub player_id: String,
    pub stats: PlayerStatsSnapshot,
    pub karma: u32,
    pub level: u32,
    pub gold: u64,
    pub zone: ZoneId,
    pub last_seq: u64,
}

/// Materialized estate physical safe state inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EstateSafeRecord {
    pub estate_id: String,
    pub owner_id: String,
    pub stored_gold: u64,
    pub item_count: u32,
    pub last_seq: u64,
}

/// Materialized castle sovereignty state inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastleOwnershipRecord {
    pub castle_id: String,
    pub previous_guild_id: Option<String>,
    pub new_guild_id: Option<String>,
    pub tax_rate_percent: u8,
    pub treasury_gold: u64,
    pub last_seq: u64,
}

/// Materialized tavern card Elo rating inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TavernEloRecord {
    pub player_id: String,
    pub elo: u32,
    pub wins: u32,
    pub losses: u32,
    pub last_seq: u64,
}

/// Compacted point-in-time world persistence snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldSnapshot {
    pub checkpoint_seq: u64,
    pub players: BTreeMap<String, PlayerProgressRecord>,
    pub estate_safes: BTreeMap<String, EstateSafeRecord>,
    pub castles: BTreeMap<String, CastleOwnershipRecord>,
    pub tavern_elos: BTreeMap<String, TavernEloRecord>,
}

impl WorldSnapshot {
    /// Applies a committed [`PersistMutation`] at sequence `seq` in-place.
    pub fn apply_mutation(&mut self, seq: u64, mutation: PersistMutation) {
        match mutation {
            PersistMutation::PlayerProgress {
                player_id,
                stats,
                karma,
                level,
                gold,
                zone,
            } => {
                self.players.insert(
                    player_id.clone(),
                    PlayerProgressRecord {
                        player_id,
                        stats,
                        karma,
                        level,
                        gold,
                        zone,
                        last_seq: seq,
                    },
                );
            }
            PersistMutation::EstateSafeUpdate {
                estate_id,
                owner_id,
                stored_gold,
                item_count,
            } => {
                self.estate_safes.insert(
                    estate_id.clone(),
                    EstateSafeRecord {
                        estate_id,
                        owner_id,
                        stored_gold,
                        item_count,
                        last_seq: seq,
                    },
                );
            }
            PersistMutation::CastleOwnershipChange {
                castle_id,
                previous_guild_id,
                new_guild_id,
                tax_rate_percent,
                treasury_gold,
            } => {
                self.castles.insert(
                    castle_id.clone(),
                    CastleOwnershipRecord {
                        castle_id,
                        previous_guild_id,
                        new_guild_id,
                        tax_rate_percent,
                        treasury_gold,
                        last_seq: seq,
                    },
                );
            }
            PersistMutation::TavernEloUpdate {
                player_id,
                elo,
                wins,
                losses,
            } => {
                self.tavern_elos.insert(
                    player_id.clone(),
                    TavernEloRecord {
                        player_id,
                        elo,
                        wins,
                        losses,
                        last_seq: seq,
                    },
                );
            }
        }
    }
}

/// Summary produced by [`recover_from_dir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryReport {
    pub snapshot: WorldSnapshot,
    pub snapshot_loaded: bool,
    pub wal_records_replayed: usize,
    pub wal_records_skipped_below_checkpoint: usize,
    pub truncated_tail_bytes: usize,
    pub last_seq: u64,
    pub valid_wal_bytes: u64,
}

/// Configuration for [`WriteAheadStore`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteAheadConfig {
    /// Bounded MPSC queue depth between simulation ticks and disk worker.
    pub channel_capacity: usize,
    /// When true, calls `sync_data()` after each flushed write batch.
    pub sync_on_flush: bool,
    /// Optional automatic checkpoint interval in appended WAL records.
    pub auto_checkpoint_every: Option<u64>,
}

impl Default for WriteAheadConfig {
    fn default() -> Self {
        Self {
            channel_capacity: DEFAULT_WAL_CHANNEL_CAPACITY,
            sync_on_flush: true,
            auto_checkpoint_every: None,
        }
    }
}

/// Summary returned by [`WriteAheadStore::checkpoint`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckpointReport {
    pub checkpoint_seq: u64,
    pub compacted_records: u64,
}

/// Live atomic metrics for observing async write-behind health without locks.
#[derive(Debug, Default)]
pub struct WalMetrics {
    pub enqueued_records: AtomicU64,
    pub persisted_records: AtomicU64,
    pub queue_full_rejections: AtomicU64,
    pub last_persisted_seq: AtomicU64,
    pub checkpoints_completed: AtomicU64,
}

/// Snapshot of [`WalMetrics`] counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalMetricsSnapshot {
    pub enqueued_records: u64,
    pub persisted_records: u64,
    pub queue_full_rejections: u64,
    pub last_persisted_seq: u64,
    pub checkpoints_completed: u64,
}

impl WalMetrics {
    pub fn snapshot(&self) -> WalMetricsSnapshot {
        WalMetricsSnapshot {
            enqueued_records: self.enqueued_records.load(Ordering::Acquire),
            persisted_records: self.persisted_records.load(Ordering::Acquire),
            queue_full_rejections: self.queue_full_rejections.load(Ordering::Acquire),
            last_persisted_seq: self.last_persisted_seq.load(Ordering::Acquire),
            checkpoints_completed: self.checkpoints_completed.load(Ordering::Acquire),
        }
    }
}

/// Recovers the materialized [`WorldSnapshot`] and diagnostic metadata from `dir`.
///
/// Protocol guarantees:
/// - Reads `snapshot.json` if present (ignoring any leftover `snapshot.json.tmp`
///   from an interrupted checkpoint).
/// - Replays `wal.ndjson` line by line, skipping any record whose `seq <= snapshot.checkpoint_seq`
///   (handles crashes between snapshot rename and WAL truncation).
/// - Cleanly ignores a half-written or corrupt trailing line at EOF (such as power loss
///   mid-write or trailing NUL padding) while reporting `truncated_tail_bytes`.
/// - Rejects mid-file corruption or complete-line checksum mismatches.
pub fn recover_from_dir(dir: impl AsRef<Path>) -> Result<RecoveryReport, WalError> {
    let dir = dir.as_ref();
    let snapshot_path = dir.join(SNAPSHOT_FILE_NAME);
    let wal_path = dir.join(WAL_FILE_NAME);

    let (mut snapshot, snapshot_loaded) = if snapshot_path.exists() {
        let raw = fs::read(&snapshot_path)?;
        let parsed: WorldSnapshot = serde_json::from_slice(&raw).map_err(|err| {
            WalError::CorruptSnapshot {
                path: snapshot_path.clone(),
                reason: err.to_string(),
            }
        })?;
        (parsed, true)
    } else {
        (WorldSnapshot::default(), false)
    };

    let mut last_seq = snapshot.checkpoint_seq;
    let mut wal_records_replayed = 0usize;
    let mut wal_records_skipped_below_checkpoint = 0usize;
    let mut truncated_tail_bytes = 0usize;
    let mut valid_wal_bytes = 0u64;

    if wal_path.exists() {
        let raw = fs::read(&wal_path)?;
        let total_len = raw.len();
        let mut cursor = 0usize;
        let mut line_no = 0usize;

        while cursor < total_len {
            line_no += 1;
            let remaining = &raw[cursor..];
            let newline_rel = remaining.iter().position(|&b| b == b'\n');

            match newline_rel {
                None => {
                    // Trailing fragment without '\n' — power loss mid-line write.
                    truncated_tail_bytes = total_len - cursor;
                    break;
                }
                Some(rel_end) => {
                    let line_end = cursor + rel_end + 1;
                    let is_last_segment = line_end == total_len;
                    let mut slice = &raw[cursor..cursor + rel_end];
                    if slice.last() == Some(&b'\r') {
                        slice = &slice[..slice.len() - 1];
                    }

                    // Ignore blank/whitespace-only trailing or separator lines.
                    if slice.iter().all(|b| b.is_ascii_whitespace()) {
                        if is_last_segment && slice.is_empty() {
                            valid_wal_bytes = line_end as u64;
                        } else if !is_last_segment {
                            valid_wal_bytes = line_end as u64;
                        } else {
                            truncated_tail_bytes = total_len - cursor;
                            break;
                        }
                        cursor = line_end;
                        continue;
                    }

                    let parsed: Result<WalRecord, serde_json::Error> =
                        serde_json::from_slice(slice);

                    let record = match parsed {
                        Ok(rec) => rec,
                        Err(err) => {
                            // If this is the final segment (or followed only by NUL/partial EOF garbage),
                            // treat an unparseable line as a half-written crash tail.
                            let rest_is_unterminated = raw[line_end..].iter().all(|&b| b == 0)
                                || !raw[line_end..].contains(&b'\n');
                            if is_last_segment || rest_is_unterminated {
                                truncated_tail_bytes = total_len - cursor;
                                break;
                            }
                            return Err(WalError::CorruptRecord {
                                line: line_no,
                                reason: err.to_string(),
                            });
                        }
                    };

                    record.verify()?;

                    if record.seq <= snapshot.checkpoint_seq {
                        wal_records_skipped_below_checkpoint += 1;
                    } else {
                        if record.seq <= last_seq {
                            return Err(WalError::NonMonotonicSequence {
                                prev: last_seq,
                                found: record.seq,
                            });
                        }
                        last_seq = record.seq;
                        snapshot.apply_mutation(record.seq, record.mutation);
                        wal_records_replayed += 1;
                    }

                    valid_wal_bytes = line_end as u64;
                    cursor = line_end;
                }
            }
        }
    }

    Ok(RecoveryReport {
        snapshot,
        snapshot_loaded,
        wal_records_replayed,
        wal_records_skipped_below_checkpoint,
        truncated_tail_bytes,
        last_seq,
        valid_wal_bytes,
    })
}

enum WorkerCommand {
    Append(PersistMutation),
    Flush(oneshot::Sender<Result<u64, WalError>>),
    Checkpoint(oneshot::Sender<Result<CheckpointReport, WalError>>),
    Snapshot(oneshot::Sender<WorldSnapshot>),
    Shutdown(oneshot::Sender<Result<u64, WalError>>),
}

/// Async write-behind persistence handle safe to call from 20 Hz simulation ticks.
#[derive(Clone)]
pub struct WriteAheadStore {
    dir: PathBuf,
    channel_capacity: usize,
    tx: mpsc::Sender<WorkerCommand>,
    metrics: Arc<WalMetrics>,
    worker_done_rx: watch::Receiver<bool>,
}

impl WriteAheadStore {
    /// Opens (or initializes) a crash-safe WAL + snapshot store in `dir` with default config.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, WalError> {
        Self::open_with_config(dir, WriteAheadConfig::default())
    }

    /// Opens (or initializes) a crash-safe WAL + snapshot store in `dir` with custom config.
    pub fn open_with_config(
        dir: impl AsRef<Path>,
        config: WriteAheadConfig,
    ) -> Result<Self, WalError> {
        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;

        let tmp_snapshot = dir.join(SNAPSHOT_TMP_FILE_NAME);
        if tmp_snapshot.exists() {
            let _ = fs::remove_file(&tmp_snapshot);
        }

        let recovery = recover_from_dir(&dir)?;
        let wal_path = dir.join(WAL_FILE_NAME);

        // Repair any crash-truncated trailing fragment before opening for append.
        if wal_path.exists() && recovery.truncated_tail_bytes > 0 {
            let file = OpenOptions::new().write(true).open(&wal_path)?;
            file.set_len(recovery.valid_wal_bytes)?;
            file.sync_all()?;
        }

        let wal_file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&wal_path)?;

        let channel_capacity = config.channel_capacity.max(1);
        let (tx, rx) = mpsc::channel(channel_capacity);
        let (done_tx, done_rx) = watch::channel(false);

        let metrics = Arc::new(WalMetrics::default());
        metrics
            .last_persisted_seq
            .store(recovery.last_seq, Ordering::Release);

        let worker_state = WalWorker {
            dir: dir.clone(),
            wal_path,
            snapshot_path: dir.join(SNAPSHOT_FILE_NAME),
            tmp_snapshot_path: tmp_snapshot,
            wal_writer: Some(BufWriter::new(wal_file)),
            snapshot: recovery.snapshot,
            next_seq: recovery.last_seq + 1,
            records_since_checkpoint: recovery.wal_records_replayed as u64,
            config,
            metrics: Arc::clone(&metrics),
        };

        tokio::task::spawn_blocking(move || {
            worker_state.run(rx);
            let _ = done_tx.send(true);
        });

        Ok(Self {
            dir,
            channel_capacity,
            tx,
            metrics,
            worker_done_rx: done_rx,
        })
    }

    /// Returns the directory managed by this store.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Enqueues a mutation without blocking on disk I/O or awaiting channel capacity.
    ///
    /// Intended for the 20 Hz simulation tick loop: returns immediately in O(1) memory-only time.
    pub fn try_record(&self, mutation: PersistMutation) -> Result<(), WalError> {
        match self.tx.try_send(WorkerCommand::Append(mutation)) {
            Ok(()) => {
                self.metrics.enqueued_records.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
            Err(mpsc::error::TrySendError::Full(_)) => {
                self.metrics
                    .queue_full_rejections
                    .fetch_add(1, Ordering::Relaxed);
                Err(WalError::QueueFull {
                    capacity: self.channel_capacity,
                })
            }
            Err(mpsc::error::TrySendError::Closed(_)) => Err(WalError::WorkerClosed),
        }
    }

    /// Enqueues a mutation asynchronously, applying bounded backpressure if the queue is full.
    pub async fn record(&self, mutation: PersistMutation) -> Result<(), WalError> {
        self.tx
            .send(WorkerCommand::Append(mutation))
            .await
            .map_err(|_| WalError::WorkerClosed)?;
        self.metrics.enqueued_records.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Flushes all previously queued mutations to `wal.ndjson` and returns the latest persisted `seq`.
    pub async fn flush(&self) -> Result<u64, WalError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(WorkerCommand::Flush(reply_tx))
            .await
            .map_err(|_| WalError::WorkerClosed)?;
        reply_rx.await.map_err(|_| WalError::WorkerClosed)?
    }

    /// Atomically checkpoints all queued + applied mutations into `snapshot.json` and truncates `wal.ndjson`.
    pub async fn checkpoint(&self) -> Result<CheckpointReport, WalError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(WorkerCommand::Checkpoint(reply_tx))
            .await
            .map_err(|_| WalError::WorkerClosed)?;
        reply_rx.await.map_err(|_| WalError::WorkerClosed)?
    }

    /// Reads the current materialized [`WorldSnapshot`] directly from the background worker.
    pub async fn current_snapshot(&self) -> Result<WorldSnapshot, WalError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(WorkerCommand::Snapshot(reply_tx))
            .await
            .map_err(|_| WalError::WorkerClosed)?;
        reply_rx.await.map_err(|_| WalError::WorkerClosed)
    }

    /// Returns a lock-free snapshot of WAL throughput and persistence metrics.
    pub fn metrics(&self) -> WalMetricsSnapshot {
        self.metrics.snapshot()
    }

    /// Flushes remaining records, stops the background worker, and waits for clean exit.
    pub async fn shutdown(&self) -> Result<u64, WalError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        if self.tx.send(WorkerCommand::Shutdown(reply_tx)).await.is_ok() {
            let seq = reply_rx.await.map_err(|_| WalError::WorkerClosed)??;
            let mut done = self.worker_done_rx.clone();
            let _ = done.wait_for(|&is_done| is_done).await;
            return Ok(seq);
        }
        Ok(self.metrics.last_persisted_seq.load(Ordering::Acquire))
    }
}

struct WalWorker {
    dir: PathBuf,
    wal_path: PathBuf,
    snapshot_path: PathBuf,
    tmp_snapshot_path: PathBuf,
    wal_writer: Option<BufWriter<File>>,
    snapshot: WorldSnapshot,
    next_seq: u64,
    records_since_checkpoint: u64,
    config: WriteAheadConfig,
    metrics: Arc<WalMetrics>,
}

impl WalWorker {
    fn run(mut self, mut rx: mpsc::Receiver<WorkerCommand>) {
        while let Some(first_cmd) = rx.blocking_recv() {
            let mut pending_mutations = Vec::new();
            let mut flushes = Vec::new();
            let mut checkpoints = Vec::new();
            let mut snapshot_queries = Vec::new();
            let mut shutdowns = Vec::new();

            self.classify_cmd(
                first_cmd,
                &mut pending_mutations,
                &mut flushes,
                &mut checkpoints,
                &mut snapshot_queries,
                &mut shutdowns,
            );

            // Coalesce burst mutations from a 20 Hz tick into one buffered write + sync.
            while pending_mutations.len() < MAX_BATCH_SIZE
                && checkpoints.is_empty()
                && shutdowns.is_empty()
            {
                match rx.try_recv() {
                    Ok(cmd) => self.classify_cmd(
                        cmd,
                        &mut pending_mutations,
                        &mut flushes,
                        &mut checkpoints,
                        &mut snapshot_queries,
                        &mut shutdowns,
                    ),
                    Err(_) => break,
                }
            }

            let write_res = if !pending_mutations.is_empty() {
                self.write_batch(&pending_mutations)
            } else {
                Ok(())
            };

            let last_seq = self.next_seq.saturating_sub(1);

            for reply in flushes {
                let res = match &write_res {
                    Ok(()) => Ok(last_seq),
                    Err(err) => Err(WalError::Io(std::io::Error::other(err.to_string()))),
                };
                let _ = reply.send(res);
            }

            for reply in snapshot_queries {
                let _ = reply.send(self.snapshot.clone());
            }

            let should_auto_checkpoint = checkpoints.is_empty()
                && shutdowns.is_empty()
                && write_res.is_ok()
                && self
                    .config
                    .auto_checkpoint_every
                    .is_some_and(|every| every > 0 && self.records_since_checkpoint >= every);

            if should_auto_checkpoint {
                let _ = self.perform_checkpoint();
            }

            for reply in checkpoints {
                let res = match &write_res {
                    Ok(()) => self.perform_checkpoint(),
                    Err(err) => Err(WalError::Io(std::io::Error::other(err.to_string()))),
                };
                let _ = reply.send(res);
            }

            if !shutdowns.is_empty() {
                let final_seq = self.next_seq.saturating_sub(1);
                let _ = self.flush_wal_writer();
                for reply in shutdowns {
                    let res = match &write_res {
                        Ok(()) => Ok(final_seq),
                        Err(err) => Err(WalError::Io(std::io::Error::other(err.to_string()))),
                    };
                    let _ = reply.send(res);
                }
                return;
            }
        }

        let _ = self.flush_wal_writer();
    }

    fn classify_cmd(
        &self,
        cmd: WorkerCommand,
        mutations: &mut Vec<PersistMutation>,
        flushes: &mut Vec<oneshot::Sender<Result<u64, WalError>>>,
        checkpoints: &mut Vec<oneshot::Sender<Result<CheckpointReport, WalError>>>,
        snapshot_queries: &mut Vec<oneshot::Sender<WorldSnapshot>>,
        shutdowns: &mut Vec<oneshot::Sender<Result<u64, WalError>>>,
    ) {
        match cmd {
            WorkerCommand::Append(m) => mutations.push(m),
            WorkerCommand::Flush(tx) => flushes.push(tx),
            WorkerCommand::Checkpoint(tx) => checkpoints.push(tx),
            WorkerCommand::Snapshot(tx) => snapshot_queries.push(tx),
            WorkerCommand::Shutdown(tx) => shutdowns.push(tx),
        }
    }

    fn write_batch(&mut self, batch: &[PersistMutation]) -> Result<(), WalError> {
        let writer = self.wal_writer.as_mut().ok_or_else(|| {
            WalError::Io(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "WAL writer handle missing",
            ))
        })?;

        for mutation in batch {
            let seq = self.next_seq;
            let record = WalRecord::new(seq, mutation.clone())?;
            serde_json::to_writer(&mut *writer, &record)?;
            writer.write_all(b"\n")?;

            self.snapshot.apply_mutation(seq, mutation.clone());
            self.next_seq += 1;
            self.records_since_checkpoint += 1;
        }

        self.flush_wal_writer()?;

        let committed_seq = self.next_seq.saturating_sub(1);
        self.metrics
            .persisted_records
            .fetch_add(batch.len() as u64, Ordering::Relaxed);
        self.metrics
            .last_persisted_seq
            .store(committed_seq, Ordering::Release);

        Ok(())
    }

    fn flush_wal_writer(&mut self) -> Result<(), WalError> {
        if let Some(writer) = self.wal_writer.as_mut() {
            writer.flush()?;
            if self.config.sync_on_flush {
                writer.get_ref().sync_data()?;
            }
        }
        Ok(())
    }

    fn perform_checkpoint(&mut self) -> Result<CheckpointReport, WalError> {
        self.flush_wal_writer()?;

        let checkpoint_seq = self.next_seq.saturating_sub(1);
        let compacted_records = self.records_since_checkpoint;
        self.snapshot.checkpoint_seq = checkpoint_seq;

        // Stage 1: write and fsync temp snapshot file.
        {
            let tmp_file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&self.tmp_snapshot_path)?;
            let mut tmp_writer = BufWriter::new(tmp_file);
            serde_json::to_writer_pretty(&mut tmp_writer, &self.snapshot)?;
            tmp_writer.write_all(b"\n")?;
            tmp_writer.flush()?;
            tmp_writer.get_ref().sync_all()?;
        }

        // Stage 2: atomically replace snapshot.json.
        fs::rename(&self.tmp_snapshot_path, &self.snapshot_path)?;
        sync_parent_dir(&self.dir);

        // Stage 3: close WAL writer, truncate wal.ndjson, and reopen for append.
        drop(self.wal_writer.take());
        {
            let truncated = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&self.wal_path)?;
            truncated.sync_all()?;
        }
        let reopened = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.wal_path)?;
        self.wal_writer = Some(BufWriter::new(reopened));

        self.records_since_checkpoint = 0;
        self.metrics
            .checkpoints_completed
            .fetch_add(1, Ordering::Relaxed);

        Ok(CheckpointReport {
            checkpoint_seq,
            compacted_records,
        })
    }
}

#[cfg(unix)]
fn sync_parent_dir(dir: &Path) {
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_parent_dir(_dir: &Path) {}
