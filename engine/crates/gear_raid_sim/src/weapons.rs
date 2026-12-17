//! World of Warcraft × Lineage 2 Weapon Proficiency & Class Affinity System (`gear_raid_sim::weapons`).
//!
//! - **WoW Per-Weapon Proficiency (`1..=300`, capped at `Level × 5`):** Using a weapon family
//!   in combat steadily trains proficiency in THAT weapon type, improving hit rate, critical
//!   precision, and reducing glancing-blow damage penalties.
//! - **Lineage 2 Class-Tied Weapon Affinities:**
//!   - **Archers / Rangers:** Tied to `Bow` & `Crossbow` (+ `Dagger` melee backup).
//!   - **Mages:** Wield `TwoHandStaff`, `OneHandStaff` (+ offhand focus), and `Dagger`.
//!   - **Shield-Bearing Classes (`Tank`, `ArmoredHealer`, `ShieldFighter`):** Pair `Shield`
//!     with appropriate 1-handed weapons (`1H Sword`, `1H Axe`, `1H Mace`, or `1H Staff` for clerics).
//!   - **Melee Fighters / Knights / Polearm Masters:** Wield `TwoHandSword`, `Polearm`,
//!     `1H/2H Axes`, `1H/2H Maces`, `1H Swords`, `Daggers`, and `Shields` per archetype.

use crate::equipment::WeaponCategory;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Classic WoW skill cap formula: `character_level * 5` (Lv. 60 = `300`).
pub const WEAPON_SKILL_POINTS_PER_LEVEL: u16 = 5;
pub const MAX_WEAPON_SKILL: u16 = 300;

/// Broad Lineage 2 weapon-affinity archetype controlling allowed weapon loadouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ClassWeaponArchetype {
    /// Archers & Rangers — signature skills tied strictly to Bows & Crossbows (+ Dagger backup).
    ArcherRanger,
    /// Arcane / Elemental Mages — 2H Staves, 1H Staves (+ focus), and Daggers.
    ArcaneMage,
    /// Armored Clerics & Battle-Healers — 1H/2H Staves, 1H Maces + Shields.
    ArmoredHealer,
    /// Shield Tanks / Paladins / Guardians — 1H Sword/Axe/Mace + Shield, or 2H Sword/Polearm.
    VanguardTank,
    /// Melee Bruisers / Knights / Lancers — 2H Swords, Polearms, Axes, Maces, 1H + Shield.
    MeleeKnightLancer,
    /// Rogues / Assassins / Shadow-Dancers — Daggers, 1H Swords, Bows (secondary).
    AssassinRogue,
}

impl ClassWeaponArchetype {
    /// Returns whether this class archetype is permitted to equip `weapon` in the main hand.
    pub const fn can_equip_main_hand(self, weapon: WeaponCategory) -> bool {
        match self {
            Self::ArcherRanger => matches!(
                weapon,
                WeaponCategory::Bow | WeaponCategory::Crossbow | WeaponCategory::Dagger
            ),
            Self::ArcaneMage => matches!(
                weapon,
                WeaponCategory::TwoHandStaff
                    | WeaponCategory::OneHandStaff
                    | WeaponCategory::Dagger
            ),
            Self::ArmoredHealer => matches!(
                weapon,
                WeaponCategory::OneHandStaff
                    | WeaponCategory::TwoHandStaff
                    | WeaponCategory::OneHandMace
                    | WeaponCategory::TwoHandMace
                    | WeaponCategory::Dagger
            ),
            Self::VanguardTank => matches!(
                weapon,
                WeaponCategory::OneHandSword
                    | WeaponCategory::TwoHandSword
                    | WeaponCategory::Polearm
                    | WeaponCategory::OneHandAxe
                    | WeaponCategory::OneHandMace
                    | WeaponCategory::TwoHandMace
            ),
            Self::MeleeKnightLancer => matches!(
                weapon,
                WeaponCategory::OneHandSword
                    | WeaponCategory::TwoHandSword
                    | WeaponCategory::Polearm
                    | WeaponCategory::OneHandAxe
                    | WeaponCategory::TwoHandAxe
                    | WeaponCategory::OneHandMace
                    | WeaponCategory::TwoHandMace
                    | WeaponCategory::Dagger
            ),
            Self::AssassinRogue => matches!(
                weapon,
                WeaponCategory::Dagger
                    | WeaponCategory::OneHandSword
                    | WeaponCategory::Bow
            ),
        }
    }

    /// Returns whether this class archetype can equip a `Shield` in the offhand alongside `main_hand`.
    pub const fn can_equip_shield_with(self, main_hand: WeaponCategory) -> bool {
        if main_hand.is_two_handed() || !main_hand.can_pair_with_shield() {
            return false;
        }
        match self {
            Self::VanguardTank | Self::MeleeKnightLancer => matches!(
                main_hand,
                WeaponCategory::OneHandSword
                    | WeaponCategory::OneHandAxe
                    | WeaponCategory::OneHandMace
            ),
            Self::ArmoredHealer => matches!(
                main_hand,
                WeaponCategory::OneHandMace | WeaponCategory::OneHandStaff
            ),
            Self::ArcherRanger | Self::ArcaneMage | Self::AssassinRogue => false,
        }
    }

    /// Returns whether signature archery skills (bow/crossbow class lock) can fire with `main_hand`.
    pub const fn satisfies_signature_weapon_lock(self, main_hand: WeaponCategory) -> bool {
        match self {
            Self::ArcherRanger => {
                matches!(main_hand, WeaponCategory::Bow | WeaponCategory::Crossbow)
            }
            _ => self.can_equip_main_hand(main_hand),
        }
    }
}

