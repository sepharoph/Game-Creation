//! Minimal Crash-Safe Cross-Zone Handoff State Machine (`handoff`).
//!
//! Implements the converged production cross-zone transfer protocol for Veldris:
//! 1. **Bounded Reserved Capacity**: fixed staging pool per destination zone
//!    ([`MAX_INFLIGHT_HANDOFFS_PER_ZONE`] = 64). If destination zone B's staging pool
//!    is full, new handoffs are cleanly refused BEFORE freezing so the player remains
//!    `Active` in zone A.
//! 2. **Signed Border Hysteresis + Cooldown**: [`HANDOFF_ENTER_DISTANCE_M`] = `5.0` m
//!    (`d >= +5.0` triggers `A -> B`; `d <= -5.0` triggers `B -> A`) paired with
//!    [`HANDOFF_COOLDOWN_MS`] = `2_000` ms to eliminate border ping-pong oscillation.
//! 3. **Freeze-then-Intent -> Commit or Explicit Mutually-Exclusive Abort**:
//!    - Origin zone A is NEVER silently unfrozen on timeout.
//!    - A frozen [`HandoffState::TransferIntent`] terminates exclusively via either
//!      a durable [`PersistMutation::TransferCommitted`] (routing strictly to `(B, epoch + 1)`
//!      and rejecting stale `(A, epoch)` commands) OR an explicit durable
//!      [`PersistMutation::TransferAborted`] (restoring A from `frozen_state`).
//! 4. **Startup Journal Recovery Before Session Admission**:
//!    - [`HandoffCoordinator::recover_from_wal`] replays the WAL BEFORE admitting any
//!      player sessions. Every unresolved `TransferIntent` appends an explicit durable
//!      `TransferAborted` and restores A; every `TransferCommitted` routes strictly to
//!      `(B, epoch + 1)` and discards A, guaranteeing zero duplicate owners.

use crate::actor::ZonePlayerState;
use crate::wal::{
    recover_from_dir, FrozenPlayerSnapshot, PersistMutation, TransferJournalStatus, WalError,
    WriteAheadStore, ZoneId,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use thiserror::Error;

/// Maximum concurrent in-flight handoffs reserved per destination zone staging pool.
pub const MAX_INFLIGHT_HANDOFFS_PER_ZONE: usize = 64;

/// Signed border hysteresis distance in meters (`d >= +5.0` -> A to B; `d <= -5.0` -> B to A).
pub const HANDOFF_ENTER_DISTANCE_M: f32 = 5.0;

/// Minimum cooldown in milliseconds after a committed handoff before triggering another.
pub const HANDOFF_COOLDOWN_MS: u64 = 2_000;

/// Errors raised by [`HandoffCoordinator`] state transitions, backpressure, and epoch guards.
#[derive(Debug, Error)]
pub enum HandoffError {
    #[error("sessions are not yet admitted: run startup WAL recovery first")]
    SessionsNotAdmitted,
    #[error("player '{0}' is not registered in handoff coordinator")]
    PlayerNotFound(String),
    #[error("player '{player_id}' is already registered in zone {zone}")]
    PlayerAlreadyRegistered { player_id: String, zone: ZoneId },
    #[error(
        "destination zone {to_zone} staging pool is full ({in_flight}/{capacity}); player '{player_id}' remains active in zone {from_zone}"
    )]
    DestinationStagingPoolFull {
        player_id: String,
        from_zone: ZoneId,
        to_zone: ZoneId,
        in_flight: usize,
        capacity: usize,
    },
    #[error(
        "handoff cooldown active for player '{player_id}': {remaining_ms}ms remaining"
    )]
    CooldownActive {
        player_id: String,
        remaining_ms: u64,
    },
    #[error(
        "player '{player_id}' is frozen in transfer '{transfer_id}' ({from_zone} -> {to_zone}) and cannot accept zone mutations"
    )]
    PlayerFrozenInTransfer {
        player_id: String,
        transfer_id: String,
        from_zone: ZoneId,
        to_zone: ZoneId,
    },
    #[error(
        "stale epoch/zone command for '{player_id}': expected (zone={expected_zone}, epoch={expected_epoch}), got (zone={got_zone}, epoch={got_epoch})"
    )]
    StaleEpoch {
        player_id: String,
        expected_zone: ZoneId,
        expected_epoch: u64,
        got_zone: ZoneId,
        got_epoch: u64,
    },
    #[error("transfer '{0}' not found or not currently in TransferIntent state")]
    TransferNotPending(String),
    #[error("transfer '{transfer_id}' was already durably committed to (zone={new_zone}, epoch={new_epoch}) and cannot be aborted")]
    AlreadyCommitted {
        transfer_id: String,
        new_zone: ZoneId,
        new_epoch: u64,
    },
    #[error("transfer '{transfer_id}' was already durably aborted to (zone={restored_zone}, epoch={epoch}) and cannot be committed")]
    AlreadyAborted {
        transfer_id: String,
        restored_zone: ZoneId,
        epoch: u64,
    },
    #[error("transfer_id '{0}' already exists in handoff coordinator")]
    DuplicateTransferId(String),
    #[error("cannot handoff player '{player_id}' to the same zone {zone}")]
    SameZoneHandoff { player_id: String, zone: ZoneId },
    #[error("durable WAL error during handoff: {0}")]
    Wal(#[from] WalError),
}

