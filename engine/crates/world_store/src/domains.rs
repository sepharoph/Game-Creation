//! 4 Independent Domain Actors & Lock-Free [`RealmDomainHub`].
//!
//! Eliminates the single-mailbox siege bottleneck by isolating realm state into 4
//! independent `tokio::spawn` actors communicating over bounded `tokio::sync::mpsc`
//! channels with ZERO shared `RwLock` or `Mutex`:
//! 1. [`EconomyActor`] (**Single Authoritative Custody Writer**): owns gold balances,
//!    unequipped auctionable item custody, escrow, single-WAL-record atomic `list_item`
//!    & `settle_auction` (buyer debit + seller credit + patron-paid castle tax credit +
//!    custody transfer + listing closure), account-scoped idempotency, and castle tax
//!    beneficiary updates ordered in the same single commit stream.
//! 2. [`CastleGuildActor`]: enforces the 1-castle-per-guild hard cap, alliances, and
//!    siege flips emitting `UpdateCastleBeneficiary` directly to `EconomyActor`.
//! 3. [`CompetitiveActor`]: owns 5,000-start Tavern ELO ratings, zero-stat rating skin
//!    unlocks, and Level 60 Olympiad bouts.
//! 4. [`HousingEstatesActor`]: enforces the 10,000-gold / 40-slot safe-zone Town Banker
//!    hard cap, unlimited-gold estate safes, and hidden-tier anti-scouting guards.

use crate::wal::{
    hash_serializable_payload, recover_from_dir, IdempotencyEntry, IdempotencyLedger,
    IdempotencyLookup, ItemCustodyOwner, PersistMutation, WalError, WorldSnapshot,
    WriteAheadStore,
};
pub use crate::wal::GuardTier;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use thiserror::Error;
use tokio::sync::{mpsc, oneshot, watch};

/// Alias allowing economy callers to reference `EconomyError::Overflow` directly.
pub type EconomyError = DomainError;

/// Sentinel viewer ID used only by legacy viewer-less `RevealGuardInCombat` calls.
const LEGACY_COMBAT_VIEWER_ID: u64 = 0;

/// Default bounded mailbox depth for each independent domain actor.
pub const DEFAULT_DOMAIN_CHANNEL_CAPACITY: usize = 4096;

/// Maximum patron-paid castle tax rate (`0..=15%`).
pub const MAX_CASTLE_TAX_RATE_PERCENT: u8 = 15;

/// Starting Chess-style Tavern ELO rating in Veldris.
pub const TAVERN_STARTING_ELO: u32 = 5_000;

/// Rating skin ELO milestones (purely cosmetic, zero stat bonus),
/// unified with `tavern_games::skins` (`5000 / 5400 / 5800 / 6200`).
pub const RATING_SKIN_MILESTONES: &[(u32, &str)] = &[
    (5_000, "silver_crest_cardback"),
    (5_400, "gilded_veldris_cloak"),
    (5_800, "mythril_tactician_aura"),
    (6_200, "sovereign_chronicle_mantle"),
];

/// Minimum character level required to enter Olympiad bouts.
pub const OLYMPIAD_MIN_LEVEL: u32 = 60;
/// Starting Olympiad cycle points per contender.
pub const OLYMPIAD_STARTING_POINTS: u32 = 18;
/// Minimum wins in a cycle required for Olympiad Hero eligibility.
pub const OLYMPIAD_MIN_WINS_FOR_HERO: u32 = 9;

/// Safe-zone Town Banker hard gold cap.
pub const TOWN_BANKER_GOLD_CAP: u64 = 10_000;
/// Safe-zone Town Banker hard item slot cap.
pub const TOWN_BANKER_SLOT_CAP: usize = 40;

/// Errors returned by domain actors and [`RealmDomainHub`].
#[derive(Debug, Error)]
pub enum DomainError {
    #[error("domain actor '{0}' mailbox is closed")]
    ActorClosed(&'static str),
    #[error("domain actor '{actor}' mailbox is full (capacity {capacity})")]
    MailboxFull {
        actor: &'static str,
        capacity: usize,
    },
    #[error("account '{account_id}' has insufficient gold: available {available}, required {required}")]
    InsufficientGold {
        account_id: String,
        available: u64,
        required: u64,
    },
    #[error("item '{0}' not found in authoritative economy custody")]
    ItemNotFound(String),
    #[error("item '{item_id}' is not owned by '{expected_owner}' (current owner: {actual_owner:?})")]
    ItemNotOwned {
        item_id: String,
        expected_owner: String,
        actual_owner: ItemCustodyOwner,
    },
    #[error("item '{0}' is already registered in authoritative economy custody")]
    DuplicateItemId(String),
    #[error("auction listing '{0}' not found")]
    ListingNotFound(String),
    #[error("auction listing '{0}' already exists")]
    DuplicateListingId(String),
    #[error("auction listing '{0}' is already closed")]
    ListingClosed(String),
    #[error("invalid domain operation: {0}")]
    InvalidOperation(String),
    #[error(
        "idempotency conflict for account '{account_id}' op '{op_id}': existing payload hash {expected_hash:#018x}, attempted {actual_hash:#018x}"
    )]
    IdempotencyConflict {
        account_id: String,
        op_id: String,
        expected_hash: u64,
        actual_hash: u64,
    },
    #[error(
        "stale beneficiary epoch for castle '{castle_id}': current {current_epoch}, attempted {attempted_epoch}"
    )]
    StaleBeneficiaryEpoch {
        castle_id: String,
        current_epoch: u64,
        attempted_epoch: u64,
    },
    #[error("guild '{0}' not found")]
    GuildNotFound(String),
    #[error("guild '{0}' already exists")]
    DuplicateGuild(String),
    #[error("alliance '{0}' not found")]
    AllianceNotFound(String),
    #[error("alliance '{0}' already exists")]
    DuplicateAlliance(String),
    #[error("castle '{0}' not found")]
    CastleNotFound(String),
    #[error(
        "guild '{guild_id}' already holds castle '{existing_castle_id}' and cannot capture '{attempted_castle_id}' (max 1 castle per guild)"
    )]
    GuildAlreadyHoldsCastle {
        guild_id: String,
        existing_castle_id: String,
        attempted_castle_id: String,
    },
    #[error(
        "guild '{attacker_guild_id}' cannot siege allied guild '{defender_guild_id}' in alliance '{alliance_id}' for castle '{castle_id}'"
    )]
    AllyCannotSiegeAlly {
        attacker_guild_id: String,
        defender_guild_id: String,
        alliance_id: String,
        castle_id: String,
    },
    #[error("player '{player_id}' level {level} is below Olympiad minimum level {min_level}")]
    OlympiadLevelTooLow {
        player_id: String,
        level: u32,
        min_level: u32,
    },
    #[error("Olympiad contender '{0}' not registered")]
    ContenderNotFound(String),
    #[error(
        "town banker gold cap exceeded for '{player_id}': current {current} + {attempted_add} > cap {cap}"
    )]
    BankerGoldCapExceeded {
        player_id: String,
        current: u64,
        attempted_add: u64,
        cap: u64,
    },
    #[error("town banker 40-slot item cap exceeded for '{player_id}' (cap {cap})")]
    BankerItemSlotCapExceeded { player_id: String, cap: usize },
    #[error("estate '{0}' not found")]
    EstateNotFound(String),
    #[error("guard '{guard_id}' not found in estate '{estate_id}'")]
    GuardNotFound { estate_id: String, guard_id: String },
    #[error("arithmetic overflow: {0}")]
    Overflow(String),
    #[error("WAL persistence error: {0}")]
    Wal(#[from] WalError),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

// ============================================================================
// 1. EconomyActor — Single Authoritative Custody Writer
// ============================================================================

/// Computes exact patron-paid castle tax (`0..=15%`, half-up integer rounding).
/// Seller keeps 100% of `sale_price`; buyer pays `sale_price + tax_gold`; castle receives `tax_gold`.
pub fn compute_patron_castle_tax(sale_price: u64, tax_rate_percent: u8) -> (u64, u64) {
    let clamped = tax_rate_percent.min(MAX_CASTLE_TAX_RATE_PERCENT);
    let tax = ((sale_price as u128 * clamped as u128 + 50) / 100) as u64;
    let total_patron_paid = sale_price.saturating_add(tax);
    (tax, total_patron_paid)
}

/// Authoritative unequipped auctionable item tracked by [`EconomyActor`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustodyItem {
    pub item_id: String,
    pub item_name: String,
    pub owner: ItemCustodyOwner,
}

/// Authoritative auction listing tracked by [`EconomyActor`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuctionListing {
    pub listing_id: String,
    pub seller_id: String,
    pub item_id: String,
    pub item_name: String,
    pub price_gold: u64,
    pub castle_id: String,
    pub active: bool,
    pub buyer_id: Option<String>,
    pub castle_tax_gold: u64,
}

/// Castle tax beneficiary & treasury tracked inside [`EconomyActor`]'s single commit stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastleBeneficiaryState {
    pub castle_id: String,
    pub beneficiary_guild_id: Option<String>,
    pub tax_rate_percent: u8,
    pub epoch: u64,
    pub treasury_gold: u64,
}

/// Receipt returned by [`EconomyActor`] when an item is atomically listed in escrow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuctionListingReceipt {
    pub listing_id: String,
    pub seller_id: String,
    pub item_id: String,
    pub price_gold: u64,
    pub castle_id: String,
    pub wal_seq: u64,
    pub deduplicated: bool,
}

/// Receipt returned by [`EconomyActor`] when an auction settles in 1 atomic WAL record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuctionSettlementReceipt {
    pub listing_id: String,
    pub buyer_id: String,
    pub seller_id: String,
    pub item_id: String,
    pub sale_price_gold: u64,
    pub castle_id: String,
    pub beneficiary_guild_id: Option<String>,
    pub castle_tax_gold: u64,
    pub total_patron_paid: u64,
    pub seller_net_gold: u64,
    pub wal_seq: u64,
    pub deduplicated: bool,
}

/// Telemetry counters for [`EconomyActor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EconomyStats {
    pub commands_processed: u64,
    pub active_listings: usize,
    pub settled_listings: usize,
    pub tracked_items: usize,
    pub idempotency_entries: usize,
}

/// Commands accepted by [`EconomyActor`] over its bounded `mpsc` inbox.
pub enum EconomyCommand {
    CreditGold {
        account_id: String,
        op_id: String,
        amount_gold: u64,
        reply: oneshot::Sender<Result<u64, DomainError>>,
    },
    DebitGold {
        account_id: String,
        op_id: String,
        amount_gold: u64,
        reply: oneshot::Sender<Result<u64, DomainError>>,
    },
    /// Internal in-memory balance sync after another domain actor durably committed an atomic
    /// single-WAL-record mutation that already included `amount_gold` (e.g., `TavernMatchRecorded`).
    SyncAtomicRewardGold {
        account_id: String,
        amount_gold: u64,
        reply: oneshot::Sender<Result<u64, DomainError>>,
    },
    RegisterItem {
        owner_id: String,
        op_id: String,
        item_id: String,
        item_name: String,
        reply: oneshot::Sender<Result<CustodyItem, DomainError>>,
    },
    ListItem {
        seller_id: String,
        op_id: String,
        listing_id: String,
        item_id: String,
        price_gold: u64,
        castle_id: String,
        reply: oneshot::Sender<Result<AuctionListingReceipt, DomainError>>,
    },
    SettleAuction {
        buyer_id: String,
        op_id: String,
        listing_id: String,
        reply: oneshot::Sender<Result<AuctionSettlementReceipt, DomainError>>,
    },
    UpdateCastleBeneficiary {
        castle_id: String,
        beneficiary_guild_id: Option<String>,
        tax_rate_percent: u8,
        epoch: u64,
        reply: oneshot::Sender<Result<CastleBeneficiaryState, DomainError>>,
    },
    QueryBalance {
        account_id: String,
        reply: oneshot::Sender<u64>,
    },
    QueryItemCustody {
        item_id: String,
        reply: oneshot::Sender<Option<CustodyItem>>,
    },
    QueryListing {
        listing_id: String,
        reply: oneshot::Sender<Option<AuctionListing>>,
    },
    QueryCastleBeneficiary {
        castle_id: String,
        reply: oneshot::Sender<Option<CastleBeneficiaryState>>,
    },
    QueryStats {
        reply: oneshot::Sender<EconomyStats>,
    },
}

/// Single Authoritative Custody Writer actor for gold, unequipped item custody,
/// auctions, and ordered castle tax beneficiary updates.
pub struct EconomyActor {
    balances: HashMap<String, u64>,
    items: HashMap<String, CustodyItem>,
    listings: HashMap<String, AuctionListing>,
    castle_beneficiaries: HashMap<String, CastleBeneficiaryState>,
    idempotency: IdempotencyLedger,
    wal: Option<WriteAheadStore>,
    commands_processed: u64,
    local_seq: u64,
}

impl EconomyActor {
    /// Builds an [`EconomyActor`] pre-populated from a recovered [`WorldSnapshot`].
    pub fn from_snapshot(snapshot: &WorldSnapshot, wal: Option<WriteAheadStore>) -> Self {
        let mut balances = HashMap::new();
        for (acct, &bal) in &snapshot.account_gold {
            balances.insert(acct.clone(), bal);
        }
        let mut items = HashMap::new();
        for (id, rec) in &snapshot.item_custody {
            items.insert(
                id.clone(),
                CustodyItem {
                    item_id: rec.item_id.clone(),
                    item_name: rec.item_name.clone(),
                    owner: rec.owner.clone(),
                },
            );
        }
        let mut listings = HashMap::new();
        for (id, rec) in &snapshot.auction_listings {
            listings.insert(
                id.clone(),
                AuctionListing {
                    listing_id: rec.listing_id.clone(),
                    seller_id: rec.seller_id.clone(),
                    item_id: rec.item_id.clone(),
                    item_name: rec.item_name.clone(),
                    price_gold: rec.price_gold,
                    castle_id: rec.castle_id.clone(),
                    active: rec.active,
                    buyer_id: rec.buyer_id.clone(),
                    castle_tax_gold: rec.castle_tax_gold,
                },
            );
        }
        let mut castle_beneficiaries = HashMap::new();
        for (id, rec) in &snapshot.castle_beneficiaries {
            castle_beneficiaries.insert(
                id.clone(),
                CastleBeneficiaryState {
                    castle_id: rec.castle_id.clone(),
                    beneficiary_guild_id: rec.beneficiary_guild_id.clone(),
                    tax_rate_percent: rec.tax_rate_percent,
                    epoch: rec.epoch,
                    treasury_gold: rec.treasury_gold,
                },
            );
        }

        Self {
            balances,
            items,
            listings,
            castle_beneficiaries,
            idempotency: snapshot.idempotency_ledger.clone(),
            wal,
            commands_processed: 0,
            local_seq: snapshot.checkpoint_seq,
        }
    }

