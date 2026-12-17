//! Crash-safe Two-Class Write-Ahead Log (WAL), Account-Scoped Idempotency Ledger &
//! Consistent-Cut Snapshot store.
//!
//! Guarantees zero disk I/O blocking on the 20 Hz simulation tick while enforcing strict
//! fsync-backed durability for custody, economic, and cross-zone handoff mutations:
//! - **Class A ([`PersistClass::Checkpointed`])**: fast non-blocking write-behind via
//!   [`WriteAheadStore::try_record`] for high-frequency state (position, HP, cooldowns).
//! - **Class B ([`PersistClass::DurablyCommitted`])**: durable fsync-acknowledged commits
//!   via [`WriteAheadStore::commit_durable`] and [`WriteAheadStore::commit_idempotent`] for
//!   gold, item custody, auctions, castle ownership/tax beneficiaries, Tavern ELO, and
//!   cross-zone handoff journal transitions. Never blocks the 20 Hz tick thread because
//!   disk writes execute exclusively on a dedicated `spawn_blocking` worker.
//! - **Account-Scoped Idempotency Ledger**: tracks `(account_id, op_id)` + payload hash so
//!   retries with identical payloads return the cached original ack (even across crashes/restarts)
//!   while mismatched payloads for an existing `(account_id, op_id)` return
//!   [`WalError::IdempotencyConflict`].
//! - **Consistent-Cut Snapshots ([`ConsistentCutSnapshot`])**: record the exact `wal_seq`
//!   captured in `snapshot.json`, so recovery replays strictly WAL entries with `seq > wal_seq`.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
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
/// Maximum number of Class A mutations drained in a single background write batch.
const MAX_BATCH_SIZE: usize = 256;

/// Two-class durability classification for Veldris persistence writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PersistClass {
    /// Class A: high-frequency simulation state (position, HP, cooldowns) — fast write-behind.
    Checkpointed,
    /// Class B: custody, gold, auctions, castle sovereignty, Tavern ELO, and handoff journal —
    /// returns durability ack ONLY after WAL flush + `sync_data()`.
    DurablyCommitted,
}

/// Errors raised during WAL initialization, appending, idempotency validation, checkpointing, or recovery.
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
    #[error(
        "idempotency conflict for account '{account_id}' op '{op_id}': existing payload hash {expected_hash:#018x}, attempted {actual_hash:#018x}"
    )]
    IdempotencyConflict {
        account_id: String,
        op_id: String,
        expected_hash: u64,
        actual_hash: u64,
    },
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

/// Bit-exact `Eq`-safe frozen character state captured at the start of a cross-zone handoff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenPlayerSnapshot {
    pub player_id: String,
    pub zone_id: ZoneId,
    pub epoch: u64,
    pub position_bits: [u32; 3],
    pub yaw_bits: u32,
    pub level: u32,
    pub gold: u64,
    pub karma: u32,
    pub stats: PlayerStatsSnapshot,
}

impl FrozenPlayerSnapshot {
    /// Constructs a frozen snapshot from floating-point spatial coordinates and character state.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        player_id: impl Into<String>,
        zone_id: ZoneId,
        epoch: u64,
        position: [f32; 3],
        yaw: f32,
        level: u32,
        gold: u64,
        karma: u32,
        stats: PlayerStatsSnapshot,
    ) -> Self {
        Self {
            player_id: player_id.into(),
            zone_id,
            epoch,
            position_bits: [
                position[0].to_bits(),
                position[1].to_bits(),
                position[2].to_bits(),
            ],
            yaw_bits: yaw.to_bits(),
            level,
            gold,
            karma,
            stats,
        }
    }

    /// Returns the exact `[f32; 3]` world position captured when frozen.
    pub fn position(&self) -> [f32; 3] {
        [
            f32::from_bits(self.position_bits[0]),
            f32::from_bits(self.position_bits[1]),
            f32::from_bits(self.position_bits[2]),
        ]
    }

    /// Returns the exact `f32` yaw captured when frozen.
    pub fn yaw(&self) -> f32 {
        f32::from_bits(self.yaw_bits)
    }
}

/// True internal tier of an Estate Guard (concealed from scouts until combat begins).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuardTier {
    Militia,
    Veteran,
    ArcaneSentinel,
    ShadowBaneElite,
}

/// Typed durable state mutations emitted by simulation, zone handoff, and domain actors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data")]
pub enum PersistMutation {
    /// Class A / baseline character progression, karma, wealth, and current zone assignment.
    PlayerProgress {
        player_id: String,
        stats: PlayerStatsSnapshot,
        karma: u32,
        level: u32,
        gold: u64,
        zone: ZoneId,
    },
    /// Class B durable player estate / guild hall / castle vault safe balance & inventory count.
    EstateSafeUpdate {
        estate_id: String,
        owner_id: String,
        stored_gold: u64,
        item_count: u32,
    },
    /// Class B durable castle siege / sovereignty transition and regional tax state.
    CastleOwnershipChange {
        castle_id: String,
        previous_guild_id: Option<String>,
        new_guild_id: Option<String>,
        tax_rate_percent: u8,
        treasury_gold: u64,
    },
    /// Class B durable Chronicles of Veldris tavern card / mini-game Elo rating update.
    TavernEloUpdate {
        player_id: String,
        elo: u32,
        wins: u32,
        losses: u32,
    },
    /// Class B durable freeze-then-intent record for a cross-zone handoff.
    TransferIntent {
        transfer_id: String,
        player_id: String,
        from_zone: ZoneId,
        to_zone: ZoneId,
        epoch: u64,
        frozen_state: FrozenPlayerSnapshot,
    },
    /// Class B durable commit record advancing ownership strictly to `(new_zone, new_epoch)`.
    TransferCommitted {
        transfer_id: String,
        player_id: String,
        from_zone: ZoneId,
        new_zone: ZoneId,
        new_epoch: u64,
    },
    /// Class B explicit mutually-exclusive abort restoring origin zone `restored_zone` at `epoch`.
    TransferAborted {
        transfer_id: String,
        player_id: String,
        restored_zone: ZoneId,
        epoch: u64,
        reason: String,
    },
    /// Class B single-record atomic auction listing: escrows item custody and opens listing.
    AtomicAuctionListed {
        listing_id: String,
        seller_id: String,
        item_id: String,
        item_name: String,
        price_gold: u64,
        castle_id: String,
    },
    /// Class B single-record atomic auction settlement: buyer debit + seller credit +
    /// patron-paid castle tax credit + item custody transfer + listing closure.
    AtomicAuctionSettled {
        listing_id: String,
        buyer_id: String,
        seller_id: String,
        item_id: String,
        gross_price_gold: u64,
        castle_id: String,
        beneficiary_guild_id: Option<String>,
        castle_tax_gold: u64,
        seller_net_gold: u64,
    },
    /// Class B castle tax beneficiary update ordered in `EconomyActor`'s single commit stream.
    CastleBeneficiaryUpdated {
        castle_id: String,
        beneficiary_guild_id: Option<String>,
        tax_rate_percent: u8,
        epoch: u64,
    },
    /// Class B authoritative account gold balance update emitted by `EconomyActor`.
    AccountGoldSet {
        account_id: String,
        balance_gold: u64,
    },
    /// Class B authoritative unequipped item custody registration emitted by `EconomyActor`.
    ItemCustodyAssigned {
        item_id: String,
        item_name: String,
        owner_id: String,
    },
    /// Class B durable guild registration emitted by `CastleGuildActor`.
    GuildRegistered {
        guild_id: String,
        name: String,
    },
    /// Class B durable alliance creation emitted by `CastleGuildActor`.
    AllianceCreated {
        alliance_id: String,
        name: String,
        member_guild_ids: Vec<String>,
    },
    /// Class B durable castle registration emitted by `CastleGuildActor`.
    CastleRegistered {
        castle_id: String,
        owner_guild_id: Option<String>,
        tax_rate_percent: u8,
        epoch: u64,
    },
    /// Class B single-record atomic Tavern match ELO + peak + skins + games_played + gold reward.
    TavernMatchRecorded {
        winner_id: String,
        winner_elo: u32,
        winner_peak_elo: u32,
        winner_wins: u32,
        winner_losses: u32,
        winner_games_played: u32,
        winner_unlocked_skins: BTreeSet<String>,
        loser_id: String,
        loser_elo: u32,
        loser_peak_elo: u32,
        loser_wins: u32,
        loser_losses: u32,
        loser_games_played: u32,
        loser_unlocked_skins: BTreeSet<String>,
        #[serde(default)]
        winner_gold_reward: u64,
    },
    /// Class B durable Olympiad contender registration emitted by `CompetitiveActor`.
    OlympiadContenderRegistered {
        player_id: String,
        class_id: String,
        level: u32,
        points: u32,
    },
    /// Class B durable atomic Olympiad 1v1 bout settlement emitted by `CompetitiveActor`.
    OlympiadBoutRecorded {
        winner_id: String,
        winner_points: u32,
        winner_wins: u32,
        winner_hero_eligible: bool,
        loser_id: String,
        loser_points: u32,
        loser_losses: u32,
        points_transferred: u32,
    },
    /// Class B durable Olympiad Hero / cycle winner record emitted by `CompetitiveActor`.
    OlympiadWinnerRecorded {
        cycle_id: u64,
        class_id: String,
        player_id: String,
        points: u32,
        wins: u32,
    },
    /// Class B durable Town Banker balance & slot inventory state emitted by `HousingEstatesActor`.
    TownBankerUpdated {
        player_id: String,
        gold: u64,
        items: Vec<String>,
    },
    /// Class B durable estate guard roster & per-viewer combat reveal update.
    EstateGuardUpdated {
        estate_id: String,
        guard_id: String,
        true_tier: GuardTier,
        #[serde(default)]
        combat_revealed_viewers: BTreeSet<u64>,
    },
    /// Class B durable estate owner/co-owner viewer access list update.
    EstateViewerAccessUpdated {
        estate_id: String,
        owner_viewer_id: Option<u64>,
        #[serde(default)]
        co_owner_viewer_ids: BTreeSet<u64>,
    },
}

