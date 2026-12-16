//! Veldris Crafting Recipes, Inventory & Atomic Recipe Execution.
//!
//! Covers all four core universal crafting pipelines:
//! 1. **Blacksmithing** — heavy plate armor, swords, axes, and siege hinges.
//! 2. **Lumberjack Carpentry / Timberwork** — House Timber Beams, Guild Hall Pillars,
//!    10-Page Lore Bookshelves, Longbows, Mage Staves, and Siege Battering Rams.
//! 3. **Skinning → Leatherworking** — cured hides, ranger armor, saddlebags, greatbow grips.
//! 4. **Cloth → Weaving** — linen cloth, mage robes, bard cloaks, and guild banners.

use crate::professions::{
    CharacterProfessions, EquippedLoadout, ProfessionError, ProfessionKind, SkillUpReport,
    UniformRequirement,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Broad functional category for crafted items (housing, siege, combat, lore, utility).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ItemCategory {
    Material,
    HeavyArmor,
    MediumArmor,
    ClothArmor,
    MeleeWeapon,
    RangedWeapon,
    CasterWeapon,
    HousingStructure,
    LoreFurniture,
    SiegeComponent,
    SiegeEngine,
    UtilityGear,
    GuildBanner,
}

/// A required material and quantity for a crafting recipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ingredient {
    pub item_id: String,
    pub quantity: u32,
}

impl Ingredient {
    pub fn new(item_id: impl Into<String>, quantity: u32) -> Self {
        Self {
            item_id: item_id.into(),
            quantity,
        }
    }
}

/// Declarative crafting recipe serializable to/from plain-text JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CraftingRecipe {
    pub id: String,
    pub display_name: String,
    pub profession: ProfessionKind,
    pub required_skill: u32,
    pub ingredients: Vec<Ingredient>,
    pub output_item_id: String,
    pub output_quantity: u32,
    pub output_category: ItemCategory,
    pub xp_reward: u64,
    pub description: String,
}

/// Simple deterministic item stack container used by crafting & gathering pipelines.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CraftingInventory {
    pub items: BTreeMap<String, u32>,
}

impl CraftingInventory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `quantity` units of `item_id` into inventory.
    pub fn add(&mut self, item_id: impl Into<String>, quantity: u32) {
        if quantity == 0 {
            return;
        }
        let entry = self.items.entry(item_id.into()).or_insert(0);
        *entry = entry.saturating_add(quantity);
    }

    /// Returns the current count of `item_id` in inventory.
    pub fn count(&self, item_id: &str) -> u32 {
        self.items.get(item_id).copied().unwrap_or(0)
    }

    /// Checks whether all listed ingredients are present in sufficient quantities.
    pub fn has_all(&self, ingredients: &[Ingredient]) -> bool {
        ingredients
            .iter()
            .all(|ing| self.count(&ing.item_id) >= ing.quantity)
    }

    /// Consumes `quantity` units of `item_id`, removing empty stacks cleanly.
    pub fn consume(&mut self, item_id: &str, quantity: u32) -> Result<(), CraftError> {
        let available = self.count(item_id);
        if available < quantity {
            return Err(CraftError::MissingIngredient {
                item_id: item_id.to_string(),
                required: quantity,
                available,
            });
        }
        let remaining = available - quantity;
        if remaining == 0 {
            self.items.remove(item_id);
        } else {
            self.items.insert(item_id.to_string(), remaining);
        }
        Ok(())
    }
}

/// Errors returned when validating or executing a crafting recipe.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum CraftError {
    #[error("unknown recipe id '{recipe_id}'")]
    UnknownRecipe { recipe_id: String },
    #[error(transparent)]
    Profession(#[from] ProfessionError),
    #[error(
        "{profession:?} skill {actual} is too low to craft '{recipe_id}' (requires skill {required})"
    )]
    InsufficientSkill {
        recipe_id: String,
        profession: ProfessionKind,
        required: u32,
        actual: u32,
    },
    #[error("missing ingredient '{item_id}': need {required}, have {available}")]
    MissingIngredient {
        item_id: String,
        required: u32,
        available: u32,
    },
}

/// Result returned when `craft_recipe` succeeds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CraftOutcome {
    pub recipe_id: String,
    pub profession: ProfessionKind,
    pub output_item_id: String,
    pub output_quantity: u32,
    pub output_category: ItemCategory,
    pub xp_gained: u64,
    pub skill_up: SkillUpReport,
}

