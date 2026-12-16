//! Chronicles of Veldris — Card catalog, zero-pay-to-win deck rules, and
//! Tavern NPC game-learning progression.
//!
//! Players discover and learn Chronicles of Veldris by speaking with Tavern/Inn
//! NPCs across the World of Veldris. Every card belongs to an equal-access
//! catalog with zero pay-to-win stats or premium deck locks.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use thiserror::Error;

/// Minimum number of cards required in a legal tournament deck.
pub const MIN_DECK_SIZE: usize = 20;

/// Maximum number of cards allowed in a legal tournament deck.
pub const MAX_DECK_SIZE: usize = 40;

/// Maximum copies of any single card ID permitted per deck.
pub const MAX_COPIES_PER_CARD: usize = 2;

/// Maximum mana cost allowed on any Chronicles of Veldris card.
pub const MAX_CARD_MANA_COST: u8 = 10;

/// Elemental and martial disciplines of the World of Veldris.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ElementalSchool {
    Water,
    Wind,
    Fire,
    Light,
    Dark,
    Martial,
    LoreHero,
}

/// Tactical combat keywords available on Veldris unit cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CardKeyword {
    /// Enemies must attack a non-stealthed unit with Taunt before other targets.
    Taunt,
    /// Unit bypasses summoning sickness and may attack on the turn it is played.
    Haste,
    /// Damage dealt by this unit heals its controller's hero up to max HP.
    Lifesteal,
    /// Absorbs the first instance of damage this unit would take.
    Ward,
    /// Unit cannot be targeted by enemy attacks or spells until it attacks.
    Stealth,
    /// Deals +2 bonus damage to enemy heroes and carries excess unit damage to the hero.
    Siege,
}

/// Card category distinguishing board-summoned units from immediate spells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardKind {
    Unit { attack: i32, health: i32 },
    Spell { damage: i32, heal: i32 },
}

/// Immutable definition for a Chronicles of Veldris card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardDef {
    pub id: String,
    pub name: String,
    pub school: ElementalSchool,
    pub mana_cost: u8,
    pub kind: CardKind,
    pub keywords: Vec<CardKeyword>,
    pub lore_caption: String,
}

impl CardDef {
    /// Returns `true` if this card carries the given combat keyword.
    pub fn has_keyword(&self, keyword: CardKeyword) -> bool {
        self.keywords.contains(&keyword)
    }

    /// Returns `true` if this card summons a board unit.
    pub fn is_unit(&self) -> bool {
        matches!(self.kind, CardKind::Unit { .. })
    }

    /// Returns `true` if this card resolves as an instant spell.
    pub fn is_spell(&self) -> bool {
        matches!(self.kind, CardKind::Spell { .. })
    }

    /// Validates intrinsic card metadata and stat bounds.
    pub fn validate(&self) -> Result<(), DeckError> {
        if self.id.trim().is_empty() {
            return Err(DeckError::InvalidCardDefinition {
                card_id: self.id.clone(),
                reason: "card id cannot be empty".to_string(),
            });
        }
        if self.name.trim().is_empty() {
            return Err(DeckError::InvalidCardDefinition {
                card_id: self.id.clone(),
                reason: "card name cannot be empty".to_string(),
            });
        }
        if self.mana_cost > MAX_CARD_MANA_COST {
            return Err(DeckError::InvalidCardDefinition {
                card_id: self.id.clone(),
                reason: format!(
                    "mana cost {} exceeds maximum {}",
                    self.mana_cost, MAX_CARD_MANA_COST
                ),
            });
        }
        match self.kind {
            CardKind::Unit { attack, health } => {
                if attack < 0 || health <= 0 {
                    return Err(DeckError::InvalidCardDefinition {
                        card_id: self.id.clone(),
                        reason: format!(
                            "unit requires attack >= 0 and health > 0 (got {attack}/{health})"
                        ),
                    });
                }
            }
            CardKind::Spell { damage, heal } => {
                if !self.keywords.is_empty() {
                    return Err(DeckError::InvalidCardDefinition {
                        card_id: self.id.clone(),
                        reason: "spells cannot carry unit combat keywords".to_string(),
                    });
                }
                if damage < 0 || heal < 0 || (damage == 0 && heal == 0) {
                    return Err(DeckError::InvalidCardDefinition {
                        card_id: self.id.clone(),
                        reason: format!(
                            "spell requires non-negative damage/heal with at least one > 0 (got {damage}/{heal})"
                        ),
                    });
                }
            }
        }
        Ok(())
    }
}