/// Authoritative per-player state in the crash-safe cross-zone handoff state machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum HandoffState {
    /// Player is actively simulated by `zone` at monotonic `epoch`.
    Active { zone: ZoneId, epoch: u64 },
    /// Origin zone A has frozen the player and durably journaled transfer intent toward B.
    /// Origin A MUST NEVER unfreeze silently on timeout; only commit or explicit durable abort
    /// resolves this state.
    TransferIntent {
        transfer_id: String,
        from_zone: ZoneId,
        to_zone: ZoneId,
        epoch: u64,
        frozen_state: FrozenPlayerSnapshot,
    },
    /// Transfer durably committed; player routes strictly to `(new_zone, new_epoch)` and A is discarded.
    TransferCommitted {
        transfer_id: String,
        new_zone: ZoneId,
        new_epoch: u64,
    },
    /// Transfer explicitly and durably aborted; origin zone A restored from `frozen_state` at `epoch`.
    TransferAborted {
        transfer_id: String,
        restored_zone: ZoneId,
        epoch: u64,
    },
}

impl HandoffState {
    /// Returns the authoritative `(zone, epoch)` if the player is not currently frozen.
    pub fn authoritative_route(&self) -> Option<(ZoneId, u64)> {
        match self {
            HandoffState::Active { zone, epoch } => Some((*zone, *epoch)),
            HandoffState::TransferCommitted {
                new_zone,
                new_epoch,
                ..
            } => Some((*new_zone, *new_epoch)),
            HandoffState::TransferAborted {
                restored_zone,
                epoch,
                ..
            } => Some((*restored_zone, *epoch)),
            HandoffState::TransferIntent { .. } => None,
        }
    }

    /// Returns `true` if this player is currently frozen in an in-flight `TransferIntent`.
    pub fn is_frozen(&self) -> bool {
        matches!(self, HandoffState::TransferIntent { .. })
    }
}

/// Decision returned by signed border hysteresis evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderHysteresisDecision {
    /// Player remains within the `(-5.0, +5.0)` deadband or on their current side of the border.
    Stay,
    /// Border crossing suppressed because the 2,000 ms post-handoff cooldown is still active.
    CooldownSuppressed { remaining_ms: u64 },
    /// Player crossed `>= +5.0` m (`A -> B`) or `<= -5.0` m (`B -> A`) outside cooldown.
    TriggerHandoff { from_zone: ZoneId, to_zone: ZoneId },
}

/// Evaluates signed border distance `d` (meters) between `zone_a` (negative side) and
/// `zone_b` (positive side) using [`HANDOFF_ENTER_DISTANCE_M`] (`±5.0 m`) and
/// [`HANDOFF_COOLDOWN_MS`] (`2_000 ms`).
///
/// - When `current_zone == zone_a`: triggers `zone_a -> zone_b` only if `signed_distance_m >= +5.0`.
/// - When `current_zone == zone_b`: triggers `zone_b -> zone_a` only if `signed_distance_m <= -5.0`.
/// - Any oscillation inside `(-5.0, +5.0)` or during the 2,000 ms cooldown returns `Stay` or
///   `CooldownSuppressed`, preventing border ping-ponging.
pub fn evaluate_border_hysteresis(
    current_zone: ZoneId,
    zone_a: ZoneId,
    zone_b: ZoneId,
    signed_distance_m: f32,
    now_ms: u64,
    last_handoff_ms: Option<u64>,
) -> BorderHysteresisDecision {
    if !signed_distance_m.is_finite() {
        return BorderHysteresisDecision::Stay;
    }

    let wants_transfer = if current_zone == zone_a && signed_distance_m >= HANDOFF_ENTER_DISTANCE_M
    {
        Some((zone_a, zone_b))
    } else if current_zone == zone_b && signed_distance_m <= -HANDOFF_ENTER_DISTANCE_M {
        Some((zone_b, zone_a))
    } else {
        None
    };

    let Some((from_zone, to_zone)) = wants_transfer else {
        return BorderHysteresisDecision::Stay;
    };

    if let Some(last_ms) = last_handoff_ms {
        let elapsed = now_ms.saturating_sub(last_ms);
        if elapsed < HANDOFF_COOLDOWN_MS {
            return BorderHysteresisDecision::CooldownSuppressed {
                remaining_ms: HANDOFF_COOLDOWN_MS - elapsed,
            };
        }
    }

    BorderHysteresisDecision::TriggerHandoff { from_zone, to_zone }
}

