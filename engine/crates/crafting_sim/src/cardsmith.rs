//! Universal `Cardsmith` Profession — Chronicles of Veldris Card Crafting Pipeline.
//!
//! Open to ALL 9 playable Veldris races with zero job caps, requiring the civilian
//! `CardsmithApron` uniform and `InscribingQuill` tool. Higher card effectiveness tiers
//! strictly require higher `Cardsmith` skill levels (`Common` Lv. 1 → `Uncommon` Lv. 20 →
//! `Rare` Lv. 45 → `Epic` Lv. 70 → `Mythic` Lv. 90) and rarer inscribed materials
//! (`PineParchment`, `OakInk`, `SilverFoil`, `MythrilDust`, `ArcaneEssence`).
//!
//! Crafting a card atomically validates loadout, Cardsmith level, and ingredients,
//! consumes materials, awards Cardsmith XP/level-ups, and returns the crafted `card_id`
//! ready to add directly to a player's `CardCollection`.

use crate::professions::{
    CharacterProfessions, EquippedLoadout, ProfessionError, ProfessionKind, SkillUpReport,
    UniformRequirement,
};
use crate::recipes::{CraftingInventory, Ingredient};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Canonical item ID for Pine Parchment (`CardsmithMaterial::PineParchment`).
pub const MAT_PINE_PARCHMENT: &str = "pine_parchment";

/// Canonical item ID for Oak Ink (`CardsmithMaterial::OakInk`).
pub const MAT_OAK_INK: &str = "oak_ink";

/// Canonical item ID for Silver Foil (`CardsmithMaterial::SilverFoil`).
pub const MAT_SILVER_FOIL: &str = "silver_foil";

/// Canonical item ID for Mythril Dust (`CardsmithMaterial::MythrilDust`).
pub const MAT_MYTHRIL_DUST: &str = "mythril_dust";

/// Canonical item ID for Arcane Essence (`CardsmithMaterial::ArcaneEssence`).
pub const MAT_ARCANE_ESSENCE: &str = "arcane_essence";

/// Specialized inscription materials used by Veldris Cardsmiths.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CardsmithMaterial {
    PineParchment,
    OakInk,
    SilverFoil,
    MythrilDust,
    ArcaneEssence,
}

impl CardsmithMaterial {
    /// Returns all five canonical Cardsmith materials.
    pub const fn all() -> [Self; 5] {
        [
            Self::PineParchment,
            Self::OakInk,
            Self::SilverFoil,
            Self::MythrilDust,
            Self::ArcaneEssence,
        ]
    }

    /// Inventory item ID used inside `CraftingInventory` and `Ingredient`.
    pub const fn item_id(self) -> &'static str {
        match self {
            Self::PineParchment => MAT_PINE_PARCHMENT,
            Self::OakInk => MAT_OAK_INK,
            Self::SilverFoil => MAT_SILVER_FOIL,
            Self::MythrilDust => MAT_MYTHRIL_DUST,
            Self::ArcaneEssence => MAT_ARCANE_ESSENCE,
        }
    }

    /// Convenience constructor building an `Ingredient` for this Cardsmith material.
    pub fn ingredient(self, quantity: u32) -> Ingredient {
        Ingredient::new(self.item_id(), quantity)
    }
}

/// Card crafting progression tier mapping card effectiveness strictly to Cardsmith level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CardCraftTier {
    /// Cardsmith Level `1+`.
    Common,
    /// Cardsmith Level `20+`.
    Uncommon,
    /// Cardsmith Level `45+`.
    Rare,
    /// Cardsmith Level `70+`.
    Epic,
    /// Cardsmith Level `90+`.
    Mythic,
}

impl CardCraftTier {
    /// Returns all five tiers in strictly ascending Cardsmith skill order.
    pub const fn all() -> [Self; 5] {
        [
            Self::Common,
            Self::Uncommon,
            Self::Rare,
            Self::Epic,
            Self::Mythic,
        ]
    }

    /// Minimum `Cardsmith` profession level strictly required for this tier.
    pub const fn min_cardsmith_level(self) -> u32 {
        match self {
            Self::Common => 1,
            Self::Uncommon => 20,
            Self::Rare => 45,
            Self::Epic => 70,
            Self::Mythic => 90,
        }
    }