impl PersistMutation {
    /// Returns the default [`PersistClass`] for this mutation variant.
    pub fn persist_class(&self) -> PersistClass {
        match self {
            PersistMutation::PlayerProgress { .. } => PersistClass::Checkpointed,
            PersistMutation::EstateSafeUpdate { .. }
            | PersistMutation::CastleOwnershipChange { .. }
            | PersistMutation::TavernEloUpdate { .. }
            | PersistMutation::TransferIntent { .. }
            | PersistMutation::TransferCommitted { .. }
            | PersistMutation::TransferAborted { .. }
            | PersistMutation::AtomicAuctionListed { .. }
            | PersistMutation::AtomicAuctionSettled { .. }
            | PersistMutation::CastleBeneficiaryUpdated { .. }
            | PersistMutation::AccountGoldSet { .. }
            | PersistMutation::ItemCustodyAssigned { .. }
            | PersistMutation::GuildRegistered { .. }
            | PersistMutation::AllianceCreated { .. }
            | PersistMutation::CastleRegistered { .. }
            | PersistMutation::TavernMatchRecorded { .. }
            | PersistMutation::OlympiadContenderRegistered { .. }
            | PersistMutation::OlympiadBoutRecorded { .. }
            | PersistMutation::OlympiadWinnerRecorded { .. }
            | PersistMutation::TownBankerUpdated { .. }
            | PersistMutation::EstateGuardUpdated { .. }
            | PersistMutation::EstateViewerAccessUpdated { .. } => PersistClass::DurablyCommitted,
        }
    }
}

/// Optional account-scoped idempotency metadata stamped onto a durable [`WalRecord`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdempotencyStamp {
    pub account_id: String,
    pub op_id: String,
    pub payload_hash: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_payload: Option<String>,
}

/// Persisted entry in the account-scoped idempotency ledger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdempotencyEntry {
    pub account_id: String,
    pub op_id: String,
    pub payload_hash: u64,
    pub wal_seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_payload: Option<String>,
}

/// Outcome of checking an account-scoped `(account_id, op_id, payload_hash)` against [`IdempotencyLedger`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdempotencyLookup {
    /// Operation has not been committed yet; caller may proceed.
    Fresh,
    /// Same `(account_id, op_id)` and same `payload_hash` was already committed; return cached entry.
    Replay(IdempotencyEntry),
}

/// Account-scoped idempotency ledger mapping `(account_id, op_id)` -> [`IdempotencyEntry`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdempotencyLedger {
    /// Nested map `account_id -> (op_id -> IdempotencyEntry)` for clean JSON serialization.
    #[serde(default)]
    pub accounts: BTreeMap<String, BTreeMap<String, IdempotencyEntry>>,
}

impl IdempotencyLedger {
    /// Checks `(account_id, op_id)` against `payload_hash`.
    ///
    /// - Absent -> [`IdempotencyLookup::Fresh`].
    /// - Same `(account_id, op_id)` and identical `payload_hash` -> [`IdempotencyLookup::Replay`].
    /// - Same `(account_id, op_id)` and different `payload_hash` -> [`WalError::IdempotencyConflict`].
    pub fn check(
        &self,
        account_id: &str,
        op_id: &str,
        payload_hash: u64,
    ) -> Result<IdempotencyLookup, WalError> {
        if let Some(entry) = self
            .accounts
            .get(account_id)
            .and_then(|ops| ops.get(op_id))
        {
            if entry.payload_hash == payload_hash {
                return Ok(IdempotencyLookup::Replay(entry.clone()));
            }
            return Err(WalError::IdempotencyConflict {
                account_id: account_id.to_string(),
                op_id: op_id.to_string(),
                expected_hash: entry.payload_hash,
                actual_hash: payload_hash,
            });
        }
        Ok(IdempotencyLookup::Fresh)
    }

    /// Inserts or updates a committed entry in the ledger.
    pub fn record(&mut self, entry: IdempotencyEntry) {
        self.accounts
            .entry(entry.account_id.clone())
            .or_default()
            .insert(entry.op_id.clone(), entry);
    }

    /// Returns total recorded idempotency entries across all accounts.
    pub fn len(&self) -> usize {
        self.accounts.values().map(BTreeMap::len).sum()
    }

    /// Returns true if no idempotent operations have been recorded.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Durability acknowledgement returned ONLY after Class B WAL flush + `sync_data()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DurableCommitAck {
    pub seq: u64,
    pub class: PersistClass,
    pub deduplicated: bool,
    pub result_payload: Option<String>,
}