/// Converts a [`ZonePlayerState`] and monotonic `epoch` into a bit-exact [`FrozenPlayerSnapshot`].
pub fn freeze_zone_player(state: &ZonePlayerState, epoch: u64) -> FrozenPlayerSnapshot {
    FrozenPlayerSnapshot::new(
        state.player_id.clone(),
        state.zone_id,
        epoch,
        state.position,
        state.yaw,
        state.level,
        state.gold,
        state.karma,
        state.stats,
    )
}

/// Restores a [`ZonePlayerState`] from a [`FrozenPlayerSnapshot`].
pub fn thaw_zone_player(frozen: &FrozenPlayerSnapshot, zone_id: ZoneId) -> ZonePlayerState {
    ZonePlayerState {
        player_id: frozen.player_id.clone(),
        zone_id,
        position: frozen.position(),
        yaw: frozen.yaw(),
        level: frozen.level,
        gold: frozen.gold,
        karma: frozen.karma,
        stats: frozen.stats,
    }
}

/// Internal per-player handoff tracking record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerHandoffRecord {
    pub player_id: String,
    pub state: HandoffState,
    pub snapshot: FrozenPlayerSnapshot,
    pub last_handoff_ms: Option<u64>,
}

/// Resolution ledger entry enforcing mutual exclusion between Commit and Abort per `transfer_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TransferResolution {
    Pending {
        player_id: String,
    },
    Committed {
        new_zone: ZoneId,
        new_epoch: u64,
    },
    Aborted {
        restored_zone: ZoneId,
        epoch: u64,
    },
}

/// Summary returned by [`HandoffCoordinator::recover_from_wal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffRecoverySummary {
    /// Transfer IDs found unresolved in `TransferIntent` and explicitly aborted to WAL on startup.
    pub aborted_intents: Vec<String>,
    /// Transfer IDs already durably committed and routed strictly to `(new_zone, new_epoch)`.
    pub committed_transfers: Vec<String>,
    /// Transfer IDs that were already durably aborted prior to restart.
    pub previously_aborted_transfers: Vec<String>,
    /// Total players restored with authoritative single-zone ownership.
    pub restored_players: usize,
    /// Number of WAL records replayed during startup recovery.
    pub wal_records_replayed: usize,
}

/// Crash-safe cross-zone handoff coordinator enforcing bounded staging capacity,
/// signed border hysteresis, epoch fencing, and WAL-backed Commit/Abort mutual exclusion.
#[derive(Debug)]
pub struct HandoffCoordinator {
    max_inflight_per_zone: usize,
    sessions_admitted: bool,
    players: BTreeMap<String, PlayerHandoffRecord>,
    staging_pools: BTreeMap<ZoneId, BTreeSet<String>>,
    transfers: BTreeMap<String, TransferResolution>,
}

impl Default for HandoffCoordinator {
    fn default() -> Self {
        Self::new(MAX_INFLIGHT_HANDOFFS_PER_ZONE)
    }
}

impl HandoffCoordinator {
    /// Creates a fresh coordinator ready to admit sessions with `max_inflight_per_zone`
    /// reserved staging slots per destination zone (default: [`MAX_INFLIGHT_HANDOFFS_PER_ZONE`]).
    pub fn new(max_inflight_per_zone: usize) -> Self {
        Self {
            max_inflight_per_zone: max_inflight_per_zone.max(1),
            sessions_admitted: true,
            players: BTreeMap::new(),
            staging_pools: BTreeMap::new(),
            transfers: BTreeMap::new(),
        }
    }