/// Errors when validating a class weapon loadout.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum WeaponLoadoutError {
    #[error("class {archetype:?} cannot wield {weapon:?}")]
    ForbiddenWeaponForClass {
        archetype: ClassWeaponArchetype,
        weapon: WeaponCategory,
    },
    #[error("cannot equip a Shield with two-handed or incompatible weapon {main_hand:?}")]
    InvalidShieldPairing { main_hand: WeaponCategory },
    #[error("class {archetype:?} is not trained to equip Shields with {main_hand:?}")]
    ClassCannotUseShield {
        archetype: ClassWeaponArchetype,
        main_hand: WeaponCategory,
    },
}

/// Validates a character's main-hand + optional shield pairing against Lineage 2 class rules.
pub fn validate_weapon_loadout(
    archetype: ClassWeaponArchetype,
    main_hand: WeaponCategory,
    equip_shield: bool,
) -> Result<(), WeaponLoadoutError> {
    if !archetype.can_equip_main_hand(main_hand) {
        return Err(WeaponLoadoutError::ForbiddenWeaponForClass {
            archetype,
            weapon: main_hand,
        });
    }
    if equip_shield {
        if main_hand.is_two_handed() || !main_hand.can_pair_with_shield() {
            return Err(WeaponLoadoutError::InvalidShieldPairing { main_hand });
        }
        if !archetype.can_equip_shield_with(main_hand) {
            return Err(WeaponLoadoutError::ClassCannotUseShield {
                archetype,
                main_hand,
            });
        }
    }
    Ok(())
}

/// Combat accuracy & damage modifiers derived from WoW-style weapon proficiency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProficiencyCombatBonus {
    pub weapon_skill: u16,
    pub level_cap: u16,
    /// Hit chance bonus/penalty in basis points relative to cap (`0` at cap, negative if undertrained).
    pub hit_modifier_bps: i32,
    /// Crit chance bonus in basis points (up to `+400` bps = `+4.0%` at `300` mastery).
    pub crit_bonus_bps: u32,
    /// Glancing blow damage retention (`7000` = 70% when untrained -> `9500` = 95% when mastered).
    pub glancing_damage_bps: u32,
}

/// Per-character WoW-style weapon skill ledger tracking proficiency for every weapon category.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponProficiencyLedger {
    skills: BTreeMap<WeaponCategory, u16>,
    swings: BTreeMap<WeaponCategory, u64>,
}

impl WeaponProficiencyLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Current weapon skill cap for `character_level` (`Level × 5`, capped at `300`).
    pub fn skill_cap_for_level(character_level: u8) -> u16 {
        (u16::from(character_level.max(1)) * WEAPON_SKILL_POINTS_PER_LEVEL).min(MAX_WEAPON_SKILL)
    }

    /// Current proficiency in `weapon` (defaults to `1` for any weapon never trained before).
    pub fn skill_of(&self, weapon: WeaponCategory) -> u16 {
        self.skills.get(&weapon).copied().unwrap_or(1)
    }

    /// Records `combat_hits` landed with `weapon` at `character_level`, advancing proficiency
    /// smoothly toward `character_level * 5` (faster early catch-up, slower near cap).
    /// Returns the number of weapon skill points gained.
    pub fn record_combat_usage(
        &mut self,
        weapon: WeaponCategory,
        character_level: u8,
        combat_hits: u32,
    ) -> u16 {
        let cap = Self::skill_cap_for_level(character_level);
        let current = self.skill_of(weapon);
        let swings_entry = self.swings.entry(weapon).or_insert(0);
        *swings_entry = swings_entry.saturating_add(u64::from(combat_hits));

        if current >= cap || combat_hits == 0 {
            self.skills.entry(weapon).or_insert(current);
            return 0;
        }

        // Deterministic training curve: every 3 hits below 50% cap grants +1, every 6 hits near cap grants +1.
        let mut skill = current;
        let mut remaining_hits = combat_hits;
        while skill < cap && remaining_hits > 0 {
            let hits_needed = if skill * 2 < cap { 3 } else { 6 };
            if remaining_hits >= hits_needed {
                remaining_hits -= hits_needed;
                skill += 1;
            } else {
                break;
            }
        }
        let gained = skill - current;
        self.skills.insert(weapon, skill);
        gained
    }

    /// Computes live combat hit/crit/glancing modifiers from the character's mastery of `weapon`.
    pub fn combat_bonus(&self, weapon: WeaponCategory, character_level: u8) -> ProficiencyCombatBonus {
        let cap = Self::skill_cap_for_level(character_level);
        let skill = self.skill_of(weapon).min(cap);
        let deficit = i32::from(cap) - i32::from(skill);
        let hit_modifier_bps = -(deficit * 12).min(2_500);
        let crit_bonus_bps = (u32::from(skill) * 400) / u32::from(MAX_WEAPON_SKILL);
        let ratio_bps = (u32::from(skill) * 10_000) / u32::from(cap.max(1));
        let glancing_damage_bps = 7_000 + (ratio_bps * 2_500) / 10_000;

        ProficiencyCombatBonus {
            weapon_skill: skill,
            level_cap: cap,
            hit_modifier_bps,
            crit_bonus_bps,
            glancing_damage_bps,
        }
    }
}
