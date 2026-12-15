//! Ultima Online-style Estates, Guild Halls, Castles & Expanding Physical Safes.
//!
//! Unlike the hard-capped Safe-Zone Town Banker, physical safes store unlimited gold —
//! but as stored gold grows, the 3D physical safe expands and requires more interior
//! floor area, pushing prosperous players and guilds to upgrade from Cottages to Manors,
//! Guild Halls, and conquered Castle Vaults.

use crate::banker::StoredItem;
use crate::henchmen::{
    HenchmanTier, HiredHenchman, InfiltrationOutcome, PublicHenchmanView, StealthTier,
    AMBUSH_KARMA_PENALTY,
};
use crate::lockpick::{LockDifficulty, LockpickSession};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use world_schema::LoreBook;

/// Minimum page count required for collectible Lore Books placed on estate bookshelves.
pub const MIN_LORE_BOOK_PAGES: usize = 10;

/// Property archetype governing interior safe floor area, guard slots, pricing, and bookshelves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PropertyKind {
    Cottage,
    Townhouse,
    Manor,
    PurchasableGuildHall,
    ConquerableGuildHall,
    CastleVault,
}

impl PropertyKind {
    /// Maximum floor area (square meters) available for the property's expanding physical safe.
    pub fn max_safe_footprint_m2(self) -> f32 {
        match self {
            Self::Cottage => 4.0,
            Self::Townhouse => 9.0,
            Self::Manor => 20.0,
            Self::PurchasableGuildHall => 45.0,
            Self::ConquerableGuildHall => 75.0,
            Self::CastleVault => 200.0,
        }
    }

    /// Maximum number of stationed henchmen allowed inside this property.
    pub fn max_henchman_slots(self) -> usize {
        match self {
            Self::Cottage => 2,
            Self::Townhouse => 4,
            Self::Manor => 8,
            Self::PurchasableGuildHall => 14,
            Self::ConquerableGuildHall => 20,
            Self::CastleVault => 36,
        }
    }

    /// Base purchase price in gold (`0` for properties acquired exclusively through conquest).
    pub fn base_purchase_price(self) -> u64 {
        match self {
            Self::Cottage => 15_000,
            Self::Townhouse => 65_000,
            Self::Manor => 250_000,
            Self::PurchasableGuildHall => 750_000,
            Self::ConquerableGuildHall => 0,
            Self::CastleVault => 0,
        }
    }

    /// Maximum number of 10+ page collectible Lore Books that fit on the property's bookshelves.
    pub fn bookshelf_capacity(self) -> usize {
        match self {
            Self::Cottage => 15,
            Self::Townhouse => 40,
            Self::Manor => 120,
            Self::PurchasableGuildHall => 250,
            Self::ConquerableGuildHall => 400,
            Self::CastleVault => 1_000,
        }
    }

    /// Default weekly protection tax rate paid to an adjacent castle-owning guild.
    pub fn default_protection_tax_rate(self) -> f32 {
        match self {
            Self::PurchasableGuildHall => 0.10,
            _ => 0.0,
        }
    }
}

/// Errors produced by Estate management operations.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum EstateError {
    #[error(
        "expanding safe requires {required_m2:.2} m^2, exceeding {property_kind:?} room capacity of {max_room_m2:.2} m^2"
    )]
    SafeExceedsRoomCapacity {
        required_m2: f32,
        max_room_m2: f32,
        property_kind: PropertyKind,
    },
    #[error("safe gold overflow")]
    GoldOverflow,
    #[error("insufficient gold in physical safe (available: {available}, requested: {requested})")]
    InsufficientSafeGold { available: u64, requested: u64 },
    #[error("item '{0}' not found in physical safe")]
    ItemNotFound(String),
    #[error("estate henchman slots full ({current}/{max})")]
    HenchmanSlotsFull { current: usize, max: usize },
    #[error("henchman with guard_id '{0}' is already stationed at this estate")]
    DuplicateGuardId(String),
    #[error("bookshelf is full ({current}/{max} books)")]
    BookshelfFull { current: usize, max: usize },
    #[error("lore book '{book_id}' has only {page_count} pages (minimum {min_pages} required)")]
    LoreBookTooShort {
        book_id: String,
        page_count: usize,
        min_pages: usize,
    },
    #[error("lore book '{0}' is already shelved in this estate")]
    BookAlreadyShelved(String),
}