    /// Creates a coordinator locked against session admission until startup recovery finishes.
    pub fn new_pre_recovery(max_inflight_per_zone: usize) -> Self {
        Self {
            max_inflight_per_zone: max_inflight_per_zone.max(1),
            sessions_admitted: false,
            players: BTreeMap::new(),
            staging_pools: BTreeMap::new(),
            transfers: BTreeMap::new(),
        }
    }

    /// Replays `dir`'s snapshot + WAL journal BEFORE admitting any player sessions:
    /// - Any unresolved `TransferIntent` appends an explicit durable `PersistMutation::TransferAborted`
    ///   to `wal` and restores the player to `(from_zone, epoch)` from `frozen_state`.
    /// - Any `TransferCommitted` routes the player strictly to `(new_zone, new_epoch)` and discards A.
    /// - Any already-aborted transfer restores `(restored_zone, epoch)`.
    /// - Only after all unresolved intents are durably resolved does the coordinator enable session admission.
    pub async fn recover_from_wal(
        dir: impl AsRef<Path>,
        wal: &WriteAheadStore,
    ) -> Result<(Self, HandoffRecoverySummary), HandoffError> {
        let mut coord = Self::new_pre_recovery(MAX_INFLIGHT_HANDOFFS_PER_ZONE);
        let report = recover_from_dir(dir)?;

        let mut aborted_intents = Vec::new();
        let mut committed_transfers = Vec::new();
        let mut previously_aborted_transfers = Vec::new();
        // HIGH-R11: Track highest WAL sequence applied per player so an older HandoffCommitted
        // or HandoffAborted record NEVER rolls back a newer PlayerProgress zone/state!
        let mut player_last_seq: BTreeMap<String, u64> = BTreeMap::new();

        // First seed baseline player snapshots from persisted progress records.
        for (player_id, rec) in &report.snapshot.players {
            let (zone, epoch) = report
                .snapshot
                .player_epochs
                .get(player_id)
                .copied()
                .unwrap_or((rec.zone, 0));
            let snapshot = FrozenPlayerSnapshot::new(
                player_id.clone(),
                zone,
                epoch,
                [0.0, 0.0, 0.0],
                0.0,
                rec.level,
                rec.gold,
                rec.karma,
                rec.stats,
            );
            coord.players.insert(
                player_id.clone(),
                PlayerHandoffRecord {
                    player_id: player_id.clone(),
                    state: HandoffState::Active { zone, epoch },
                    snapshot,
                    last_handoff_ms: None,
                },
            );
            player_last_seq.insert(player_id.clone(), rec.last_seq);
        }

        // Replay transfer journal in WAL sequence order so latest transition per player wins,
        // without rolling back any PlayerProgress record that has a strictly higher WAL `seq`.
        let mut ordered_transfers: Vec<_> = report.snapshot.transfers.values().cloned().collect();
        ordered_transfers.sort_by_key(|t| t.last_seq);

        for tr in ordered_transfers {
            let current_seq = player_last_seq.get(&tr.player_id).copied().unwrap_or(0);
            let transfer_is_latest = tr.last_seq >= current_seq;

            match tr.status {
                TransferJournalStatus::Intent => {
                    // Crash occurred between TransferIntent and TransferCommitted:
                    // MUST append an explicit durable TransferAborted and restore A from frozen_state.
                    let abort_reason = "startup_recovery_unresolved_intent".to_string();
                    wal.commit_durable(PersistMutation::TransferAborted {
                        transfer_id: tr.transfer_id.clone(),
                        player_id: tr.player_id.clone(),
                        restored_zone: tr.from_zone,
                        epoch: tr.epoch,
                        reason: abort_reason,
                    })
                    .await?;

                    if transfer_is_latest {
                        let restored_state = HandoffState::TransferAborted {
                            transfer_id: tr.transfer_id.clone(),
                            restored_zone: tr.from_zone,
                            epoch: tr.epoch,
                        };
                        let mut restored_snap = tr.frozen_state.clone();
                        restored_snap.zone_id = tr.from_zone;
                        restored_snap.epoch = tr.epoch;

                        coord.players.insert(
                            tr.player_id.clone(),
                            PlayerHandoffRecord {
                                player_id: tr.player_id.clone(),
                                state: restored_state,
                                snapshot: restored_snap,
                                last_handoff_ms: None,
                            },
                        );
                        player_last_seq.insert(tr.player_id.clone(), tr.last_seq);
                    }
                    coord.transfers.insert(
                        tr.transfer_id.clone(),
                        TransferResolution::Aborted {
                            restored_zone: tr.from_zone,
                            epoch: tr.epoch,
                        },
                    );
                    aborted_intents.push(tr.transfer_id);
                }
                TransferJournalStatus::Committed {
                    new_zone,
                    new_epoch,
                } => {
                    // Crash occurred after TransferCommitted: route strictly to (B, epoch+1), discard A,
                    // UNLESS a newer PlayerProgress record with higher WAL `seq` supersedes this handoff!
                    if transfer_is_latest {
                        let committed_state = HandoffState::TransferCommitted {
                            transfer_id: tr.transfer_id.clone(),
                            new_zone,
                            new_epoch,
                        };
                        let mut committed_snap = tr.frozen_state.clone();
                        committed_snap.zone_id = new_zone;
                        committed_snap.epoch = new_epoch;

                        coord.players.insert(
                            tr.player_id.clone(),
                            PlayerHandoffRecord {
                                player_id: tr.player_id.clone(),
                                state: committed_state,
                                snapshot: committed_snap,
                                last_handoff_ms: None,
                            },
                        );
                        player_last_seq.insert(tr.player_id.clone(), tr.last_seq);
                    }
                    coord.transfers.insert(
                        tr.transfer_id.clone(),
                        TransferResolution::Committed {
                            new_zone,
                            new_epoch,
                        },
                    );
                    committed_transfers.push(tr.transfer_id);
                }
                TransferJournalStatus::Aborted {
                    restored_zone,
                    epoch,
                    ..
                } => {
                    if transfer_is_latest {
                        let aborted_state = HandoffState::TransferAborted {
                            transfer_id: tr.transfer_id.clone(),
                            restored_zone,
                            epoch,
                        };
                        let mut restored_snap = tr.frozen_state.clone();
                        restored_snap.zone_id = restored_zone;
                        restored_snap.epoch = epoch;

                        coord.players.insert(
                            tr.player_id.clone(),
                            PlayerHandoffRecord {
                                player_id: tr.player_id.clone(),
                                state: aborted_state,
                                snapshot: restored_snap,
                                last_handoff_ms: None,
                            },
                        );
                        player_last_seq.insert(tr.player_id.clone(), tr.last_seq);
                    }
                    coord.transfers.insert(
                        tr.transfer_id.clone(),
                        TransferResolution::Aborted {
                            restored_zone,
                            epoch,
                        },
                    );
                    previously_aborted_transfers.push(tr.transfer_id);
                }
            }
        }

        // Only enable session admission after all unresolved journal records are durably settled.
        coord.sessions_admitted = true;

        let summary = HandoffRecoverySummary {
            aborted_intents,
            committed_transfers,
            previously_aborted_transfers,
            restored_players: coord.players.len(),
            wal_records_replayed: report.wal_records_replayed,
        };
        Ok((coord, summary))
    }

