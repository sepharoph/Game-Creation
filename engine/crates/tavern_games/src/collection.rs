//! Persistent Card Collection & Owned-Card Custom Deck Builder for Chronicles of Veldris.
//!
//! Players accumulate card copies through Tavern starter grants, match rewards,
//! world quests, or crafting via the universal `Cardsmith` profession (zero pay-to-win —
//! no cash-shop boosters or stat-boosted cards). Custom decks strictly enforce that
//! a player may include only cards they own (up to owned copies), while preserving
//! tournament deck legality (`MIN_DECK_SIZE = 20`, `MAX_DECK_SIZE = 40`, `MAX_COPIES_PER_CARD = 2`).

use crate::cards::{starter_veldris_deck, veldris_card_catalog, CardDef, Deck, DeckError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use thiserror::Error;

/// Rarity and Cardsmith crafting progression tier for Chronicles of Veldris cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CardRarity {
    Common,
    Uncommon,
    Rare,
    Epic,
    Mythic,
}

impl CardRarity {
    /// Returns all five card rarities in ascending power/crafting order.
    pub const fn all() -> [Self; 5] {
        [
            Self::Common,
            Self::Uncommon,
            Self::Rare,
            Self::Epic,
            Self::Mythic,
        ]
    }

    /// Minimum `Cardsmith` profession level required to craft a card of this rarity.
    pub const fn required_cardsmith_level(self) -> u8 {
        match self {
            Self::Common => 1,
            Self::Uncommon => 20,
            Self::Rare => 45,
            Self::Epic => 70,
            Self::Mythic => 90,
        }
    }

    /// Ascending effectiveness tier (`1..=5`) corresponding to this rarity.
    pub const fn effectiveness_tier(self) -> u8 {
        match self {
            Self::Common => 1,
            Self::Uncommon => 2,
            Self::Rare => 3,
            Self::Epic => 4,
            Self::Mythic => 5,
        }
    }

    /// Human-readable rarity title.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Common => "Common",
            Self::Uncommon => "Uncommon",
            Self::Rare => "Rare",
            Self::Epic => "Epic",
            Self::Mythic => "Mythic",
        }
    }
}

/// Resolves the canonical `CardRarity` for an official Veldris catalog card ID.
pub fn card_rarity_for(card_id: &str) -> CardRarity {
    match card_id {
        "water_silverglade_initiate"
        | "martial_durnwick_shieldbearer"
        | "wind_nyxspire_gale_runner"
        | "dark_bramble_shade"
        | "light_alderwatch_dawn_mend"
        | "fire_cinder_pact_bolt" => CardRarity::Common,

        "dark_mournhaven_siphon"
        | "martial_ironhollow_ram"
        | "water_aerindel_fountain_guard" => CardRarity::Uncommon,

        "wind_malveth_tempest"
        | "fire_brimstone_cinderhound"
        | "light_sera_mirror_warden"
        | "dark_grimhollow_drain" => CardRarity::Rare,

        "lore_durgan_ironbrow" => CardRarity::Epic,

        "lore_vaelor_first_smith" | "lore_grommash_redtusk" => CardRarity::Mythic,

        _ => CardRarity::Common,
    }
}

/// Errors returned when constructing a custom deck from a player's `CardCollection`.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CollectionError {
    #[error("deck name cannot be empty")]
    EmptyDeckName,
    #[error("card '{card_id}' does not exist in the provided card catalog")]
    UnknownCatalogCard { card_id: String },
    #[error("insufficient owned copies of '{card_id}': requested {requested}, owned {owned}")]
    InsufficientOwnedCopies {
        card_id: String,
        requested: usize,
        owned: u32,
    },
    #[error(transparent)]
    Deck(#[from] DeckError),
}

/// Persistent per-player Chronicles of Veldris card binder tracking owned copy counts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardCollection {
    pub player_id: String,
    pub owned_cards: BTreeMap<String, u32>,
}

impl CardCollection {
    /// Creates an empty card collection for `player_id`.
    pub fn new(player_id: impl Into<String>) -> Self {
        Self {
            player_id: player_id.into(),
            owned_cards: BTreeMap::new(),
        }
    }

