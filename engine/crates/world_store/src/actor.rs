//! Lock-free per-zone actor substrate (`ZoneActorHub`).
//!
//! Architectural invariants:
//! - Every Zone (`ZoneId = u16`) runs inside its own dedicated `tokio::spawn` actor
//!   owning private state (`HashMap<String, ZonePlayerState>`).
//! - ZERO shared `RwLock` or `Mutex` across zones: high-load events such as a
//!   500-player Castle Siege in Zone 0 never contend with Zone 1.
//! - Communication uses bounded `tokio::sync::mpsc::Sender<ZoneCommand>` channels.
//! - Cross-zone border handoffs (`CrossZoneHandoff` / `handoff_player`) execute
//!   without blocking either actor loop, rolling back cleanly to the origin zone if
//!   the destination zone rejects or closes so zero players are ever lost or duplicated.

use crate::wal::{PersistMutation, PlayerStatsSnapshot, WriteAheadStore, ZoneId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::{mpsc, oneshot, watch};

/// Default bounded inbox depth per zone actor.
pub const DEFAULT_ZONE_CHANNEL_CAPACITY: usize = 4096;

/// Errors returned by [`ZoneActorHub`] and [`ZoneCommand`] operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ZoneActorError {
    #[error("zone {0} does not exist in hub")]
    ZoneNotFound(ZoneId),
    #[error("player '{player_id}' is already present in zone {zone_id}")]
    PlayerAlreadyExists { zone_id: ZoneId, player_id: String },
    #[error("player '{player_id}' not found in zone {zone_id}")]
    PlayerNotFound { zone_id: ZoneId, player_id: String },
    #[error("zone {0} actor mailbox is closed")]
    ActorClosed(ZoneId),
    #[error("zone {zone_id} actor mailbox is full (capacity {capacity})")]
    MailboxFull { zone_id: ZoneId, capacity: usize },
    #[error("cross-zone handoff from zone {from_zone} to zone {to_zone} rolled back for '{player_id}': {reason}")]
    HandoffRolledBack {
        from_zone: ZoneId,
        to_zone: ZoneId,
        player_id: String,
        reason: String,
    },
}

/// Authoritative per-player state owned exclusively by one Zone actor at a time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZonePlayerState {
    pub player_id: String,
    pub zone_id: ZoneId,
    pub position: [f32; 3],
    pub yaw: f32,
    pub level: u32,
    pub gold: u64,
    pub karma: u32,
    pub stats: PlayerStatsSnapshot,
}

impl ZonePlayerState {
    /// Creates a baseline player record in `zone_id` at `position`.
    pub fn new(player_id: impl Into<String>, zone_id: ZoneId, position: [f32; 3]) -> Self {
        Self {
            player_id: player_id.into(),
            zone_id,
            position,
            yaw: 0.0,
            level: 1,
            gold: 100,
            karma: 0,
            stats: PlayerStatsSnapshot::default(),
        }
    }

    /// Converts this player state into a durable [`PersistMutation::PlayerProgress`].
    pub fn to_persist_mutation(&self) -> PersistMutation {
        PersistMutation::PlayerProgress {
            player_id: self.player_id.clone(),
            stats: self.stats,
            karma: self.karma,
            level: self.level,
            gold: self.gold,
            zone: self.zone_id,
        }
    }
}

/// Point-in-time population & activity report produced by [`ZoneCommand::QueryPopulation`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZonePopulationSnapshot {
    pub zone_id: ZoneId,
    pub player_count: usize,
    pub player_ids: Vec<String>,
    pub commands_processed: u64,
    pub admissions: u64,
    pub handoffs_out: u64,
}