    /// Returns whether startup recovery is complete and sessions may be admitted.
    pub fn sessions_admitted(&self) -> bool {
        self.sessions_admitted
    }

    /// Returns the per-zone in-flight staging pool capacity.
    pub fn max_inflight_per_zone(&self) -> usize {
        self.max_inflight_per_zone
    }

    /// Returns the number of currently reserved staging slots for destination `zone_id`.
    pub fn inflight_count_for_zone(&self, zone_id: ZoneId) -> usize {
        self.staging_pools.get(&zone_id).map_or(0, BTreeSet::len)
    }

    /// Admits a player into `zone` at `epoch` as [`HandoffState::Active`].
    pub fn admit_player(
        &mut self,
        snapshot: FrozenPlayerSnapshot,
    ) -> Result<&PlayerHandoffRecord, HandoffError> {
        if !self.sessions_admitted {
            return Err(HandoffError::SessionsNotAdmitted);
        }
        if let Some(existing) = self.players.get(&snapshot.player_id) {
            let zone = existing
                .state
                .authoritative_route()
                .map(|(z, _)| z)
                .unwrap_or(existing.snapshot.zone_id);
            return Err(HandoffError::PlayerAlreadyRegistered {
                player_id: snapshot.player_id,
                zone,
            });
        }
        let player_id = snapshot.player_id.clone();
        let zone = snapshot.zone_id;
        let epoch = snapshot.epoch;
        let record = PlayerHandoffRecord {
            player_id: player_id.clone(),
            state: HandoffState::Active { zone, epoch },
            snapshot,
            last_handoff_ms: None,
        };
        self.players.insert(player_id.clone(), record);
        Ok(&self.players[&player_id])
    }