/// Collection of Veldris crafting recipes indexed by recipe ID.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeBook {
    pub recipes: BTreeMap<String, CraftingRecipe>,
}

impl RecipeBook {
    pub fn new() -> Self {
        Self::default()
    }

    /// Inserts or replaces a recipe by its ID.
    pub fn register(&mut self, recipe: CraftingRecipe) {
        self.recipes.insert(recipe.id.clone(), recipe);
    }

    /// Looks up a recipe by ID.
    pub fn get(&self, recipe_id: &str) -> Option<&CraftingRecipe> {
        self.recipes.get(recipe_id)
    }

    /// Lists all recipes belonging to a given profession.
    pub fn for_profession(&self, profession: ProfessionKind) -> Vec<&CraftingRecipe> {
        self.recipes
            .values()
            .filter(|recipe| recipe.profession == profession)
            .collect()
    }

    /// Builds the canonical Veldris recipe catalog covering Blacksmithing, Lumberjack
    /// Carpentry/Timberwork, Leatherworking, and Weaving.
    pub fn veldris_default() -> Self {
        let mut book = Self::new();
        for recipe in default_veldris_recipes() {
            book.register(recipe);
        }
        book
    }

    /// Serializes this recipe catalog to plain-text pretty JSON for AI-Agent-Native authoring.
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    /// Deserializes a recipe catalog from plain-text JSON.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}

/// Returns the complete canonical set of Veldris crafting recipes.
pub fn default_veldris_recipes() -> Vec<CraftingRecipe> {
    vec![
        // =====================================================================
        // BLACKSMITHING (Mining -> Blacksmithing)
        // =====================================================================
        CraftingRecipe {
            id: "smelt_iron_ingot".into(),
            display_name: "Smelt Iron Ingot".into(),
            profession: ProfessionKind::Blacksmithing,
            required_skill: 1,
            ingredients: vec![Ingredient::new("iron_ore", 2), Ingredient::new("coal", 1)],
            output_item_id: "iron_ingot".into(),
            output_quantity: 1,
            output_category: ItemCategory::Material,
            xp_reward: 45,
            description: "Refine raw iron ore and coal into a workable forge ingot.".into(),
        },
        CraftingRecipe {
            id: "forged_iron_longsword".into(),
            display_name: "Forged Iron Longsword".into(),
            profession: ProfessionKind::Blacksmithing,
            required_skill: 1,
            ingredients: vec![
                Ingredient::new("iron_ingot", 3),
                Ingredient::new("leather_strip", 1),
            ],
            output_item_id: "iron_longsword".into(),
            output_quantity: 1,
            output_category: ItemCategory::MeleeWeapon,
            xp_reward: 70,
            description: "Balanced double-edged medieval blade prized by Alderwatch footmen."
                .into(),
        },
        CraftingRecipe {
            id: "bearded_battle_axe".into(),
            display_name: "Bearded Battle Axe".into(),
            profession: ProfessionKind::Blacksmithing,
            required_skill: 10,
            ingredients: vec![
                Ingredient::new("iron_ingot", 4),
                Ingredient::new("oak_log", 1),
            ],
            output_item_id: "bearded_battle_axe".into(),
            output_quantity: 1,
            output_category: ItemCategory::MeleeWeapon,
            xp_reward: 95,
            description: "Heavy iron war-axe mounted on a seasoned oak haft.".into(),
        },
        CraftingRecipe {
            id: "reinforced_siege_hinges".into(),
            display_name: "Reinforced Siege Hinges".into(),
            profession: ProfessionKind::Blacksmithing,
            required_skill: 15,
            ingredients: vec![
                Ingredient::new("iron_ingot", 4),
                Ingredient::new("coal", 2),
            ],
            output_item_id: "siege_hinges".into(),
            output_quantity: 2,
            output_category: ItemCategory::SiegeComponent,
            xp_reward: 110,
            description: "Thick riveted iron hinges engineered for battering rams and castle gates."
                .into(),
        },
        CraftingRecipe {
            id: "heavy_plate_cuirass".into(),
            display_name: "Valen Heavy Plate Cuirass".into(),
            profession: ProfessionKind::Blacksmithing,
            required_skill: 20,
            ingredients: vec![
                Ingredient::new("iron_ingot", 6),
                Ingredient::new("cured_leather", 2),
            ],
            output_item_id: "heavy_plate_cuirass".into(),
            output_quantity: 1,
            output_category: ItemCategory::HeavyArmor,
            xp_reward: 150,
            description: "Full fluted steel-iron chestplate lined with cured beast leather.".into(),
        },
        CraftingRecipe {
            id: "veldris_steel_greatsword".into(),
            display_name: "Veldris Steel Greatsword".into(),
            profession: ProfessionKind::Blacksmithing,
            required_skill: 35,
            ingredients: vec![
                Ingredient::new("iron_ingot", 5),
                Ingredient::new("coal", 3),
                Ingredient::new("greatbow_grip", 1),
            ],
            output_item_id: "veldris_steel_greatsword".into(),
            output_quantity: 1,
            output_category: ItemCategory::MeleeWeapon,
            xp_reward: 200,
            description: "Two-handed siegebreaker greatsword wrapped in a heavy leather grip."
                .into(),
        },
        // =====================================================================
        // LUMBERJACK CARPENTRY / TIMBERWORK (Lumberjack -> Housing / Bows / Siege)
        // =====================================================================
        CraftingRecipe {
            id: "house_timber_beams".into(),
            display_name: "House Timber Beams".into(),
            profession: ProfessionKind::Lumberjack,
            required_skill: 1,
            ingredients: vec![Ingredient::new("oak_log", 4)],
            output_item_id: "house_timber_beam".into(),
            output_quantity: 2,
            output_category: ItemCategory::HousingStructure,
            xp_reward: 60,
            description: "Load-bearing oak beams milled for open-world player houses and estates."
                .into(),
        },
        CraftingRecipe {
            id: "yew_longbow".into(),
            display_name: "Veldris War Longbow".into(),
            profession: ProfessionKind::Lumberjack,
            required_skill: 5,
            ingredients: vec![
                Ingredient::new("oak_log", 2),
                Ingredient::new("flax_bowstring", 1),
            ],
            output_item_id: "yew_longbow".into(),
            output_quantity: 1,
            output_category: ItemCategory::RangedWeapon,
            xp_reward: 80,
            description: "High-draw wooden longbow suited for Crown Marksmen and rangers.".into(),
        },
        CraftingRecipe {
            id: "runed_oak_mage_staff".into(),
            display_name: "Runed Oak Mage Staff".into(),
            profession: ProfessionKind::Lumberjack,
            required_skill: 10,
            ingredients: vec![
                Ingredient::new("oak_log", 3),
                Ingredient::new("arcane_crystal_shard", 1),
            ],
            output_item_id: "runed_oak_mage_staff".into(),
            output_quantity: 1,
            output_category: ItemCategory::CasterWeapon,
            xp_reward: 100,
            description: "Carved heartwood stave inlaid with an arcane focus crystal.".into(),
        },
        CraftingRecipe {
            id: "lore_bookshelf_10page".into(),
            display_name: "10-Page Lore Bookshelf".into(),
            profession: ProfessionKind::Lumberjack,
            required_skill: 12,
            ingredients: vec![
                Ingredient::new("pine_log", 4),
                Ingredient::new("house_timber_beam", 2),
            ],
            output_item_id: "lore_bookshelf_10page".into(),
            output_quantity: 1,
            output_category: ItemCategory::LoreFurniture,
            xp_reward: 115,
            description: "Fine conifer-and-oak library shelf built to house Skyrim-style 10-page Veldris Lore Books.".into(),
        },
        CraftingRecipe {
            id: "guild_hall_pillars".into(),
            display_name: "Guild Hall Pillars".into(),
            profession: ProfessionKind::Lumberjack,
            required_skill: 18,
            ingredients: vec![
                Ingredient::new("oak_log", 6),
                Ingredient::new("house_timber_beam", 2),
            ],
            output_item_id: "guild_hall_pillar".into(),
            output_quantity: 2,
            output_category: ItemCategory::HousingStructure,
            xp_reward: 135,
            description: "Carved monumental timber columns supporting grand Guild Halls.".into(),
        },
        CraftingRecipe {
            id: "siege_battering_ram".into(),
            display_name: "Siege Battering Ram".into(),
            profession: ProfessionKind::Lumberjack,
            required_skill: 25,
            ingredients: vec![
                Ingredient::new("house_timber_beam", 4),
                Ingredient::new("siege_hinges", 2),
            ],
            output_item_id: "siege_battering_ram".into(),
            output_quantity: 1,
            output_category: ItemCategory::SiegeEngine,
            xp_reward: 210,
            description: "Iron-hinged timber battering ram built to shatter castle gates during bi-weekly sieges.".into(),
        },
        // =====================================================================
        // LEATHERWORKING (Skinning -> Leatherworking)
        // =====================================================================
        CraftingRecipe {
            id: "cure_beast_leather".into(),
            display_name: "Cure Beast Leather".into(),
            profession: ProfessionKind::Leatherworking,
            required_skill: 1,
            ingredients: vec![Ingredient::new("raw_beast_hide", 2)],
            output_item_id: "cured_leather".into(),
            output_quantity: 1,
            output_category: ItemCategory::Material,
            xp_reward: 45,
            description: "Tan and oil raw wilderness pelts into supple cured leather.".into(),
        },
        CraftingRecipe {
            id: "cut_leather_strips".into(),
            display_name: "Cut Leather Strips".into(),
            profession: ProfessionKind::Leatherworking,
            required_skill: 1,
            ingredients: vec![Ingredient::new("cured_leather", 1)],
            output_item_id: "leather_strip".into(),
            output_quantity: 2,
            output_category: ItemCategory::Material,
            xp_reward: 35,
            description: "Tough binding straps used across hilts, harnesses, and armor joints."
                .into(),
        },
        CraftingRecipe {
            id: "greatbow_leather_grip".into(),
            display_name: "Greatbow Leather Grip".into(),
            profession: ProfessionKind::Leatherworking,
            required_skill: 5,
            ingredients: vec![
                Ingredient::new("cured_leather", 2),
                Ingredient::new("leather_strip", 1),
            ],
            output_item_id: "greatbow_grip".into(),
            output_quantity: 1,
            output_category: ItemCategory::UtilityGear,
            xp_reward: 70,
            description: "Ribbed heavy hide grip absorbing the recoil of Warbow Ravager greatbows."
                .into(),
        },
        CraftingRecipe {
            id: "travelers_saddlebags".into(),
            display_name: "Traveler's Saddlebags".into(),
            profession: ProfessionKind::Leatherworking,
            required_skill: 10,
            ingredients: vec![
                Ingredient::new("cured_leather", 3),
                Ingredient::new("leather_strip", 2),
            ],
            output_item_id: "travelers_saddlebags".into(),
            output_quantity: 1,
            output_category: ItemCategory::UtilityGear,
            xp_reward: 95,
            description: "Weatherproof leather packs expanding wilderness hauling capacity.".into(),
        },
        CraftingRecipe {
            id: "ranger_leather_armor".into(),
            display_name: "Ranger Leather Armor".into(),
            profession: ProfessionKind::Leatherworking,
            required_skill: 15,
            ingredients: vec![
                Ingredient::new("cured_leather", 5),
                Ingredient::new("leather_strip", 2),
            ],
            output_item_id: "ranger_leather_armor".into(),
            output_quantity: 1,
            output_category: ItemCategory::MediumArmor,
            xp_reward: 130,
            description: "Silent hardened-hide ranger jerkin crafted for scouts and archers."
                .into(),
        },
        // =====================================================================
        // WEAVING (Cloth / Fiber -> Weaving)
        // =====================================================================
        CraftingRecipe {
            id: "weave_linen_cloth".into(),
            display_name: "Weave Linen Cloth Bolt".into(),
            profession: ProfessionKind::Weaving,
            required_skill: 1,
            ingredients: vec![Ingredient::new("flax_fiber", 3)],
            output_item_id: "linen_cloth_bolt".into(),
            output_quantity: 1,
            output_category: ItemCategory::Material,
            xp_reward: 45,
            description: "Loom raw flax fibers into fine, durable Veldris linen cloth.".into(),
        },
        CraftingRecipe {
            id: "spin_flax_bowstring".into(),
            display_name: "Spin Flax Bowstring".into(),
            profession: ProfessionKind::Weaving,
            required_skill: 1,
            ingredients: vec![Ingredient::new("flax_fiber", 2)],
            output_item_id: "flax_bowstring".into(),
            output_quantity: 1,
            output_category: ItemCategory::Material,
            xp_reward: 35,
            description: "Waxed multi-strand flax bowstring ready for bowyers.".into(),
        },
        CraftingRecipe {
            id: "velvet_bard_cloak".into(),
            display_name: "Velvet Bard Cloak".into(),
            profession: ProfessionKind::Weaving,
            required_skill: 8,
            ingredients: vec![
                Ingredient::new("linen_cloth_bolt", 3),
                Ingredient::new("dyed_silk_thread", 1),
            ],
            output_item_id: "velvet_bard_cloak".into(),
            output_quantity: 1,
            output_category: ItemCategory::ClothArmor,
            xp_reward: 90,
            description: "Flowing tavern-bard cloak hemmed with shimmering dyed silk thread."
                .into(),
        },
        CraftingRecipe {
            id: "arcane_mage_robes".into(),
            display_name: "Arcane Mage Robes".into(),
            profession: ProfessionKind::Weaving,
            required_skill: 15,
            ingredients: vec![
                Ingredient::new("linen_cloth_bolt", 4),
                Ingredient::new("dyed_silk_thread", 2),
            ],
            output_item_id: "arcane_mage_robes".into(),
            output_quantity: 1,
            output_category: ItemCategory::ClothArmor,
            xp_reward: 130,
            description: "Spell-woven vestments enhancing mana flow for Veldris casters.".into(),
        },
        CraftingRecipe {
            id: "woven_guild_banner".into(),
            display_name: "Woven Guild Banner".into(),
            profession: ProfessionKind::Weaving,
            required_skill: 20,
            ingredients: vec![
                Ingredient::new("linen_cloth_bolt", 4),
                Ingredient::new("dyed_silk_thread", 2),
                Ingredient::new("house_timber_beam", 1),
            ],
            output_item_id: "woven_guild_banner".into(),
            output_quantity: 1,
            output_category: ItemCategory::GuildBanner,
            xp_reward: 150,
            description: "Heraldic war standard hoisted over claimed castles and Guild Halls."
                .into(),
        },
    ]
}

/// Crafts a recipe from the canonical Veldris `RecipeBook`.
///
/// Atomically validates:
/// 1. Recipe existence
/// 2. Equipped uniform + tool requirement for the recipe's profession
/// 3. Character's skill level in that profession
/// 4. Availability of every required ingredient
///
/// Only after all checks succeed does this consume ingredients, add the crafted item to
/// `inventory`, and award profession XP (potentially triggering skill-ups).
pub fn craft_recipe(
    professions: &mut CharacterProfessions,
    uniform: &EquippedLoadout,
    inventory: &mut CraftingInventory,
    recipe_id: &str,
) -> Result<CraftOutcome, CraftError> {
    let book = RecipeBook::veldris_default();
    craft_recipe_from_book(&book, professions, uniform, inventory, recipe_id)
}

/// Crafts a recipe from a caller-provided `RecipeBook` (enabling custom JSON recipe sets).
pub fn craft_recipe_from_book(
    book: &RecipeBook,
    professions: &mut CharacterProfessions,
    uniform: &EquippedLoadout,
    inventory: &mut CraftingInventory,
    recipe_id: &str,
) -> Result<CraftOutcome, CraftError> {
    let recipe = book
        .get(recipe_id)
        .ok_or_else(|| CraftError::UnknownRecipe {
            recipe_id: recipe_id.to_string(),
        })?;

    // 1. Validate uniform + tool gate.
    UniformRequirement::for_profession(recipe.profession).validate_loadout(uniform)?;

    // 2. Validate profession skill level.
    let actual_skill = professions.level_of(recipe.profession);
    if actual_skill < recipe.required_skill {
        return Err(CraftError::InsufficientSkill {
            recipe_id: recipe.id.clone(),
            profession: recipe.profession,
            required: recipe.required_skill,
            actual: actual_skill,
        });
    }

    // 3. Validate all ingredients BEFORE mutating inventory (strict atomicity).
    for ingredient in &recipe.ingredients {
        let available = inventory.count(&ingredient.item_id);
        if available < ingredient.quantity {
            return Err(CraftError::MissingIngredient {
                item_id: ingredient.item_id.clone(),
                required: ingredient.quantity,
                available,
            });
        }
    }

    // 4. Consume inputs.
    for ingredient in &recipe.ingredients {
        inventory.consume(&ingredient.item_id, ingredient.quantity)?;
    }

    // 5. Output crafted item and award profession XP.
    inventory.add(recipe.output_item_id.clone(), recipe.output_quantity);
    let skill_up = professions.award_xp(recipe.profession, recipe.xp_reward);

    Ok(CraftOutcome {
        recipe_id: recipe.id.clone(),
        profession: recipe.profession,
        output_item_id: recipe.output_item_id.clone(),
        output_quantity: recipe.output_quantity,
        output_category: recipe.output_category,
        xp_gained: recipe.xp_reward,
        skill_up,
    })
}
