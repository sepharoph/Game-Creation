//! Cooking & Apothecary Consumable Buff Engine (Locked 2A).
//!
//! Enforces Veldris's strict PvP/siege consumable cap:
//! - **Max 1 active Meal Buff** (`ConsumableBuffKind::MealBuff`) from Cooking.
//! - **Max 1 active Elixir/Potion Buff** (`ConsumableBuffKind::ElixirBuff`) from Apothecary.
//! - Eating a new meal replaces the active meal buff; drinking a new elixir replaces the active
//!   elixir buff (zero 20-buff stacking).
//! - All consumable buffs last **30–60 minutes** (`1800.0..=3600.0` seconds).
//! - `persists_through_death` is **true ONLY for high-tier Guild Banquets**; standard meals and
//!   all elixirs/potions clear on player death.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Minimum allowed consumable buff duration (30 minutes).
pub const MIN_CONSUMABLE_BUFF_DURATION_SEC: f64 = 1800.0;

/// Maximum allowed consumable buff duration (60 minutes).
pub const MAX_CONSUMABLE_BUFF_DURATION_SEC: f64 = 3600.0;

/// Maximum simultaneous active consumable buffs (1 Meal + 1 Elixir).
pub const MAX_ACTIVE_CONSUMABLE_BUFFS: usize = 2;

/// Exclusive buff slot kind enforced by `ActiveConsumableBuffs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ConsumableBuffKind {
    /// Granted by Cooking meals and high-tier Guild Banquets (max 1 active).
    MealBuff,
    /// Granted by Apothecary potions, elixirs, antidotes, and salves (max 1 active).
    ElixirBuff,
}

/// Stat bonuses granted while a Cooking meal or Apothecary elixir is active.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct BuffStatBonuses {
    pub strength: i32,
    pub dexterity: i32,
    pub constitution: i32,
    pub intelligence: i32,
    pub wisdom: i32,
    pub focus: i32,
    pub max_hp: f32,
    pub max_mp: f32,
    pub physical_attack: f32,
    pub spell_power: f32,
    pub armor_rating: f32,
    pub hp_regen_per_sec: f32,
    pub mp_regen_per_sec: f32,
    /// True for Apothecary Antidotes/Salves that purge active poison effects on consumption.
    pub cleanses_poison: bool,
}

impl BuffStatBonuses {
    /// Combines two bonus sets (e.g., 1 active Meal Buff + 1 active Elixir Buff).
    pub fn combine(self, other: Self) -> Self {
        Self {
            strength: self.strength + other.strength,
            dexterity: self.dexterity + other.dexterity,
            constitution: self.constitution + other.constitution,
            intelligence: self.intelligence + other.intelligence,
            wisdom: self.wisdom + other.wisdom,
            focus: self.focus + other.focus,
            max_hp: self.max_hp + other.max_hp,
            max_mp: self.max_mp + other.max_mp,
            physical_attack: self.physical_attack + other.physical_attack,
            spell_power: self.spell_power + other.spell_power,
            armor_rating: self.armor_rating + other.armor_rating,
            hp_regen_per_sec: self.hp_regen_per_sec + other.hp_regen_per_sec,
            mp_regen_per_sec: self.mp_regen_per_sec + other.mp_regen_per_sec,
            cleanses_poison: self.cleanses_poison || other.cleanses_poison,
        }
    }
}

/// Errors produced when validating or applying consumable buffs.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum BuffError {
    #[error(
        "buff '{buff_id}' duration {duration_sec:.1}s is outside allowed 30-60 min range ({MIN_CONSUMABLE_BUFF_DURATION_SEC:.0}..={MAX_CONSUMABLE_BUFF_DURATION_SEC:.0}s)"
    )]
    DurationOutOfRange { buff_id: String, duration_sec: f64 },
    #[error(
        "buff '{buff_id}' cannot persist through death: only high-tier Guild Banquets may set persists_through_death = true"
    )]
    InvalidDeathPersistence { buff_id: String },
}