    /// Returns the current [`HandoffState`] for `player_id`.
    pub fn player_state(&self, player_id: &str) -> Option<&HandoffState> {
        self.players.get(player_id).map(|r| &r.state)
    }

    /// Returns the authoritative `(zone, epoch)` for `player_id`, or `None` if frozen/missing.
    pub fn authoritative_route(&self, player_id: &str) -> Option<(ZoneId, u64)> {
        self.players
            .get(player_id)
            .and_then(|r| r.state.authoritative_route())
    }

    /// Returns the full [`PlayerHandoffRecord`] for `player_id`.
    pub fn player_record(&self, player_id: &str) -> Option<&PlayerHandoffRecord> {
        self.players.get(player_id)
    }

    /// Returns sorted player IDs whose authoritative owner is currently `zone_id`.
    /// Players frozen in `TransferIntent` have NO active zone owner until committed or aborted.
    pub fn owners_in_zone(&self, zone_id: ZoneId) -> Vec<String> {
        self.players
            .values()
            .filter(|rec| rec.state.authoritative_route().is_some_and(|(z, _)| z == zone_id))
            .map(|rec| rec.player_id.clone())
            .collect()
    }

    /// Counts how many zones currently claim authoritative ownership of `player_id` (always 0 or 1).
    pub fn ownership_count(&self, player_id: &str) -> usize {
        self.authoritative_route(player_id).map_or(0, |_| 1)
    }

    /// Validates that a zone command targeting `(zone, epoch)` is permitted for `player_id`.
    ///
    /// Rejects commands for frozen players (`PlayerFrozenInTransfer`) and rejects any
    /// stale-epoch or wrong-zone command (`StaleEpoch`).
    pub fn validate_zone_command(
        &self,
        player_id: &str,
        zone: ZoneId,
        epoch: u64,
    ) -> Result<(), HandoffError> {
        if !self.sessions_admitted {
            return Err(HandoffError::SessionsNotAdmitted);
        }
        let rec = self
            .players
            .get(player_id)
            .ok_or_else(|| HandoffError::PlayerNotFound(player_id.to_string()))?;

        match &rec.state {
            HandoffState::TransferIntent {
                transfer_id,
                from_zone,
                to_zone,
                ..
            } => Err(HandoffError::PlayerFrozenInTransfer {
                player_id: player_id.to_string(),
                transfer_id: transfer_id.clone(),
                from_zone: *from_zone,
                to_zone: *to_zone,
            }),
            state => {
                let (expected_zone, expected_epoch) = state
                    .authoritative_route()
                    .expect("non-intent state always has authoritative route");
                if zone != expected_zone || epoch != expected_epoch {
                    return Err(HandoffError::StaleEpoch {
                        player_id: player_id.to_string(),
                        expected_zone,
                        expected_epoch,
                        got_zone: zone,
                        got_epoch: epoch,
                    });
                }
                Ok(())
            }
        }
    }

    /// Evaluates signed border hysteresis for `player_id` against border `(zone_a, zone_b)`.
    pub fn evaluate_player_border(
        &self,
        player_id: &str,
        zone_a: ZoneId,
        zone_b: ZoneId,
        signed_distance_m: f32,
        now_ms: u64,
    ) -> Result<BorderHysteresisDecision, HandoffError> {
        let rec = self
            .players
            .get(player_id)
            .ok_or_else(|| HandoffError::PlayerNotFound(player_id.to_string()))?;
        let Some((current_zone, _)) = rec.state.authoritative_route() else {
            if let HandoffState::TransferIntent {
                transfer_id,
                from_zone,
                to_zone,
                ..
            } = &rec.state
            {
                return Err(HandoffError::PlayerFrozenInTransfer {
                    player_id: player_id.to_string(),
                    transfer_id: transfer_id.clone(),
                    from_zone: *from_zone,
                    to_zone: *to_zone,
                });
            }
            return Ok(BorderHysteresisDecision::Stay);
        };
        Ok(evaluate_border_hysteresis(
            current_zone,
            zone_a,
            zone_b,
            signed_distance_m,
            now_ms,
            rec.last_handoff_ms,
        ))
    }