    /// Grants the free 20-card Tavern starter collection (10 distinct cards × 2 copies).
    ///
    /// Idempotent: ensures the player owns at least the starter copy count for each starter
    /// card without inflating counts if called more than once.
    pub fn grant_starter_cards(&mut self) {
        let mut starter_counts: BTreeMap<String, u32> = BTreeMap::new();
        for card in starter_veldris_deck().cards {
            *starter_counts.entry(card.id).or_insert(0) += 1;
        }
        for (card_id, min_copies) in starter_counts {
            let entry = self.owned_cards.entry(card_id).or_insert(0);
            if *entry < min_copies {
                *entry = min_copies;
            }
        }
    }

    /// Adds `count` owned copies of `card_id` (from matches, quests, or Cardsmith crafting)
    /// and returns the updated owned copy count.
    pub fn add_card(&mut self, card_id: impl Into<String>, count: u32) -> u32 {
        let card_id = card_id.into();
        if count == 0 {
            return self.owned_copies(&card_id);
        }
        let entry = self.owned_cards.entry(card_id).or_insert(0);
        *entry = entry.saturating_add(count);
        *entry
    }

    /// Returns the number of copies of `card_id` currently owned by this player.
    pub fn owned_copies(&self, card_id: &str) -> u32 {
        self.owned_cards.get(card_id).copied().unwrap_or(0)
    }

    /// Number of distinct card IDs with at least 1 owned copy.
    pub fn distinct_cards_owned(&self) -> usize {
        self.owned_cards.values().filter(|&&count| count > 0).count()
    }

    /// Total number of card copies owned across the entire collection.
    pub fn total_cards_owned(&self) -> u64 {
        self.owned_cards.values().map(|&c| c as u64).sum()
    }

    /// Builds and validates a custom tournament deck from `card_ids` against `catalog`.
    ///
    /// Enforces:
    /// 1. Non-empty deck name.
    /// 2. Every requested `card_id` exists in `catalog`.
    /// 3. Player owns at least as many copies of every `card_id` as requested.
    /// 4. Standard Chronicles of Veldris deck legality (`MIN_DECK_SIZE = 20`,
    ///    `MAX_DECK_SIZE = 40`, `MAX_COPIES_PER_CARD = 2`, and valid card definitions).
    pub fn build_custom_deck(
        &self,
        deck_name: impl Into<String>,
        card_ids: &[String],
        catalog: &[CardDef],
    ) -> Result<Deck, CollectionError> {
        let deck_name = deck_name.into();
        if deck_name.trim().is_empty() {
            return Err(CollectionError::EmptyDeckName);
        }

        let catalog_map: HashMap<&str, &CardDef> = catalog
            .iter()
            .map(|card| (card.id.as_str(), card))
            .collect();

        let mut requested_counts: HashMap<&str, usize> = HashMap::new();
        let mut resolved_cards = Vec::with_capacity(card_ids.len());

        for card_id in card_ids {
            let Some(&card_def) = catalog_map.get(card_id.as_str()) else {
                return Err(CollectionError::UnknownCatalogCard {
                    card_id: card_id.clone(),
                });
            };

            let req = requested_counts.entry(card_id.as_str()).or_insert(0);
            *req += 1;

            let owned = self.owned_copies(card_id);
            if *req > owned as usize {
                return Err(CollectionError::InsufficientOwnedCopies {
                    card_id: card_id.clone(),
                    requested: *req,
                    owned,
                });
            }

            resolved_cards.push(card_def.clone());
        }

        let deck = Deck::new(deck_name, resolved_cards)?;
        Ok(deck)
    }

    /// Convenience wrapper building a custom deck against the official `veldris_card_catalog()`.
    pub fn build_official_custom_deck(
        &self,
        deck_name: impl Into<String>,
        card_ids: &[String],
    ) -> Result<Deck, CollectionError> {
        let catalog = veldris_card_catalog();
        self.build_custom_deck(deck_name, card_ids, &catalog)
    }
}
