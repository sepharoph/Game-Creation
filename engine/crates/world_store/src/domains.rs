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
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use thiserror::Error;
use tokio::sync::{mpsc, oneshot, watch};

/// Default bounded mailbox depth for each independent domain actor.
pub const DEFAULT_DOMAIN_CHANNEL_CAPACITY: usize = 4096;

/// Maximum patron-paid castle tax rate (`0..=15%`).
pub const MAX_CASTLE_TAX_RATE_PERCENT: u8 = 15;

/// Starting Chess-style Tavern ELO rating in Veldris.
pub const TAVERN_STARTING_ELO: u32 = 5_000;

/// Rating skin ELO milestones (purely cosmetic, zero stat bonus).
pub const RATING_SKIN_MILESTONES: &[(u32, &str)] = &[
    (5_500, "silver_crest_cardback"),
    (6_000, "gilded_veldris_cloak"),
    (6_500, "mythril_tactician_aura"),
    (7_000, "sovereign_chronicle_mantle"),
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

        let new_balance = self
            .balances
            .get(&account_id)
            .copied()
            .unwrap_or(0)
            .saturating_add(amount_gold);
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

        let (castle_tax_gold, total_patron_paid) =
            compute_patron_castle_tax(listing.price_gold, tax_rate_percent);
        let seller_net_gold = listing.price_gold;

        let buyer_balance = *self.balances.get(&buyer_id).unwrap_or(&0);
        if buyer_balance < total_patron_paid {
            return Err(DomainError::InsufficientGold {
                account_id: buyer_id,
                available: buyer_balance,
                required: total_patron_paid,
            });
        }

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

        // Apply all 5 state transitions atomically in EconomyActor's single-threaded state:
        // 1. Buyer debit
        *self.balances.entry(buyer_id.clone()).or_insert(0) -= total_patron_paid;
        // 2. Seller credit (keeps 100% of sale_price)
        *self.balances.entry(listing.seller_id.clone()).or_insert(0) += seller_net_gold;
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
        castle_entry.treasury_gold = castle_entry.treasury_gold.saturating_add(castle_tax_gold);
        if let Some(guild_id) = &beneficiary_guild_id {
            let guild_key = format!("guild_treasury:{guild_id}");
            *self.balances.entry(guild_key).or_insert(0) += castle_tax_gold;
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
    fn new(
        economy_tx: Option<mpsc::WeakSender<EconomyCommand>>,
        wal: Option<WriteAheadStore>,
    ) -> Self {
        Self {
            guilds: HashMap::new(),
            alliances: HashMap::new(),
            castles: HashMap::new(),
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
                let res = if self.guilds.contains_key(&guild_id) {
                    Err(DomainError::DuplicateGuild(guild_id))
                } else {
                    let rec = GuildRecord {
                        guild_id: guild_id.clone(),
                        name,
                        alliance_id: None,
                        held_castle_id: None,
                    };
                    self.guilds.insert(guild_id, rec.clone());
                    Ok(rec)
                };
                let _ = reply.send(res);
            }
            CastleGuildCommand::CreateAlliance {
                alliance_id,
                name,
                member_guild_ids,
                reply,
            } => {
                let res = self.create_alliance(alliance_id, name, member_guild_ids);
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

    fn create_alliance(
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
            unlocked_skins: BTreeSet::new(),
        }
    }

    fn unlock_milestone_skins(&mut self) -> Vec<String> {
        let mut newly_unlocked = Vec::new();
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
}

/// Independent actor owning Tavern 5000-start ELO ratings, cosmetic rating skins, and Olympiad bouts.
pub struct CompetitiveActor {
    tavern_ratings: HashMap<String, TavernPlayerRating>,
    olympiad_contenders: HashMap<String, OlympiadContenderRecord>,
    wal: Option<WriteAheadStore>,
}

impl CompetitiveActor {
    fn from_snapshot(snapshot: &WorldSnapshot, wal: Option<WriteAheadStore>) -> Self {
        let mut tavern_ratings = HashMap::new();
        for (pid, rec) in &snapshot.tavern_elos {
            let mut profile = TavernPlayerRating {
                player_id: pid.clone(),
                elo: rec.elo,
                peak_elo: rec.elo.max(TAVERN_STARTING_ELO),
                wins: rec.wins,
                losses: rec.losses,
                unlocked_skins: BTreeSet::new(),
            };
            profile.unlock_milestone_skins();
            tavern_ratings.insert(pid.clone(), profile);
        }
        Self {
            tavern_ratings,
            olympiad_contenders: HashMap::new(),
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
                let res = self.record_tavern_match(winner_id, loser_id).await;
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
                let res = self.register_olympiad_contender(player_id, class_id, level);
                let _ = reply.send(res);
            }
            CompetitiveCommand::RecordOlympiadBout {
                winner_id,
                loser_id,
                reply,
            } => {
                let res = self.record_olympiad_bout(winner_id, loser_id);
                let _ = reply.send(res);
            }
            CompetitiveCommand::QueryOlympiadContender { player_id, reply } => {
                let _ = reply.send(self.olympiad_contenders.get(&player_id).cloned());
            }
        }
    }

    async fn record_tavern_match(
        &mut self,
        winner_id: String,
        loser_id: String,
    ) -> Result<TavernMatchEloReport, DomainError> {
        if winner_id == loser_id {
            return Err(DomainError::InvalidOperation(
                "tavern match winner and loser must be distinct players".to_string(),
            ));
        }

        let winner_elo = self
            .tavern_ratings
            .entry(winner_id.clone())
            .or_insert_with(|| TavernPlayerRating::new(winner_id.clone()))
            .elo;
        let loser_elo = self
            .tavern_ratings
            .entry(loser_id.clone())
            .or_insert_with(|| TavernPlayerRating::new(loser_id.clone()))
            .elo;

        // Standard Chess ELO expected score & adaptive K-factor (40 provisional, 32 standard).
        let expected_winner =
            1.0 / (1.0 + 10.0_f64.powf((f64::from(loser_elo) - f64::from(winner_elo)) / 400.0));
        let k_factor = 40.0_f64;
        let delta = (k_factor * (1.0 - expected_winner)).round().max(1.0) as u32;

        let (winner_new_elo, winner_wins, winner_losses, newly_unlocked) = {
            let w = self.tavern_ratings.get_mut(&winner_id).expect("inserted");
            w.elo = w.elo.saturating_add(delta);
            w.peak_elo = w.peak_elo.max(w.elo);
            w.wins += 1;
            let skins = w.unlock_milestone_skins();
            (w.elo, w.wins, w.losses, skins)
        };

        let (loser_new_elo, loser_wins, loser_losses) = {
            let l = self.tavern_ratings.get_mut(&loser_id).expect("inserted");
            l.elo = l.elo.saturating_sub(delta).max(1_000);
            l.losses += 1;
            (l.elo, l.wins, l.losses)
        };

        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::TavernEloUpdate {
                player_id: winner_id.clone(),
                elo: winner_new_elo,
                wins: winner_wins,
                losses: winner_losses,
            })
            .await?;
            wal.commit_durable(PersistMutation::TavernEloUpdate {
                player_id: loser_id.clone(),
                elo: loser_new_elo,
                wins: loser_wins,
                losses: loser_losses,
            })
            .await?;
        }

        Ok(TavernMatchEloReport {
            winner_id,
            loser_id,
            winner_new_elo,
            loser_new_elo,
            newly_unlocked_winner_skins: newly_unlocked,
        })
    }

    fn register_olympiad_contender(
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

    fn record_olympiad_bout(
        &mut self,
        winner_id: String,
        loser_id: String,
    ) -> Result<OlympiadBoutReport, DomainError> {
        if winner_id == loser_id {
            return Err(DomainError::InvalidOperation(
                "Olympiad bout requires two distinct contenders".to_string(),
            ));
        }
        if !self.olympiad_contenders.contains_key(&winner_id) {
            return Err(DomainError::ContenderNotFound(winner_id));
        }
        if !self.olympiad_contenders.contains_key(&loser_id) {
            return Err(DomainError::ContenderNotFound(loser_id));
        }

        let loser_pts = self.olympiad_contenders[&loser_id].points;
        let stake = (loser_pts / 5).clamp(1, 10).min(loser_pts);

        let loser = self.olympiad_contenders.get_mut(&loser_id).expect("checked");
        loser.points = loser.points.saturating_sub(stake);
        loser.losses += 1;
        let loser_points = loser.points;

        let winner = self.olympiad_contenders.get_mut(&winner_id).expect("checked");
        winner.points = winner.points.saturating_add(stake);
        winner.wins += 1;
        winner.hero_eligible = winner.wins >= OLYMPIAD_MIN_WINS_FOR_HERO;
        let winner_points = winner.points;
        let winner_hero_eligible = winner.hero_eligible;

        Ok(OlympiadBoutReport {
            winner_id,
            loser_id,
            points_transferred: stake,
            winner_points,
            loser_points,
            winner_hero_eligible,
        })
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

/// True internal tier of an Estate Guard (concealed from scouts until combat begins).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuardTier {
    Militia,
    Veteran,
    ArcaneSentinel,
    ShadowBaneElite,
}

/// Estate guard with anti-scouting tier concealment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HiddenTierGuard {
    pub guard_id: String,
    pub true_tier: GuardTier,
    pub combat_revealed: bool,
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
}

/// Commands accepted by [`HousingEstatesActor`].
pub enum HousingEstatesCommand {
    BankerDepositGold {
        player_id: String,
        amount_gold: u64,
        reply: oneshot::Sender<Result<u64, DomainError>>,
    },
    BankerDepositItem {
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
    DepositEstateSafe {
        estate_id: String,
        add_gold: u64,
        add_items: u32,
        reply: oneshot::Sender<Result<EstateDomainRecord, DomainError>>,
    },
    HireEstateGuard {
        estate_id: String,
        guard_id: String,
        tier: GuardTier,
        reply: oneshot::Sender<Result<PublicGuardView, DomainError>>,
    },
    ScoutEstateGuards {
        estate_id: String,
        reply: oneshot::Sender<Result<Vec<PublicGuardView>, DomainError>>,
    },
    RevealGuardInCombat {
        estate_id: String,
        guard_id: String,
        reply: oneshot::Sender<Result<PublicGuardView, DomainError>>,
    },
}

/// Independent actor owning Town Banker hard caps, unlimited-gold Estate Safes, and hidden-tier guards.
pub struct HousingEstatesActor {
    bankers: HashMap<String, TownBankerAccount>,
    estates: HashMap<String, EstateDomainRecord>,
    wal: Option<WriteAheadStore>,
}

impl HousingEstatesActor {
    fn from_snapshot(snapshot: &WorldSnapshot, wal: Option<WriteAheadStore>) -> Self {
        let mut estates = HashMap::new();
        for (eid, rec) in &snapshot.estate_safes {
            estates.insert(
                eid.clone(),
                EstateDomainRecord {
                    estate_id: eid.clone(),
                    owner_id: rec.owner_id.clone(),
                    safe_gold: rec.stored_gold,
                    safe_item_count: rec.item_count,
                    guards: BTreeMap::new(),
                },
            );
        }
        Self {
            bankers: HashMap::new(),
            estates,
            wal,
        }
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
                let acct = self
                    .bankers
                    .entry(player_id.clone())
                    .or_insert_with(|| TownBankerAccount {
                        player_id: player_id.clone(),
                        gold: 0,
                        items: Vec::new(),
                    });
                let next = acct.gold.checked_add(amount_gold);
                let res = match next {
                    Some(total) if total <= TOWN_BANKER_GOLD_CAP => {
                        acct.gold = total;
                        Ok(total)
                    }
                    _ => Err(DomainError::BankerGoldCapExceeded {
                        player_id,
                        current: acct.gold,
                        attempted_add: amount_gold,
                        cap: TOWN_BANKER_GOLD_CAP,
                    }),
                };
                let _ = reply.send(res);
            }
            HousingEstatesCommand::BankerDepositItem {
                player_id,
                item_id,
                reply,
            } => {
                let acct = self
                    .bankers
                    .entry(player_id.clone())
                    .or_insert_with(|| TownBankerAccount {
                        player_id: player_id.clone(),
                        gold: 0,
                        items: Vec::new(),
                    });
                let res = if acct.items.len() >= TOWN_BANKER_SLOT_CAP {
                    Err(DomainError::BankerItemSlotCapExceeded {
                        player_id,
                        cap: TOWN_BANKER_SLOT_CAP,
                    })
                } else {
                    acct.items.push(item_id);
                    Ok(acct.items.len())
                };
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
                let rec = self
                    .estates
                    .entry(estate_id.clone())
                    .or_insert_with(|| EstateDomainRecord {
                        estate_id,
                        owner_id,
                        safe_gold: 0,
                        safe_item_count: 0,
                        guards: BTreeMap::new(),
                    })
                    .clone();
                let _ = reply.send(Ok(rec));
            }
            HousingEstatesCommand::DepositEstateSafe {
                estate_id,
                add_gold,
                add_items,
                reply,
            } => {
                let res = self.deposit_estate_safe(estate_id, add_gold, add_items).await;
                let _ = reply.send(res);
            }
            HousingEstatesCommand::HireEstateGuard {
                estate_id,
                guard_id,
                tier,
                reply,
            } => {
                let res = match self.estates.get_mut(&estate_id) {
                    Some(estate) => {
                        let guard = HiddenTierGuard {
                            guard_id: guard_id.clone(),
                            true_tier: tier,
                            combat_revealed: false,
                        };
                        let view = public_guard_view(&guard);
                        estate.guards.insert(guard_id, guard);
                        Ok(view)
                    }
                    None => Err(DomainError::EstateNotFound(estate_id)),
                };
                let _ = reply.send(res);
            }
            HousingEstatesCommand::ScoutEstateGuards { estate_id, reply } => {
                let res = match self.estates.get(&estate_id) {
                    Some(estate) => Ok(estate.guards.values().map(public_guard_view).collect()),
                    None => Err(DomainError::EstateNotFound(estate_id)),
                };
                let _ = reply.send(res);
            }
            HousingEstatesCommand::RevealGuardInCombat {
                estate_id,
                guard_id,
                reply,
            } => {
                let res = match self.estates.get_mut(&estate_id) {
                    Some(estate) => match estate.guards.get_mut(&guard_id) {
                        Some(guard) => {
                            guard.combat_revealed = true;
                            Ok(public_guard_view(guard))
                        }
                        None => Err(DomainError::GuardNotFound {
                            estate_id,
                            guard_id,
                        }),
                    },
                    None => Err(DomainError::EstateNotFound(estate_id)),
                };
                let _ = reply.send(res);
            }
        }
    }

    async fn deposit_estate_safe(
        &mut self,
        estate_id: String,
        add_gold: u64,
        add_items: u32,
    ) -> Result<EstateDomainRecord, DomainError> {
        let Some(estate) = self.estates.get_mut(&estate_id) else {
            return Err(DomainError::EstateNotFound(estate_id));
        };
        let new_gold = estate.safe_gold.saturating_add(add_gold);
        let new_items = estate.safe_item_count.saturating_add(add_items);
        let owner_id = estate.owner_id.clone();

        if let Some(wal) = &self.wal {
            wal.commit_durable(PersistMutation::EstateSafeUpdate {
                estate_id: estate_id.clone(),
                owner_id,
                stored_gold: new_gold,
                item_count: new_items,
            })
            .await?;
        }

        let estate = self.estates.get_mut(&estate_id).expect("checked");
        estate.safe_gold = new_gold;
        estate.safe_item_count = new_items;
        Ok(estate.clone())
    }
}