/// Single checksummed NDJSON WAL record persisted on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalRecord {
    pub seq: u64,
    pub crc32_fnv: u32,
    pub mutation: PersistMutation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persist_class: Option<PersistClass>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotency: Option<IdempotencyStamp>,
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
            persist_class: None,
            idempotency: None,
        })
    }

    /// Constructs a new [`WalRecord`] with explicit [`PersistClass`] and optional [`IdempotencyStamp`].
    pub fn new_classified(
        seq: u64,
        mutation: PersistMutation,
        persist_class: PersistClass,
        idempotency: Option<IdempotencyStamp>,
    ) -> Result<Self, WalError> {
        let crc32_fnv = Self::compute_record_checksum(seq, &mutation, idempotency.as_ref())?;
        Ok(Self {
            seq,
            crc32_fnv,
            mutation,
            persist_class: Some(persist_class),
            idempotency,
        })
    }

    fn compute_record_checksum(
        seq: u64,
        mutation: &PersistMutation,
        idempotency: Option<&IdempotencyStamp>,
    ) -> Result<u32, WalError> {
        let mut payload = serde_json::to_vec(mutation)?;
        if let Some(stamp) = idempotency {
            payload.push(0x1f);
            let stamp_bytes = serde_json::to_vec(stamp)?;
            payload.extend_from_slice(&stamp_bytes);
        }
        Ok(compute_crc32_fnv(seq, &payload))
    }

    /// Recomputes and verifies the checksum against the canonical JSON of `self.mutation`
    /// (and `self.idempotency` when present).
    pub fn verify(&self) -> Result<(), WalError> {
        let actual =
            Self::compute_record_checksum(self.seq, &self.mutation, self.idempotency.as_ref())?;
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

/// Computes a deterministic 64-bit FNV-1a payload hash for account-scoped idempotency checks.
pub fn compute_payload_hash_fnv64(payload: &[u8]) -> u64 {
    const FNV64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV64_PRIME: u64 = 0x0000_0100_0000_01b3;

    let mut hash = FNV64_OFFSET_BASIS;
    for &byte in payload {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV64_PRIME);
    }
    hash
}

/// Computes the deterministic 64-bit payload hash for any serializable command or mutation.
pub fn hash_serializable_payload<T: Serialize>(value: &T) -> Result<u64, WalError> {
    let bytes = serde_json::to_vec(value)?;
    Ok(compute_payload_hash_fnv64(&bytes))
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
    #[serde(default)]
    pub epoch: u64,
    pub last_seq: u64,
}

/// Materialized tavern card Elo rating inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TavernEloRecord {
    pub player_id: String,
    pub elo: u32,
    pub wins: u32,
    pub losses: u32,
    #[serde(default)]
    pub peak_elo: u32,
    #[serde(default)]
    pub games_played: u32,
    #[serde(default)]
    pub unlocked_skins: BTreeSet<String>,
    pub last_seq: u64,
}

/// Materialized guild sovereignty record inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildSnapshotRecord {
    pub guild_id: String,
    pub name: String,
    pub alliance_id: Option<String>,
    pub held_castle_id: Option<String>,
    pub last_seq: u64,
}

/// Materialized alliance record inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllianceSnapshotRecord {
    pub alliance_id: String,
    pub name: String,
    pub members: BTreeSet<String>,
    pub last_seq: u64,
}

/// Materialized Town Banker vault state inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TownBankerSnapshotRecord {
    pub player_id: String,
    pub gold: u64,
    pub items: Vec<String>,
    pub last_seq: u64,
}

/// Materialized hidden-tier estate guard state inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EstateGuardSnapshotRecord {
    pub guard_id: String,
    pub true_tier: GuardTier,
    #[serde(default)]
    pub combat_revealed_viewers: BTreeSet<u64>,
    pub last_seq: u64,
}

/// Materialized Olympiad contender state inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OlympiadContenderSnapshotRecord {
    pub player_id: String,
    pub class_id: String,
    pub level: u32,
    pub points: u32,
    pub wins: u32,
    pub losses: u32,
    pub hero_eligible: bool,
    pub last_seq: u64,
}

/// Materialized Olympiad Hero / cycle winner record inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OlympiadWinnerSnapshotRecord {
    pub cycle_id: u64,
    pub class_id: String,
    pub player_id: String,
    pub points: u32,
    pub wins: u32,
    pub last_seq: u64,
}

/// Resolution state of a cross-zone handoff journal entry in [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferJournalStatus {
    /// Frozen in origin zone; awaiting either commit or explicit abort.
    Intent,
    /// Durably committed to `(new_zone, new_epoch)`.
    Committed { new_zone: ZoneId, new_epoch: u64 },
    /// Explicitly aborted and restored to `(restored_zone, epoch)`.
    Aborted {
        restored_zone: ZoneId,
        epoch: u64,
        reason: String,
    },
}

/// Materialized cross-zone transfer journal record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferJournalRecord {
    pub transfer_id: String,
    pub player_id: String,
    pub from_zone: ZoneId,
    pub to_zone: ZoneId,
    pub epoch: u64,
    pub frozen_state: FrozenPlayerSnapshot,
    pub status: TransferJournalStatus,
    pub last_seq: u64,
}

/// Exclusive authoritative owner of an unequipped auctionable item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemCustodyOwner {
    /// Held directly by a player account.
    Player(String),
    /// Locked inside auction escrow for `listing_id` on behalf of `seller_id`.
    AuctionEscrow {
        listing_id: String,
        seller_id: String,
    },
}

/// Materialized unequipped item custody record inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemCustodyRecord {
    pub item_id: String,
    pub item_name: String,
    pub owner: ItemCustodyOwner,
    pub last_seq: u64,
}

/// Materialized auction listing record inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuctionListingRecord {
    pub listing_id: String,
    pub seller_id: String,
    pub item_id: String,
    pub item_name: String,
    pub price_gold: u64,
    pub castle_id: String,
    pub active: bool,
    pub buyer_id: Option<String>,
    pub castle_tax_gold: u64,
    pub last_seq: u64,
}

/// Materialized castle tax beneficiary & accumulated auction treasury inside [`WorldSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastleBeneficiaryRecord {
    pub castle_id: String,
    pub beneficiary_guild_id: Option<String>,
    pub tax_rate_percent: u8,
    pub epoch: u64,
    pub treasury_gold: u64,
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
    #[serde(default)]
    pub transfers: BTreeMap<String, TransferJournalRecord>,
    #[serde(default)]
    pub player_epochs: BTreeMap<String, (ZoneId, u64)>,
    #[serde(default)]
    pub account_gold: BTreeMap<String, u64>,
    #[serde(default)]
    pub item_custody: BTreeMap<String, ItemCustodyRecord>,
    #[serde(default)]
    pub auction_listings: BTreeMap<String, AuctionListingRecord>,
    #[serde(default)]
    pub castle_beneficiaries: BTreeMap<String, CastleBeneficiaryRecord>,
    #[serde(default)]
    pub idempotency_ledger: IdempotencyLedger,
    #[serde(default)]
    pub guilds: BTreeMap<String, GuildSnapshotRecord>,
    #[serde(default)]
    pub alliances: BTreeMap<String, AllianceSnapshotRecord>,
    #[serde(default)]
    pub town_bankers: BTreeMap<String, TownBankerSnapshotRecord>,
    #[serde(default)]
    pub estate_guards: BTreeMap<String, BTreeMap<String, EstateGuardSnapshotRecord>>,
    #[serde(default)]
    pub estate_owner_viewers: BTreeMap<String, u64>,
    #[serde(default)]
    pub estate_co_owners: BTreeMap<String, BTreeSet<u64>>,
    #[serde(default)]
    pub olympiad_contenders: BTreeMap<String, OlympiadContenderSnapshotRecord>,
    #[serde(default)]
    pub olympiad_winners: BTreeMap<String, OlympiadWinnerSnapshotRecord>,
}