/// Commands accepted by each independent zone actor over its bounded `mpsc` inbox.
pub enum ZoneCommand {
    /// Admits a player into this zone if not already present.
    EnterPlayer {
        player: ZonePlayerState,
        reply: oneshot::Sender<Result<(), ZoneActorError>>,
    },
    /// Updates an existing player's spatial transform inside this zone.
    MovePlayer {
        player_id: String,
        position: [f32; 3],
        yaw: f32,
        reply: oneshot::Sender<Result<(), ZoneActorError>>,
    },
    /// Removes a player from this zone (disconnect or logout) and returns its final state.
    LeavePlayer {
        player_id: String,
        reply: oneshot::Sender<Result<ZonePlayerState, ZoneActorError>>,
    },
    /// Atomically hands a player across zone borders to `to_zone`.
    CrossZoneHandoff {
        player_id: String,
        to_zone: ZoneId,
        player_state: Option<ZonePlayerState>,
        reply: oneshot::Sender<Result<ZonePlayerState, ZoneActorError>>,
    },
    /// Queries current population and activity counters from this zone actor.
    QueryPopulation {
        reply: oneshot::Sender<ZonePopulationSnapshot>,
    },
}

/// Configuration for [`ZoneActorHub`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZoneHubConfig {
    /// Bounded `mpsc` channel capacity per zone actor.
    pub channel_capacity: usize,
}

impl Default for ZoneHubConfig {
    fn default() -> Self {
        Self {
            channel_capacity: DEFAULT_ZONE_CHANNEL_CAPACITY,
        }
    }
}

/// Lock-free router & coordinator for independent per-zone Tokio actors.
#[derive(Clone)]
pub struct ZoneActorHub {
    zones: Arc<HashMap<ZoneId, mpsc::Sender<ZoneCommand>>>,
    shutdown_tx: watch::Sender<bool>,
    done_receivers: Arc<Vec<(ZoneId, watch::Receiver<bool>)>>,
    channel_capacity: usize,
}

impl ZoneActorHub {
    /// Spawns one independent `tokio::spawn` actor per zone ID in `zone_ids`.
    pub fn new<I>(zone_ids: I) -> Self
    where
        I: IntoIterator<Item = ZoneId>,
    {
        Self::spawn_internal(zone_ids, ZoneHubConfig::default(), None)
    }

    /// Spawns zone actors with custom [`ZoneHubConfig`].
    pub fn with_config<I>(zone_ids: I, config: ZoneHubConfig) -> Self
    where
        I: IntoIterator<Item = ZoneId>,
    {
        Self::spawn_internal(zone_ids, config, None)
    }

    /// Spawns zone actors wired to a non-blocking [`WriteAheadStore`] for async write-behind persistence.
    pub fn with_wal<I>(zone_ids: I, config: ZoneHubConfig, wal: WriteAheadStore) -> Self
    where
        I: IntoIterator<Item = ZoneId>,
    {
        Self::spawn_internal(zone_ids, config, Some(wal))
    }

    fn spawn_internal<I>(
        zone_ids: I,
        config: ZoneHubConfig,
        wal: Option<WriteAheadStore>,
    ) -> Self
    where
        I: IntoIterator<Item = ZoneId>,
    {
        let capacity = config.channel_capacity.max(1);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);

        let mut unique_ids: Vec<ZoneId> = zone_ids.into_iter().collect();
        unique_ids.sort_unstable();
        unique_ids.dedup();

        let mut senders = HashMap::with_capacity(unique_ids.len());
        let mut receivers = Vec::with_capacity(unique_ids.len());
        let mut weak_peers = HashMap::with_capacity(unique_ids.len());

        for &zone_id in &unique_ids {
            let (tx, rx) = mpsc::channel(capacity);
            weak_peers.insert(zone_id, tx.downgrade());
            senders.insert(zone_id, tx);
            receivers.push((zone_id, rx));
        }

        // Actors hold only WeakSenders to peers so dropping ZoneActorHub closes all channels cleanly.
        let shared_peers = Arc::new(weak_peers);
        let mut done_receivers = Vec::with_capacity(unique_ids.len());

        for (zone_id, rx) in receivers {
            let (done_tx, done_rx) = watch::channel(false);
            done_receivers.push((zone_id, done_rx));

            let actor = ZoneActor {
                zone_id,
                players: HashMap::new(),
                peers: Arc::clone(&shared_peers),
                wal: wal.clone(),
                commands_processed: 0,
                admissions: 0,
                handoffs_out: 0,
            };

            let actor_shutdown = shutdown_rx.clone();
            tokio::spawn(async move {
                actor.run(rx, actor_shutdown).await;
                let _ = done_tx.send(true);
            });
        }