/// A Cooking meal/banquet buff or Apothecary elixir/potion buff.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoodOrElixirBuff {
    pub id: String,
    pub display_name: String,
    pub source_item_id: String,
    pub kind: ConsumableBuffKind,
    /// True only for high-tier Guild Banquets cooked for raids and castle sieges.
    pub is_guild_banquet: bool,
    /// Full buff duration in seconds (`1800.0..=3600.0`, i.e., 30–60 minutes).
    pub duration_sec: f64,
    /// Remaining active time in seconds.
    pub remaining_sec: f64,
    /// True ONLY for high-tier Guild Banquets; standard meals and elixirs clear on death.
    pub persists_through_death: bool,
    pub bonuses: BuffStatBonuses,
}

impl FoodOrElixirBuff {
    /// Validates duration bounds (`1800..=3600s`) and strict Guild Banquet death persistence rule.
    pub fn validate(&self) -> Result<(), BuffError> {
        if !(MIN_CONSUMABLE_BUFF_DURATION_SEC..=MAX_CONSUMABLE_BUFF_DURATION_SEC)
            .contains(&self.duration_sec)
        {
            return Err(BuffError::DurationOutOfRange {
                buff_id: self.id.clone(),
                duration_sec: self.duration_sec,
            });
        }
        if self.persists_through_death
            && !(self.kind == ConsumableBuffKind::MealBuff && self.is_guild_banquet)
        {
            return Err(BuffError::InvalidDeathPersistence {
                buff_id: self.id.clone(),
            });
        }
        Ok(())
    }

    /// Returns `true` if the buff's remaining duration has expired.
    pub fn is_expired(&self) -> bool {
        self.remaining_sec <= 0.0
    }
}

/// Per-character consumable buff state enforcing **max 1 Meal Buff + max 1 Elixir Buff**.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ActiveConsumableBuffs {
    pub meal_buff: Option<FoodOrElixirBuff>,
    pub elixir_buff: Option<FoodOrElixirBuff>,
}

impl ActiveConsumableBuffs {
    /// Creates an empty consumable buff tracker (0 active buffs).
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies a Cooking meal or Apothecary elixir buff, strictly replacing any existing buff
    /// in the same slot (1 Meal + 1 Elixir max; zero multi-buff stacking).
    ///
    /// Returns the replaced buff in that slot, if any.
    pub fn apply(
        &mut self,
        mut buff: FoodOrElixirBuff,
    ) -> Result<Option<FoodOrElixirBuff>, BuffError> {
        buff.validate()?;
        buff.remaining_sec = buff.duration_sec;
        match buff.kind {
            ConsumableBuffKind::MealBuff => Ok(self.meal_buff.replace(buff)),
            ConsumableBuffKind::ElixirBuff => Ok(self.elixir_buff.replace(buff)),
        }
    }

    /// Advances active buff timers by `elapsed_sec` and expires any buffs reaching `0.0`.
    pub fn tick(&mut self, elapsed_sec: f64) {
        let dt = elapsed_sec.max(0.0);
        if let Some(meal) = self.meal_buff.as_mut() {
            meal.remaining_sec = (meal.remaining_sec - dt).max(0.0);
            if meal.is_expired() {
                self.meal_buff = None;
            }
        }
        if let Some(elixir) = self.elixir_buff.as_mut() {
            elixir.remaining_sec = (elixir.remaining_sec - dt).max(0.0);
            if elixir.is_expired() {
                self.elixir_buff = None;
            }
        }
    }

    /// Handles player death: removes all standard meals and elixirs, preserving ONLY
    /// high-tier Guild Banquets with `persists_through_death == true`.
    pub fn on_player_death(&mut self) {
        if let Some(meal) = &self.meal_buff {
            if !meal.persists_through_death {
                self.meal_buff = None;
            }
        }
        if let Some(elixir) = &self.elixir_buff {
            if !elixir.persists_through_death {
                self.elixir_buff = None;
            }
        }
    }

    /// Number of currently active consumable buffs (always `0`, `1`, or `2`).
    pub fn active_count(&self) -> usize {
        usize::from(self.meal_buff.is_some()) + usize::from(self.elixir_buff.is_some())
    }