    async fn run(
        mut self,
        mut rx: mpsc::Receiver<EconomyCommand>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) {
        loop {
            tokio::select! {
                biased;
                maybe_cmd = rx.recv() => {
                    match maybe_cmd {
                        Some(cmd) => self.handle_command(cmd).await,
                        None => break,
                    }
                }
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        while let Ok(cmd) = rx.try_recv() {
                            self.handle_command(cmd).await;
                        }
                        break;
                    }
                }
            }
        }
    }

    fn next_local_seq(&mut self) -> u64 {
        self.local_seq += 1;
        self.local_seq
    }

    fn check_idempotency(
        &self,
        account_id: &str,
        op_id: &str,
        payload_hash: u64,
    ) -> Result<IdempotencyLookup, DomainError> {
        self.idempotency
            .check(account_id, op_id, payload_hash)
            .map_err(|err| match err {
                WalError::IdempotencyConflict {
                    account_id,
                    op_id,
                    expected_hash,
                    actual_hash,
                } => DomainError::IdempotencyConflict {
                    account_id,
                    op_id,
                    expected_hash,
                    actual_hash,
                },
                other => DomainError::Wal(other),
            })
    }

    async fn handle_command(&mut self, cmd: EconomyCommand) {
        self.commands_processed += 1;
        match cmd {
            EconomyCommand::CreditGold {
                account_id,
                op_id,
                amount_gold,
                reply,
            } => {
                let res = self.credit_gold(account_id, op_id, amount_gold).await;
                let _ = reply.send(res);
            }
            EconomyCommand::DebitGold {
                account_id,
                op_id,
                amount_gold,
                reply,
            } => {
                let res = self.debit_gold(account_id, op_id, amount_gold).await;
                let _ = reply.send(res);
            }
            EconomyCommand::SyncAtomicRewardGold {
                account_id,
                amount_gold,
                reply,
            } => {
                let res = self.sync_atomic_reward_gold(account_id, amount_gold);
                let _ = reply.send(res);
            }
            EconomyCommand::RegisterItem {
                owner_id,
                op_id,
                item_id,
                item_name,
                reply,
            } => {
                let res = self
                    .register_item(owner_id, op_id, item_id, item_name)
                    .await;
                let _ = reply.send(res);
            }
            EconomyCommand::ListItem {
                seller_id,
                op_id,
                listing_id,
                item_id,
                price_gold,
                castle_id,
                reply,
            } => {
                let res = self
                    .list_item(seller_id, op_id, listing_id, item_id, price_gold, castle_id)
                    .await;
                let _ = reply.send(res);
            }
            EconomyCommand::SettleAuction {
                buyer_id,
                op_id,
                listing_id,
                reply,
            } => {
                let res = self.settle_auction(buyer_id, op_id, listing_id).await;
                let _ = reply.send(res);
            }
            EconomyCommand::UpdateCastleBeneficiary {
                castle_id,
                beneficiary_guild_id,
                tax_rate_percent,
                epoch,
                reply,
            } => {
                let res = self
                    .update_castle_beneficiary(castle_id, beneficiary_guild_id, tax_rate_percent, epoch)
                    .await;
                let _ = reply.send(res);
            }
            EconomyCommand::QueryBalance { account_id, reply } => {
                let _ = reply.send(*self.balances.get(&account_id).unwrap_or(&0));
            }
            EconomyCommand::QueryItemCustody { item_id, reply } => {
                let _ = reply.send(self.items.get(&item_id).cloned());
            }
            EconomyCommand::QueryListing { listing_id, reply } => {
                let _ = reply.send(self.listings.get(&listing_id).cloned());
            }
            EconomyCommand::QueryCastleBeneficiary { castle_id, reply } => {
                let _ = reply.send(self.castle_beneficiaries.get(&castle_id).cloned());
            }
            EconomyCommand::QueryStats { reply } => {
                let active_listings = self.listings.values().filter(|l| l.active).count();
                let settled_listings = self.listings.len() - active_listings;
                let _ = reply.send(EconomyStats {
                    commands_processed: self.commands_processed,
                    active_listings,
                    settled_listings,
                    tracked_items: self.items.len(),
                    idempotency_entries: self.idempotency.len(),
                });
            }
        }
    }

    async fn credit_gold(
        &mut self,
        account_id: String,
        op_id: String,
        amount_gold: u64,
    ) -> Result<u64, DomainError> {
        let payload_hash = hash_serializable_payload(&("credit_gold", &account_id, amount_gold))?;
        if let IdempotencyLookup::Replay(entry) =
            self.check_idempotency(&account_id, &op_id, payload_hash)?
        {
            if let Some(raw) = entry.result_payload {
                if let Ok(cached_balance) = serde_json::from_str::<u64>(&raw) {
                    return Ok(cached_balance);
                }
            }
            return Ok(*self.balances.get(&account_id).unwrap_or(&0));
        }

        let current_balance = self.balances.get(&account_id).copied().unwrap_or(0);
        let new_balance = current_balance.checked_add(amount_gold).ok_or_else(|| {
            DomainError::Overflow(format!(
                "credit_gold overflow for account '{account_id}': {current_balance} + {amount_gold}"
            ))
        })?;
        let result_json = serde_json::to_string(&new_balance)?;

        let wal_seq = if let Some(wal) = &self.wal {
            let ack = wal
                .commit_idempotent_with_hash(
                    account_id.clone(),
                    op_id.clone(),
                    payload_hash,
                    PersistMutation::AccountGoldSet {
                        account_id: account_id.clone(),
                        balance_gold: new_balance,
                    },
                    Some(result_json.clone()),
                )
                .await?;
            ack.seq
        } else {
            self.next_local_seq()
        };

        self.balances.insert(account_id.clone(), new_balance);
        self.idempotency.record(IdempotencyEntry {
            account_id,
            op_id,
            payload_hash,
            wal_seq,
            result_payload: Some(result_json),
        });
        Ok(new_balance)
    }

    async fn debit_gold(
        &mut self,
        account_id: String,
        op_id: String,
        amount_gold: u64,
    ) -> Result<u64, DomainError> {
        let payload_hash = hash_serializable_payload(&("debit_gold", &account_id, amount_gold))?;
        if let IdempotencyLookup::Replay(entry) =
            self.check_idempotency(&account_id, &op_id, payload_hash)?
        {
            if let Some(raw) = entry.result_payload {
                if let Ok(cached_balance) = serde_json::from_str::<u64>(&raw) {
                    return Ok(cached_balance);
                }
            }
            return Ok(*self.balances.get(&account_id).unwrap_or(&0));
        }

        let current_balance = self.balances.get(&account_id).copied().unwrap_or(0);
        let new_balance = current_balance.checked_sub(amount_gold).ok_or_else(|| {
            DomainError::InsufficientGold {
                account_id: account_id.clone(),
                available: current_balance,
                required: amount_gold,
            }
        })?;
        let result_json = serde_json::to_string(&new_balance)?;

        let wal_seq = if let Some(wal) = &self.wal {
            let ack = wal
                .commit_idempotent_with_hash(
                    account_id.clone(),
                    op_id.clone(),
                    payload_hash,
                    PersistMutation::AccountGoldSet {
                        account_id: account_id.clone(),
                        balance_gold: new_balance,
                    },
                    Some(result_json.clone()),
                )
                .await?;
            ack.seq
        } else {
            self.next_local_seq()
        };

        self.balances.insert(account_id.clone(), new_balance);
        self.idempotency.record(IdempotencyEntry {
            account_id,
            op_id,
            payload_hash,
            wal_seq,
            result_payload: Some(result_json),
        });
        Ok(new_balance)
    }

    fn sync_atomic_reward_gold(
        &mut self,
        account_id: String,
        amount_gold: u64,
    ) -> Result<u64, DomainError> {
        let current = self.balances.get(&account_id).copied().unwrap_or(0);
        let next = current.checked_add(amount_gold).ok_or_else(|| {
            DomainError::Overflow(format!(
                "atomic reward gold overflow for account '{account_id}': {current} + {amount_gold}"
            ))
        })?;
        self.balances.insert(account_id, next);
        Ok(next)
    }

    async fn register_item(
        &mut self,
        owner_id: String,
        op_id: String,
        item_id: String,
        item_name: String,
    ) -> Result<CustodyItem, DomainError> {
        let payload_hash =
            hash_serializable_payload(&("register_item", &owner_id, &item_id, &item_name))?;
        if let IdempotencyLookup::Replay(entry) =
            self.check_idempotency(&owner_id, &op_id, payload_hash)?
        {
            if let Some(raw) = entry.result_payload {
                if let Ok(item) = serde_json::from_str::<CustodyItem>(&raw) {
                    return Ok(item);
                }
            }
            if let Some(item) = self.items.get(&item_id) {
                return Ok(item.clone());
            }
        }

        if self.items.contains_key(&item_id) {
            return Err(DomainError::DuplicateItemId(item_id));
        }

        let item = CustodyItem {
            item_id: item_id.clone(),
            item_name: item_name.clone(),
            owner: ItemCustodyOwner::Player(owner_id.clone()),
        };
        let result_json = serde_json::to_string(&item)?;

        let wal_seq = if let Some(wal) = &self.wal {
            let ack = wal
                .commit_idempotent_with_hash(
                    owner_id.clone(),
                    op_id.clone(),
                    payload_hash,
                    PersistMutation::ItemCustodyAssigned {
                        item_id: item_id.clone(),
                        item_name,
                        owner_id: owner_id.clone(),
                    },
                    Some(result_json.clone()),
                )
                .await?;
            ack.seq
        } else {
            self.next_local_seq()
        };

        self.items.insert(item_id, item.clone());
        self.idempotency.record(IdempotencyEntry {
            account_id: owner_id,
            op_id,
            payload_hash,
            wal_seq,
            result_payload: Some(result_json),
        });
        Ok(item)
    }

    async fn list_item(
        &mut self,
        seller_id: String,
        op_id: String,
        listing_id: String,
        item_id: String,
        price_gold: u64,
        castle_id: String,
    ) -> Result<AuctionListingReceipt, DomainError> {
        let payload_hash = hash_serializable_payload(&(
            "list_item",
            &seller_id,
            &listing_id,
            &item_id,
            price_gold,
            &castle_id,
        ))?;

        if let IdempotencyLookup::Replay(entry) =
            self.check_idempotency(&seller_id, &op_id, payload_hash)?
        {
            if let Some(raw) = entry.result_payload {
                let mut receipt: AuctionListingReceipt = serde_json::from_str(&raw)?;
                receipt.deduplicated = true;
                return Ok(receipt);
            }
        }

        if price_gold == 0 {
            return Err(DomainError::InvalidOperation(
                "auction price_gold must be > 0".to_string(),
            ));
        }
        if self.listings.contains_key(&listing_id) {
            return Err(DomainError::DuplicateListingId(listing_id));
        }

        let item = self
            .items
            .get(&item_id)
            .ok_or_else(|| DomainError::ItemNotFound(item_id.clone()))?;
        if item.owner != ItemCustodyOwner::Player(seller_id.clone()) {
            return Err(DomainError::ItemNotOwned {
                item_id,
                expected_owner: seller_id,
                actual_owner: item.owner.clone(),
            });
        }
        let item_name = item.item_name.clone();

        // Build receipt skeleton before single-WAL-record durable commit.
        let mut receipt = AuctionListingReceipt {
            listing_id: listing_id.clone(),
            seller_id: seller_id.clone(),
            item_id: item_id.clone(),
            price_gold,
            castle_id: castle_id.clone(),
            wal_seq: 0,
            deduplicated: false,
        };

        let wal_seq = if let Some(wal) = &self.wal {
            // Single atomic Class B WAL record for escrow custody transfer + listing open.
            let pre_result_json = serde_json::to_string(&receipt)?;
            let ack = wal
                .commit_idempotent_with_hash(
                    seller_id.clone(),
                    op_id.clone(),
                    payload_hash,
                    PersistMutation::AtomicAuctionListed {
                        listing_id: listing_id.clone(),
                        seller_id: seller_id.clone(),
                        item_id: item_id.clone(),
                        item_name: item_name.clone(),
                        price_gold,
                        castle_id: castle_id.clone(),
                    },
                    Some(pre_result_json),
                )
                .await?;
            if ack.deduplicated {
                receipt.wal_seq = ack.seq;
                receipt.deduplicated = true;
                return Ok(receipt);
            }
            ack.seq
        } else {
            self.next_local_seq()
        };

        receipt.wal_seq = wal_seq;
        let final_result_json = serde_json::to_string(&receipt)?;

        // Atomically transfer item custody into escrow and publish listing.
        if let Some(custody_item) = self.items.get_mut(&item_id) {
            custody_item.owner = ItemCustodyOwner::AuctionEscrow {
                listing_id: listing_id.clone(),
                seller_id: seller_id.clone(),
            };
        }
        self.listings.insert(
            listing_id.clone(),
            AuctionListing {
                listing_id,
                seller_id: seller_id.clone(),
                item_id,
                item_name,
                price_gold,
                castle_id,
                active: true,
                buyer_id: None,
                castle_tax_gold: 0,
            },
        );
        self.idempotency.record(IdempotencyEntry {
            account_id: seller_id,
            op_id,
            payload_hash,
            wal_seq,
            result_payload: Some(final_result_json),
        });

        Ok(receipt)
    }

    async fn settle_auction(
        &mut self,
        buyer_id: String,
        op_id: String,
        listing_id: String,
    ) -> Result<AuctionSettlementReceipt, DomainError> {
        let payload_hash =
            hash_serializable_payload(&("settle_auction", &buyer_id, &listing_id))?;

        if let IdempotencyLookup::Replay(entry) =
            self.check_idempotency(&buyer_id, &op_id, payload_hash)?
        {
            if let Some(raw) = entry.result_payload {
                let mut receipt: AuctionSettlementReceipt = serde_json::from_str(&raw)?;
                receipt.wal_seq = entry.wal_seq;
                receipt.deduplicated = true;
                return Ok(receipt);
            }
        }

        let listing = self
            .listings
            .get(&listing_id)
            .ok_or_else(|| DomainError::ListingNotFound(listing_id.clone()))?
            .clone();

        if !listing.active {
            return Err(DomainError::ListingClosed(listing_id));
        }
        if listing.seller_id == buyer_id {
            return Err(DomainError::InvalidOperation(
                "seller cannot purchase their own auction listing".to_string(),
            ));
        }

        // Verify item is held in escrow exclusively for this listing.
        let expected_escrow = ItemCustodyOwner::AuctionEscrow {
            listing_id: listing.listing_id.clone(),
            seller_id: listing.seller_id.clone(),
        };
        let item = self
            .items
            .get(&listing.item_id)
            .ok_or_else(|| DomainError::ItemNotFound(listing.item_id.clone()))?;
        if item.owner != expected_escrow {
            return Err(DomainError::ItemNotOwned {
                item_id: listing.item_id.clone(),
                expected_owner: format!("escrow:{listing_id}"),
                actual_owner: item.owner.clone(),
            });
        }

        // Read castle tax beneficiary directly from EconomyActor's ordered commit stream!
        let (beneficiary_guild_id, tax_rate_percent) = self
            .castle_beneficiaries
            .get(&listing.castle_id)
            .map(|b| (b.beneficiary_guild_id.clone(), b.tax_rate_percent))
            .unwrap_or((None, 0));

        let (castle_tax_gold, _) =
            compute_patron_castle_tax(listing.price_gold, tax_rate_percent);
        let total_patron_paid = listing
            .price_gold
            .checked_add(castle_tax_gold)
            .ok_or_else(|| {
                DomainError::Overflow(format!(
                    "auction total_patron_paid overflow for listing '{}': {} + {}",
                    listing.listing_id, listing.price_gold, castle_tax_gold
                ))
            })?;
        let seller_net_gold = listing.price_gold;

        let buyer_balance = *self.balances.get(&buyer_id).unwrap_or(&0);
        let new_buyer_balance = buyer_balance.checked_sub(total_patron_paid).ok_or_else(|| {
            DomainError::InsufficientGold {
                account_id: buyer_id.clone(),
                available: buyer_balance,
                required: total_patron_paid,
            }
        })?;

        let seller_balance = *self.balances.get(&listing.seller_id).unwrap_or(&0);
        let new_seller_balance = seller_balance.checked_add(seller_net_gold).ok_or_else(|| {
            DomainError::Overflow(format!(
                "seller balance overflow for '{}': {seller_balance} + {seller_net_gold}",
                listing.seller_id
            ))
        })?;

        let existing_castle_treasury = self
            .castle_beneficiaries
            .get(&listing.castle_id)
            .map_or(0, |c| c.treasury_gold);
        let new_castle_treasury = existing_castle_treasury
            .checked_add(castle_tax_gold)
            .ok_or_else(|| {
                DomainError::Overflow(format!(
                    "castle treasury overflow for '{}': {existing_castle_treasury} + {castle_tax_gold}",
                    listing.castle_id
                ))
            })?;

        let new_guild_treasury = if let Some(guild_id) = &beneficiary_guild_id {
            let guild_key = format!("guild_treasury:{guild_id}");
            let cur_guild_bal = *self.balances.get(&guild_key).unwrap_or(&0);
            let next_guild_bal = cur_guild_bal.checked_add(castle_tax_gold).ok_or_else(|| {
                DomainError::Overflow(format!(
                    "guild treasury overflow for '{guild_key}': {cur_guild_bal} + {castle_tax_gold}"
                ))
            })?;
            Some((guild_key, next_guild_bal))
        } else {
            None
        };

        let mut receipt = AuctionSettlementReceipt {
            listing_id: listing.listing_id.clone(),
            buyer_id: buyer_id.clone(),
            seller_id: listing.seller_id.clone(),
            item_id: listing.item_id.clone(),
            sale_price_gold: listing.price_gold,
            castle_id: listing.castle_id.clone(),
            beneficiary_guild_id: beneficiary_guild_id.clone(),
            castle_tax_gold,
            total_patron_paid,
            seller_net_gold,
            wal_seq: 0,
            deduplicated: false,
        };

        let wal_seq = if let Some(wal) = &self.wal {
            // SINGLE atomic Class B WAL record:
            // buyer debit + seller credit + patron-paid castle tax credit + custody transfer + listing closure!
            let pre_result_json = serde_json::to_string(&receipt)?;
            let ack = wal
                .commit_idempotent_with_hash(
                    buyer_id.clone(),
                    op_id.clone(),
                    payload_hash,
                    PersistMutation::AtomicAuctionSettled {
                        listing_id: listing.listing_id.clone(),
                        buyer_id: buyer_id.clone(),
                        seller_id: listing.seller_id.clone(),
                        item_id: listing.item_id.clone(),
                        gross_price_gold: listing.price_gold,
                        castle_id: listing.castle_id.clone(),
                        beneficiary_guild_id: beneficiary_guild_id.clone(),
                        castle_tax_gold,
                        seller_net_gold,
                    },
                    Some(pre_result_json),
                )
                .await?;
            if ack.deduplicated {
                receipt.wal_seq = ack.seq;
                receipt.deduplicated = true;
                return Ok(receipt);
            }
            ack.seq
        } else {
            self.next_local_seq()
        };

        receipt.wal_seq = wal_seq;
        let final_result_json = serde_json::to_string(&receipt)?;

        // Apply all 5 pre-checked state transitions atomically in EconomyActor's single-threaded state:
        // 1. Buyer debit
        self.balances.insert(buyer_id.clone(), new_buyer_balance);
        // 2. Seller credit (keeps 100% of sale_price)
        self.balances
            .insert(listing.seller_id.clone(), new_seller_balance);
        // 3. Patron-paid castle tax credit (castle treasury + beneficiary guild treasury account)
        let castle_entry = self
            .castle_beneficiaries
            .entry(listing.castle_id.clone())
            .or_insert_with(|| CastleBeneficiaryState {
                castle_id: listing.castle_id.clone(),
                beneficiary_guild_id: beneficiary_guild_id.clone(),
                tax_rate_percent,
                epoch: 0,
                treasury_gold: 0,
            });
        castle_entry.treasury_gold = new_castle_treasury;
        if let Some((guild_key, next_guild_bal)) = new_guild_treasury {
            self.balances.insert(guild_key, next_guild_bal);
        }
        // 4. Exclusive item custody transfer Escrow -> Buyer
        if let Some(custody_item) = self.items.get_mut(&listing.item_id) {
            custody_item.owner = ItemCustodyOwner::Player(buyer_id.clone());
        }
        // 5. Listing closure
        if let Some(active_listing) = self.listings.get_mut(&listing_id) {
            active_listing.active = false;
            active_listing.buyer_id = Some(buyer_id.clone());
            active_listing.castle_tax_gold = castle_tax_gold;
        }

        self.idempotency.record(IdempotencyEntry {
            account_id: buyer_id,
            op_id,
            payload_hash,
            wal_seq,
            result_payload: Some(final_result_json),
        });

        Ok(receipt)
    }

    async fn update_castle_beneficiary(
        &mut self,
        castle_id: String,
        beneficiary_guild_id: Option<String>,
        tax_rate_percent: u8,
        epoch: u64,
    ) -> Result<CastleBeneficiaryState, DomainError> {
        if let Some(existing) = self.castle_beneficiaries.get(&castle_id) {
            if epoch < existing.epoch {
                return Err(DomainError::StaleBeneficiaryEpoch {
                    castle_id,
                    current_epoch: existing.epoch,
                    attempted_epoch: epoch,
                });
            }
        }
        let clamped_tax = tax_rate_percent.min(MAX_CASTLE_TAX_RATE_PERCENT);

        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::CastleBeneficiaryUpdated {
                castle_id: castle_id.clone(),
                beneficiary_guild_id: beneficiary_guild_id.clone(),
                tax_rate_percent: clamped_tax,
                epoch,
            })
            .await?;
        }

        let entry = self
            .castle_beneficiaries
            .entry(castle_id.clone())
            .or_insert_with(|| CastleBeneficiaryState {
                castle_id,
                beneficiary_guild_id: beneficiary_guild_id.clone(),
                tax_rate_percent: clamped_tax,
                epoch,
                treasury_gold: 0,
            });
        entry.beneficiary_guild_id = beneficiary_guild_id;
        entry.tax_rate_percent = clamped_tax;
        entry.epoch = epoch;

        Ok(entry.clone())
    }
}