    /// Step 1 of cross-zone handoff:
    /// 1. Validates session admission, non-duplicate `transfer_id`, matching `(from_zone, expected_epoch)`,
    ///    and 2,000 ms post-handoff cooldown.
    /// 2. Checks destination zone `to_zone`'s fixed staging pool (`MAX_INFLIGHT_HANDOFFS_PER_ZONE = 64`).
    ///    If full, refuses cleanly BEFORE freezing or writing WAL — player remains Active in A.
    /// 3. Freezes player in A, reserves staging slot in B, and durably fsyncs
    ///    [`PersistMutation::TransferIntent`] via `wal.commit_durable(...)`.
    #[allow(clippy::too_many_arguments)]
    pub async fn begin_transfer_intent(
        &mut self,
        transfer_id: impl Into<String>,
        player_id: impl Into<String>,
        from_zone: ZoneId,
        to_zone: ZoneId,
        expected_epoch: u64,
        mut frozen_state: FrozenPlayerSnapshot,
        now_ms: u64,
        wal: &WriteAheadStore,
    ) -> Result<HandoffState, HandoffError> {
        if !self.sessions_admitted {
            return Err(HandoffError::SessionsNotAdmitted);
        }
        let transfer_id = transfer_id.into();
        let player_id = player_id.into();

        if from_zone == to_zone {
            return Err(HandoffError::SameZoneHandoff {
                player_id,
                zone: from_zone,
            });
        }
        if self.transfers.contains_key(&transfer_id) {
            return Err(HandoffError::DuplicateTransferId(transfer_id));
        }

        // Validate player is active at (from_zone, expected_epoch) and not already frozen.
        self.validate_zone_command(&player_id, from_zone, expected_epoch)?;

        // Check cooldown from previous committed handoff.
        if let Some(last_ms) = self.players[&player_id].last_handoff_ms {
            let elapsed = now_ms.saturating_sub(last_ms);
            if elapsed < HANDOFF_COOLDOWN_MS {
                return Err(HandoffError::CooldownActive {
                    player_id,
                    remaining_ms: HANDOFF_COOLDOWN_MS - elapsed,
                });
            }
        }

        // Bounded Reserved Capacity check BEFORE freezing or journaling!
        let inflight = self.inflight_count_for_zone(to_zone);
        if inflight >= self.max_inflight_per_zone {
            return Err(HandoffError::DestinationStagingPoolFull {
                player_id,
                from_zone,
                to_zone,
                in_flight: inflight,
                capacity: self.max_inflight_per_zone,
            });
        }

        frozen_state.player_id = player_id.clone();
        frozen_state.zone_id = from_zone;
        frozen_state.epoch = expected_epoch;

        // Durably journal TransferIntent (Class B fsync) before marking intent live.
        wal.commit_durable(PersistMutation::TransferIntent {
            transfer_id: transfer_id.clone(),
            player_id: player_id.clone(),
            from_zone,
            to_zone,
            epoch: expected_epoch,
            frozen_state: frozen_state.clone(),
        })
        .await?;

        // Reserve destination staging slot and freeze origin state.
        self.staging_pools
            .entry(to_zone)
            .or_default()
            .insert(transfer_id.clone());

        let intent_state = HandoffState::TransferIntent {
            transfer_id: transfer_id.clone(),
            from_zone,
            to_zone,
            epoch: expected_epoch,
            frozen_state: frozen_state.clone(),
        };

        let rec = self.players.get_mut(&player_id).expect("validated above");
        rec.state = intent_state.clone();
        rec.snapshot = frozen_state;
        self.transfers.insert(
            transfer_id,
            TransferResolution::Pending {
                player_id: player_id.clone(),
            },
        );

        Ok(intent_state)
    }