/// Physical 3D safe / vault with unlimited gold capacity whose footprint grows with wealth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicalSafe {
    pub gold: u64,
    pub stored_items: Vec<StoredItem>,
    pub lock_difficulty: LockDifficulty,
}

impl PhysicalSafe {
    pub fn new(lock_difficulty: LockDifficulty) -> Self {
        Self {
            gold: 0,
            stored_items: Vec::new(),
            lock_difficulty,
        }
    }

    /// Compute the physical 3D bounding scale `[width_x, height_y, depth_z]` in meters for `gold`.
    pub fn scale_3d_for_gold(gold: u64) -> [f32; 3] {
        if gold == 0 {
            return [0.80, 0.70, 0.80];
        }
        let g = gold as f64;
        let width_depth = (0.80 + 0.08 * g.powf(0.23)) as f32;
        let height = (0.70 + 0.055 * g.powf(0.21)) as f32;
        [width_depth, height, width_depth]
    }

    /// Compute the 2D floor footprint (square meters) occupied by a safe storing `gold`.
    pub fn footprint_m2_for_gold(gold: u64) -> f32 {
        let [w, _, d] = Self::scale_3d_for_gold(gold);
        w * d
    }

    /// Current 3D scale `[width_x, height_y, depth_z]` in meters of this physical safe.
    pub fn safe_scale_3d(&self) -> [f32; 3] {
        Self::scale_3d_for_gold(self.gold)
    }

    /// Current interior floor footprint (square meters) consumed by this physical safe.
    pub fn safe_footprint_m2(&self) -> f32 {
        Self::footprint_m2_for_gold(self.gold)
    }
}

/// Player or Guild-owned physical estate in the open world or castle grounds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Estate {
    pub estate_id: String,
    pub owner_id: String,
    pub guild_id: Option<String>,
    pub co_owners: Vec<String>,
    pub property_kind: PropertyKind,
    pub safe: PhysicalSafe,
    pub henchmen: Vec<HiredHenchman>,
    pub bookshelf_book_ids: Vec<String>,
    pub adjacent_castle_id: Option<String>,
    pub town_protection_tax_rate: f32,
    pub in_combat: bool,
}

impl Estate {
    pub fn new(
        estate_id: impl Into<String>,
        owner_id: impl Into<String>,
        property_kind: PropertyKind,
    ) -> Self {
        let default_lock = match property_kind {
            PropertyKind::Cottage => LockDifficulty::Simple,
            PropertyKind::Townhouse => LockDifficulty::Sturdy,
            PropertyKind::Manor => LockDifficulty::Reinforced,
            PropertyKind::PurchasableGuildHall => LockDifficulty::Masterwork,
            PropertyKind::ConquerableGuildHall | PropertyKind::CastleVault => {
                LockDifficulty::GrandVault
            }
        };
        Self {
            estate_id: estate_id.into(),
            owner_id: owner_id.into(),
            guild_id: None,
            co_owners: Vec::new(),
            property_kind,
            safe: PhysicalSafe::new(default_lock),
            henchmen: Vec::new(),
            bookshelf_book_ids: Vec::new(),
            adjacent_castle_id: None,
            town_protection_tax_rate: property_kind.default_protection_tax_rate(),
            in_combat: false,
        }
    }

    pub fn with_guild(mut self, guild_id: impl Into<String>) -> Self {
        self.guild_id = Some(guild_id.into());
        self
    }