// ============================================================================
// 2. CastleGuildActor — 1-Castle-Per-Guild Cap, Alliances & Siege Flips
// ============================================================================

/// Guild sovereignty record owned by [`CastleGuildActor`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildRecord {
    pub guild_id: String,
    pub name: String,
    pub alliance_id: Option<String>,
    pub held_castle_id: Option<String>,
}

/// Alliance record owned by [`CastleGuildActor`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllianceRecord {
    pub alliance_id: String,
    pub name: String,
    pub members: BTreeSet<String>,
}

/// Castle sovereignty record owned by [`CastleGuildActor`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastleDomainRecord {
    pub castle_id: String,
    pub owner_guild_id: Option<String>,
    pub tax_rate_percent: u8,
    pub epoch: u64,
    pub siege_ticks_processed: u64,
}

/// Outcome returned when a siege flip completes and emits beneficiary update to [`EconomyActor`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiegeFlipOutcome {
    pub castle_id: String,
    pub previous_guild_id: Option<String>,
    pub new_guild_id: String,
    pub tax_rate_percent: u8,
    pub epoch: u64,
    pub economy_beneficiary_synced: bool,
}

/// Commands accepted by [`CastleGuildActor`].
pub enum CastleGuildCommand {
    RegisterGuild {
        guild_id: String,
        name: String,
        reply: oneshot::Sender<Result<GuildRecord, DomainError>>,
    },
    CreateAlliance {
        alliance_id: String,
        name: String,
        member_guild_ids: Vec<String>,
        reply: oneshot::Sender<Result<AllianceRecord, DomainError>>,
    },
    RegisterCastle {
        castle_id: String,
        initial_owner_guild_id: Option<String>,
        tax_rate_percent: u8,
        reply: oneshot::Sender<Result<CastleDomainRecord, DomainError>>,
    },
    /// Simulates high-frequency siege combat commands to stress-test mailbox isolation.
    ProcessSiegeTick {
        castle_id: String,
        combatants: u32,
        reply: oneshot::Sender<Result<u64, DomainError>>,
    },
    /// Executes an authoritative siege capture, enforcing the 1-castle-per-guild cap and
    /// emitting `UpdateCastleBeneficiary` into [`EconomyActor`]'s commit stream.
    FlipCastleSiege {
        castle_id: String,
        attacker_guild_id: String,
        new_tax_rate_percent: u8,
        reply: oneshot::Sender<Result<SiegeFlipOutcome, DomainError>>,
    },
    QueryCastle {
        castle_id: String,
        reply: oneshot::Sender<Option<CastleDomainRecord>>,
    },
    QueryGuild {
        guild_id: String,
        reply: oneshot::Sender<Option<GuildRecord>>,
    },
}

/// Independent actor owning castle sovereignty, guild alliances, and siege transitions.
pub struct CastleGuildActor {
    guilds: HashMap<String, GuildRecord>,
    alliances: HashMap<String, AllianceRecord>,
    castles: HashMap<String, CastleDomainRecord>,
    economy_tx: Option<mpsc::WeakSender<EconomyCommand>>,
    wal: Option<WriteAheadStore>,
}

impl CastleGuildActor {
    fn from_snapshot(
        snapshot: &WorldSnapshot,
        economy_tx: Option<mpsc::WeakSender<EconomyCommand>>,
        wal: Option<WriteAheadStore>,
    ) -> Self {
        let mut guilds = HashMap::new();
        for (gid, rec) in &snapshot.guilds {
            guilds.insert(
                gid.clone(),
                GuildRecord {
                    guild_id: rec.guild_id.clone(),
                    name: rec.name.clone(),
                    alliance_id: rec.alliance_id.clone(),
                    held_castle_id: rec.held_castle_id.clone(),
                },
            );
        }
        let mut alliances = HashMap::new();
        for (aid, rec) in &snapshot.alliances {
            alliances.insert(
                aid.clone(),
                AllianceRecord {
                    alliance_id: rec.alliance_id.clone(),
                    name: rec.name.clone(),
                    members: rec.members.clone(),
                },
            );
        }
        let mut castles = HashMap::new();
        for (cid, rec) in &snapshot.castles {
            let owner_guild_id = rec.new_guild_id.clone();
            if let Some(owner_gid) = &owner_guild_id {
                if let Some(guild) = guilds.get_mut(owner_gid) {
                    guild.held_castle_id = Some(cid.clone());
                }
            }
            castles.insert(
                cid.clone(),
                CastleDomainRecord {
                    castle_id: rec.castle_id.clone(),
                    owner_guild_id,
                    tax_rate_percent: rec.tax_rate_percent,
                    epoch: rec.epoch.max(1),
                    siege_ticks_processed: 0,
                },
            );
        }
        Self {
            guilds,
            alliances,
            castles,
            economy_tx,
            wal,
        }
    }