impl WorldSnapshot {
    /// Applies a full [`WalRecord`] (both its mutation and optional idempotency stamp).
    pub fn apply_record(&mut self, record: WalRecord) {
        if let Some(stamp) = record.idempotency {
            self.idempotency_ledger.record(IdempotencyEntry {
                account_id: stamp.account_id,
                op_id: stamp.op_id,
                payload_hash: stamp.payload_hash,
                wal_seq: record.seq,
                result_payload: stamp.result_payload,
            });
        }
        self.apply_mutation(record.seq, record.mutation);
    }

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
                // CRITICAL-R2: EconomyActor custody mutations are the single authoritative writer
                // for `account_gold`. Class A PlayerProgress checkpoints (e.g. movement ticks
                // emitting `gold: 0`) MUST NEVER overwrite existing authoritative balances.
                if gold > 0 && !self.account_gold.contains_key(&player_id) {
                    self.account_gold.insert(player_id.clone(), gold);
                }
                self.player_epochs
                    .entry(player_id.clone())
                    .and_modify(|(z, _)| *z = zone)
                    .or_insert((zone, 0));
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
                let next_epoch = self
                    .castles
                    .get(&castle_id)
                    .map_or(1, |c| c.epoch.saturating_add(1).max(1));
                if let Some(prev_gid) = &previous_guild_id {
                    if let Some(prev_guild) = self.guilds.get_mut(prev_gid) {
                        if prev_guild.held_castle_id.as_deref() == Some(castle_id.as_str()) {
                            prev_guild.held_castle_id = None;
                            prev_guild.last_seq = seq;
                        }
                    }
                }
                if let Some(new_gid) = &new_guild_id {
                    if let Some(new_guild) = self.guilds.get_mut(new_gid) {
                        new_guild.held_castle_id = Some(castle_id.clone());
                        new_guild.last_seq = seq;
                    }
                }
                self.castles.insert(
                    castle_id.clone(),
                    CastleOwnershipRecord {
                        castle_id,
                        previous_guild_id,
                        new_guild_id,
                        tax_rate_percent,
                        treasury_gold,
                        epoch: next_epoch,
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
                let prev = self.tavern_elos.get(&player_id);
                let peak_elo = prev.map_or(elo, |p| p.peak_elo.max(elo));
                let unlocked_skins = prev
                    .map(|p| p.unlocked_skins.clone())
                    .unwrap_or_default();
                let games_played = wins.saturating_add(losses);
                self.tavern_elos.insert(
                    player_id.clone(),
                    TavernEloRecord {
                        player_id,
                        elo,
                        wins,
                        losses,
                        peak_elo,
                        games_played,
                        unlocked_skins,
                        last_seq: seq,
                    },
                );
            }
            PersistMutation::TransferIntent {
                transfer_id,
                player_id,
                from_zone,
                to_zone,
                epoch,
                frozen_state,
            } => {
                self.transfers.insert(
                    transfer_id.clone(),
                    TransferJournalRecord {
                        transfer_id,
                        player_id,
                        from_zone,
                        to_zone,
                        epoch,
                        frozen_state,
                        status: TransferJournalStatus::Intent,
                        last_seq: seq,
                    },
                );
            }
            PersistMutation::TransferCommitted {
                transfer_id,
                player_id,
                from_zone,
                new_zone,
                new_epoch,
            } => {
                if let Some(entry) = self.transfers.get_mut(&transfer_id) {
                    entry.status = TransferJournalStatus::Committed {
                        new_zone,
                        new_epoch,
                    };
                    entry.last_seq = seq;
                    let frozen = entry.frozen_state.clone();
                    self.players.insert(
                        player_id.clone(),
                        PlayerProgressRecord {
                            player_id: player_id.clone(),
                            stats: frozen.stats,
                            karma: frozen.karma,
                            level: frozen.level,
                            gold: frozen.gold,
                            zone: new_zone,
                            last_seq: seq,
                        },
                    );
                } else {
                    // Record even if intent was compacted into an earlier checkpoint.
                    let fallback = FrozenPlayerSnapshot::new(
                        player_id.clone(),
                        new_zone,
                        new_epoch,
                        [0.0, 0.0, 0.0],
                        0.0,
                        1,
                        0,
                        0,
                        PlayerStatsSnapshot::default(),
                    );
                    self.transfers.insert(
                        transfer_id.clone(),
                        TransferJournalRecord {
                            transfer_id,
                            player_id: player_id.clone(),
                            from_zone,
                            to_zone: new_zone,
                            epoch: new_epoch.saturating_sub(1),
                            frozen_state: fallback,
                            status: TransferJournalStatus::Committed {
                                new_zone,
                                new_epoch,
                            },
                            last_seq: seq,
                        },
                    );
                }
                self.player_epochs.insert(player_id, (new_zone, new_epoch));
            }
            PersistMutation::TransferAborted {
                transfer_id,
                player_id,
                restored_zone,
                epoch,
                reason,
            } => {
                if let Some(entry) = self.transfers.get_mut(&transfer_id) {
                    entry.status = TransferJournalStatus::Aborted {
                        restored_zone,
                        epoch,
                        reason,
                    };
                    entry.last_seq = seq;
                    let frozen = entry.frozen_state.clone();
                    self.players.insert(
                        player_id.clone(),
                        PlayerProgressRecord {
                            player_id: player_id.clone(),
                            stats: frozen.stats,
                            karma: frozen.karma,
                            level: frozen.level,
                            gold: frozen.gold,
                            zone: restored_zone,
                            last_seq: seq,
                        },
                    );
                }
                self.player_epochs.insert(player_id, (restored_zone, epoch));
            }
            PersistMutation::AtomicAuctionListed {
                listing_id,
                seller_id,
                item_id,
                item_name,
                price_gold,
                castle_id,
            } => {
                self.item_custody.insert(
                    item_id.clone(),
                    ItemCustodyRecord {
                        item_id: item_id.clone(),
                        item_name: item_name.clone(),
                        owner: ItemCustodyOwner::AuctionEscrow {
                            listing_id: listing_id.clone(),
                            seller_id: seller_id.clone(),
                        },
                        last_seq: seq,
                    },
                );
                self.auction_listings.insert(
                    listing_id.clone(),
                    AuctionListingRecord {
                        listing_id,
                        seller_id,
                        item_id,
                        item_name,
                        price_gold,
                        castle_id,
                        active: true,
                        buyer_id: None,
                        castle_tax_gold: 0,
                        last_seq: seq,
                    },
                );
            }
            PersistMutation::AtomicAuctionSettled {
                listing_id,
                buyer_id,
                seller_id,
                item_id,
                gross_price_gold,
                castle_id,
                beneficiary_guild_id,
                castle_tax_gold,
                seller_net_gold,
            } => {
                let total_patron_debit = gross_price_gold.saturating_add(castle_tax_gold);
                let buyer_bal = self.account_gold.entry(buyer_id.clone()).or_insert(0);
                *buyer_bal = buyer_bal.saturating_sub(total_patron_debit);

                let seller_bal = self.account_gold.entry(seller_id).or_insert(0);
                *seller_bal = seller_bal.saturating_add(seller_net_gold);

                let beneficiary_entry = self
                    .castle_beneficiaries
                    .entry(castle_id.clone())
                    .or_insert_with(|| CastleBeneficiaryRecord {
                        castle_id: castle_id.clone(),
                        beneficiary_guild_id: beneficiary_guild_id.clone(),
                        tax_rate_percent: 0,
                        epoch: 0,
                        treasury_gold: 0,
                        last_seq: seq,
                    });
                if beneficiary_guild_id.is_some() {
                    beneficiary_entry.beneficiary_guild_id = beneficiary_guild_id.clone();
                }
                beneficiary_entry.treasury_gold = beneficiary_entry
                    .treasury_gold
                    .saturating_add(castle_tax_gold);
                beneficiary_entry.last_seq = seq;

                if let Some(guild_id) = beneficiary_guild_id {
                    let guild_treasury_key = format!("guild_treasury:{guild_id}");
                    let guild_bal = self.account_gold.entry(guild_treasury_key).or_insert(0);
                    *guild_bal = guild_bal.saturating_add(castle_tax_gold);
                }

                let item_name = self
                    .item_custody
                    .get(&item_id)
                    .map(|r| r.item_name.clone())
                    .or_else(|| {
                        self.auction_listings
                            .get(&listing_id)
                            .map(|l| l.item_name.clone())
                    })
                    .unwrap_or_default();

                self.item_custody.insert(
                    item_id.clone(),
                    ItemCustodyRecord {
                        item_id,
                        item_name,
                        owner: ItemCustodyOwner::Player(buyer_id.clone()),
                        last_seq: seq,
                    },
                );

                if let Some(listing) = self.auction_listings.get_mut(&listing_id) {
                    listing.active = false;
                    listing.buyer_id = Some(buyer_id);
                    listing.castle_tax_gold = castle_tax_gold;
                    listing.last_seq = seq;
                }
            }
            PersistMutation::CastleBeneficiaryUpdated {
                castle_id,
                beneficiary_guild_id,
                tax_rate_percent,
                epoch,
            } => {
                let entry = self
                    .castle_beneficiaries
                    .entry(castle_id.clone())
                    .or_insert_with(|| CastleBeneficiaryRecord {
                        castle_id,
                        beneficiary_guild_id: beneficiary_guild_id.clone(),
                        tax_rate_percent,
                        epoch,
                        treasury_gold: 0,
                        last_seq: seq,
                    });
                entry.beneficiary_guild_id = beneficiary_guild_id;
                entry.tax_rate_percent = tax_rate_percent;
                entry.epoch = epoch;
                entry.last_seq = seq;
            }
            PersistMutation::AccountGoldSet {
                account_id,
                balance_gold,
            } => {
                self.account_gold.insert(account_id, balance_gold);
            }
            PersistMutation::ItemCustodyAssigned {
                item_id,
                item_name,
                owner_id,
            } => {
                self.item_custody.insert(
                    item_id.clone(),
                    ItemCustodyRecord {
                        item_id,
                        item_name,
                        owner: ItemCustodyOwner::Player(owner_id),
                        last_seq: seq,
                    },
                );
            }
            PersistMutation::GuildRegistered { guild_id, name } => {
                self.guilds.insert(
                    guild_id.clone(),
                    GuildSnapshotRecord {
                        guild_id,
                        name,
                        alliance_id: None,
                        held_castle_id: None,
                        last_seq: seq,
                    },
                );
            }
            PersistMutation::AllianceCreated {
                alliance_id,
                name,
                member_guild_ids,
            } => {
                let mut members = BTreeSet::new();
                for gid in member_guild_ids {
                    if let Some(g) = self.guilds.get_mut(&gid) {
                        g.alliance_id = Some(alliance_id.clone());
                        g.last_seq = seq;
                    }
                    members.insert(gid);
                }
                self.alliances.insert(
                    alliance_id.clone(),
                    AllianceSnapshotRecord {
                        alliance_id,
                        name,
                        members,
                        last_seq: seq,
                    },
                );
            }
            PersistMutation::CastleRegistered {
                castle_id,
                owner_guild_id,
                tax_rate_percent,
                epoch,
            } => {
                if let Some(owner_gid) = &owner_guild_id {
                    if let Some(guild) = self.guilds.get_mut(owner_gid) {
                        guild.held_castle_id = Some(castle_id.clone());
                        guild.last_seq = seq;
                    }
                }
                self.castles.insert(
                    castle_id.clone(),
                    CastleOwnershipRecord {
                        castle_id,
                        previous_guild_id: None,
                        new_guild_id: owner_guild_id,
                        tax_rate_percent,
                        treasury_gold: 0,
                        epoch,
                        last_seq: seq,
                    },
                );
            }
            PersistMutation::TavernMatchRecorded {
                winner_id,
                winner_elo,
                winner_peak_elo,
                winner_wins,
                winner_losses,
                winner_games_played,
                winner_unlocked_skins,
                loser_id,
                loser_elo,
                loser_peak_elo,
                loser_wins,
                loser_losses,
                loser_games_played,
                loser_unlocked_skins,
                winner_gold_reward,
            } => {
                self.tavern_elos.insert(
                    winner_id.clone(),
                    TavernEloRecord {
                        player_id: winner_id.clone(),
                        elo: winner_elo,
                        wins: winner_wins,
                        losses: winner_losses,
                        peak_elo: winner_peak_elo,
                        games_played: winner_games_played,
                        unlocked_skins: winner_unlocked_skins,
                        last_seq: seq,
                    },
                );
                self.tavern_elos.insert(
                    loser_id.clone(),
                    TavernEloRecord {
                        player_id: loser_id,
                        elo: loser_elo,
                        wins: loser_wins,
                        losses: loser_losses,
                        peak_elo: loser_peak_elo,
                        games_played: loser_games_played,
                        unlocked_skins: loser_unlocked_skins,
                        last_seq: seq,
                    },
                );
                if winner_gold_reward > 0 {
                    let bal = self.account_gold.entry(winner_id).or_insert(0);
                    *bal = bal.saturating_add(winner_gold_reward);
                }
            }
            PersistMutation::OlympiadContenderRegistered {
                player_id,
                class_id,
                level,
                points,
            } => {
                let entry = self
                    .olympiad_contenders
                    .entry(player_id.clone())
                    .or_insert_with(|| OlympiadContenderSnapshotRecord {
                        player_id,
                        class_id: class_id.clone(),
                        level,
                        points,
                        wins: 0,
                        losses: 0,
                        hero_eligible: false,
                        last_seq: seq,
                    });
                entry.level = level;
                entry.last_seq = seq;
            }
            PersistMutation::OlympiadBoutRecorded {
                winner_id,
                winner_points,
                winner_wins,
                winner_hero_eligible,
                loser_id,
                loser_points,
                loser_losses,
                ..
            } => {
                if let Some(winner) = self.olympiad_contenders.get_mut(&winner_id) {
                    winner.points = winner_points;
                    winner.wins = winner_wins;
                    winner.hero_eligible = winner_hero_eligible;
                    winner.last_seq = seq;
                }
                if let Some(loser) = self.olympiad_contenders.get_mut(&loser_id) {
                    loser.points = loser_points;
                    loser.losses = loser_losses;
                    loser.last_seq = seq;
                }
            }
            PersistMutation::OlympiadWinnerRecorded {
                cycle_id,
                class_id,
                player_id,
                points,
                wins,
            } => {
                let key = format!("{cycle_id}:{class_id}");
                self.olympiad_winners.insert(
                    key,
                    OlympiadWinnerSnapshotRecord {
                        cycle_id,
                        class_id,
                        player_id,
                        points,
                        wins,
                        last_seq: seq,
                    },
                );
            }
            PersistMutation::TownBankerUpdated {
                player_id,
                gold,
                items,
            } => {
                self.town_bankers.insert(
                    player_id.clone(),
                    TownBankerSnapshotRecord {
                        player_id,
                        gold,
                        items,
                        last_seq: seq,
                    },
                );
            }
            PersistMutation::EstateGuardUpdated {
                estate_id,
                guard_id,
                true_tier,
                combat_revealed_viewers,
            } => {
                self.estate_guards
                    .entry(estate_id)
                    .or_default()
                    .insert(
                        guard_id.clone(),
                        EstateGuardSnapshotRecord {
                            guard_id,
                            true_tier,
                            combat_revealed_viewers,
                            last_seq: seq,
                        },
                    );
            }
            PersistMutation::EstateViewerAccessUpdated {
                estate_id,
                owner_viewer_id,
                co_owner_viewer_ids,
            } => {
                if let Some(owner_vid) = owner_viewer_id {
                    self.estate_owner_viewers.insert(estate_id.clone(), owner_vid);
                } else {
                    self.estate_owner_viewers.remove(&estate_id);
                }
                self.estate_co_owners.insert(estate_id, co_owner_viewer_ids);
            }
        }
    }
}