    /// Baseline effectiveness score band for this tier (strictly ascending with level).
    pub const fn min_effectiveness_score(self) -> u32 {
        match self {
            Self::Common => 10,
            Self::Uncommon => 30,
            Self::Rare => 55,
            Self::Epic => 80,
            Self::Mythic => 100,
        }
    }

    /// Human-readable tier name.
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

/// Declarative Cardsmith recipe for inscribing a Chronicles of Veldris card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardsmithRecipe {
    pub card_id: String,
    pub card_name: String,
    pub tier: CardCraftTier,
    pub min_cardsmith_level: u32,
    pub effectiveness_score: u32,
    pub ingredients: Vec<Ingredient>,
    pub xp_reward: u64,
}

impl CardsmithRecipe {
    /// Validates recipe invariants ensuring higher tiers strictly enforce higher level & score.
    pub fn validate(&self) -> Result<(), CardsmithError> {
        if self.card_id.trim().is_empty() {
            return Err(CardsmithError::InvalidRecipe {
                card_id: self.card_id.clone(),
                reason: "card_id cannot be empty".to_string(),
            });
        }
        if self.card_name.trim().is_empty() {
            return Err(CardsmithError::InvalidRecipe {
                card_id: self.card_id.clone(),
                reason: "card_name cannot be empty".to_string(),
            });
        }
        let tier_min_lvl = self.tier.min_cardsmith_level();
        if self.min_cardsmith_level < tier_min_lvl {
            return Err(CardsmithError::InvalidRecipe {
                card_id: self.card_id.clone(),
                reason: format!(
                    "{:?} tier requires min_cardsmith_level >= {tier_min_lvl}, got {}",
                    self.tier, self.min_cardsmith_level
                ),
            });
        }
        let tier_min_eff = self.tier.min_effectiveness_score();
        if self.effectiveness_score < tier_min_eff {
            return Err(CardsmithError::InvalidRecipe {
                card_id: self.card_id.clone(),
                reason: format!(
                    "{:?} tier requires effectiveness_score >= {tier_min_eff}, got {}",
                    self.tier, self.effectiveness_score
                ),
            });
        }
        if self.ingredients.is_empty() {
            return Err(CardsmithError::InvalidRecipe {
                card_id: self.card_id.clone(),
                reason: "cardsmith recipe requires at least one material ingredient".to_string(),
            });
        }
        Ok(())
    }
}

/// Errors produced when validating or executing a Cardsmith inscription recipe.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum CardsmithError {
    #[error("unknown cardsmith recipe for card '{card_id}'")]
    UnknownCardRecipe { card_id: String },
    #[error(transparent)]
    Profession(#[from] ProfessionError),
    #[error(
        "Cardsmith level {actual} is too low to craft '{card_id}' ({tier:?} requires level {required})"
    )]
    InsufficientCardsmithLevel {
        card_id: String,
        tier: CardCraftTier,
        required: u32,
        actual: u32,
    },
    #[error("missing cardsmith material '{item_id}': need {required}, have {available}")]
    MissingMaterial {
        item_id: String,
        required: u32,
        available: u32,
    },
    #[error("invalid cardsmith recipe '{card_id}': {reason}")]
    InvalidRecipe { card_id: String, reason: String },
}

/// Result returned when `craft_card` succeeds, carrying the crafted `card_id` for `CardCollection`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardCraftOutcome {
    pub card_id: String,
    pub card_name: String,
    pub tier: CardCraftTier,
    pub effectiveness_score: u32,
    pub copies_crafted: u32,
    pub xp_gained: u64,
    pub skill_up: SkillUpReport,
}

/// Indexed collection of Cardsmith recipes serializable to/from plain-text JSON.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardsmithGrimoire {
    pub recipes: BTreeMap<String, CardsmithRecipe>,
}

impl CardsmithGrimoire {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers or replaces a `CardsmithRecipe` indexed by its `card_id`.
    pub fn register(&mut self, recipe: CardsmithRecipe) {
        self.recipes.insert(recipe.card_id.clone(), recipe);
    }

    /// Looks up a recipe by Chronicles of Veldris `card_id`.
    pub fn get(&self, card_id: &str) -> Option<&CardsmithRecipe> {
        self.recipes.get(card_id)
    }

    /// Lists all recipes belonging to `tier`.
    pub fn recipes_for_tier(&self, tier: CardCraftTier) -> Vec<&CardsmithRecipe> {
        self.recipes.values().filter(|r| r.tier == tier).collect()
    }