    async fn run(
        mut self,
        mut rx: mpsc::Receiver<CastleGuildCommand>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) {
        loop {
            tokio::select! {
                biased;
                maybe_cmd = rx.recv() => {
                    match maybe_cmd {
                        Some(cmd) => self.handle_command(cmd).await,
                        None => break,
                    }
                }
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        while let Ok(cmd) = rx.try_recv() {
                            self.handle_command(cmd).await;
                        }
                        break;
                    }
                }
            }
        }
    }

    async fn handle_command(&mut self, cmd: CastleGuildCommand) {
        match cmd {
            CastleGuildCommand::RegisterGuild {
                guild_id,
                name,
                reply,
            } => {
                let res = self.register_guild(guild_id, name).await;
                let _ = reply.send(res);
            }
            CastleGuildCommand::CreateAlliance {
                alliance_id,
                name,
                member_guild_ids,
                reply,
            } => {
                let res = self
                    .create_alliance(alliance_id, name, member_guild_ids)
                    .await;
                let _ = reply.send(res);
            }
            CastleGuildCommand::RegisterCastle {
                castle_id,
                initial_owner_guild_id,
                tax_rate_percent,
                reply,
            } => {
                let res = self
                    .register_castle(castle_id, initial_owner_guild_id, tax_rate_percent)
                    .await;
                let _ = reply.send(res);
            }
            CastleGuildCommand::ProcessSiegeTick {
                castle_id,
                combatants,
                reply,
            } => {
                let res = match self.castles.get_mut(&castle_id) {
                    Some(castle) => {
                        castle.siege_ticks_processed += u64::from(combatants.max(1));
                        Ok(castle.siege_ticks_processed)
                    }
                    None => Err(DomainError::CastleNotFound(castle_id)),
                };
                let _ = reply.send(res);
            }
            CastleGuildCommand::FlipCastleSiege {
                castle_id,
                attacker_guild_id,
                new_tax_rate_percent,
                reply,
            } => {
                let res = self
                    .flip_castle_siege(castle_id, attacker_guild_id, new_tax_rate_percent)
                    .await;
                let _ = reply.send(res);
            }
            CastleGuildCommand::QueryCastle { castle_id, reply } => {
                let _ = reply.send(self.castles.get(&castle_id).cloned());
            }
            CastleGuildCommand::QueryGuild { guild_id, reply } => {
                let _ = reply.send(self.guilds.get(&guild_id).cloned());
            }
        }
    }

    async fn register_guild(
        &mut self,
        guild_id: String,
        name: String,
    ) -> Result<GuildRecord, DomainError> {
        if self.guilds.contains_key(&guild_id) {
            return Err(DomainError::DuplicateGuild(guild_id));
        }
        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::GuildRegistered {
                guild_id: guild_id.clone(),
                name: name.clone(),
            })
            .await?;
        }
        let rec = GuildRecord {
            guild_id: guild_id.clone(),
            name,
            alliance_id: None,
            held_castle_id: None,
        };
        self.guilds.insert(guild_id, rec.clone());
        Ok(rec)
    }

    async fn create_alliance(
        &mut self,
        alliance_id: String,
        name: String,
        member_guild_ids: Vec<String>,
    ) -> Result<AllianceRecord, DomainError> {
        if self.alliances.contains_key(&alliance_id) {
            return Err(DomainError::DuplicateAlliance(alliance_id));
        }
        for gid in &member_guild_ids {
            if !self.guilds.contains_key(gid) {
                return Err(DomainError::GuildNotFound(gid.clone()));
            }
        }
        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::AllianceCreated {
                alliance_id: alliance_id.clone(),
                name: name.clone(),
                member_guild_ids: member_guild_ids.clone(),
            })
            .await?;
        }
        let mut members = BTreeSet::new();
        for gid in member_guild_ids {
            if let Some(g) = self.guilds.get_mut(&gid) {
                g.alliance_id = Some(alliance_id.clone());
            }
            members.insert(gid);
        }
        let rec = AllianceRecord {
            alliance_id: alliance_id.clone(),
            name,
            members,
        };
        self.alliances.insert(alliance_id, rec.clone());
        Ok(rec)
    }

    async fn register_castle(
        &mut self,
        castle_id: String,
        initial_owner_guild_id: Option<String>,
        tax_rate_percent: u8,
    ) -> Result<CastleDomainRecord, DomainError> {
        let clamped_tax = tax_rate_percent.min(MAX_CASTLE_TAX_RATE_PERCENT);
        if let Some(owner_gid) = &initial_owner_guild_id {
            let guild = self
                .guilds
                .get(owner_gid)
                .ok_or_else(|| DomainError::GuildNotFound(owner_gid.clone()))?;
            if let Some(existing_castle) = &guild.held_castle_id {
                return Err(DomainError::GuildAlreadyHoldsCastle {
                    guild_id: owner_gid.clone(),
                    existing_castle_id: existing_castle.clone(),
                    attempted_castle_id: castle_id,
                });
            }
        }

        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::CastleRegistered {
                castle_id: castle_id.clone(),
                owner_guild_id: initial_owner_guild_id.clone(),
                tax_rate_percent: clamped_tax,
                epoch: 1,
            })
            .await?;
        }

        if let Some(owner_gid) = &initial_owner_guild_id {
            if let Some(guild) = self.guilds.get_mut(owner_gid) {
                guild.held_castle_id = Some(castle_id.clone());
            }
        }

        let rec = CastleDomainRecord {
            castle_id: castle_id.clone(),
            owner_guild_id: initial_owner_guild_id.clone(),
            tax_rate_percent: clamped_tax,
            epoch: 1,
            siege_ticks_processed: 0,
        };
        self.castles.insert(castle_id.clone(), rec.clone());

        self.sync_economy_beneficiary(&castle_id, initial_owner_guild_id, clamped_tax, 1)
            .await;

        Ok(rec)
    }

    async fn flip_castle_siege(
        &mut self,
        castle_id: String,
        attacker_guild_id: String,
        new_tax_rate_percent: u8,
    ) -> Result<SiegeFlipOutcome, DomainError> {
        let clamped_tax = new_tax_rate_percent.min(MAX_CASTLE_TAX_RATE_PERCENT);
        let castle = self
            .castles
            .get(&castle_id)
            .ok_or_else(|| DomainError::CastleNotFound(castle_id.clone()))?
            .clone();

        let attacker = self
            .guilds
            .get(&attacker_guild_id)
            .ok_or_else(|| DomainError::GuildNotFound(attacker_guild_id.clone()))?
            .clone();

        // Enforce 1-castle-per-guild hard cap!
        if let Some(existing_castle_id) = &attacker.held_castle_id {
            if existing_castle_id != &castle_id {
                return Err(DomainError::GuildAlreadyHoldsCastle {
                    guild_id: attacker_guild_id,
                    existing_castle_id: existing_castle_id.clone(),
                    attempted_castle_id: castle_id,
                });
            }
        }

        // Prevent allied guilds from sieging each other's castles.
        if let Some(defender_gid) = &castle.owner_guild_id {
            if defender_gid == &attacker_guild_id {
                return Err(DomainError::InvalidOperation(format!(
                    "guild '{attacker_guild_id}' already holds castle '{castle_id}'"
                )));
            }
            if let Some(defender) = self.guilds.get(defender_gid) {
                if let (Some(att_all), Some(def_all)) =
                    (&attacker.alliance_id, &defender.alliance_id)
                {
                    if att_all == def_all {
                        return Err(DomainError::AllyCannotSiegeAlly {
                            attacker_guild_id,
                            defender_guild_id: defender_gid.clone(),
                            alliance_id: att_all.clone(),
                            castle_id,
                        });
                    }
                }
            }
        }

        let new_epoch = castle.epoch + 1;
        let previous_guild_id = castle.owner_guild_id.clone();

        // Persist durable CastleOwnershipChange first.
        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::CastleOwnershipChange {
                castle_id: castle_id.clone(),
                previous_guild_id: previous_guild_id.clone(),
                new_guild_id: Some(attacker_guild_id.clone()),
                tax_rate_percent: clamped_tax,
                treasury_gold: 0,
            })
            .await?;
        }

        // Release previous owner's castle slot and assign attacker's 1-castle slot.
        if let Some(prev_gid) = &previous_guild_id {
            if let Some(prev_guild) = self.guilds.get_mut(prev_gid) {
                if prev_guild.held_castle_id.as_deref() == Some(castle_id.as_str()) {
                    prev_guild.held_castle_id = None;
                }
            }
        }
        if let Some(att_guild) = self.guilds.get_mut(&attacker_guild_id) {
            att_guild.held_castle_id = Some(castle_id.clone());
        }
        if let Some(castle_mut) = self.castles.get_mut(&castle_id) {
            castle_mut.owner_guild_id = Some(attacker_guild_id.clone());
            castle_mut.tax_rate_percent = clamped_tax;
            castle_mut.epoch = new_epoch;
        }

        // Emit ordered beneficiary update into EconomyActor's commit stream!
        let economy_beneficiary_synced = self
            .sync_economy_beneficiary(
                &castle_id,
                Some(attacker_guild_id.clone()),
                clamped_tax,
                new_epoch,
            )
            .await;

        Ok(SiegeFlipOutcome {
            castle_id,
            previous_guild_id,
            new_guild_id: attacker_guild_id,
            tax_rate_percent: clamped_tax,
            epoch: new_epoch,
            economy_beneficiary_synced,
        })
    }

    async fn sync_economy_beneficiary(
        &self,
        castle_id: &str,
        beneficiary_guild_id: Option<String>,
        tax_rate_percent: u8,
        epoch: u64,
    ) -> bool {
        let Some(econ_tx) = self.economy_tx.as_ref().and_then(|w| w.upgrade()) else {
            return false;
        };
        let (tx, rx) = oneshot::channel();
        if econ_tx
            .send(EconomyCommand::UpdateCastleBeneficiary {
                castle_id: castle_id.to_string(),
                beneficiary_guild_id,
                tax_rate_percent,
                epoch,
                reply: tx,
            })
            .await
            .is_err()
        {
            return false;
        }
        rx.await.is_ok_and(|res| res.is_ok())
    }
}

// ============================================================================
// 3. CompetitiveActor — 5000-Start Tavern ELO, Rating Skins & Olympiad Bouts
// ============================================================================

/// Tavern ELO profile owned by [`CompetitiveActor`] (starts at `5000`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TavernPlayerRating {
    pub player_id: String,
    pub elo: u32,
    pub peak_elo: u32,
    pub wins: u32,
    pub losses: u32,
    #[serde(default)]
    pub games_played: u32,
    /// Purely cosmetic zero-stat skins unlocked by ELO milestones.
    pub unlocked_skins: BTreeSet<String>,
}

impl TavernPlayerRating {
    fn new(player_id: String) -> Self {
        Self {
            player_id,
            elo: TAVERN_STARTING_ELO,
            peak_elo: TAVERN_STARTING_ELO,
            wins: 0,
            losses: 0,
            games_played: 0,
            unlocked_skins: BTreeSet::new(),
        }
    }

    fn unlock_milestone_skins(&mut self) -> Vec<String> {
        let mut newly_unlocked = Vec::new();
        // HIGH-R7: Require at least 1 game played so fresh 0-game 5000-ELO players do NOT get free skins.
        if self.games_played == 0 {
            return newly_unlocked;
        }
        for &(threshold, skin_id) in RATING_SKIN_MILESTONES {
            if self.peak_elo >= threshold && self.unlocked_skins.insert(skin_id.to_string()) {
                newly_unlocked.push(skin_id.to_string());
            }
        }
        newly_unlocked
    }
}

/// Result of recording a 1v1 Tavern match ELO update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TavernMatchEloReport {
    pub winner_id: String,
    pub loser_id: String,
    pub winner_new_elo: u32,
    pub loser_new_elo: u32,
    pub newly_unlocked_winner_skins: Vec<String>,
}

/// Level 60 Olympiad contender state owned by [`CompetitiveActor`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OlympiadContenderRecord {
    pub player_id: String,
    pub class_id: String,
    pub level: u32,
    pub points: u32,
    pub wins: u32,
    pub losses: u32,
    pub hero_eligible: bool,
}

/// Persisted Olympiad Hero / cycle winner record owned by [`CompetitiveActor`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OlympiadWinnerRecord {
    pub cycle_id: u64,
    pub class_id: String,
    pub player_id: String,
    pub points: u32,
    pub wins: u32,
}

/// Result of resolving a Level 60 Olympiad 1v1 bout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OlympiadBoutReport {
    pub winner_id: String,
    pub loser_id: String,
    pub points_transferred: u32,
    pub winner_points: u32,
    pub loser_points: u32,
    pub winner_hero_eligible: bool,
}

/// Commands accepted by [`CompetitiveActor`].
pub enum CompetitiveCommand {
    RecordTavernMatch {
        winner_id: String,
        loser_id: String,
        reply: oneshot::Sender<Result<TavernMatchEloReport, DomainError>>,
    },
    RecordTavernMatchWithReward {
        winner_id: String,
        loser_id: String,
        winner_gold_reward: u64,
        reply: oneshot::Sender<Result<TavernMatchEloReport, DomainError>>,
    },
    QueryTavernRating {
        player_id: String,
        reply: oneshot::Sender<TavernPlayerRating>,
    },
    RegisterOlympiadContender {
        player_id: String,
        class_id: String,
        level: u32,
        reply: oneshot::Sender<Result<OlympiadContenderRecord, DomainError>>,
    },
    RecordOlympiadBout {
        winner_id: String,
        loser_id: String,
        reply: oneshot::Sender<Result<OlympiadBoutReport, DomainError>>,
    },
    QueryOlympiadContender {
        player_id: String,
        reply: oneshot::Sender<Option<OlympiadContenderRecord>>,
    },
    CrownOlympiadWinner {
        cycle_id: u64,
        class_id: String,
        player_id: String,
        reply: oneshot::Sender<Result<OlympiadWinnerRecord, DomainError>>,
    },
    QueryOlympiadWinners {
        reply: oneshot::Sender<Vec<OlympiadWinnerRecord>>,
    },
}

/// Independent actor owning Tavern 5000-start ELO ratings, cosmetic rating skins, and Olympiad bouts.
pub struct CompetitiveActor {
    tavern_ratings: HashMap<String, TavernPlayerRating>,
    olympiad_contenders: HashMap<String, OlympiadContenderRecord>,
    olympiad_winners: BTreeMap<String, OlympiadWinnerRecord>,
    economy_tx: Option<mpsc::WeakSender<EconomyCommand>>,
    wal: Option<WriteAheadStore>,
}

impl CompetitiveActor {
    fn from_snapshot(
        snapshot: &WorldSnapshot,
        economy_tx: Option<mpsc::WeakSender<EconomyCommand>>,
        wal: Option<WriteAheadStore>,
    ) -> Self {
        let mut tavern_ratings = HashMap::new();
        for (pid, rec) in &snapshot.tavern_elos {
            let games_played = rec
                .games_played
                .max(rec.wins.saturating_add(rec.losses));
            let peak_elo = rec.peak_elo.max(rec.elo).max(TAVERN_STARTING_ELO);
            let mut profile = TavernPlayerRating {
                player_id: pid.clone(),
                elo: rec.elo,
                peak_elo,
                wins: rec.wins,
                losses: rec.losses,
                games_played,
                unlocked_skins: rec.unlocked_skins.clone(),
            };
            if profile.games_played >= 1 {
                profile.unlock_milestone_skins();
            }
            tavern_ratings.insert(pid.clone(), profile);
        }

        let mut olympiad_contenders = HashMap::new();
        for (pid, rec) in &snapshot.olympiad_contenders {
            olympiad_contenders.insert(
                pid.clone(),
                OlympiadContenderRecord {
                    player_id: rec.player_id.clone(),
                    class_id: rec.class_id.clone(),
                    level: rec.level,
                    points: rec.points,
                    wins: rec.wins,
                    losses: rec.losses,
                    hero_eligible: rec.hero_eligible,
                },
            );
        }

        let mut olympiad_winners = BTreeMap::new();
        for (key, rec) in &snapshot.olympiad_winners {
            olympiad_winners.insert(
                key.clone(),
                OlympiadWinnerRecord {
                    cycle_id: rec.cycle_id,
                    class_id: rec.class_id.clone(),
                    player_id: rec.player_id.clone(),
                    points: rec.points,
                    wins: rec.wins,
                },
            );
        }

        Self {
            tavern_ratings,
            olympiad_contenders,
            olympiad_winners,
            economy_tx,
            wal,
        }
    }