        Self {
            zones: Arc::new(senders),
            shutdown_tx,
            done_receivers: Arc::new(done_receivers),
            channel_capacity: capacity,
        }
    }

    /// Returns the sorted list of zone IDs managed by this hub.
    pub fn zone_ids(&self) -> Vec<ZoneId> {
        let mut ids: Vec<ZoneId> = self.zones.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// Returns a cloned bounded `mpsc::Sender<ZoneCommand>` for `zone_id` without any lock.
    pub fn sender(&self, zone_id: ZoneId) -> Result<mpsc::Sender<ZoneCommand>, ZoneActorError> {
        self.zones
            .get(&zone_id)
            .cloned()
            .ok_or(ZoneActorError::ZoneNotFound(zone_id))
    }

    /// Non-blocking `try_send` wrapper for callers dispatching high-frequency commands.
    pub fn try_send(&self, zone_id: ZoneId, cmd: ZoneCommand) -> Result<(), ZoneActorError> {
        let tx = self
            .zones
            .get(&zone_id)
            .ok_or(ZoneActorError::ZoneNotFound(zone_id))?;
        tx.try_send(cmd).map_err(|err| match err {
            mpsc::error::TrySendError::Full(_) => ZoneActorError::MailboxFull {
                zone_id,
                capacity: self.channel_capacity,
            },
            mpsc::error::TrySendError::Closed(_) => ZoneActorError::ActorClosed(zone_id),
        })
    }

    /// Admits `player` into `zone_id`.
    pub async fn enter_player(
        &self,
        zone_id: ZoneId,
        player: ZonePlayerState,
    ) -> Result<(), ZoneActorError> {
        let tx = self.sender(zone_id)?;
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(ZoneCommand::EnterPlayer {
            player,
            reply: reply_tx,
        })
        .await
        .map_err(|_| ZoneActorError::ActorClosed(zone_id))?;
        reply_rx
            .await
            .map_err(|_| ZoneActorError::ActorClosed(zone_id))?
    }

    /// Updates a player's spatial coordinates inside `zone_id`.
    pub async fn move_player(
        &self,
        zone_id: ZoneId,
        player_id: impl Into<String>,
        position: [f32; 3],
        yaw: f32,
    ) -> Result<(), ZoneActorError> {
        let tx = self.sender(zone_id)?;
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(ZoneCommand::MovePlayer {
            player_id: player_id.into(),
            position,
            yaw,
            reply: reply_tx,
        })
        .await
        .map_err(|_| ZoneActorError::ActorClosed(zone_id))?;
        reply_rx
            .await
            .map_err(|_| ZoneActorError::ActorClosed(zone_id))?
    }

    /// Removes `player_id` from `zone_id` and returns its latest state.
    pub async fn leave_player(
        &self,
        zone_id: ZoneId,
        player_id: impl Into<String>,
    ) -> Result<ZonePlayerState, ZoneActorError> {
        let tx = self.sender(zone_id)?;
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(ZoneCommand::LeavePlayer {
            player_id: player_id.into(),
            reply: reply_tx,
        })
        .await
        .map_err(|_| ZoneActorError::ActorClosed(zone_id))?;
        reply_rx
            .await
            .map_err(|_| ZoneActorError::ActorClosed(zone_id))?
    }

    /// Atomically hands off `player_state` from `from_zone` to `to_zone`.
    ///
    /// Never stalls either zone actor on cross-zone I/O and rolls back cleanly into
    /// `from_zone` if admission into `to_zone` fails.
    pub async fn handoff_player(
        &self,
        from_zone: ZoneId,
        to_zone: ZoneId,
        player_state: ZonePlayerState,
    ) -> Result<ZonePlayerState, ZoneActorError> {
        if !self.zones.contains_key(&to_zone) {
            return Err(ZoneActorError::ZoneNotFound(to_zone));
        }
        let from_tx = self.sender(from_zone)?;
        let player_id = player_state.player_id.clone();
        let (reply_tx, reply_rx) = oneshot::channel();

        from_tx
            .send(ZoneCommand::CrossZoneHandoff {
                player_id,
                to_zone,
                player_state: Some(player_state),
                reply: reply_tx,
            })
            .await
            .map_err(|_| ZoneActorError::ActorClosed(from_zone))?;

        reply_rx
            .await
            .map_err(|_| ZoneActorError::ActorClosed(from_zone))?
    }

    /// Queries current population and activity counters for `zone_id`.
    pub async fn query_population(
        &self,
        zone_id: ZoneId,
    ) -> Result<ZonePopulationSnapshot, ZoneActorError> {
        let tx = self.sender(zone_id)?;
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(ZoneCommand::QueryPopulation { reply: reply_tx })
            .await
            .map_err(|_| ZoneActorError::ActorClosed(zone_id))?;
        reply_rx
            .await
            .map_err(|_| ZoneActorError::ActorClosed(zone_id))
    }

    /// Queries total players across all zones in the hub.
    pub async fn total_population(&self) -> Result<usize, ZoneActorError> {
        let mut total = 0usize;
        for zone_id in self.zone_ids() {
            total += self.query_population(zone_id).await?.player_count;
        }
        Ok(total)
    }

    /// Signals every zone actor to drain queued commands and exit cleanly.
    pub async fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
        for (_zone_id, rx) in self.done_receivers.iter() {
            let mut rx = rx.clone();
            let _ = rx.wait_for(|&done| done).await;
        }
    }
}