    /// Combined stat bonuses from the active Meal Buff and active Elixir Buff.
    pub fn total_bonuses(&self) -> BuffStatBonuses {
        let meal = self
            .meal_buff
            .as_ref()
            .map(|b| b.bonuses)
            .unwrap_or_default();
        let elixir = self
            .elixir_buff
            .as_ref()
            .map(|b| b.bonuses)
            .unwrap_or_default();
        meal.combine(elixir)
    }

    /// Currently active Meal Buff, if any.
    pub fn meal(&self) -> Option<&FoodOrElixirBuff> {
        self.meal_buff.as_ref()
    }

    /// Currently active Elixir/Potion Buff, if any.
    pub fn elixir(&self) -> Option<&FoodOrElixirBuff> {
        self.elixir_buff.as_ref()
    }
}

/// Canonical catalog of all Veldris Cooking Meal/Banquet buffs and Apothecary Elixir/Salve buffs.
pub fn default_consumable_buffs() -> Vec<FoodOrElixirBuff> {
    vec![
        // =====================================================================
        // COOKING MEAL BUFFS (30-60 min; persists_through_death ONLY for Guild Banquets)
        // =====================================================================
        FoodOrElixirBuff {
            id: "buff_hearthside_venison_stew".into(),
            display_name: "Well Fed: Hearthside Venison Stew".into(),
            source_item_id: "hearthside_venison_stew".into(),
            kind: ConsumableBuffKind::MealBuff,
            is_guild_banquet: false,
            duration_sec: 1800.0,
            remaining_sec: 1800.0,
            persists_through_death: false,
            bonuses: BuffStatBonuses {
                strength: 4,
                constitution: 5,
                max_hp: 90.0,
                hp_regen_per_sec: 2.5,
                ..BuffStatBonuses::default()
            },
        },
        FoodOrElixirBuff {
            id: "buff_pan_seared_river_trout".into(),
            display_name: "Well Fed: Pan-Seared River Trout".into(),
            source_item_id: "pan_seared_river_trout".into(),
            kind: ConsumableBuffKind::MealBuff,
            is_guild_banquet: false,
            duration_sec: 1800.0,
            remaining_sec: 1800.0,
            persists_through_death: false,
            bonuses: BuffStatBonuses {
                intelligence: 4,
                wisdom: 5,
                max_mp: 85.0,
                mp_regen_per_sec: 3.0,
                ..BuffStatBonuses::default()
            },
        },
        FoodOrElixirBuff {
            id: "buff_spiced_boar_salmon_platter".into(),
            display_name: "Well Fed: Spiced Boar & Salmon Platter".into(),
            source_item_id: "spiced_boar_salmon_platter".into(),
            kind: ConsumableBuffKind::MealBuff,
            is_guild_banquet: false,
            duration_sec: 2700.0,
            remaining_sec: 2700.0,
            persists_through_death: false,
            bonuses: BuffStatBonuses {
                strength: 6,
                dexterity: 6,
                constitution: 6,
                max_hp: 140.0,
                physical_attack: 12.0,
                ..BuffStatBonuses::default()
            },
        },
        FoodOrElixirBuff {
            id: "buff_highland_elk_storm_eel_roast".into(),
            display_name: "Well Fed: Highland Elk & Storm Eel Roast".into(),
            source_item_id: "highland_elk_storm_eel_roast".into(),
            kind: ConsumableBuffKind::MealBuff,
            is_guild_banquet: false,
            duration_sec: 2700.0,
            remaining_sec: 2700.0,
            persists_through_death: false,
            bonuses: BuffStatBonuses {
                intelligence: 7,
                focus: 7,
                wisdom: 5,
                max_mp: 150.0,
                spell_power: 16.0,
                ..BuffStatBonuses::default()
            },
        },
        FoodOrElixirBuff {
            id: "buff_sovereign_guild_war_banquet".into(),
            display_name: "Guild Banquet: Sovereign War Feast".into(),
            source_item_id: "sovereign_guild_war_banquet".into(),
            kind: ConsumableBuffKind::MealBuff,
            is_guild_banquet: true,
            duration_sec: 3600.0,
            remaining_sec: 3600.0,
            persists_through_death: true,
            bonuses: BuffStatBonuses {
                strength: 10,
                dexterity: 10,
                constitution: 12,
                intelligence: 10,
                wisdom: 10,
                focus: 10,
                max_hp: 260.0,
                max_mp: 220.0,
                physical_attack: 22.0,
                spell_power: 22.0,
                hp_regen_per_sec: 4.0,
                mp_regen_per_sec: 4.0,
                ..BuffStatBonuses::default()
            },
        },
        // =====================================================================
        // APOTHECARY ELIXIR / POTION / ANTIDOTE / SALVE BUFFS (30-60 min)
        // =====================================================================
        FoodOrElixirBuff {
            id: "buff_sunleaf_vitality_salve".into(),
            display_name: "Salve: Sunleaf Vitality Balm".into(),
            source_item_id: "sunleaf_vitality_salve".into(),
            kind: ConsumableBuffKind::ElixirBuff,
            is_guild_banquet: false,
            duration_sec: 1800.0,
            remaining_sec: 1800.0,
            persists_through_death: false,
            bonuses: BuffStatBonuses {
                constitution: 5,
                max_hp: 110.0,
                armor_rating: 18.0,
                hp_regen_per_sec: 3.5,
                ..BuffStatBonuses::default()
            },
        },
        FoodOrElixirBuff {
            id: "buff_duskroot_venom_antidote".into(),
            display_name: "Antidote: Duskroot Ward".into(),
            source_item_id: "duskroot_venom_antidote".into(),
            kind: ConsumableBuffKind::ElixirBuff,
            is_guild_banquet: false,
            duration_sec: 1800.0,
            remaining_sec: 1800.0,
            persists_through_death: false,
            bonuses: BuffStatBonuses {
                constitution: 4,
                wisdom: 4,
                armor_rating: 14.0,
                hp_regen_per_sec: 2.0,
                cleanses_poison: true,
                ..BuffStatBonuses::default()
            },
        },
        FoodOrElixirBuff {
            id: "buff_moonbloom_mana_elixir".into(),
            display_name: "Elixir: Moonbloom Clarity".into(),
            source_item_id: "moonbloom_mana_elixir".into(),
            kind: ConsumableBuffKind::ElixirBuff,
            is_guild_banquet: false,
            duration_sec: 2700.0,
            remaining_sec: 2700.0,
            persists_through_death: false,
            bonuses: BuffStatBonuses {
                intelligence: 7,
                wisdom: 6,
                max_mp: 160.0,
                spell_power: 18.0,
                mp_regen_per_sec: 5.0,
                ..BuffStatBonuses::default()
            },
        },
        FoodOrElixirBuff {
            id: "buff_luminous_warlord_draught".into(),
            display_name: "Elixir: Luminous Warlord's Draught".into(),
            source_item_id: "luminous_warlord_draught".into(),
            kind: ConsumableBuffKind::ElixirBuff,
            is_guild_banquet: false,
            duration_sec: 3600.0,
            remaining_sec: 3600.0,
            persists_through_death: false,
            bonuses: BuffStatBonuses {
                strength: 10,
                dexterity: 8,
                physical_attack: 28.0,
                armor_rating: 32.0,
                ..BuffStatBonuses::default()
            },
        },
        FoodOrElixirBuff {
            id: "buff_astral_archmage_elixir".into(),
            display_name: "Elixir: Astral Archmage's Philter".into(),
            source_item_id: "astral_archmage_elixir".into(),
            kind: ConsumableBuffKind::ElixirBuff,
            is_guild_banquet: false,
            duration_sec: 3600.0,
            remaining_sec: 3600.0,
            persists_through_death: false,
            bonuses: BuffStatBonuses {
                intelligence: 11,
                focus: 9,
                max_mp: 220.0,
                spell_power: 32.0,
                mp_regen_per_sec: 6.5,
                ..BuffStatBonuses::default()
            },
        },
    ]
}

/// Looks up the canonical `FoodOrElixirBuff` granted by consuming `item_id`.
pub fn consumable_buff_for_item(item_id: &str) -> Option<FoodOrElixirBuff> {
    default_consumable_buffs()
        .into_iter()
        .find(|buff| buff.source_item_id == item_id)
}