    async fn run(
        mut self,
        mut rx: mpsc::Receiver<CompetitiveCommand>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) {
        loop {
            tokio::select! {
                biased;
                maybe_cmd = rx.recv() => {
                    match maybe_cmd {
                        Some(cmd) => self.handle_command(cmd).await,
                        None => break,
                    }
                }
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        while let Ok(cmd) = rx.try_recv() {
                            self.handle_command(cmd).await;
                        }
                        break;
                    }
                }
            }
        }
    }

    async fn handle_command(&mut self, cmd: CompetitiveCommand) {
        match cmd {
            CompetitiveCommand::RecordTavernMatch {
                winner_id,
                loser_id,
                reply,
            } => {
                let res = self.record_tavern_match_internal(winner_id, loser_id, 0).await;
                let _ = reply.send(res);
            }
            CompetitiveCommand::RecordTavernMatchWithReward {
                winner_id,
                loser_id,
                winner_gold_reward,
                reply,
            } => {
                let res = self
                    .record_tavern_match_internal(winner_id, loser_id, winner_gold_reward)
                    .await;
                let _ = reply.send(res);
            }
            CompetitiveCommand::QueryTavernRating { player_id, reply } => {
                let rating = self
                    .tavern_ratings
                    .get(&player_id)
                    .cloned()
                    .unwrap_or_else(|| TavernPlayerRating::new(player_id));
                let _ = reply.send(rating);
            }
            CompetitiveCommand::RegisterOlympiadContender {
                player_id,
                class_id,
                level,
                reply,
            } => {
                let res = self
                    .register_olympiad_contender(player_id, class_id, level)
                    .await;
                let _ = reply.send(res);
            }
            CompetitiveCommand::RecordOlympiadBout {
                winner_id,
                loser_id,
                reply,
            } => {
                let res = self.record_olympiad_bout(winner_id, loser_id).await;
                let _ = reply.send(res);
            }
            CompetitiveCommand::QueryOlympiadContender { player_id, reply } => {
                let _ = reply.send(self.olympiad_contenders.get(&player_id).cloned());
            }
            CompetitiveCommand::CrownOlympiadWinner {
                cycle_id,
                class_id,
                player_id,
                reply,
            } => {
                let res = self
                    .crown_olympiad_winner(cycle_id, class_id, player_id)
                    .await;
                let _ = reply.send(res);
            }
            CompetitiveCommand::QueryOlympiadWinners { reply } => {
                let _ = reply.send(self.olympiad_winners.values().cloned().collect());
            }
        }
    }

    async fn record_tavern_match_internal(
        &mut self,
        winner_id: String,
        loser_id: String,
        winner_gold_reward: u64,
    ) -> Result<TavernMatchEloReport, DomainError> {
        if winner_id == loser_id {
            return Err(DomainError::InvalidOperation(
                "tavern match winner and loser must be distinct players".to_string(),
            ));
        }

        // Pre-check gold reward overflow against EconomyActor BEFORE committing to WAL.
        if winner_gold_reward > 0 {
            if let Some(econ_tx) = self.economy_tx.as_ref().and_then(|w| w.upgrade()) {
                let (q_tx, q_rx) = oneshot::channel();
                econ_tx
                    .send(EconomyCommand::QueryBalance {
                        account_id: winner_id.clone(),
                        reply: q_tx,
                    })
                    .await
                    .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
                let cur_bal = q_rx
                    .await
                    .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
                if cur_bal.checked_add(winner_gold_reward).is_none() {
                    return Err(DomainError::Overflow(format!(
                        "tavern match gold reward overflow for '{winner_id}': {cur_bal} + {winner_gold_reward}"
                    )));
                }
            }
        }

        // Stage next states in clones first so any WAL failure leaves in-memory state untouched.
        let mut next_winner = self
            .tavern_ratings
            .get(&winner_id)
            .cloned()
            .unwrap_or_else(|| TavernPlayerRating::new(winner_id.clone()));
        let mut next_loser = self
            .tavern_ratings
            .get(&loser_id)
            .cloned()
            .unwrap_or_else(|| TavernPlayerRating::new(loser_id.clone()));

        // Standard Chess ELO expected score & K-factor without an exploitable `.max(1.0)` farm floor.
        let expected_winner = 1.0
            / (1.0
                + 10.0_f64.powf((f64::from(next_loser.elo) - f64::from(next_winner.elo)) / 400.0));
        let k_factor = 40.0_f64;
        let raw_delta = (k_factor * (1.0 - expected_winner)).round();
        let delta = if raw_delta.is_finite() && raw_delta > 0.0 {
            raw_delta as u32
        } else {
            0
        };

        next_winner.elo = next_winner.elo.saturating_add(delta);
        next_winner.peak_elo = next_winner.peak_elo.max(next_winner.elo);
        next_winner.wins = next_winner.wins.saturating_add(1);
        next_winner.games_played = next_winner.games_played.saturating_add(1);
        let newly_unlocked = next_winner.unlock_milestone_skins();

        next_loser.elo = next_loser.elo.saturating_sub(delta).max(1_000);
        next_loser.losses = next_loser.losses.saturating_add(1);
        next_loser.games_played = next_loser.games_played.saturating_add(1);

        // HIGH-R7: Persist winner ELO, loser ELO, peak_elo, games_played, unlocked_skins, AND
        // winner gold reward atomically in ONE SINGLE Class B WAL record!
        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::TavernMatchRecorded {
                winner_id: winner_id.clone(),
                winner_elo: next_winner.elo,
                winner_peak_elo: next_winner.peak_elo,
                winner_wins: next_winner.wins,
                winner_losses: next_winner.losses,
                winner_games_played: next_winner.games_played,
                winner_unlocked_skins: next_winner.unlocked_skins.clone(),
                loser_id: loser_id.clone(),
                loser_elo: next_loser.elo,
                loser_peak_elo: next_loser.peak_elo,
                loser_wins: next_loser.wins,
                loser_losses: next_loser.losses,
                loser_games_played: next_loser.games_played,
                loser_unlocked_skins: next_loser.unlocked_skins.clone(),
                winner_gold_reward,
            })
            .await?;
        }

        let winner_new_elo = next_winner.elo;
        let loser_new_elo = next_loser.elo;
        self.tavern_ratings.insert(winner_id.clone(), next_winner);
        self.tavern_ratings.insert(loser_id.clone(), next_loser);

        // Sync EconomyActor in-memory balance WITHOUT emitting a second WAL record.
        if winner_gold_reward > 0 {
            if let Some(econ_tx) = self.economy_tx.as_ref().and_then(|w| w.upgrade()) {
                let (s_tx, s_rx) = oneshot::channel();
                econ_tx
                    .send(EconomyCommand::SyncAtomicRewardGold {
                        account_id: winner_id.clone(),
                        amount_gold: winner_gold_reward,
                        reply: s_tx,
                    })
                    .await
                    .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
                s_rx.await
                    .map_err(|_| DomainError::ActorClosed("EconomyActor"))??;
            }
        }

        Ok(TavernMatchEloReport {
            winner_id,
            loser_id,
            winner_new_elo,
            loser_new_elo,
            newly_unlocked_winner_skins: newly_unlocked,
        })
    }

    async fn register_olympiad_contender(
        &mut self,
        player_id: String,
        class_id: String,
        level: u32,
    ) -> Result<OlympiadContenderRecord, DomainError> {
        if level < OLYMPIAD_MIN_LEVEL {
            return Err(DomainError::OlympiadLevelTooLow {
                player_id,
                level,
                min_level: OLYMPIAD_MIN_LEVEL,
            });
        }
        let points = self
            .olympiad_contenders
            .get(&player_id)
            .map_or(OLYMPIAD_STARTING_POINTS, |c| c.points);
        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::OlympiadContenderRegistered {
                player_id: player_id.clone(),
                class_id: class_id.clone(),
                level,
                points,
            })
            .await?;
        }
        let rec = self
            .olympiad_contenders
            .entry(player_id.clone())
            .or_insert_with(|| OlympiadContenderRecord {
                player_id,
                class_id,
                level,
                points: OLYMPIAD_STARTING_POINTS,
                wins: 0,
                losses: 0,
                hero_eligible: false,
            });
        rec.level = level;
        Ok(rec.clone())
    }

    async fn record_olympiad_bout(
        &mut self,
        winner_id: String,
        loser_id: String,
    ) -> Result<OlympiadBoutReport, DomainError> {
        if winner_id == loser_id {
            return Err(DomainError::InvalidOperation(
                "Olympiad bout requires two distinct contenders".to_string(),
            ));
        }
        let winner_prev = self
            .olympiad_contenders
            .get(&winner_id)
            .ok_or_else(|| DomainError::ContenderNotFound(winner_id.clone()))?
            .clone();
        let loser_prev = self
            .olympiad_contenders
            .get(&loser_id)
            .ok_or_else(|| DomainError::ContenderNotFound(loser_id.clone()))?
            .clone();

        let loser_pts = loser_prev.points;
        let stake = (loser_pts / 5).clamp(1, 10).min(loser_pts);

        let loser_points = loser_prev.points.saturating_sub(stake);
        let loser_losses = loser_prev.losses.saturating_add(1);
        let winner_points = winner_prev.points.saturating_add(stake);
        let winner_wins = winner_prev.wins.saturating_add(1);
        let winner_hero_eligible = winner_wins >= OLYMPIAD_MIN_WINS_FOR_HERO;

        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::OlympiadBoutRecorded {
                winner_id: winner_id.clone(),
                winner_points,
                winner_wins,
                winner_hero_eligible,
                loser_id: loser_id.clone(),
                loser_points,
                loser_losses,
                points_transferred: stake,
            })
            .await?;
        }

        let loser = self.olympiad_contenders.get_mut(&loser_id).expect("checked");
        loser.points = loser_points;
        loser.losses = loser_losses;

        let winner = self
            .olympiad_contenders
            .get_mut(&winner_id)
            .expect("checked");
        winner.points = winner_points;
        winner.wins = winner_wins;
        winner.hero_eligible = winner_hero_eligible;

        Ok(OlympiadBoutReport {
            winner_id,
            loser_id,
            points_transferred: stake,
            winner_points,
            loser_points,
            winner_hero_eligible,
        })
    }

    async fn crown_olympiad_winner(
        &mut self,
        cycle_id: u64,
        class_id: String,
        player_id: String,
    ) -> Result<OlympiadWinnerRecord, DomainError> {
        let contender = self
            .olympiad_contenders
            .get(&player_id)
            .ok_or_else(|| DomainError::ContenderNotFound(player_id.clone()))?
            .clone();
        if contender.class_id != class_id {
            return Err(DomainError::InvalidOperation(format!(
                "contender '{player_id}' registered as class '{}', cannot win '{class_id}'",
                contender.class_id
            )));
        }
        if !contender.hero_eligible {
            return Err(DomainError::InvalidOperation(format!(
                "contender '{player_id}' has {} wins, requires >= {} wins for Olympiad Hero",
                contender.wins, OLYMPIAD_MIN_WINS_FOR_HERO
            )));
        }

        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::OlympiadWinnerRecorded {
                cycle_id,
                class_id: class_id.clone(),
                player_id: player_id.clone(),
                points: contender.points,
                wins: contender.wins,
            })
            .await?;
        }

        let rec = OlympiadWinnerRecord {
            cycle_id,
            class_id: class_id.clone(),
            player_id,
            points: contender.points,
            wins: contender.wins,
        };
        let key = format!("{cycle_id}:{class_id}");
        self.olympiad_winners.insert(key, rec.clone());
        Ok(rec)
    }
}

// ============================================================================
// 4. HousingEstatesActor — 10k/40-Slot Banker Cap, Safes & Hidden-Tier Guards
// ============================================================================

/// Safe-zone Town Banker account with strict 10,000 gold and 40 item slot caps.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TownBankerAccount {
    pub player_id: String,
    pub gold: u64,
    pub items: Vec<String>,
}

/// Estate guard with per-viewer anti-scouting tier concealment (HIGH-R10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HiddenTierGuard {
    pub guard_id: String,
    pub true_tier: GuardTier,
    /// Per-attacker/viewer set of players who have engaged this guard in combat and revealed its tier.
    #[serde(default)]
    pub combat_revealed_viewers: BTreeSet<u64>,
}

/// Public scouting view of a guard — conceals `true_tier` until combat begins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicGuardView {
    pub guard_id: String,
    pub display_name: String,
    pub revealed_tier: Option<GuardTier>,
}

/// Player Estate record with unlimited-gold Physical Safe and hidden-tier guards.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EstateDomainRecord {
    pub estate_id: String,
    pub owner_id: String,
    pub safe_gold: u64,
    pub safe_item_count: u32,
    pub guards: BTreeMap<String, HiddenTierGuard>,
    #[serde(default)]
    pub owner_viewer_id: Option<u64>,
    #[serde(default)]
    pub co_owner_viewer_ids: BTreeSet<u64>,
}

/// Commands accepted by [`HousingEstatesActor`].
pub enum HousingEstatesCommand {
    BankerDepositGold {
        player_id: String,
        amount_gold: u64,
        reply: oneshot::Sender<Result<u64, DomainError>>,
    },
    BankerWithdrawGold {
        player_id: String,
        amount_gold: u64,
        reply: oneshot::Sender<Result<u64, DomainError>>,
    },
    /// Custody-wired deposit: debits `EconomyActor` before crediting Town Banker (zero gold minting).
    BankerDepositGoldFromCustody {
        player_id: String,
        op_id: String,
        amount_gold: u64,
        reply: oneshot::Sender<Result<u64, DomainError>>,
    },
    /// Custody-wired withdrawal: debits Town Banker and credits `EconomyActor`.
    BankerWithdrawGoldToCustody {
        player_id: String,
        op_id: String,
        amount_gold: u64,
        reply: oneshot::Sender<Result<u64, DomainError>>,
    },
    BankerDepositItem {
        player_id: String,
        item_id: String,
        reply: oneshot::Sender<Result<usize, DomainError>>,
    },
    BankerWithdrawItem {
        player_id: String,
        item_id: String,
        reply: oneshot::Sender<Result<usize, DomainError>>,
    },
    QueryBanker {
        player_id: String,
        reply: oneshot::Sender<TownBankerAccount>,
    },
    RegisterEstate {
        estate_id: String,
        owner_id: String,
        reply: oneshot::Sender<Result<EstateDomainRecord, DomainError>>,
    },
    QueryEstate {
        estate_id: String,
        reply: oneshot::Sender<Option<EstateDomainRecord>>,
    },
    DepositEstateSafe {
        estate_id: String,
        add_gold: u64,
        add_items: u32,
        reply: oneshot::Sender<Result<EstateDomainRecord, DomainError>>,
    },
    WithdrawEstateSafe {
        estate_id: String,
        withdraw_gold: u64,
        withdraw_items: u32,
        reply: oneshot::Sender<Result<EstateDomainRecord, DomainError>>,
    },
    /// Custody-wired safe deposit: debits `EconomyActor` before crediting Physical Safe (zero gold minting).
    DepositEstateSafeFromCustody {
        estate_id: String,
        depositor_id: String,
        op_id: String,
        add_gold: u64,
        add_items: u32,
        reply: oneshot::Sender<Result<EstateDomainRecord, DomainError>>,
    },
    /// Custody-wired safe withdrawal: debits Physical Safe and credits `EconomyActor`.
    WithdrawEstateSafeToCustody {
        estate_id: String,
        caller_id: String,
        op_id: String,
        withdraw_gold: u64,
        withdraw_items: u32,
        reply: oneshot::Sender<Result<EstateDomainRecord, DomainError>>,
    },
    HireEstateGuard {
        estate_id: String,
        guard_id: String,
        tier: GuardTier,
        reply: oneshot::Sender<Result<PublicGuardView, DomainError>>,
    },
    SetEstateViewerAccess {
        estate_id: String,
        owner_viewer_id: Option<u64>,
        co_owner_viewer_ids: BTreeSet<u64>,
        reply: oneshot::Sender<Result<EstateDomainRecord, DomainError>>,
    },
    ScoutEstateGuards {
        estate_id: String,
        reply: oneshot::Sender<Result<Vec<PublicGuardView>, DomainError>>,
    },
    ScoutEstateGuardsForViewer {
        estate_id: String,
        viewer_id: u64,
        reply: oneshot::Sender<Result<Vec<PublicGuardView>, DomainError>>,
    },
    GuardSnapshotForViewer {
        estate_id: String,
        guard_id: String,
        viewer_id: u64,
        reply: oneshot::Sender<Result<PublicGuardView, DomainError>>,
    },
    RevealGuardInCombat {
        estate_id: String,
        guard_id: String,
        reply: oneshot::Sender<Result<PublicGuardView, DomainError>>,
    },
    TriggerGuardCombatForViewer {
        estate_id: String,
        guard_id: String,
        attacker_id: u64,
        reply: oneshot::Sender<Result<PublicGuardView, DomainError>>,
    },
}

/// Independent actor owning Town Banker hard caps, unlimited-gold Estate Safes, and hidden-tier guards.
pub struct HousingEstatesActor {
    bankers: HashMap<String, TownBankerAccount>,
    estates: HashMap<String, EstateDomainRecord>,
    economy_tx: Option<mpsc::WeakSender<EconomyCommand>>,
    enforce_custody_for_vaults: bool,
    local_op_seq: u64,
    wal: Option<WriteAheadStore>,
}

impl HousingEstatesActor {
    fn from_snapshot(
        snapshot: &WorldSnapshot,
        economy_tx: Option<mpsc::WeakSender<EconomyCommand>>,
        enforce_custody_for_vaults: bool,
        wal: Option<WriteAheadStore>,
    ) -> Self {
        let mut bankers = HashMap::new();
        for (pid, rec) in &snapshot.town_bankers {
            bankers.insert(
                pid.clone(),
                TownBankerAccount {
                    player_id: rec.player_id.clone(),
                    gold: rec.gold,
                    items: rec.items.clone(),
                },
            );
        }

        let mut estates = HashMap::new();
        for (eid, rec) in &snapshot.estate_safes {
            let mut guards = BTreeMap::new();
            if let Some(guard_map) = snapshot.estate_guards.get(eid) {
                for (gid, g) in guard_map {
                    guards.insert(
                        gid.clone(),
                        HiddenTierGuard {
                            guard_id: g.guard_id.clone(),
                            true_tier: g.true_tier,
                            combat_revealed_viewers: g.combat_revealed_viewers.clone(),
                        },
                    );
                }
            }
            estates.insert(
                eid.clone(),
                EstateDomainRecord {
                    estate_id: eid.clone(),
                    owner_id: rec.owner_id.clone(),
                    safe_gold: rec.stored_gold,
                    safe_item_count: rec.item_count,
                    guards,
                    owner_viewer_id: snapshot.estate_owner_viewers.get(eid).copied(),
                    co_owner_viewer_ids: snapshot
                        .estate_co_owners
                        .get(eid)
                        .cloned()
                        .unwrap_or_default(),
                },
            );
        }

        // Also hydrate guards for estates that had guard records even before safe deposits.
        for (eid, guard_map) in &snapshot.estate_guards {
            let estate = estates
                .entry(eid.clone())
                .or_insert_with(|| EstateDomainRecord {
                    estate_id: eid.clone(),
                    owner_id: String::new(),
                    safe_gold: 0,
                    safe_item_count: 0,
                    guards: BTreeMap::new(),
                    owner_viewer_id: snapshot.estate_owner_viewers.get(eid).copied(),
                    co_owner_viewer_ids: snapshot
                        .estate_co_owners
                        .get(eid)
                        .cloned()
                        .unwrap_or_default(),
                });
            for (gid, g) in guard_map {
                estate
                    .guards
                    .entry(gid.clone())
                    .or_insert_with(|| HiddenTierGuard {
                        guard_id: g.guard_id.clone(),
                        true_tier: g.true_tier,
                        combat_revealed_viewers: g.combat_revealed_viewers.clone(),
                    });
            }
        }

        Self {
            bankers,
            estates,
            economy_tx,
            enforce_custody_for_vaults,
            local_op_seq: snapshot.checkpoint_seq,
            wal,
        }
    }