fn public_guard_view(guard: &HiddenTierGuard) -> PublicGuardView {
    if guard.combat_revealed {
        PublicGuardView {
            guard_id: guard.guard_id.clone(),
            display_name: format!("{:?}", guard.true_tier),
            revealed_tier: Some(guard.true_tier),
        }
    } else {
        PublicGuardView {
            guard_id: guard.guard_id.clone(),
            display_name: "Estate Guard".to_string(),
            revealed_tier: None,
        }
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
}

impl Default for RealmDomainConfig {
    fn default() -> Self {
        Self {
            economy_channel_capacity: DEFAULT_DOMAIN_CHANNEL_CAPACITY,
            castle_guild_channel_capacity: DEFAULT_DOMAIN_CHANNEL_CAPACITY,
            competitive_channel_capacity: DEFAULT_DOMAIN_CHANNEL_CAPACITY,
            housing_estates_channel_capacity: DEFAULT_DOMAIN_CHANNEL_CAPACITY,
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
        let castle_actor = CastleGuildActor::new(Some(economy_weak), wal.clone());
        let castle_shutdown = shutdown_rx.clone();
        tokio::spawn(async move {
            castle_actor.run(castle_guild_rx, castle_shutdown).await;
            let _ = castle_done_tx.send(true);
        });

        let (comp_done_tx, comp_done_rx) = watch::channel(false);
        let comp_actor = CompetitiveActor::from_snapshot(snapshot, wal.clone());
        let comp_shutdown = shutdown_rx.clone();
        tokio::spawn(async move {
            comp_actor.run(competitive_rx, comp_shutdown).await;
            let _ = comp_done_tx.send(true);
        });

        let (housing_done_tx, housing_done_rx) = watch::channel(false);
        let housing_actor = HousingEstatesActor::from_snapshot(snapshot, wal);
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