/// Errors produced when building or validating a Chronicles of Veldris deck.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DeckError {
    #[error("deck '{deck_name}' has {actual} cards; minimum is {min}")]
    TooFewCards {
        deck_name: String,
        actual: usize,
        min: usize,
    },
    #[error("deck '{deck_name}' has {actual} cards; maximum is {max}")]
    TooManyCards {
        deck_name: String,
        actual: usize,
        max: usize,
    },
    #[error("card '{card_id}' appears {copies} times; maximum allowed is {max}")]
    TooManyCopies {
        card_id: String,
        copies: usize,
        max: usize,
    },
    #[error("invalid card definition for '{card_id}': {reason}")]
    InvalidCardDefinition { card_id: String, reason: String },
    #[error("card '{card_id}' appears with conflicting definitions in the same deck")]
    InconsistentCardDefinition { card_id: String },
    #[error("card '{card_id}' is not part of the equal-access Veldris catalog")]
    UnauthorizedCard { card_id: String },
}

/// Validated player deck for Chronicles of Veldris matches and tournaments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deck {
    pub name: String,
    pub cards: Vec<CardDef>,
}

impl Deck {
    /// Construct and validate a deck against size, copy-limit, and card integrity rules.
    pub fn new(name: impl Into<String>, cards: Vec<CardDef>) -> Result<Self, DeckError> {
        let deck = Self {
            name: name.into(),
            cards,
        };
        deck.validate()?;
        Ok(deck)
    }

    /// Number of cards currently in the deck.
    pub fn len(&self) -> usize {
        self.cards.len()
    }

    /// Returns `true` if the deck has zero cards.
    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }

    /// Validates deck size, copy limits (`<= MAX_COPIES_PER_CARD`), and card definitions.
    pub fn validate(&self) -> Result<(), DeckError> {
        if self.cards.len() < MIN_DECK_SIZE {
            return Err(DeckError::TooFewCards {
                deck_name: self.name.clone(),
                actual: self.cards.len(),
                min: MIN_DECK_SIZE,
            });
        }
        if self.cards.len() > MAX_DECK_SIZE {
            return Err(DeckError::TooManyCards {
                deck_name: self.name.clone(),
                actual: self.cards.len(),
                max: MAX_DECK_SIZE,
            });
        }

        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut seen_defs: HashMap<&str, &CardDef> = HashMap::new();

        for card in &self.cards {
            card.validate()?;
            if let Some(prev) = seen_defs.get(card.id.as_str()) {
                if *prev != card {
                    return Err(DeckError::InconsistentCardDefinition {
                        card_id: card.id.clone(),
                    });
                }
            } else {
                seen_defs.insert(card.id.as_str(), card);
            }

            let count = counts.entry(card.id.as_str()).or_insert(0);
            *count += 1;
            if *count > MAX_COPIES_PER_CARD {
                return Err(DeckError::TooManyCopies {
                    card_id: card.id.clone(),
                    copies: *count,
                    max: MAX_COPIES_PER_CARD,
                });
            }
        }

        Ok(())
    }

    /// Validates standard deck rules AND verifies every card matches the official
    /// zero-pay-to-win Veldris card catalog without stat modifications.
    pub fn validate_official_pool(&self) -> Result<(), DeckError> {
        self.validate()?;
        let catalog: HashMap<String, CardDef> = veldris_card_catalog()
            .into_iter()
            .map(|card| (card.id.clone(), card))
            .collect();

        for card in &self.cards {
            match catalog.get(&card.id) {
                Some(canonical) if canonical == card => {}
                Some(_) => {
                    return Err(DeckError::InvalidCardDefinition {
                        card_id: card.id.clone(),
                        reason: "card stats do not match the equal-access Veldris catalog"
                            .to_string(),
                    });
                }
                None => {
                    return Err(DeckError::UnauthorizedCard {
                        card_id: card.id.clone(),
                    });
                }
            }
        }
        Ok(())
    }
}