    fn next_internal_op_id(&mut self, prefix: &str) -> String {
        self.local_op_seq = self.local_op_seq.saturating_add(1);
        format!("{prefix}:{}", self.local_op_seq)
    }

    async fn debit_economy_gold(
        &self,
        account_id: &str,
        op_id: String,
        amount_gold: u64,
    ) -> Result<u64, DomainError> {
        let econ_tx = self
            .economy_tx
            .as_ref()
            .and_then(|w| w.upgrade())
            .ok_or(DomainError::ActorClosed("EconomyActor"))?;
        let (tx, rx) = oneshot::channel();
        econ_tx
            .send(EconomyCommand::DebitGold {
                account_id: account_id.to_string(),
                op_id,
                amount_gold,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?
    }

    async fn credit_economy_gold(
        &self,
        account_id: &str,
        op_id: String,
        amount_gold: u64,
    ) -> Result<u64, DomainError> {
        let econ_tx = self
            .economy_tx
            .as_ref()
            .and_then(|w| w.upgrade())
            .ok_or(DomainError::ActorClosed("EconomyActor"))?;
        let (tx, rx) = oneshot::channel();
        econ_tx
            .send(EconomyCommand::CreditGold {
                account_id: account_id.to_string(),
                op_id,
                amount_gold,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?
    }

    async fn run(
        mut self,
        mut rx: mpsc::Receiver<HousingEstatesCommand>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) {
        loop {
            tokio::select! {
                biased;
                maybe_cmd = rx.recv() => {
                    match maybe_cmd {
                        Some(cmd) => self.handle_command(cmd).await,
                        None => break,
                    }
                }
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        while let Ok(cmd) = rx.try_recv() {
                            self.handle_command(cmd).await;
                        }
                        break;
                    }
                }
            }
        }
    }

    async fn handle_command(&mut self, cmd: HousingEstatesCommand) {
        match cmd {
            HousingEstatesCommand::BankerDepositGold {
                player_id,
                amount_gold,
                reply,
            } => {
                let res = if self.enforce_custody_for_vaults {
                    let op_id = self.next_internal_op_id("banker_dep");
                    self.banker_deposit_gold_internal(player_id, amount_gold, Some(op_id))
                        .await
                } else {
                    self.banker_deposit_gold_internal(player_id, amount_gold, None)
                        .await
                };
                let _ = reply.send(res);
            }
            HousingEstatesCommand::BankerWithdrawGold {
                player_id,
                amount_gold,
                reply,
            } => {
                let res = if self.enforce_custody_for_vaults {
                    let op_id = self.next_internal_op_id("banker_wd");
                    self.banker_withdraw_gold_internal(player_id, amount_gold, Some(op_id))
                        .await
                } else {
                    self.banker_withdraw_gold_internal(player_id, amount_gold, None)
                        .await
                };
                let _ = reply.send(res);
            }
            HousingEstatesCommand::BankerDepositGoldFromCustody {
                player_id,
                op_id,
                amount_gold,
                reply,
            } => {
                let res = self
                    .banker_deposit_gold_internal(player_id, amount_gold, Some(op_id))
                    .await;
                let _ = reply.send(res);
            }
            HousingEstatesCommand::BankerWithdrawGoldToCustody {
                player_id,
                op_id,
                amount_gold,
                reply,
            } => {
                let res = self
                    .banker_withdraw_gold_internal(player_id, amount_gold, Some(op_id))
                    .await;
                let _ = reply.send(res);
            }
            HousingEstatesCommand::BankerDepositItem {
                player_id,
                item_id,
                reply,
            } => {
                let res = self.banker_deposit_item(player_id, item_id).await;
                let _ = reply.send(res);
            }
            HousingEstatesCommand::BankerWithdrawItem {
                player_id,
                item_id,
                reply,
            } => {
                let res = self.banker_withdraw_item(player_id, item_id).await;
                let _ = reply.send(res);
            }
            HousingEstatesCommand::QueryBanker { player_id, reply } => {
                let acct = self
                    .bankers
                    .get(&player_id)
                    .cloned()
                    .unwrap_or_else(|| TownBankerAccount {
                        player_id,
                        gold: 0,
                        items: Vec::new(),
                    });
                let _ = reply.send(acct);
            }
            HousingEstatesCommand::RegisterEstate {
                estate_id,
                owner_id,
                reply,
            } => {
                let res = self.register_estate(estate_id, owner_id).await;
                let _ = reply.send(res);
            }
            HousingEstatesCommand::QueryEstate { estate_id, reply } => {
                let _ = reply.send(self.estates.get(&estate_id).cloned());
            }
            HousingEstatesCommand::DepositEstateSafe {
                estate_id,
                add_gold,
                add_items,
                reply,
            } => {
                let res = if self.enforce_custody_for_vaults {
                    let owner_id = self
                        .estates
                        .get(&estate_id)
                        .map(|e| e.owner_id.clone())
                        .unwrap_or_default();
                    let op_id = self.next_internal_op_id("safe_dep");
                    self.deposit_estate_safe_internal(
                        estate_id,
                        add_gold,
                        add_items,
                        Some((owner_id, op_id)),
                    )
                    .await
                } else {
                    self.deposit_estate_safe_internal(estate_id, add_gold, add_items, None)
                        .await
                };
                let _ = reply.send(res);
            }
            HousingEstatesCommand::WithdrawEstateSafe {
                estate_id,
                withdraw_gold,
                withdraw_items,
                reply,
            } => {
                let res = if self.enforce_custody_for_vaults {
                    let owner_id = self
                        .estates
                        .get(&estate_id)
                        .map(|e| e.owner_id.clone())
                        .unwrap_or_default();
                    let op_id = self.next_internal_op_id("safe_wd");
                    self.withdraw_estate_safe_internal(
                        estate_id,
                        withdraw_gold,
                        withdraw_items,
                        Some((owner_id, op_id)),
                    )
                    .await
                } else {
                    self.withdraw_estate_safe_internal(
                        estate_id,
                        withdraw_gold,
                        withdraw_items,
                        None,
                    )
                    .await
                };
                let _ = reply.send(res);
            }
            HousingEstatesCommand::DepositEstateSafeFromCustody {
                estate_id,
                depositor_id,
                op_id,
                add_gold,
                add_items,
                reply,
            } => {
                let res = self
                    .deposit_estate_safe_internal(
                        estate_id,
                        add_gold,
                        add_items,
                        Some((depositor_id, op_id)),
                    )
                    .await;
                let _ = reply.send(res);
            }
            HousingEstatesCommand::WithdrawEstateSafeToCustody {
                estate_id,
                caller_id,
                op_id,
                withdraw_gold,
                withdraw_items,
                reply,
            } => {
                let res = self
                    .withdraw_estate_safe_internal(
                        estate_id,
                        withdraw_gold,
                        withdraw_items,
                        Some((caller_id, op_id)),
                    )
                    .await;
                let _ = reply.send(res);
            }
            HousingEstatesCommand::HireEstateGuard {
                estate_id,
                guard_id,
                tier,
                reply,
            } => {
                let res = self.hire_estate_guard(estate_id, guard_id, tier).await;
                let _ = reply.send(res);
            }
            HousingEstatesCommand::SetEstateViewerAccess {
                estate_id,
                owner_viewer_id,
                co_owner_viewer_ids,
                reply,
            } => {
                let res = self
                    .set_estate_viewer_access(estate_id, owner_viewer_id, co_owner_viewer_ids)
                    .await;
                let _ = reply.send(res);
            }
            HousingEstatesCommand::ScoutEstateGuards { estate_id, reply } => {
                let res = match self.estates.get(&estate_id) {
                    Some(estate) => Ok(estate
                        .guards
                        .values()
                        .map(public_redacted_guard_view)
                        .collect()),
                    None => Err(DomainError::EstateNotFound(estate_id)),
                };
                let _ = reply.send(res);
            }
            HousingEstatesCommand::ScoutEstateGuardsForViewer {
                estate_id,
                viewer_id,
                reply,
            } => {
                let res = match self.estates.get(&estate_id) {
                    Some(estate) => Ok(estate
                        .guards
                        .values()
                        .map(|g| guard_snapshot_for_viewer(estate, g, viewer_id))
                        .collect()),
                    None => Err(DomainError::EstateNotFound(estate_id)),
                };
                let _ = reply.send(res);
            }
            HousingEstatesCommand::GuardSnapshotForViewer {
                estate_id,
                guard_id,
                viewer_id,
                reply,
            } => {
                let res = match self.estates.get(&estate_id) {
                    Some(estate) => match estate.guards.get(&guard_id) {
                        Some(guard) => Ok(guard_snapshot_for_viewer(estate, guard, viewer_id)),
                        None => Err(DomainError::GuardNotFound {
                            estate_id,
                            guard_id,
                        }),
                    },
                    None => Err(DomainError::EstateNotFound(estate_id)),
                };
                let _ = reply.send(res);
            }
            HousingEstatesCommand::RevealGuardInCombat {
                estate_id,
                guard_id,
                reply,
            } => {
                let res = self
                    .trigger_guard_combat_for_viewer(estate_id, guard_id, LEGACY_COMBAT_VIEWER_ID)
                    .await;
                let _ = reply.send(res);
            }
            HousingEstatesCommand::TriggerGuardCombatForViewer {
                estate_id,
                guard_id,
                attacker_id,
                reply,
            } => {
                let res = self
                    .trigger_guard_combat_for_viewer(estate_id, guard_id, attacker_id)
                    .await;
                let _ = reply.send(res);
            }
        }
    }

    async fn banker_deposit_gold_internal(
        &mut self,
        player_id: String,
        amount_gold: u64,
        custody_op_id: Option<String>,
    ) -> Result<u64, DomainError> {
        let (cur_gold, items) = self
            .bankers
            .get(&player_id)
            .map(|a| (a.gold, a.items.clone()))
            .unwrap_or((0, Vec::new()));

        let total = match cur_gold.checked_add(amount_gold) {
            Some(total) if total <= TOWN_BANKER_GOLD_CAP => total,
            _ => {
                return Err(DomainError::BankerGoldCapExceeded {
                    player_id,
                    current: cur_gold,
                    attempted_add: amount_gold,
                    cap: TOWN_BANKER_GOLD_CAP,
                });
            }
        };

        // When wired through custody, debit EconomyActor BEFORE persisting vault deposit so gold
        // can NEVER be minted out of thin air!
        if let Some(op_id) = &custody_op_id {
            if amount_gold > 0 {
                self.debit_economy_gold(&player_id, op_id.clone(), amount_gold)
                    .await?;
            }
        }

        if let Some(wal) = &self.wal {
            if let Err(err) = wal
                .commit_durable(PersistMutation::TownBankerUpdated {
                    player_id: player_id.clone(),
                    gold: total,
                    items: items.clone(),
                })
                .await
            {
                if let Some(op_id) = custody_op_id {
                    if amount_gold > 0 {
                        let _ = self
                            .credit_economy_gold(
                                &player_id,
                                format!("{op_id}:rollback"),
                                amount_gold,
                            )
                            .await;
                    }
                }
                return Err(DomainError::Wal(err));
            }
        }

        let acct = self
            .bankers
            .entry(player_id.clone())
            .or_insert_with(|| TownBankerAccount {
                player_id,
                gold: 0,
                items: Vec::new(),
            });
        acct.gold = total;
        Ok(total)
    }

    async fn banker_withdraw_gold_internal(
        &mut self,
        player_id: String,
        amount_gold: u64,
        custody_op_id: Option<String>,
    ) -> Result<u64, DomainError> {
        let (cur_gold, items) = self
            .bankers
            .get(&player_id)
            .map(|a| (a.gold, a.items.clone()))
            .unwrap_or((0, Vec::new()));

        let remaining = cur_gold
            .checked_sub(amount_gold)
            .ok_or_else(|| DomainError::InsufficientGold {
                account_id: player_id.clone(),
                available: cur_gold,
                required: amount_gold,
            })?;

        if let Some(op_id) = &custody_op_id {
            if amount_gold > 0 {
                self.credit_economy_gold(&player_id, op_id.clone(), amount_gold)
                    .await?;
            }
        }

        if let Some(wal) = &self.wal {
            if let Err(err) = wal
                .commit_durable(PersistMutation::TownBankerUpdated {
                    player_id: player_id.clone(),
                    gold: remaining,
                    items: items.clone(),
                })
                .await
            {
                if let Some(op_id) = custody_op_id {
                    if amount_gold > 0 {
                        let _ = self
                            .debit_economy_gold(&player_id, format!("{op_id}:rollback"), amount_gold)
                            .await;
                    }
                }
                return Err(DomainError::Wal(err));
            }
        }

        let acct = self
            .bankers
            .entry(player_id.clone())
            .or_insert_with(|| TownBankerAccount {
                player_id,
                gold: 0,
                items: Vec::new(),
            });
        acct.gold = remaining;
        Ok(remaining)
    }

    async fn banker_deposit_item(
        &mut self,
        player_id: String,
        item_id: String,
    ) -> Result<usize, DomainError> {
        let (gold, mut next_items) = self
            .bankers
            .get(&player_id)
            .map(|a| (a.gold, a.items.clone()))
            .unwrap_or((0, Vec::new()));
        if next_items.len() >= TOWN_BANKER_SLOT_CAP {
            return Err(DomainError::BankerItemSlotCapExceeded {
                player_id,
                cap: TOWN_BANKER_SLOT_CAP,
            });
        }
        next_items.push(item_id);
        let new_len = next_items.len();

        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::TownBankerUpdated {
                player_id: player_id.clone(),
                gold,
                items: next_items.clone(),
            })
            .await?;
        }

        let acct = self
            .bankers
            .entry(player_id.clone())
            .or_insert_with(|| TownBankerAccount {
                player_id,
                gold: 0,
                items: Vec::new(),
            });
        acct.items = next_items;
        Ok(new_len)
    }