    pub fn with_adjacent_castle(
        mut self,
        castle_id: impl Into<String>,
        protection_tax_rate: f32,
    ) -> Self {
        self.adjacent_castle_id = Some(castle_id.into());
        self.town_protection_tax_rate = protection_tax_rate.clamp(0.0, 0.50);
        self
    }

    /// Returns true if `player_id` is the primary owner or a registered co-owner.
    pub fn is_authorized(&self, player_id: &str) -> bool {
        self.owner_id == player_id || self.co_owners.iter().any(|c| c == player_id)
    }

    pub fn add_co_owner(&mut self, co_owner_id: impl Into<String>) {
        let id = co_owner_id.into();
        if !self.is_authorized(&id) {
            self.co_owners.push(id);
        }
    }

    pub fn remove_co_owner(&mut self, co_owner_id: &str) -> bool {
        let before = self.co_owners.len();
        self.co_owners.retain(|c| c != co_owner_id);
        self.co_owners.len() < before
    }

    /// Deposit gold into the estate's physical safe, ensuring the expanded safe fits the room.
    pub fn deposit_gold(&mut self, amount: u64) -> Result<u64, EstateError> {
        let projected_gold = self
            .safe
            .gold
            .checked_add(amount)
            .ok_or(EstateError::GoldOverflow)?;
        let required_m2 = PhysicalSafe::footprint_m2_for_gold(projected_gold);
        let max_room_m2 = self.property_kind.max_safe_footprint_m2();

        if required_m2 > max_room_m2 {
            return Err(EstateError::SafeExceedsRoomCapacity {
                required_m2,
                max_room_m2,
                property_kind: self.property_kind,
            });
        }

        self.safe.gold = projected_gold;
        Ok(self.safe.gold)
    }

    /// Withdraw gold from the estate's physical safe (shrinking its footprint accordingly).
    pub fn withdraw_gold(&mut self, amount: u64) -> Result<u64, EstateError> {
        if amount > self.safe.gold {
            return Err(EstateError::InsufficientSafeGold {
                available: self.safe.gold,
                requested: amount,
            });
        }
        self.safe.gold -= amount;
        Ok(self.safe.gold)
    }

    pub fn deposit_item(&mut self, item: StoredItem) {
        self.safe.stored_items.push(item);
    }

    pub fn withdraw_item(&mut self, item_id: &str) -> Result<StoredItem, EstateError> {
        let idx = self
            .safe
            .stored_items
            .iter()
            .position(|item| item.item_id == item_id)
            .ok_or_else(|| EstateError::ItemNotFound(item_id.to_string()))?;
        Ok(self.safe.stored_items.remove(idx))
    }

    /// Hire and station a henchman at this estate, returning the upfront hire cost.
    pub fn hire_henchman(
        &mut self,
        guard_id: impl Into<String>,
        tier: HenchmanTier,
    ) -> Result<u64, EstateError> {
        let guard_id = guard_id.into();
        let max = self.property_kind.max_henchman_slots();
        if self.henchmen.len() >= max {
            return Err(EstateError::HenchmanSlotsFull {
                current: self.henchmen.len(),
                max,
            });
        }
        if self.henchmen.iter().any(|g| g.guard_id == guard_id) {
            return Err(EstateError::DuplicateGuardId(guard_id));
        }
        self.henchmen.push(HiredHenchman::new(guard_id, tier));
        Ok(tier.hire_cost())
    }

    /// Combined daily gold upkeep for all stationed henchmen.
    pub fn total_daily_henchman_upkeep(&self) -> u64 {
        self.henchmen
            .iter()
            .map(|g| g.tier.daily_upkeep())
            .fold(0u64, u64::saturating_add)
    }

    /// Shelve a validated 10+ page collectible `LoreBook` onto the estate's bookshelves.
    pub fn shelve_lore_book(&mut self, book: &LoreBook) -> Result<usize, EstateError> {
        if book.pages.len() < MIN_LORE_BOOK_PAGES {
            return Err(EstateError::LoreBookTooShort {
                book_id: book.id.clone(),
                page_count: book.pages.len(),
                min_pages: MIN_LORE_BOOK_PAGES,
            });
        }
        self.shelve_book_id(book.id.clone())
    }