/// Complete equal-access (zero pay-to-win) card pool for Chronicles of Veldris.
pub fn veldris_card_catalog() -> Vec<CardDef> {
    vec![
        CardDef {
            id: "water_silverglade_initiate".to_string(),
            name: "Silverglade Tide-Caller".to_string(),
            school: ElementalSchool::Water,
            mana_cost: 1,
            kind: CardKind::Unit {
                attack: 1,
                health: 3,
            },
            keywords: vec![CardKeyword::Ward],
            lore_caption: "Apprentice of Aerindel's living aqueducts; turns first blows to mist."
                .to_string(),
        },
        CardDef {
            id: "martial_durnwick_shieldbearer".to_string(),
            name: "Durnwick Shieldbearer".to_string(),
            school: ElementalSchool::Martial,
            mana_cost: 1,
            kind: CardKind::Unit {
                attack: 1,
                health: 3,
            },
            keywords: vec![CardKeyword::Taunt],
            lore_caption: "Sworn town watch of Durnwick's granite gate.".to_string(),
        },
        CardDef {
            id: "wind_nyxspire_gale_runner".to_string(),
            name: "Nyxspire Gale-Runner".to_string(),
            school: ElementalSchool::Wind,
            mana_cost: 2,
            kind: CardKind::Unit {
                attack: 2,
                health: 1,
            },
            keywords: vec![CardKeyword::Haste],
            lore_caption: "Duskborn courier riding storm-drafts out of Nyxspire.".to_string(),
        },
        CardDef {
            id: "dark_bramble_shade".to_string(),
            name: "Bramblehill Shade".to_string(),
            school: ElementalSchool::Dark,
            mana_cost: 2,
            kind: CardKind::Unit {
                attack: 3,
                health: 1,
            },
            keywords: vec![CardKeyword::Stealth],
            lore_caption: "Shadow-clad scout trained along Pippin Bramble's hidden paths."
                .to_string(),
        },
        CardDef {
            id: "light_alderwatch_dawn_mend".to_string(),
            name: "Alderwatch Dawn-Mend".to_string(),
            school: ElementalSchool::Light,
            mana_cost: 2,
            kind: CardKind::Spell { damage: 0, heal: 5 },
            keywords: vec![],
            lore_caption: "Warm hearthlight prayer sung by Alderwatch field clerics."
                .to_string(),
        },
        CardDef {
            id: "fire_cinder_pact_bolt".to_string(),
            name: "Cinder Pact Bolt".to_string(),
            school: ElementalSchool::Fire,
            mana_cost: 2,
            kind: CardKind::Spell { damage: 3, heal: 0 },
            keywords: vec![],
            lore_caption: "A spark remembered from Kaelen Malakor's ancient vow.".to_string(),
        },
        CardDef {
            id: "dark_mournhaven_siphon".to_string(),
            name: "Mournhaven Siphon".to_string(),
            school: ElementalSchool::Dark,
            mana_cost: 3,
            kind: CardKind::Unit {
                attack: 3,
                health: 2,
            },
            keywords: vec![CardKeyword::Lifesteal],
            lore_caption: "Paleblood duelist drawing vitality back to its liege.".to_string(),
        },
        CardDef {
            id: "martial_ironhollow_ram".to_string(),
            name: "Ironhollow Battering Ram".to_string(),
            school: ElementalSchool::Martial,
            mana_cost: 3,
            kind: CardKind::Unit {
                attack: 3,
                health: 3,
            },
            keywords: vec![CardKeyword::Siege],
            lore_caption: "Granite-shod siege timber forged beneath Ironhollow Keep.".to_string(),
        },
        CardDef {
            id: "water_aerindel_fountain_guard".to_string(),
            name: "Aerindel's Fountain Guard".to_string(),
            school: ElementalSchool::Water,
            mana_cost: 3,
            kind: CardKind::Unit {
                attack: 2,
                health: 4,
            },
            keywords: vec![CardKeyword::Taunt, CardKeyword::Ward],
            lore_caption: "Protector of Aerindel's Arch, veiled in a shimmering tide-ward."
                .to_string(),
        },
        CardDef {
            id: "wind_malveth_tempest".to_string(),
            name: "Tempest of Nyxspire".to_string(),
            school: ElementalSchool::Wind,
            mana_cost: 4,
            kind: CardKind::Spell { damage: 4, heal: 0 },
            keywords: vec![],
            lore_caption: "Crackling storm-arc channeled from Malveth's Spire.".to_string(),
        },
        CardDef {
            id: "fire_brimstone_cinderhound".to_string(),
            name: "Brimstone Cinderhound".to_string(),
            school: ElementalSchool::Fire,
            mana_cost: 4,
            kind: CardKind::Unit {
                attack: 4,
                health: 3,
            },
            keywords: vec![CardKeyword::Haste],
            lore_caption: "Ashland mastiff loosed from the gates of Brimstone.".to_string(),
        },
        CardDef {
            id: "light_sera_mirror_warden".to_string(),
            name: "Sera's Mirror-Warden".to_string(),
            school: ElementalSchool::Light,
            mana_cost: 4,
            kind: CardKind::Unit {
                attack: 3,
                health: 4,
            },
            keywords: vec![CardKeyword::Ward, CardKeyword::Lifesteal],
            lore_caption: "Watcher of Sera's Mirror-Pool whose blade mends the wounded."
                .to_string(),
        },
        CardDef {
            id: "dark_grimhollow_drain".to_string(),
            name: "Soul-Drain of Grimhollow".to_string(),
            school: ElementalSchool::Dark,
            mana_cost: 4,
            kind: CardKind::Spell { damage: 3, heal: 3 },
            keywords: vec![],
            lore_caption: "Marshland hex drawn from King Veyl's sunken crypts.".to_string(),
        },
        CardDef {
            id: "lore_durgan_ironbrow".to_string(),
            name: "Thane Durgan Ironbrow".to_string(),
            school: ElementalSchool::LoreHero,
            mana_cost: 5,
            kind: CardKind::Unit {
                attack: 4,
                health: 6,
            },
            keywords: vec![CardKeyword::Taunt, CardKeyword::Siege],
            lore_caption: "Author of the Universal Guild Charter and carver of Ironhollow."
                .to_string(),
        },
        CardDef {
            id: "lore_vaelor_first_smith".to_string(),
            name: "Lord Vaelor, First Smith".to_string(),
            school: ElementalSchool::LoreHero,
            mana_cost: 6,
            kind: CardKind::Unit {
                attack: 5,
                health: 6,
            },
            keywords: vec![CardKeyword::Ward, CardKeyword::Siege],
            lore_caption: "No crown shall rule Veldris without the consent of steel."
                .to_string(),
        },
        CardDef {
            id: "lore_grommash_redtusk".to_string(),
            name: "War-Chief Grommash Redtusk".to_string(),
            school: ElementalSchool::LoreHero,
            mana_cost: 6,
            kind: CardKind::Unit {
                attack: 6,
                health: 4,
            },
            keywords: vec![CardKeyword::Haste, CardKeyword::Siege],
            lore_caption: "Co-founder of the Olympiad Tournament and terror of Kraghold."
                .to_string(),
        },
    ]
}