    /// Step 2a (Mutually Exclusive with Abort): durably commits `transfer_id` to `(B, epoch + 1)`.
    ///
    /// Releases B's staging slot, appends `PersistMutation::TransferCommitted` (Class B fsync),
    /// discards origin A, and routes all future commands strictly to `(B, epoch + 1)`.
    pub async fn commit_transfer(
        &mut self,
        transfer_id: &str,
        now_ms: u64,
        wal: &WriteAheadStore,
    ) -> Result<HandoffState, HandoffError> {
        let player_id = match self.transfers.get(transfer_id) {
            Some(TransferResolution::Pending { player_id }) => player_id.clone(),
            Some(TransferResolution::Committed {
                new_zone,
                new_epoch,
            }) => {
                return Err(HandoffError::AlreadyCommitted {
                    transfer_id: transfer_id.to_string(),
                    new_zone: *new_zone,
                    new_epoch: *new_epoch,
                });
            }
            Some(TransferResolution::Aborted {
                restored_zone,
                epoch,
            }) => {
                return Err(HandoffError::AlreadyAborted {
                    transfer_id: transfer_id.to_string(),
                    restored_zone: *restored_zone,
                    epoch: *epoch,
                });
            }
            None => return Err(HandoffError::TransferNotPending(transfer_id.to_string())),
        };

        let (from_zone, to_zone, epoch, frozen_state) = match &self.players[&player_id].state {
            HandoffState::TransferIntent {
                transfer_id: tid,
                from_zone,
                to_zone,
                epoch,
                frozen_state,
            } if tid == transfer_id => (*from_zone, *to_zone, *epoch, frozen_state.clone()),
            _ => return Err(HandoffError::TransferNotPending(transfer_id.to_string())),
        };

        let new_epoch = epoch + 1;

        // Durably commit to WAL BEFORE mutating in-memory ownership.
        wal.commit_durable(PersistMutation::TransferCommitted {
            transfer_id: transfer_id.to_string(),
            player_id: player_id.clone(),
            from_zone,
            new_zone: to_zone,
            new_epoch,
        })
        .await?;

        if let Some(pool) = self.staging_pools.get_mut(&to_zone) {
            pool.remove(transfer_id);
        }

        let committed_state = HandoffState::TransferCommitted {
            transfer_id: transfer_id.to_string(),
            new_zone: to_zone,
            new_epoch,
        };

        let mut updated_snap = frozen_state;
        updated_snap.zone_id = to_zone;
        updated_snap.epoch = new_epoch;

        let rec = self.players.get_mut(&player_id).expect("validated above");
        rec.state = committed_state.clone();
        rec.snapshot = updated_snap;
        rec.last_handoff_ms = Some(now_ms);

        self.transfers.insert(
            transfer_id.to_string(),
            TransferResolution::Committed {
                new_zone: to_zone,
                new_epoch,
            },
        );

        Ok(committed_state)
    }

    /// Step 2b (Mutually Exclusive with Commit): explicitly and durably aborts `transfer_id`,
    /// restoring origin zone A from `frozen_state` at `epoch`.
    ///
    /// Origin zone A is NEVER unfrozen without persisting this explicit `TransferAborted` record.
    pub async fn abort_transfer(
        &mut self,
        transfer_id: &str,
        reason: impl Into<String>,
        wal: &WriteAheadStore,
    ) -> Result<HandoffState, HandoffError> {
        let player_id = match self.transfers.get(transfer_id) {
            Some(TransferResolution::Pending { player_id }) => player_id.clone(),
            Some(TransferResolution::Committed {
                new_zone,
                new_epoch,
            }) => {
                return Err(HandoffError::AlreadyCommitted {
                    transfer_id: transfer_id.to_string(),
                    new_zone: *new_zone,
                    new_epoch: *new_epoch,
                });
            }
            Some(TransferResolution::Aborted {
                restored_zone,
                epoch,
            }) => {
                return Err(HandoffError::AlreadyAborted {
                    transfer_id: transfer_id.to_string(),
                    restored_zone: *restored_zone,
                    epoch: *epoch,
                });
            }
            None => return Err(HandoffError::TransferNotPending(transfer_id.to_string())),
        };

        let (from_zone, to_zone, epoch, frozen_state) = match &self.players[&player_id].state {
            HandoffState::TransferIntent {
                transfer_id: tid,
                from_zone,
                to_zone,
                epoch,
                frozen_state,
            } if tid == transfer_id => (*from_zone, *to_zone, *epoch, frozen_state.clone()),
            _ => return Err(HandoffError::TransferNotPending(transfer_id.to_string())),
        };

        let reason = reason.into();

        // Durably record explicit TransferAborted BEFORE unfreezing origin A!
        wal.commit_durable(PersistMutation::TransferAborted {
            transfer_id: transfer_id.to_string(),
            player_id: player_id.clone(),
            restored_zone: from_zone,
            epoch,
            reason,
        })
        .await?;

        if let Some(pool) = self.staging_pools.get_mut(&to_zone) {
            pool.remove(transfer_id);
        }

        let aborted_state = HandoffState::TransferAborted {
            transfer_id: transfer_id.to_string(),
            restored_zone: from_zone,
            epoch,
        };

        let rec = self.players.get_mut(&player_id).expect("validated above");
        rec.state = aborted_state.clone();
        rec.snapshot = frozen_state;

        self.transfers.insert(
            transfer_id.to_string(),
            TransferResolution::Aborted {
                restored_zone: from_zone,
                epoch,
            },
        );

        Ok(aborted_state)
    }
}