    async fn banker_withdraw_item(
        &mut self,
        player_id: String,
        item_id: String,
    ) -> Result<usize, DomainError> {
        let (gold, mut next_items) = self
            .bankers
            .get(&player_id)
            .map(|a| (a.gold, a.items.clone()))
            .unwrap_or((0, Vec::new()));
        let Some(pos) = next_items.iter().position(|id| id == &item_id) else {
            return Err(DomainError::ItemNotFound(item_id));
        };
        next_items.remove(pos);
        let new_len = next_items.len();

        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::TownBankerUpdated {
                player_id: player_id.clone(),
                gold,
                items: next_items.clone(),
            })
            .await?;
        }

        if let Some(acct) = self.bankers.get_mut(&player_id) {
            acct.items = next_items;
        }
        Ok(new_len)
    }

    async fn register_estate(
        &mut self,
        estate_id: String,
        owner_id: String,
    ) -> Result<EstateDomainRecord, DomainError> {
        if let Some(existing) = self.estates.get(&estate_id) {
            return Ok(existing.clone());
        }
        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::EstateSafeUpdate {
                estate_id: estate_id.clone(),
                owner_id: owner_id.clone(),
                stored_gold: 0,
                item_count: 0,
            })
            .await?;
        }
        let rec = EstateDomainRecord {
            estate_id: estate_id.clone(),
            owner_id,
            safe_gold: 0,
            safe_item_count: 0,
            guards: BTreeMap::new(),
            owner_viewer_id: None,
            co_owner_viewer_ids: BTreeSet::new(),
        };
        self.estates.insert(estate_id, rec.clone());
        Ok(rec)
    }

    async fn deposit_estate_safe_internal(
        &mut self,
        estate_id: String,
        add_gold: u64,
        add_items: u32,
        custody: Option<(String, String)>,
    ) -> Result<EstateDomainRecord, DomainError> {
        let Some(estate) = self.estates.get(&estate_id) else {
            return Err(DomainError::EstateNotFound(estate_id));
        };
        let new_gold = estate.safe_gold.checked_add(add_gold).ok_or_else(|| {
            DomainError::Overflow(format!(
                "estate safe gold overflow for '{estate_id}': {} + {add_gold}",
                estate.safe_gold
            ))
        })?;
        let new_items = estate
            .safe_item_count
            .checked_add(add_items)
            .ok_or_else(|| {
                DomainError::Overflow(format!(
                    "estate safe item count overflow for '{estate_id}': {} + {add_items}",
                    estate.safe_item_count
                ))
            })?;
        let owner_id = estate.owner_id.clone();

        if let Some((depositor_id, op_id)) = &custody {
            if add_gold > 0 {
                self.debit_economy_gold(depositor_id, op_id.clone(), add_gold)
                    .await?;
            }
        }

        if let Some(wal) = &self.wal {
            if let Err(err) = wal
                .commit_durable(PersistMutation::EstateSafeUpdate {
                    estate_id: estate_id.clone(),
                    owner_id,
                    stored_gold: new_gold,
                    item_count: new_items,
                })
                .await
            {
                if let Some((depositor_id, op_id)) = custody {
                    if add_gold > 0 {
                        let _ = self
                            .credit_economy_gold(
                                &depositor_id,
                                format!("{op_id}:rollback"),
                                add_gold,
                            )
                            .await;
                    }
                }
                return Err(DomainError::Wal(err));
            }
        }

        let estate = self.estates.get_mut(&estate_id).expect("checked");
        estate.safe_gold = new_gold;
        estate.safe_item_count = new_items;
        Ok(estate.clone())
    }

    async fn withdraw_estate_safe_internal(
        &mut self,
        estate_id: String,
        withdraw_gold: u64,
        withdraw_items: u32,
        custody: Option<(String, String)>,
    ) -> Result<EstateDomainRecord, DomainError> {
        let Some(estate) = self.estates.get(&estate_id) else {
            return Err(DomainError::EstateNotFound(estate_id));
        };
        if let Some((caller_id, _)) = &custody {
            if !estate.owner_id.is_empty() && caller_id != &estate.owner_id {
                return Err(DomainError::InvalidOperation(format!(
                    "player '{caller_id}' is not the owner of estate '{estate_id}'"
                )));
            }
        }
        let new_gold = estate
            .safe_gold
            .checked_sub(withdraw_gold)
            .ok_or_else(|| DomainError::InsufficientGold {
                account_id: estate_id.clone(),
                available: estate.safe_gold,
                required: withdraw_gold,
            })?;
        let new_items = estate
            .safe_item_count
            .checked_sub(withdraw_items)
            .ok_or_else(|| {
                DomainError::InvalidOperation(format!(
                    "estate '{estate_id}' has {} items, cannot withdraw {withdraw_items}",
                    estate.safe_item_count
                ))
            })?;
        let owner_id = estate.owner_id.clone();

        if let Some((caller_id, op_id)) = &custody {
            if withdraw_gold > 0 {
                self.credit_economy_gold(caller_id, op_id.clone(), withdraw_gold)
                    .await?;
            }
        }

        if let Some(wal) = &self.wal {
            if let Err(err) = wal
                .commit_durable(PersistMutation::EstateSafeUpdate {
                    estate_id: estate_id.clone(),
                    owner_id,
                    stored_gold: new_gold,
                    item_count: new_items,
                })
                .await
            {
                if let Some((caller_id, op_id)) = custody {
                    if withdraw_gold > 0 {
                        let _ = self
                            .debit_economy_gold(&caller_id, format!("{op_id}:rollback"), withdraw_gold)
                            .await;
                    }
                }
                return Err(DomainError::Wal(err));
            }
        }

        let estate = self.estates.get_mut(&estate_id).expect("checked");
        estate.safe_gold = new_gold;
        estate.safe_item_count = new_items;
        Ok(estate.clone())
    }

    async fn hire_estate_guard(
        &mut self,
        estate_id: String,
        guard_id: String,
        tier: GuardTier,
    ) -> Result<PublicGuardView, DomainError> {
        if !self.estates.contains_key(&estate_id) {
            return Err(DomainError::EstateNotFound(estate_id));
        }

        let guard = HiddenTierGuard {
            guard_id: guard_id.clone(),
            true_tier: tier,
            combat_revealed_viewers: BTreeSet::new(),
        };

        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::EstateGuardUpdated {
                estate_id: estate_id.clone(),
                guard_id: guard_id.clone(),
                true_tier: tier,
                combat_revealed_viewers: BTreeSet::new(),
            })
            .await?;
        }

        let view = public_redacted_guard_view(&guard);
        let estate = self.estates.get_mut(&estate_id).expect("checked");
        estate.guards.insert(guard_id, guard);
        Ok(view)
    }

    async fn set_estate_viewer_access(
        &mut self,
        estate_id: String,
        owner_viewer_id: Option<u64>,
        co_owner_viewer_ids: BTreeSet<u64>,
    ) -> Result<EstateDomainRecord, DomainError> {
        if !self.estates.contains_key(&estate_id) {
            return Err(DomainError::EstateNotFound(estate_id));
        }
        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::EstateViewerAccessUpdated {
                estate_id: estate_id.clone(),
                owner_viewer_id,
                co_owner_viewer_ids: co_owner_viewer_ids.clone(),
            })
            .await?;
        }
        let estate = self.estates.get_mut(&estate_id).expect("checked");
        estate.owner_viewer_id = owner_viewer_id;
        estate.co_owner_viewer_ids = co_owner_viewer_ids;
        Ok(estate.clone())
    }

    async fn trigger_guard_combat_for_viewer(
        &mut self,
        estate_id: String,
        guard_id: String,
        attacker_id: u64,
    ) -> Result<PublicGuardView, DomainError> {
        let (true_tier, mut next_viewers) = {
            let Some(estate) = self.estates.get(&estate_id) else {
                return Err(DomainError::EstateNotFound(estate_id));
            };
            let Some(guard) = estate.guards.get(&guard_id) else {
                return Err(DomainError::GuardNotFound {
                    estate_id,
                    guard_id,
                });
            };
            (guard.true_tier, guard.combat_revealed_viewers.clone())
        };

        next_viewers.insert(attacker_id);

        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::EstateGuardUpdated {
                estate_id: estate_id.clone(),
                guard_id: guard_id.clone(),
                true_tier,
                combat_revealed_viewers: next_viewers.clone(),
            })
            .await?;
        }

        let estate = self.estates.get_mut(&estate_id).expect("checked");
        let guard = estate.guards.get_mut(&guard_id).expect("checked");
        guard.combat_revealed_viewers = next_viewers;
        let guard_clone = guard.clone();
        Ok(guard_snapshot_for_viewer(estate, &guard_clone, attacker_id))
    }
}

/// Computes the viewer-scoped guard snapshot (HIGH-R10):
/// reveals `true_tier` ONLY if `viewer_id` is the estate owner, a co-owner, or has personally
/// engaged this guard in combat (`combat_revealed_viewers.contains(&viewer_id)`).
pub fn guard_snapshot_for_viewer(
    estate: &EstateDomainRecord,
    guard: &HiddenTierGuard,
    viewer_id: u64,
) -> PublicGuardView {
    let is_owner_or_co_owner = estate.owner_viewer_id == Some(viewer_id)
        || estate.co_owner_viewer_ids.contains(&viewer_id);
    if is_owner_or_co_owner || guard.combat_revealed_viewers.contains(&viewer_id) {
        PublicGuardView {
            guard_id: guard.guard_id.clone(),
            display_name: format!("{:?}", guard.true_tier),
            revealed_tier: Some(guard.true_tier),
        }
    } else {
        public_redacted_guard_view(guard)
    }
}

fn public_redacted_guard_view(guard: &HiddenTierGuard) -> PublicGuardView {
    PublicGuardView {
        guard_id: guard.guard_id.clone(),
        display_name: "Estate Guard".to_string(),
        revealed_tier: None,
    }
}

// ============================================================================
// 5. RealmDomainHub — Lock-Free Coordinator for All 4 Independent Actors
// ============================================================================

/// Configuration for [`RealmDomainHub`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RealmDomainConfig {
    pub economy_channel_capacity: usize,
    pub castle_guild_channel_capacity: usize,
    pub competitive_channel_capacity: usize,
    pub housing_estates_channel_capacity: usize,
    /// When true, even legacy `banker_deposit_gold` / `deposit_estate_safe` commands require
    /// debiting `EconomyActor` custody (preventing free gold minting across all vault entrypoints).
    pub enforce_custody_for_vaults: bool,
}

impl Default for RealmDomainConfig {
    fn default() -> Self {
        Self {
            economy_channel_capacity: DEFAULT_DOMAIN_CHANNEL_CAPACITY,
            castle_guild_channel_capacity: DEFAULT_DOMAIN_CHANNEL_CAPACITY,
            competitive_channel_capacity: DEFAULT_DOMAIN_CHANNEL_CAPACITY,
            housing_estates_channel_capacity: DEFAULT_DOMAIN_CHANNEL_CAPACITY,
            enforce_custody_for_vaults: false,
        }
    }
}

impl RealmDomainConfig {
    /// Returns a production config that enforces `EconomyActor` custody debits for ALL Town Banker
    /// and Estate Physical Safe deposits/withdrawals.
    pub fn strict_custody() -> Self {
        Self {
            enforce_custody_for_vaults: true,
            ..Self::default()
        }
    }
}

/// Lock-free hub spawning and coordinating the 4 independent Veldris domain actors
/// (`EconomyActor`, `CastleGuildActor`, `CompetitiveActor`, `HousingEstatesActor`)
/// over dedicated bounded `tokio::sync::mpsc` channels.
#[derive(Clone)]
pub struct RealmDomainHub {
    economy_tx: mpsc::Sender<EconomyCommand>,
    castle_guild_tx: mpsc::Sender<CastleGuildCommand>,
    competitive_tx: mpsc::Sender<CompetitiveCommand>,
    housing_estates_tx: mpsc::Sender<HousingEstatesCommand>,
    shutdown_tx: watch::Sender<bool>,
    done_receivers: Vec<watch::Receiver<bool>>,
}

impl RealmDomainHub {
    /// Spawns all 4 independent domain actors in-memory without a WAL backend.
    pub fn new() -> Self {
        Self::spawn_internal(&WorldSnapshot::default(), RealmDomainConfig::default(), None)
    }

    /// Spawns all 4 independent domain actors backed by a durable Class B [`WriteAheadStore`].
    pub fn with_wal(wal: WriteAheadStore, config: RealmDomainConfig) -> Self {
        Self::spawn_internal(&WorldSnapshot::default(), config, Some(wal))
    }

    /// Spawns all 4 domain actors pre-hydrated from a recovered [`WorldSnapshot`] and attached to `wal`.
    pub fn from_snapshot(
        snapshot: &WorldSnapshot,
        wal: Option<WriteAheadStore>,
        config: RealmDomainConfig,
    ) -> Self {
        Self::spawn_internal(snapshot, config, wal)
    }

    /// Recovers persisted state from `dir` and spawns all 4 domain actors wired to `wal`.
    pub fn recover_from_dir(
        dir: impl AsRef<Path>,
        wal: WriteAheadStore,
        config: RealmDomainConfig,
    ) -> Result<Self, DomainError> {
        let report = recover_from_dir(dir)?;
        Ok(Self::spawn_internal(&report.snapshot, config, Some(wal)))
    }

    fn spawn_internal(
        snapshot: &WorldSnapshot,
        config: RealmDomainConfig,
        wal: Option<WriteAheadStore>,
    ) -> Self {
        let (shutdown_tx, shutdown_rx) = watch::channel(false);

        let (economy_tx, economy_rx) = mpsc::channel(config.economy_channel_capacity.max(1));
        let (castle_guild_tx, castle_guild_rx) =
            mpsc::channel(config.castle_guild_channel_capacity.max(1));
        let (competitive_tx, competitive_rx) =
            mpsc::channel(config.competitive_channel_capacity.max(1));
        let (housing_estates_tx, housing_estates_rx) =
            mpsc::channel(config.housing_estates_channel_capacity.max(1));

        let economy_weak = economy_tx.downgrade();

        let (econ_done_tx, econ_done_rx) = watch::channel(false);
        let econ_actor = EconomyActor::from_snapshot(snapshot, wal.clone());
        let econ_shutdown = shutdown_rx.clone();
        tokio::spawn(async move {
            econ_actor.run(economy_rx, econ_shutdown).await;
            let _ = econ_done_tx.send(true);
        });

        let (castle_done_tx, castle_done_rx) = watch::channel(false);
        let castle_actor =
            CastleGuildActor::from_snapshot(snapshot, Some(economy_weak.clone()), wal.clone());
        let castle_shutdown = shutdown_rx.clone();
        tokio::spawn(async move {
            castle_actor.run(castle_guild_rx, castle_shutdown).await;
            let _ = castle_done_tx.send(true);
        });

        let (comp_done_tx, comp_done_rx) = watch::channel(false);
        let comp_actor =
            CompetitiveActor::from_snapshot(snapshot, Some(economy_weak.clone()), wal.clone());
        let comp_shutdown = shutdown_rx.clone();
        tokio::spawn(async move {
            comp_actor.run(competitive_rx, comp_shutdown).await;
            let _ = comp_done_tx.send(true);
        });

        let (housing_done_tx, housing_done_rx) = watch::channel(false);
        let housing_actor = HousingEstatesActor::from_snapshot(
            snapshot,
            Some(economy_weak),
            config.enforce_custody_for_vaults,
            wal,
        );
        let housing_shutdown = shutdown_rx;
        tokio::spawn(async move {
            housing_actor.run(housing_estates_rx, housing_shutdown).await;
            let _ = housing_done_tx.send(true);
        });

        Self {
            economy_tx,
            castle_guild_tx,
            competitive_tx,
            housing_estates_tx,
            shutdown_tx,
            done_receivers: vec![econ_done_rx, castle_done_rx, comp_done_rx, housing_done_rx],
        }
    }

    /// Direct bounded channel handle to [`EconomyActor`].
    pub fn economy_sender(&self) -> mpsc::Sender<EconomyCommand> {
        self.economy_tx.clone()
    }