    /// Shelve a Lore Book by ID, enforcing bookshelf capacity and uniqueness.
    pub fn shelve_book_id(&mut self, book_id: impl Into<String>) -> Result<usize, EstateError> {
        let book_id = book_id.into();
        if self.bookshelf_book_ids.iter().any(|id| id == &book_id) {
            return Err(EstateError::BookAlreadyShelved(book_id));
        }
        let max = self.property_kind.bookshelf_capacity();
        if self.bookshelf_book_ids.len() >= max {
            return Err(EstateError::BookshelfFull {
                current: self.bookshelf_book_ids.len(),
                max,
            });
        }
        self.bookshelf_book_ids.push(book_id);
        Ok(self.bookshelf_book_ids.len())
    }

    /// Compute weekly protection tax owed by a `PurchasableGuildHall` to its adjacent castle guild.
    pub fn weekly_protection_tax_due(&self, weekly_guild_revenue: u64) -> u64 {
        if self.property_kind != PropertyKind::PurchasableGuildHall
            || self.adjacent_castle_id.is_none()
            || self.town_protection_tax_rate <= 0.0
        {
            return 0;
        }
        let rate = self.town_protection_tax_rate.clamp(0.0, 0.50) as f64;
        (weekly_guild_revenue as f64 * rate).round() as u64
    }

    /// Inspect stationed estate guards from `viewer_id`'s perspective.
    ///
    /// STRICT ANTI-LEAKAGE RULE: `revealed_tier` is `Some(...)` ONLY if `viewer_id` is
    /// the owner/co-owner, OR `in_combat == true`, OR that specific guard has already
    /// engaged `viewer_id`. Otherwise `revealed_tier` is STRICTLY `None` and the guard
    /// appears generically as `"Estate Guard"`.
    pub fn inspect_guards(&self, viewer_id: &str, in_combat: bool) -> Vec<PublicHenchmanView> {
        let is_owner = self.is_authorized(viewer_id);
        self.henchmen
            .iter()
            .map(|guard| {
                let reveal = is_owner || in_combat || guard.has_engaged(viewer_id);
                guard.to_public_view(reveal)
            })
            .collect()
    }

    /// Evaluate an intruder sneaking into or walking through this estate.
    ///
    /// If any stationed guard detects `(stealth_tier, stealth_rating)`, those guards are
    /// marked engaged against `intruder_id`, `self.in_combat` becomes `true`, and
    /// `InfiltrationOutcome::Ambushed` is returned with `criminal_flag_triggered = true`
    /// and `karma_penalty = 250` (Q1a = A). Otherwise returns `Undetected` while keeping
    /// all guard tiers hidden.
    pub fn evaluate_infiltration(
        &mut self,
        intruder_id: &str,
        stealth_tier: StealthTier,
        stealth_rating: u32,
    ) -> InfiltrationOutcome {
        let mut revealed_guards = Vec::new();
        for guard in &mut self.henchmen {
            if guard.tier.can_detect(stealth_tier, stealth_rating) {
                guard.mark_engaged(intruder_id);
                revealed_guards.push(guard.to_public_view(true));
            }
        }

        if !revealed_guards.is_empty() {
            self.in_combat = true;
            InfiltrationOutcome::Ambushed {
                revealed_guards,
                criminal_flag_triggered: true,
                karma_penalty: AMBUSH_KARMA_PENALTY,
            }
        } else {
            InfiltrationOutcome::Undetected {
                active_guard_count: self.henchmen.len(),
            }
        }
    }

    /// Start a server-authoritative Skyrim-style lockpicking session against this estate's safe.
    pub fn begin_safe_lockpick(&self, seed: u64) -> LockpickSession {
        LockpickSession::from_seed(self.safe.lock_difficulty, seed)
    }
}