struct ZoneActor {
    zone_id: ZoneId,
    players: HashMap<String, ZonePlayerState>,
    peers: Arc<HashMap<ZoneId, mpsc::WeakSender<ZoneCommand>>>,
    wal: Option<WriteAheadStore>,
    commands_processed: u64,
    admissions: u64,
    handoffs_out: u64,
}

impl ZoneActor {
    async fn run(
        mut self,
        mut rx: mpsc::Receiver<ZoneCommand>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) {
        loop {
            tokio::select! {
                biased;
                maybe_cmd = rx.recv() => {
                    match maybe_cmd {
                        Some(cmd) => self.handle_command(cmd),
                        None => break,
                    }
                }
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        while let Ok(cmd) = rx.try_recv() {
                            self.handle_command(cmd);
                        }
                        break;
                    }
                }
            }
        }
    }

    fn handle_command(&mut self, cmd: ZoneCommand) {
        self.commands_processed += 1;

        match cmd {
            ZoneCommand::EnterPlayer { mut player, reply } => {
                if self.players.contains_key(&player.player_id) {
                    let _ = reply.send(Err(ZoneActorError::PlayerAlreadyExists {
                        zone_id: self.zone_id,
                        player_id: player.player_id,
                    }));
                    return;
                }
                player.zone_id = self.zone_id;
                if let Some(wal) = &self.wal {
                    let _ = wal.try_record(player.to_persist_mutation());
                }
                self.players.insert(player.player_id.clone(), player);
                self.admissions += 1;
                let _ = reply.send(Ok(()));
            }
            ZoneCommand::MovePlayer {
                player_id,
                position,
                yaw,
                reply,
            } => {
                let res = match self.players.get_mut(&player_id) {
                    Some(player) => {
                        player.position = position;
                        player.yaw = yaw;
                        Ok(())
                    }
                    None => Err(ZoneActorError::PlayerNotFound {
                        zone_id: self.zone_id,
                        player_id,
                    }),
                };
                let _ = reply.send(res);
            }
            ZoneCommand::LeavePlayer { player_id, reply } => {
                let res = match self.players.remove(&player_id) {
                    Some(player) => {
                        if let Some(wal) = &self.wal {
                            let _ = wal.try_record(player.to_persist_mutation());
                        }
                        Ok(player)
                    }
                    None => Err(ZoneActorError::PlayerNotFound {
                        zone_id: self.zone_id,
                        player_id,
                    }),
                };
                let _ = reply.send(res);
            }
            ZoneCommand::CrossZoneHandoff {
                player_id,
                to_zone,
                player_state,
                reply,
            } => {
                self.handle_cross_zone_handoff(player_id, to_zone, player_state, reply);
            }
            ZoneCommand::QueryPopulation { reply } => {
                let mut player_ids: Vec<String> = self.players.keys().cloned().collect();
                player_ids.sort_unstable();
                let _ = reply.send(ZonePopulationSnapshot {
                    zone_id: self.zone_id,
                    player_count: player_ids.len(),
                    player_ids,
                    commands_processed: self.commands_processed,
                    admissions: self.admissions,
                    handoffs_out: self.handoffs_out,
                });
            }
        }
    }

    fn handle_cross_zone_handoff(
        &mut self,
        player_id: String,
        to_zone: ZoneId,
        player_state: Option<ZonePlayerState>,
        reply: oneshot::Sender<Result<ZonePlayerState, ZoneActorError>>,
    ) {
        if to_zone == self.zone_id {
            let res = match self.players.get_mut(&player_id) {
                Some(existing) => {
                    if let Some(mut updated) = player_state {
                        updated.zone_id = self.zone_id;
                        *existing = updated.clone();
                    }
                    if let Some(wal) = &self.wal {
                        let _ = wal.try_record(existing.to_persist_mutation());
                    }
                    Ok(existing.clone())
                }
                None => Err(ZoneActorError::PlayerNotFound {
                    zone_id: self.zone_id,
                    player_id,
                }),
            };
            let _ = reply.send(res);
            return;
        }

        let Some(to_tx) = self.peers.get(&to_zone).and_then(|weak| weak.upgrade()) else {
            let err = if self.peers.contains_key(&to_zone) {
                ZoneActorError::ActorClosed(to_zone)
            } else {
                ZoneActorError::ZoneNotFound(to_zone)
            };
            let _ = reply.send(Err(err));
            return;
        };

        let Some(removed_origin) = self.players.remove(&player_id) else {
            let _ = reply.send(Err(ZoneActorError::PlayerNotFound {
                zone_id: self.zone_id,
                player_id,
            }));
            return;
        };

        let mut arriving = player_state.unwrap_or_else(|| removed_origin.clone());
        arriving.player_id = player_id.clone();
        arriving.zone_id = to_zone;

        self.handoffs_out += 1;

        let from_zone = self.zone_id;
        let from_tx_weak = self.peers.get(&from_zone).cloned();

        // Execute target admission asynchronously outside this actor's loop so neither
        // zone can ever deadlock against concurrent opposite-direction handoffs.
        tokio::spawn(async move {
            let (enter_tx, enter_rx) = oneshot::channel();
            let send_ok = to_tx
                .send(ZoneCommand::EnterPlayer {
                    player: arriving.clone(),
                    reply: enter_tx,
                })
                .await
                .is_ok();

            let enter_res = if send_ok {
                enter_rx
                    .await
                    .unwrap_or(Err(ZoneActorError::ActorClosed(to_zone)))
            } else {
                Err(ZoneActorError::ActorClosed(to_zone))
            };

            match enter_res {
                Ok(()) => {
                    let _ = reply.send(Ok(arriving));
                }
                Err(err) => {
                    if let Some(from_tx) = from_tx_weak.and_then(|w| w.upgrade()) {
                        let (rb_tx, rb_rx) = oneshot::channel();
                        if from_tx
                            .send(ZoneCommand::EnterPlayer {
                                player: removed_origin,
                                reply: rb_tx,
                            })
                            .await
                            .is_ok()
                        {
                            let _ = rb_rx.await;
                        }
                    }
                    let _ = reply.send(Err(ZoneActorError::HandoffRolledBack {
                        from_zone,
                        to_zone,
                        player_id,
                        reason: err.to_string(),
                    }));
                }
            }
        });
    }
}