    /// Direct bounded channel handle to [`CastleGuildActor`].
    pub fn castle_guild_sender(&self) -> mpsc::Sender<CastleGuildCommand> {
        self.castle_guild_tx.clone()
    }

    /// Direct bounded channel handle to [`CompetitiveActor`].
    pub fn competitive_sender(&self) -> mpsc::Sender<CompetitiveCommand> {
        self.competitive_tx.clone()
    }

    /// Direct bounded channel handle to [`HousingEstatesActor`].
    pub fn housing_estates_sender(&self) -> mpsc::Sender<HousingEstatesCommand> {
        self.housing_estates_tx.clone()
    }

    // --- EconomyActor convenience APIs ---

    pub async fn credit_gold(
        &self,
        account_id: impl Into<String>,
        op_id: impl Into<String>,
        amount_gold: u64,
    ) -> Result<u64, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.economy_tx
            .send(EconomyCommand::CreditGold {
                account_id: account_id.into(),
                op_id: op_id.into(),
                amount_gold,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?
    }

    pub async fn debit_gold(
        &self,
        account_id: impl Into<String>,
        op_id: impl Into<String>,
        amount_gold: u64,
    ) -> Result<u64, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.economy_tx
            .send(EconomyCommand::DebitGold {
                account_id: account_id.into(),
                op_id: op_id.into(),
                amount_gold,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?
    }

    pub async fn register_item(
        &self,
        owner_id: impl Into<String>,
        op_id: impl Into<String>,
        item_id: impl Into<String>,
        item_name: impl Into<String>,
    ) -> Result<CustodyItem, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.economy_tx
            .send(EconomyCommand::RegisterItem {
                owner_id: owner_id.into(),
                op_id: op_id.into(),
                item_id: item_id.into(),
                item_name: item_name.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?
    }

    pub async fn list_item(
        &self,
        seller_id: impl Into<String>,
        op_id: impl Into<String>,
        listing_id: impl Into<String>,
        item_id: impl Into<String>,
        price_gold: u64,
        castle_id: impl Into<String>,
    ) -> Result<AuctionListingReceipt, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.economy_tx
            .send(EconomyCommand::ListItem {
                seller_id: seller_id.into(),
                op_id: op_id.into(),
                listing_id: listing_id.into(),
                item_id: item_id.into(),
                price_gold,
                castle_id: castle_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?
    }

    pub async fn settle_auction(
        &self,
        buyer_id: impl Into<String>,
        op_id: impl Into<String>,
        listing_id: impl Into<String>,
    ) -> Result<AuctionSettlementReceipt, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.economy_tx
            .send(EconomyCommand::SettleAuction {
                buyer_id: buyer_id.into(),
                op_id: op_id.into(),
                listing_id: listing_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?
    }

    pub async fn update_castle_beneficiary(
        &self,
        castle_id: impl Into<String>,
        beneficiary_guild_id: Option<String>,
        tax_rate_percent: u8,
        epoch: u64,
    ) -> Result<CastleBeneficiaryState, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.economy_tx
            .send(EconomyCommand::UpdateCastleBeneficiary {
                castle_id: castle_id.into(),
                beneficiary_guild_id,
                tax_rate_percent,
                epoch,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?
    }

    pub async fn query_balance(&self, account_id: impl Into<String>) -> Result<u64, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.economy_tx
            .send(EconomyCommand::QueryBalance {
                account_id: account_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))
    }

    pub async fn query_item_custody(
        &self,
        item_id: impl Into<String>,
    ) -> Result<Option<CustodyItem>, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.economy_tx
            .send(EconomyCommand::QueryItemCustody {
                item_id: item_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))
    }

    pub async fn query_listing(
        &self,
        listing_id: impl Into<String>,
    ) -> Result<Option<AuctionListing>, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.economy_tx
            .send(EconomyCommand::QueryListing {
                listing_id: listing_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))
    }

    pub async fn query_castle_beneficiary(
        &self,
        castle_id: impl Into<String>,
    ) -> Result<Option<CastleBeneficiaryState>, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.economy_tx
            .send(EconomyCommand::QueryCastleBeneficiary {
                castle_id: castle_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))
    }

    pub async fn query_economy_stats(&self) -> Result<EconomyStats, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.economy_tx
            .send(EconomyCommand::QueryStats { reply: tx })
            .await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("EconomyActor"))
    }

    // --- CastleGuildActor convenience APIs ---

    pub async fn register_guild(
        &self,
        guild_id: impl Into<String>,
        name: impl Into<String>,
    ) -> Result<GuildRecord, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.castle_guild_tx
            .send(CastleGuildCommand::RegisterGuild {
                guild_id: guild_id.into(),
                name: name.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CastleGuildActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CastleGuildActor"))?
    }

    pub async fn create_alliance(
        &self,
        alliance_id: impl Into<String>,
        name: impl Into<String>,
        member_guild_ids: Vec<String>,
    ) -> Result<AllianceRecord, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.castle_guild_tx
            .send(CastleGuildCommand::CreateAlliance {
                alliance_id: alliance_id.into(),
                name: name.into(),
                member_guild_ids,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CastleGuildActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CastleGuildActor"))?
    }

    pub async fn register_castle(
        &self,
        castle_id: impl Into<String>,
        initial_owner_guild_id: Option<String>,
        tax_rate_percent: u8,
    ) -> Result<CastleDomainRecord, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.castle_guild_tx
            .send(CastleGuildCommand::RegisterCastle {
                castle_id: castle_id.into(),
                initial_owner_guild_id,
                tax_rate_percent,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CastleGuildActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CastleGuildActor"))?
    }

    pub async fn flip_castle_siege(
        &self,
        castle_id: impl Into<String>,
        attacker_guild_id: impl Into<String>,
        new_tax_rate_percent: u8,
    ) -> Result<SiegeFlipOutcome, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.castle_guild_tx
            .send(CastleGuildCommand::FlipCastleSiege {
                castle_id: castle_id.into(),
                attacker_guild_id: attacker_guild_id.into(),
                new_tax_rate_percent,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CastleGuildActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CastleGuildActor"))?
    }

    pub async fn query_castle(
        &self,
        castle_id: impl Into<String>,
    ) -> Result<Option<CastleDomainRecord>, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.castle_guild_tx
            .send(CastleGuildCommand::QueryCastle {
                castle_id: castle_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CastleGuildActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CastleGuildActor"))
    }

    pub async fn query_guild(
        &self,
        guild_id: impl Into<String>,
    ) -> Result<Option<GuildRecord>, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.castle_guild_tx
            .send(CastleGuildCommand::QueryGuild {
                guild_id: guild_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CastleGuildActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CastleGuildActor"))
    }

    // --- CompetitiveActor convenience APIs ---

    pub async fn record_tavern_match(
        &self,
        winner_id: impl Into<String>,
        loser_id: impl Into<String>,
    ) -> Result<TavernMatchEloReport, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.competitive_tx
            .send(CompetitiveCommand::RecordTavernMatch {
                winner_id: winner_id.into(),
                loser_id: loser_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?
    }

    pub async fn record_tavern_match_with_reward(
        &self,
        winner_id: impl Into<String>,
        loser_id: impl Into<String>,
        winner_gold_reward: u64,
    ) -> Result<TavernMatchEloReport, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.competitive_tx
            .send(CompetitiveCommand::RecordTavernMatchWithReward {
                winner_id: winner_id.into(),
                loser_id: loser_id.into(),
                winner_gold_reward,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?
    }

    pub async fn query_tavern_rating(
        &self,
        player_id: impl Into<String>,
    ) -> Result<TavernPlayerRating, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.competitive_tx
            .send(CompetitiveCommand::QueryTavernRating {
                player_id: player_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))
    }

    pub async fn register_olympiad_contender(
        &self,
        player_id: impl Into<String>,
        class_id: impl Into<String>,
        level: u32,
    ) -> Result<OlympiadContenderRecord, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.competitive_tx
            .send(CompetitiveCommand::RegisterOlympiadContender {
                player_id: player_id.into(),
                class_id: class_id.into(),
                level,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?
    }

    pub async fn record_olympiad_bout(
        &self,
        winner_id: impl Into<String>,
        loser_id: impl Into<String>,
    ) -> Result<OlympiadBoutReport, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.competitive_tx
            .send(CompetitiveCommand::RecordOlympiadBout {
                winner_id: winner_id.into(),
                loser_id: loser_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?
    }

    pub async fn query_olympiad_contender(
        &self,
        player_id: impl Into<String>,
    ) -> Result<Option<OlympiadContenderRecord>, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.competitive_tx
            .send(CompetitiveCommand::QueryOlympiadContender {
                player_id: player_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))
    }

    pub async fn crown_olympiad_winner(
        &self,
        cycle_id: u64,
        class_id: impl Into<String>,
        player_id: impl Into<String>,
    ) -> Result<OlympiadWinnerRecord, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.competitive_tx
            .send(CompetitiveCommand::CrownOlympiadWinner {
                cycle_id,
                class_id: class_id.into(),
                player_id: player_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?
    }

    pub async fn query_olympiad_winners(&self) -> Result<Vec<OlympiadWinnerRecord>, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.competitive_tx
            .send(CompetitiveCommand::QueryOlympiadWinners { reply: tx })
            .await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("CompetitiveActor"))
    }

    // --- HousingEstatesActor convenience APIs ---

    pub async fn banker_deposit_gold(
        &self,
        player_id: impl Into<String>,
        amount_gold: u64,
    ) -> Result<u64, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::BankerDepositGold {
                player_id: player_id.into(),
                amount_gold,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn banker_withdraw_gold(
        &self,
        player_id: impl Into<String>,
        amount_gold: u64,
    ) -> Result<u64, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::BankerWithdrawGold {
                player_id: player_id.into(),
                amount_gold,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn banker_deposit_gold_from_custody(
        &self,
        player_id: impl Into<String>,
        op_id: impl Into<String>,
        amount_gold: u64,
    ) -> Result<u64, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::BankerDepositGoldFromCustody {
                player_id: player_id.into(),
                op_id: op_id.into(),
                amount_gold,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn banker_withdraw_gold_to_custody(
        &self,
        player_id: impl Into<String>,
        op_id: impl Into<String>,
        amount_gold: u64,
    ) -> Result<u64, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::BankerWithdrawGoldToCustody {
                player_id: player_id.into(),
                op_id: op_id.into(),
                amount_gold,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn banker_deposit_item(
        &self,
        player_id: impl Into<String>,
        item_id: impl Into<String>,
    ) -> Result<usize, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::BankerDepositItem {
                player_id: player_id.into(),
                item_id: item_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn banker_withdraw_item(
        &self,
        player_id: impl Into<String>,
        item_id: impl Into<String>,
    ) -> Result<usize, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::BankerWithdrawItem {
                player_id: player_id.into(),
                item_id: item_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn query_banker(
        &self,
        player_id: impl Into<String>,
    ) -> Result<TownBankerAccount, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::QueryBanker {
                player_id: player_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))
    }

    pub async fn register_estate(
        &self,
        estate_id: impl Into<String>,
        owner_id: impl Into<String>,
    ) -> Result<EstateDomainRecord, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::RegisterEstate {
                estate_id: estate_id.into(),
                owner_id: owner_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn query_estate(
        &self,
        estate_id: impl Into<String>,
    ) -> Result<Option<EstateDomainRecord>, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::QueryEstate {
                estate_id: estate_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))
    }

    pub async fn deposit_estate_safe(
        &self,
        estate_id: impl Into<String>,
        add_gold: u64,
        add_items: u32,
    ) -> Result<EstateDomainRecord, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::DepositEstateSafe {
                estate_id: estate_id.into(),
                add_gold,
                add_items,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn withdraw_estate_safe(
        &self,
        estate_id: impl Into<String>,
        withdraw_gold: u64,
        withdraw_items: u32,
    ) -> Result<EstateDomainRecord, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::WithdrawEstateSafe {
                estate_id: estate_id.into(),
                withdraw_gold,
                withdraw_items,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn deposit_estate_safe_from_custody(
        &self,
        estate_id: impl Into<String>,
        depositor_id: impl Into<String>,
        op_id: impl Into<String>,
        add_gold: u64,
        add_items: u32,
    ) -> Result<EstateDomainRecord, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::DepositEstateSafeFromCustody {
                estate_id: estate_id.into(),
                depositor_id: depositor_id.into(),
                op_id: op_id.into(),
                add_gold,
                add_items,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn withdraw_estate_safe_to_custody(
        &self,
        estate_id: impl Into<String>,
        caller_id: impl Into<String>,
        op_id: impl Into<String>,
        withdraw_gold: u64,
        withdraw_items: u32,
    ) -> Result<EstateDomainRecord, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::WithdrawEstateSafeToCustody {
                estate_id: estate_id.into(),
                caller_id: caller_id.into(),
                op_id: op_id.into(),
                withdraw_gold,
                withdraw_items,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn hire_estate_guard(
        &self,
        estate_id: impl Into<String>,
        guard_id: impl Into<String>,
        tier: GuardTier,
    ) -> Result<PublicGuardView, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::HireEstateGuard {
                estate_id: estate_id.into(),
                guard_id: guard_id.into(),
                tier,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn set_estate_viewer_access(
        &self,
        estate_id: impl Into<String>,
        owner_viewer_id: Option<u64>,
        co_owner_viewer_ids: BTreeSet<u64>,
    ) -> Result<EstateDomainRecord, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::SetEstateViewerAccess {
                estate_id: estate_id.into(),
                owner_viewer_id,
                co_owner_viewer_ids,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn scout_estate_guards(
        &self,
        estate_id: impl Into<String>,
    ) -> Result<Vec<PublicGuardView>, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::ScoutEstateGuards {
                estate_id: estate_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn scout_estate_guards_for_viewer(
        &self,
        estate_id: impl Into<String>,
        viewer_id: u64,
    ) -> Result<Vec<PublicGuardView>, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::ScoutEstateGuardsForViewer {
                estate_id: estate_id.into(),
                viewer_id,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn guard_snapshot_for_viewer(
        &self,
        estate_id: impl Into<String>,
        guard_id: impl Into<String>,
        viewer_id: u64,
    ) -> Result<PublicGuardView, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::GuardSnapshotForViewer {
                estate_id: estate_id.into(),
                guard_id: guard_id.into(),
                viewer_id,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn reveal_guard_in_combat(
        &self,
        estate_id: impl Into<String>,
        guard_id: impl Into<String>,
    ) -> Result<PublicGuardView, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::RevealGuardInCombat {
                estate_id: estate_id.into(),
                guard_id: guard_id.into(),
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    pub async fn trigger_guard_combat_for_viewer(
        &self,
        estate_id: impl Into<String>,
        guard_id: impl Into<String>,
        attacker_id: u64,
    ) -> Result<PublicGuardView, DomainError> {
        let (tx, rx) = oneshot::channel();
        self.housing_estates_tx
            .send(HousingEstatesCommand::TriggerGuardCombatForViewer {
                estate_id: estate_id.into(),
                guard_id: guard_id.into(),
                attacker_id,
                reply: tx,
            })
            .await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?;
        rx.await
            .map_err(|_| DomainError::ActorClosed("HousingEstatesActor"))?
    }

    /// Gracefully drains and shuts down all 4 independent domain actors.
    pub async fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
        for rx in &self.done_receivers {
            let mut rx = rx.clone();
            let _ = rx.wait_for(|&done| done).await;
        }
    }
}

impl Default for RealmDomainHub {
    fn default() -> Self {
        Self::new()
    }
}