/// Builds the free, balanced 20-card starter deck provided to every player who
/// learns Chronicles of Veldris from a Tavern or Inn NPC (zero pay-to-win).
pub fn starter_veldris_deck() -> Deck {
    let starter_ids = [
        "water_silverglade_initiate",
        "martial_durnwick_shieldbearer",
        "wind_nyxspire_gale_runner",
        "dark_bramble_shade",
        "light_alderwatch_dawn_mend",
        "fire_cinder_pact_bolt",
        "dark_mournhaven_siphon",
        "martial_ironhollow_ram",
        "water_aerindel_fountain_guard",
        "lore_durgan_ironbrow",
    ];

    let catalog: HashMap<String, CardDef> = veldris_card_catalog()
        .into_iter()
        .map(|card| (card.id.clone(), card))
        .collect();

    let mut cards = Vec::with_capacity(MIN_DECK_SIZE);
    for id in starter_ids {
        let card = catalog
            .get(id)
            .expect("starter deck card ID must exist in veldris_card_catalog");
        cards.push(card.clone());
        cards.push(card.clone());
    }

    Deck {
        name: "Veldris Tavern Starter".to_string(),
        cards,
    }
}

/// Record proving a player learned Chronicles of Veldris from an in-world Tavern/Inn NPC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TavernLearningRecord {
    pub player_id: String,
    pub tavern_npc_id: String,
}