/// Consistent-cut snapshot bound to an exact `wal_seq`.
///
/// Recovery strictly skips all WAL entries `<= wal_seq` and replays ONLY entries `> wal_seq`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsistentCutSnapshot {
    /// Exact WAL sequence number captured in this consistent cut.
    pub wal_seq: u64,
    /// Full materialized world & domain state as of `wal_seq`.
    pub snapshot: WorldSnapshot,
}

impl ConsistentCutSnapshot {
    /// Wraps a materialized [`WorldSnapshot`] into a [`ConsistentCutSnapshot`] at `wal_seq`.
    pub fn new(wal_seq: u64, mut snapshot: WorldSnapshot) -> Self {
        snapshot.checkpoint_seq = wal_seq;
        Self { wal_seq, snapshot }
    }

    /// Returns `true` iff a WAL record with sequence `record_seq` must be replayed on top of this cut.
    pub fn should_replay(&self, record_seq: u64) -> bool {
        record_seq > self.wal_seq
    }

    /// Applies `record` only if `record.seq > self.wal_seq`, returning `true` when applied.
    pub fn apply_if_newer(&mut self, record: WalRecord) -> bool {
        if !self.should_replay(record.seq) {
            return false;
        }
        self.snapshot.apply_record(record);
        true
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

impl RecoveryReport {
    /// Returns the recovered state as a [`ConsistentCutSnapshot`] anchored at `self.last_seq`.
    pub fn into_consistent_cut(self) -> ConsistentCutSnapshot {
        ConsistentCutSnapshot::new(self.last_seq, self.snapshot)
    }

    /// Returns a cloned [`ConsistentCutSnapshot`] anchored at the loaded checkpoint `wal_seq`.
    pub fn consistent_cut(&self) -> ConsistentCutSnapshot {
        ConsistentCutSnapshot::new(self.snapshot.checkpoint_seq, self.snapshot.clone())
    }
}

/// Configuration for [`WriteAheadStore`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteAheadConfig {
    /// Bounded MPSC queue depth between simulation ticks and disk worker.
    pub channel_capacity: usize,
    /// When true, calls `sync_data()` after each flushed Class A batch.
    /// Note: Class B (`commit_durable` / `commit_idempotent`) ALWAYS calls `sync_data()`.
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

/// Live atomic metrics for observing async write-behind & durable commit health without locks.
#[derive(Debug, Default)]
pub struct WalMetrics {
    pub enqueued_records: AtomicU64,
    pub persisted_records: AtomicU64,
    pub durable_commits: AtomicU64,
    pub idempotent_replays: AtomicU64,
    pub queue_full_rejections: AtomicU64,
    pub last_persisted_seq: AtomicU64,
    pub checkpoints_completed: AtomicU64,
}

/// Snapshot of [`WalMetrics`] counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WalMetricsSnapshot {
    pub enqueued_records: u64,
    pub persisted_records: u64,
    pub durable_commits: u64,
    pub idempotent_replays: u64,
    pub queue_full_rejections: u64,
    pub last_persisted_seq: u64,
    pub checkpoints_completed: u64,
}

impl WalMetrics {
    pub fn snapshot(&self) -> WalMetricsSnapshot {
        WalMetricsSnapshot {
            enqueued_records: self.enqueued_records.load(Ordering::Acquire),
            persisted_records: self.persisted_records.load(Ordering::Acquire),
            durable_commits: self.durable_commits.load(Ordering::Acquire),
            idempotent_replays: self.idempotent_replays.load(Ordering::Acquire),
            queue_full_rejections: self.queue_full_rejections.load(Ordering::Acquire),
            last_persisted_seq: self.last_persisted_seq.load(Ordering::Acquire),
            checkpoints_completed: self.checkpoints_completed.load(Ordering::Acquire),
        }
    }
}

/// Parses `snapshot.json` supporting both direct [`WorldSnapshot`] and wrapped [`ConsistentCutSnapshot`].
fn parse_snapshot_file(snapshot_path: &Path) -> Result<WorldSnapshot, WalError> {
    let raw = fs::read(snapshot_path)?;
    if let Ok(cut) = serde_json::from_slice::<ConsistentCutSnapshot>(&raw) {
        let mut state = cut.snapshot;
        state.checkpoint_seq = cut.wal_seq;
        return Ok(state);
    }
    serde_json::from_slice::<WorldSnapshot>(&raw).map_err(|err| WalError::CorruptSnapshot {
        path: snapshot_path.to_path_buf(),
        reason: err.to_string(),
    })
}

/// Recovers the materialized [`WorldSnapshot`] and diagnostic metadata from `dir`.
///
/// Protocol guarantees:
/// - Reads `snapshot.json` if present (ignoring any leftover `snapshot.json.tmp`
///   from an interrupted checkpoint).
/// - Replays `wal.ndjson` line by line, skipping any record whose `seq <= snapshot.checkpoint_seq`
///   (exact consistent-cut `> wal_seq` replay semantics).
/// - Cleanly ignores a half-written or corrupt trailing line at EOF (such as power loss
///   mid-write or trailing NUL padding) while reporting `truncated_tail_bytes`.
/// - Rejects mid-file corruption or complete-line checksum mismatches.
pub fn recover_from_dir(dir: impl AsRef<Path>) -> Result<RecoveryReport, WalError> {
    let dir = dir.as_ref();
    let snapshot_path = dir.join(SNAPSHOT_FILE_NAME);
    let wal_path = dir.join(WAL_FILE_NAME);

    let (mut snapshot, snapshot_loaded) = if snapshot_path.exists() {
        (parse_snapshot_file(&snapshot_path)?, true)
    } else {
        (WorldSnapshot::default(), false)
    };

    let cut_wal_seq = snapshot.checkpoint_seq;
    let mut last_seq = cut_wal_seq;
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

                    // Ignore blank/whitespace-only separator lines, and trim trailing NUL/whitespace crash tails symmetrically.
                    if slice.iter().all(|b| b.is_ascii_whitespace()) {
                        let rest = &raw[line_end..];
                        let rest_is_tail_padding = !rest.is_empty()
                            && rest.iter().all(|&b| b == 0 || b.is_ascii_whitespace());
                        if rest_is_tail_padding || (is_last_segment && !slice.is_empty()) {
                            truncated_tail_bytes = total_len - cursor;
                            break;
                        }
                        valid_wal_bytes = line_end as u64;
                        cursor = line_end;
                        continue;
                    }

                    let parsed: Result<WalRecord, serde_json::Error> =
                        serde_json::from_slice(slice);

                    let record = match parsed {
                        Ok(rec) => rec,
                        Err(err) => {
                            // Symmetrically treat a trailing corrupt/truncated line (EOF, NUL/whitespace
                            // padding, or unterminated trailing fragment) as a torn crash tail.
                            let rest = &raw[line_end..];
                            let rest_is_tail_garbage = rest.is_empty()
                                || rest.iter().all(|&b| b == 0 || b.is_ascii_whitespace())
                                || !rest.contains(&b'\n');
                            if is_last_segment || rest_is_tail_garbage {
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

                    if record.seq <= cut_wal_seq {
                        wal_records_skipped_below_checkpoint += 1;
                    } else {
                        if record.seq <= last_seq {
                            return Err(WalError::NonMonotonicSequence {
                                prev: last_seq,
                                found: record.seq,
                            });
                        }
                        last_seq = record.seq;
                        snapshot.apply_record(record);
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

struct DurableCommitRequest {
    mutation: PersistMutation,
    idempotency: Option<(String, String, u64, Option<String>)>,
    reply: oneshot::Sender<Result<DurableCommitAck, WalError>>,
}

enum WorkerCommand {
    Append(PersistMutation),
    CommitDurable(DurableCommitRequest),
    Flush(oneshot::Sender<Result<u64, WalError>>),
    Checkpoint(oneshot::Sender<Result<CheckpointReport, WalError>>),
    Snapshot(oneshot::Sender<WorldSnapshot>),
    ConsistentCut(oneshot::Sender<ConsistentCutSnapshot>),
    Shutdown(oneshot::Sender<Result<u64, WalError>>),
}

/// Async Two-Class persistence handle safe to call from 20 Hz simulation ticks and domain actors.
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

    /// Class A (`Checkpointed`): enqueues a mutation without blocking on disk I/O or awaiting capacity.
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

    /// Class A (`Checkpointed`): enqueues a mutation asynchronously with bounded backpressure.
    pub async fn record(&self, mutation: PersistMutation) -> Result<(), WalError> {
        self.tx
            .send(WorkerCommand::Append(mutation))
            .await
            .map_err(|_| WalError::WorkerClosed)?;
        self.metrics.enqueued_records.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Class B (`DurablyCommitted`): appends `mutation`, flushes & `sync_data()`s `wal.ndjson`,
    /// and returns [`DurableCommitAck`] ONLY after fsync completes on the background worker.
    ///
    /// Never blocks the 20 Hz simulation tick thread.
    pub async fn commit_durable(
        &self,
        mutation: PersistMutation,
    ) -> Result<DurableCommitAck, WalError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(WorkerCommand::CommitDurable(DurableCommitRequest {
                mutation,
                idempotency: None,
                reply: reply_tx,
            }))
            .await
            .map_err(|_| WalError::WorkerClosed)?;
        self.metrics.enqueued_records.fetch_add(1, Ordering::Relaxed);
        reply_rx.await.map_err(|_| WalError::WorkerClosed)?
    }

    /// Class B (`DurablyCommitted`) with account-scoped idempotency ledger protection.
    ///
    /// - Fresh `(account_id, op_id)`: appends, fsyncs, records `(payload_hash, wal_seq, result_payload)`
    ///   in the durable ledger, and returns `DurableCommitAck { deduplicated: false, .. }`.
    /// - Retry with matching `(account_id, op_id)` and matching payload hash: returns cached
    ///   original `DurableCommitAck { deduplicated: true, .. }` without re-applying side effects.
    /// - Retry with matching `(account_id, op_id)` and different payload hash: returns
    ///   `Err(WalError::IdempotencyConflict { .. })`.
    pub async fn commit_idempotent(
        &self,
        account_id: impl Into<String>,
        op_id: impl Into<String>,
        mutation: PersistMutation,
        result_payload: Option<String>,
    ) -> Result<DurableCommitAck, WalError> {
        let payload_hash = hash_serializable_payload(&mutation)?;
        self.commit_idempotent_with_hash(
            account_id,
            op_id,
            payload_hash,
            mutation,
            result_payload,
        )
        .await
    }

    /// Same as [`Self::commit_idempotent`] with an explicit caller-supplied payload hash.
    pub async fn commit_idempotent_with_hash(
        &self,
        account_id: impl Into<String>,
        op_id: impl Into<String>,
        payload_hash: u64,
        mutation: PersistMutation,
        result_payload: Option<String>,
    ) -> Result<DurableCommitAck, WalError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(WorkerCommand::CommitDurable(DurableCommitRequest {
                mutation,
                idempotency: Some((account_id.into(), op_id.into(), payload_hash, result_payload)),
                reply: reply_tx,
            }))
            .await
            .map_err(|_| WalError::WorkerClosed)?;
        self.metrics.enqueued_records.fetch_add(1, Ordering::Relaxed);
        reply_rx.await.map_err(|_| WalError::WorkerClosed)?
    }

    /// Dispatches a mutation using the specified [`PersistClass`].
    pub async fn record_classified(
        &self,
        class: PersistClass,
        mutation: PersistMutation,
    ) -> Result<Option<DurableCommitAck>, WalError> {
        match class {
            PersistClass::Checkpointed => {
                self.try_record(mutation)?;
                Ok(None)
            }
            PersistClass::DurablyCommitted => Ok(Some(self.commit_durable(mutation).await?)),
        }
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

    /// Captures a [`ConsistentCutSnapshot`] pinned to the worker's exact `wal_seq`.
    pub async fn consistent_cut_snapshot(&self) -> Result<ConsistentCutSnapshot, WalError> {
        let (reply_tx, reply_rx) = oneshot::channel();
        self.tx
            .send(WorkerCommand::ConsistentCut(reply_tx))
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
            let mut durable_commits = Vec::new();
            let mut flushes = Vec::new();
            let mut checkpoints = Vec::new();
            let mut snapshot_queries = Vec::new();
            let mut cut_queries = Vec::new();
            let mut shutdowns = Vec::new();

            self.classify_cmd(
                first_cmd,
                &mut pending_mutations,
                &mut durable_commits,
                &mut flushes,
                &mut checkpoints,
                &mut snapshot_queries,
                &mut cut_queries,
                &mut shutdowns,
            );

            // Coalesce burst Class A mutations from a 20 Hz tick into one buffered write,
            // stopping immediately when a Class B durable commit, checkpoint, or shutdown arrives
            // so durable callers observe low latency and strict causal ordering.
            while pending_mutations.len() < MAX_BATCH_SIZE
                && durable_commits.is_empty()
                && checkpoints.is_empty()
                && shutdowns.is_empty()
            {
                match rx.try_recv() {
                    Ok(cmd) => self.classify_cmd(
                        cmd,
                        &mut pending_mutations,
                        &mut durable_commits,
                        &mut flushes,
                        &mut checkpoints,
                        &mut snapshot_queries,
                        &mut cut_queries,
                        &mut shutdowns,
                    ),
                    Err(_) => break,
                }
            }

            let write_res = if !pending_mutations.is_empty() {
                self.write_class_a_batch(&pending_mutations)
            } else {
                Ok(())
            };

            // Process Class B durable commits in strict arrival order with mandatory fsync.
            for req in durable_commits {
                let res = match &write_res {
                    Ok(()) => self.process_durable_commit(req.mutation, req.idempotency),
                    Err(err) => Err(WalError::Io(std::io::Error::other(err.to_string()))),
                };
                let _ = req.reply.send(res);
            }

            let last_seq = self.next_seq.saturating_sub(1);

            for reply in flushes {
                let res = match &write_res {
                    Ok(()) => self.flush_wal_writer(self.config.sync_on_flush).map(|()| last_seq),
                    Err(err) => Err(WalError::Io(std::io::Error::other(err.to_string()))),
                };
                let _ = reply.send(res);
            }

            for reply in snapshot_queries {
                let _ = reply.send(self.snapshot.clone());
            }

            for reply in cut_queries {
                let cut = ConsistentCutSnapshot::new(last_seq, self.snapshot.clone());
                let _ = reply.send(cut);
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
                let _ = self.flush_wal_writer(self.config.sync_on_flush);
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

        let _ = self.flush_wal_writer(self.config.sync_on_flush);
    }

    #[allow(clippy::too_many_arguments)]
    fn classify_cmd(
        &self,
        cmd: WorkerCommand,
        mutations: &mut Vec<PersistMutation>,
        durable_commits: &mut Vec<DurableCommitRequest>,
        flushes: &mut Vec<oneshot::Sender<Result<u64, WalError>>>,
        checkpoints: &mut Vec<oneshot::Sender<Result<CheckpointReport, WalError>>>,
        snapshot_queries: &mut Vec<oneshot::Sender<WorldSnapshot>>,
        cut_queries: &mut Vec<oneshot::Sender<ConsistentCutSnapshot>>,
        shutdowns: &mut Vec<oneshot::Sender<Result<u64, WalError>>>,
    ) {
        match cmd {
            WorkerCommand::Append(m) => mutations.push(m),
            WorkerCommand::CommitDurable(req) => durable_commits.push(req),
            WorkerCommand::Flush(tx) => flushes.push(tx),
            WorkerCommand::Checkpoint(tx) => checkpoints.push(tx),
            WorkerCommand::Snapshot(tx) => snapshot_queries.push(tx),
            WorkerCommand::ConsistentCut(tx) => cut_queries.push(tx),
            WorkerCommand::Shutdown(tx) => shutdowns.push(tx),
        }
    }

    fn ensure_wal_writer(&mut self) -> Result<&mut BufWriter<File>, WalError> {
        if self.wal_writer.is_none() {
            let reopened = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.wal_path)?;
            self.wal_writer = Some(BufWriter::new(reopened));
        }
        self.wal_writer.as_mut().ok_or_else(|| {
            WalError::Io(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "WAL writer handle missing",
            ))
        })
    }

    fn rollback_partial_wal_write(&mut self, valid_len: Option<u64>) {
        let Some(len) = valid_len else {
            return;
        };
        if let Ok(file) = OpenOptions::new().write(true).open(&self.wal_path) {
            let _ = file.set_len(len);
            let _ = file.sync_data();
        }
        if let Ok(reopened) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.wal_path)
        {
            self.wal_writer = Some(BufWriter::new(reopened));
        }
    }

    fn write_class_a_batch(&mut self, batch: &[PersistMutation]) -> Result<(), WalError> {
        // HIGH-R11: Serialize the entire Class A batch into an in-memory buffer BEFORE
        // writing to disk or mutating in-memory snapshot/seq counters, guaranteeing all-or-nothing atomicity.
        let mut serialized_buf = Vec::with_capacity(batch.len() * 128);
        let mut staged_records = Vec::with_capacity(batch.len());

        for (offset, mutation) in batch.iter().enumerate() {
            let seq = self.next_seq + offset as u64;
            let record = WalRecord::new(seq, mutation.clone())?;
            serde_json::to_writer(&mut serialized_buf, &record)?;
            serialized_buf.push(b'\n');
            staged_records.push((seq, mutation.clone()));
        }

        let pre_write_len = {
            let writer = self.ensure_wal_writer()?;
            writer.flush()?;
            writer.get_ref().metadata().ok().map(|m| m.len())
        };

        let write_result: Result<(), WalError> = (|| {
            let writer = self.ensure_wal_writer()?;
            writer.write_all(&serialized_buf)?;
            self.flush_wal_writer(self.config.sync_on_flush)
        })();

        if let Err(err) = write_result {
            self.rollback_partial_wal_write(pre_write_len);
            return Err(err);
        }

        // Only apply to in-memory snapshot & advance sequence counters after flush succeeds.
        for (seq, mutation) in staged_records {
            self.snapshot.apply_mutation(seq, mutation);
        }
        self.next_seq += batch.len() as u64;
        self.records_since_checkpoint += batch.len() as u64;

        let committed_seq = self.next_seq.saturating_sub(1);
        self.metrics
            .persisted_records
            .fetch_add(batch.len() as u64, Ordering::Relaxed);
        self.metrics
            .last_persisted_seq
            .store(committed_seq, Ordering::Release);

        Ok(())
    }

    fn process_durable_commit(
        &mut self,
        mutation: PersistMutation,
        idempotency: Option<(String, String, u64, Option<String>)>,
    ) -> Result<DurableCommitAck, WalError> {
        let stamp = if let Some((account_id, op_id, payload_hash, result_payload)) = idempotency {
            match self
                .snapshot
                .idempotency_ledger
                .check(&account_id, &op_id, payload_hash)?
            {
                IdempotencyLookup::Replay(existing) => {
                    self.metrics
                        .idempotent_replays
                        .fetch_add(1, Ordering::Relaxed);
                    return Ok(DurableCommitAck {
                        seq: existing.wal_seq,
                        class: PersistClass::DurablyCommitted,
                        deduplicated: true,
                        result_payload: existing.result_payload,
                    });
                }
                IdempotencyLookup::Fresh => Some(IdempotencyStamp {
                    account_id,
                    op_id,
                    payload_hash,
                    result_payload,
                }),
            }
        } else {
            None
        };

        let seq = self.next_seq;
        let result_payload = stamp.as_ref().and_then(|s| s.result_payload.clone());
        let record = WalRecord::new_classified(
            seq,
            mutation,
            PersistClass::DurablyCommitted,
            stamp,
        )?;

        let mut serialized = serde_json::to_vec(&record)?;
        serialized.push(b'\n');

        let pre_write_len = {
            let writer = self.ensure_wal_writer()?;
            writer.flush()?;
            writer.get_ref().metadata().ok().map(|m| m.len())
        };

        let write_result: Result<(), WalError> = (|| {
            let writer = self.ensure_wal_writer()?;
            writer.write_all(&serialized)?;
            // Class B durability guarantee: ALWAYS flush and fsync before mutating/acking!
            self.flush_wal_writer(true)
        })();

        if let Err(err) = write_result {
            self.rollback_partial_wal_write(pre_write_len);
            return Err(err);
        }

        self.snapshot.apply_record(record);
        self.next_seq += 1;
        self.records_since_checkpoint += 1;

        self.metrics
            .persisted_records
            .fetch_add(1, Ordering::Relaxed);
        self.metrics
            .durable_commits
            .fetch_add(1, Ordering::Relaxed);
        self.metrics.last_persisted_seq.store(seq, Ordering::Release);

        Ok(DurableCommitAck {
            seq,
            class: PersistClass::DurablyCommitted,
            deduplicated: false,
            result_payload,
        })
    }

    fn flush_wal_writer(&mut self, force_sync: bool) -> Result<(), WalError> {
        if let Some(writer) = self.wal_writer.as_mut() {
            writer.flush()?;
            if force_sync {
                writer.get_ref().sync_data()?;
            }
        }
        Ok(())
    }

    fn perform_checkpoint(&mut self) -> Result<CheckpointReport, WalError> {
        self.flush_wal_writer(true)?;

        let checkpoint_seq = self.next_seq.saturating_sub(1);
        let compacted_records = self.records_since_checkpoint;

        // Stage 1: write and fsync temp snapshot file as a ConsistentCutSnapshot bound to `wal_seq`
        // WITHOUT mutating `self.snapshot.checkpoint_seq` or touching `self.wal_writer` until Stage 2 succeeds.
        let cut = ConsistentCutSnapshot::new(checkpoint_seq, self.snapshot.clone());
        {
            let tmp_file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&self.tmp_snapshot_path)?;
            let mut tmp_writer = BufWriter::new(tmp_file);
            serde_json::to_writer_pretty(&mut tmp_writer, &cut)?;
            tmp_writer.write_all(b"\n")?;
            tmp_writer.flush()?;
            tmp_writer.get_ref().sync_all()?;
        }

        // Stage 2: atomically replace snapshot.json.
        fs::rename(&self.tmp_snapshot_path, &self.snapshot_path)?;
        sync_parent_dir(&self.dir);
        self.snapshot.checkpoint_seq = checkpoint_seq;

        // Stage 3: truncate wal.ndjson and swap in a fresh append writer, NEVER permanently losing
        // `self.wal_writer` if truncation or reopen fails (HIGH-R11).
        let prev_writer = self.wal_writer.take();
        let reopen_result: Result<BufWriter<File>, std::io::Error> = (|| {
            let truncated = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&self.wal_path)?;
            truncated.sync_all()?;
            drop(truncated);
            let reopened = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.wal_path)?;
            Ok(BufWriter::new(reopened))
        })();

        match reopen_result {
            Ok(new_writer) => {
                drop(prev_writer);
                self.wal_writer = Some(new_writer);
            }
            Err(err) => {
                // Restore previous writer (or reopen in append mode) so WAL remains usable after error.
                self.wal_writer = prev_writer.or_else(|| {
                    OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&self.wal_path)
                        .ok()
                        .map(BufWriter::new)
                });
                return Err(WalError::Io(err));
            }
        }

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