    /// Constructs the canonical Veldris Cardsmith Grimoire covering all 5 power tiers.
    pub fn veldris_default() -> Self {
        let mut grimoire = Self::new();
        for recipe in default_cardsmith_recipes() {
            grimoire.register(recipe);
        }
        grimoire
    }

    /// Serializes this Cardsmith Grimoire to plain-text pretty JSON.
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// Deserializes a Cardsmith Grimoire from plain-text JSON.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}

/// Canonical Veldris Cardsmith recipes across `Common` (Lv. 1), `Uncommon` (Lv. 20),
/// `Rare` (Lv. 45), `Epic` (Lv. 70), and `Mythic` (Lv. 90).
///
/// Higher `effectiveness_score` cards strictly require higher `min_cardsmith_level`.
pub fn default_cardsmith_recipes() -> Vec<CardsmithRecipe> {
    use CardsmithMaterial::*;
    vec![
        // =====================================================================
        // COMMON TIER (Cardsmith Lv. 1, Effectiveness 15..=20)
        // =====================================================================
        CardsmithRecipe {
            card_id: "water_silverglade_initiate".into(),
            card_name: "Silverglade Tide-Caller".into(),
            tier: CardCraftTier::Common,
            min_cardsmith_level: CardCraftTier::Common.min_cardsmith_level(),
            effectiveness_score: 15,
            ingredients: vec![PineParchment.ingredient(2), OakInk.ingredient(1)],
            xp_reward: 45,
        },
        CardsmithRecipe {
            card_id: "martial_durnwick_shieldbearer".into(),
            card_name: "Durnwick Shieldbearer".into(),
            tier: CardCraftTier::Common,
            min_cardsmith_level: CardCraftTier::Common.min_cardsmith_level(),
            effectiveness_score: 15,
            ingredients: vec![PineParchment.ingredient(2), OakInk.ingredient(1)],
            xp_reward: 45,
        },
        CardsmithRecipe {
            card_id: "wind_nyxspire_gale_runner".into(),
            card_name: "Nyxspire Gale-Runner".into(),
            tier: CardCraftTier::Common,
            min_cardsmith_level: CardCraftTier::Common.min_cardsmith_level(),
            effectiveness_score: 18,
            ingredients: vec![PineParchment.ingredient(2), OakInk.ingredient(1)],
            xp_reward: 50,
        },
        CardsmithRecipe {
            card_id: "dark_bramble_shade".into(),
            card_name: "Bramblehill Shade".into(),
            tier: CardCraftTier::Common,
            min_cardsmith_level: CardCraftTier::Common.min_cardsmith_level(),
            effectiveness_score: 18,
            ingredients: vec![PineParchment.ingredient(2), OakInk.ingredient(1)],
            xp_reward: 50,
        },
        CardsmithRecipe {
            card_id: "light_alderwatch_dawn_mend".into(),
            card_name: "Alderwatch Dawn-Mend".into(),
            tier: CardCraftTier::Common,
            min_cardsmith_level: CardCraftTier::Common.min_cardsmith_level(),
            effectiveness_score: 20,
            ingredients: vec![PineParchment.ingredient(2), OakInk.ingredient(2)],
            xp_reward: 55,
        },
        CardsmithRecipe {
            card_id: "fire_cinder_pact_bolt".into(),
            card_name: "Cinder Pact Bolt".into(),
            tier: CardCraftTier::Common,
            min_cardsmith_level: CardCraftTier::Common.min_cardsmith_level(),
            effectiveness_score: 20,
            ingredients: vec![PineParchment.ingredient(2), OakInk.ingredient(2)],
            xp_reward: 55,
        },
        // =====================================================================
        // UNCOMMON TIER (Cardsmith Lv. 20, Effectiveness 35..=42)
        // =====================================================================
        CardsmithRecipe {
            card_id: "dark_mournhaven_siphon".into(),
            card_name: "Mournhaven Siphon".into(),
            tier: CardCraftTier::Uncommon,
            min_cardsmith_level: CardCraftTier::Uncommon.min_cardsmith_level(),
            effectiveness_score: 35,
            ingredients: vec![
                PineParchment.ingredient(3),
                OakInk.ingredient(2),
                SilverFoil.ingredient(1),
            ],
            xp_reward: 95,
        },
        CardsmithRecipe {
            card_id: "martial_ironhollow_ram".into(),
            card_name: "Ironhollow Battering Ram".into(),
            tier: CardCraftTier::Uncommon,
            min_cardsmith_level: CardCraftTier::Uncommon.min_cardsmith_level(),
            effectiveness_score: 38,
            ingredients: vec![
                PineParchment.ingredient(3),
                OakInk.ingredient(2),
                SilverFoil.ingredient(1),
            ],
            xp_reward: 100,
        },
        CardsmithRecipe {
            card_id: "water_aerindel_fountain_guard".into(),
            card_name: "Aerindel's Fountain Guard".into(),
            tier: CardCraftTier::Uncommon,
            min_cardsmith_level: CardCraftTier::Uncommon.min_cardsmith_level(),
            effectiveness_score: 42,
            ingredients: vec![
                PineParchment.ingredient(3),
                OakInk.ingredient(2),
                SilverFoil.ingredient(2),
            ],
            xp_reward: 110,
        },
        // =====================================================================
        // RARE TIER (Cardsmith Lv. 45, Effectiveness 60..=68)
        // =====================================================================
        CardsmithRecipe {
            card_id: "wind_malveth_tempest".into(),
            card_name: "Tempest of Nyxspire".into(),
            tier: CardCraftTier::Rare,
            min_cardsmith_level: CardCraftTier::Rare.min_cardsmith_level(),
            effectiveness_score: 60,
            ingredients: vec![
                PineParchment.ingredient(4),
                OakInk.ingredient(3),
                SilverFoil.ingredient(2),
                MythrilDust.ingredient(1),
            ],
            xp_reward: 175,
        },
        CardsmithRecipe {
            card_id: "fire_brimstone_cinderhound".into(),
            card_name: "Brimstone Cinderhound".into(),
            tier: CardCraftTier::Rare,
            min_cardsmith_level: CardCraftTier::Rare.min_cardsmith_level(),
            effectiveness_score: 62,
            ingredients: vec![
                PineParchment.ingredient(4),
                OakInk.ingredient(3),
                SilverFoil.ingredient(2),
                MythrilDust.ingredient(1),
            ],
            xp_reward: 180,
        },
        CardsmithRecipe {
            card_id: "light_sera_mirror_warden".into(),
            card_name: "Sera's Mirror-Warden".into(),
            tier: CardCraftTier::Rare,
            min_cardsmith_level: CardCraftTier::Rare.min_cardsmith_level(),
            effectiveness_score: 66,
            ingredients: vec![
                PineParchment.ingredient(4),
                OakInk.ingredient(3),
                SilverFoil.ingredient(3),
                MythrilDust.ingredient(1),
            ],
            xp_reward: 190,
        },
        CardsmithRecipe {
            card_id: "dark_grimhollow_drain".into(),
            card_name: "Soul-Drain of Grimhollow".into(),
            tier: CardCraftTier::Rare,
            min_cardsmith_level: CardCraftTier::Rare.min_cardsmith_level(),
            effectiveness_score: 68,
            ingredients: vec![
                PineParchment.ingredient(4),
                OakInk.ingredient(3),
                SilverFoil.ingredient(3),
                MythrilDust.ingredient(2),
            ],
            xp_reward: 195,
        },
        // =====================================================================
        // EPIC TIER (Cardsmith Lv. 70, Effectiveness 85)
        // =====================================================================
        CardsmithRecipe {
            card_id: "lore_durgan_ironbrow".into(),
            card_name: "Thane Durgan Ironbrow".into(),
            tier: CardCraftTier::Epic,
            min_cardsmith_level: CardCraftTier::Epic.min_cardsmith_level(),
            effectiveness_score: 85,
            ingredients: vec![
                PineParchment.ingredient(5),
                OakInk.ingredient(4),
                SilverFoil.ingredient(4),
                MythrilDust.ingredient(3),
                ArcaneEssence.ingredient(1),
            ],
            xp_reward: 280,
        },
        // =====================================================================
        // MYTHIC TIER (Cardsmith Lv. 90, Effectiveness 100..=105)
        // =====================================================================
        CardsmithRecipe {
            card_id: "lore_vaelor_first_smith".into(),
            card_name: "Lord Vaelor, First Smith".into(),
            tier: CardCraftTier::Mythic,
            min_cardsmith_level: CardCraftTier::Mythic.min_cardsmith_level(),
            effectiveness_score: 100,
            ingredients: vec![
                PineParchment.ingredient(6),
                OakInk.ingredient(5),
                SilverFoil.ingredient(5),
                MythrilDust.ingredient(4),
                ArcaneEssence.ingredient(3),
            ],
            xp_reward: 420,
        },
        CardsmithRecipe {
            card_id: "lore_grommash_redtusk".into(),
            card_name: "War-Chief Grommash Redtusk".into(),
            tier: CardCraftTier::Mythic,
            min_cardsmith_level: CardCraftTier::Mythic.min_cardsmith_level(),
            effectiveness_score: 105,
            ingredients: vec![
                PineParchment.ingredient(6),
                OakInk.ingredient(5),
                SilverFoil.ingredient(5),
                MythrilDust.ingredient(4),
                ArcaneEssence.ingredient(3),
            ],
            xp_reward: 420,
        },
    ]
}

/// Crafts a Chronicles of Veldris card from the canonical Veldris `CardsmithGrimoire`.
///
/// Atomically enforces:
/// 1. Recipe existence & validity.
/// 2. `CardsmithApron` uniform + `InscribingQuill` tool loadout.
/// 3. Minimum `Cardsmith` skill level for the card's tier (`1` / `20` / `45` / `70` / `90`).
/// 4. Complete availability of all inscription materials before consuming any.
///
/// On success, consumes ingredients, awards `Cardsmith` XP (triggering skill-ups up to 100),
/// and returns `CardCraftOutcome` with `card_id` ready to add into `CardCollection`.
pub fn craft_card(
    professions: &mut CharacterProfessions,
    loadout: &EquippedLoadout,
    inventory: &mut CraftingInventory,
    card_id: &str,
) -> Result<CardCraftOutcome, CardsmithError> {
    let grimoire = CardsmithGrimoire::veldris_default();
    craft_card_from_grimoire(&grimoire, professions, loadout, inventory, card_id)
}

/// Crafts a Chronicles of Veldris card from a caller-provided `CardsmithGrimoire`.
pub fn craft_card_from_grimoire(
    grimoire: &CardsmithGrimoire,
    professions: &mut CharacterProfessions,
    loadout: &EquippedLoadout,
    inventory: &mut CraftingInventory,
    card_id: &str,
) -> Result<CardCraftOutcome, CardsmithError> {
    let recipe = grimoire
        .get(card_id)
        .ok_or_else(|| CardsmithError::UnknownCardRecipe {
            card_id: card_id.to_string(),
        })?;

    recipe.validate()?;

    // 1. Enforce CardsmithApron + InscribingQuill loadout.
    UniformRequirement::for_profession(ProfessionKind::Cardsmith).validate_loadout(loadout)?;

    // 2. Enforce minimum Cardsmith level for this card & power tier.
    let required_level = recipe
        .min_cardsmith_level
        .max(recipe.tier.min_cardsmith_level());
    let actual_level = professions.level_of(ProfessionKind::Cardsmith);
    if actual_level < required_level {
        return Err(CardsmithError::InsufficientCardsmithLevel {
            card_id: recipe.card_id.clone(),
            tier: recipe.tier,
            required: required_level,
            actual: actual_level,
        });
    }

    // 3. Validate all ingredients BEFORE mutating inventory (strict atomicity).
    for ingredient in &recipe.ingredients {
        let available = inventory.count(&ingredient.item_id);
        if available < ingredient.quantity {
            return Err(CardsmithError::MissingMaterial {
                item_id: ingredient.item_id.clone(),
                required: ingredient.quantity,
                available,
            });
        }
    }

    // 4. Consume ingredients cleanly.
    for ingredient in &recipe.ingredients {
        inventory
            .consume(&ingredient.item_id, ingredient.quantity)
            .map_err(|_| CardsmithError::MissingMaterial {
                item_id: ingredient.item_id.clone(),
                required: ingredient.quantity,
                available: inventory.count(&ingredient.item_id),
            })?;
    }

    // 5. Award Cardsmith XP and return crafted card_id ready for CardCollection.
    let skill_up = professions.award_xp(ProfessionKind::Cardsmith, recipe.xp_reward);

    Ok(CardCraftOutcome {
        card_id: recipe.card_id.clone(),
        card_name: recipe.card_name.clone(),
        tier: recipe.tier,
        effectiveness_score: recipe.effectiveness_score,
        copies_crafted: 1,
        xp_gained: recipe.xp_reward,
        skill_up,
    })
}