/// Errors produced when recording or verifying Tavern NPC card-game learning.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum TavernLearnerError {
    #[error("player_id cannot be empty")]
    EmptyPlayerId,
    #[error("tavern_npc_id cannot be empty")]
    EmptyTavernNpcId,
}

/// Registry tracking which players have spoken to a Tavern/Inn NPC to learn
/// Chronicles of Veldris before entering ranked tavern tournaments.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TavernGameLearner {
    learned_players: BTreeMap<String, TavernLearningRecord>,
}

impl TavernGameLearner {
    /// Creates an empty Tavern game-learning registry.
    pub fn new() -> Self {
        Self {
            learned_players: BTreeMap::new(),
        }
    }

    /// Teaches Chronicles of Veldris to `player_id` via `tavern_npc_id`.
    ///
    /// Returns `Ok(true)` if the player learned the rules for the first time,
    /// or `Ok(false)` if they had already learned them from a Tavern NPC.
    pub fn learn_from_tavern_npc(
        &mut self,
        player_id: impl Into<String>,
        tavern_npc_id: impl Into<String>,
    ) -> Result<bool, TavernLearnerError> {
        let player_id = player_id.into();
        let tavern_npc_id = tavern_npc_id.into();

        if player_id.trim().is_empty() {
            return Err(TavernLearnerError::EmptyPlayerId);
        }
        if tavern_npc_id.trim().is_empty() {
            return Err(TavernLearnerError::EmptyTavernNpcId);
        }

        if self.learned_players.contains_key(&player_id) {
            return Ok(false);
        }

        self.learned_players.insert(
            player_id.clone(),
            TavernLearningRecord {
                player_id,
                tavern_npc_id,
            },
        );
        Ok(true)
    }

    /// Returns `true` if `player_id` has learned Chronicles of Veldris from a Tavern NPC.
    pub fn has_learned(&self, player_id: &str) -> bool {
        self.learned_players.contains_key(player_id)
    }

    /// Returns the recorded Tavern NPC details for `player_id`, if any.
    pub fn learning_record(&self, player_id: &str) -> Option<&TavernLearningRecord> {
        self.learned_players.get(player_id)
    }

    /// Total number of players who have learned Chronicles of Veldris from Tavern NPCs.
    pub fn learned_player_count(&self) -> usize {
        self.learned_players.len()
    }
}
