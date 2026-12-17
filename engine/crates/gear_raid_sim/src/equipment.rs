//! Veldris Lv. 1–60 Armor & Weapon Progression (`gear_raid_sim::equipment`).
//!
//! - **3 Armor Weights:** `Cloth` (Weaving), `Leather` (Leatherworking), `Plate` (Blacksmithing).
//! - **5 Armor Slots:** `Helm`, `Chest`, `Legs`, `Gloves`, `Boots`.
//! - **15 Named Tiers Across Lv. 1–60 (every 3–5 levels):**
//!   `1, 5, 9, 13, 17, 21, 25, 30, 34, 38, 42, 46, 50, 55, 60`.
//! - **Multi-Source Acquisition:** Monster/NPC Drops, Town Merchants/Auction House, and Player Crafting.
//! - **Strict Crafting Split:** Blacksmithing crafts Plate Armor & Metal Weapons ONLY (zero Bows or
//!   Wooden Staves); Woodworking crafts Bows, Crossbows, 1H Staves & 2H Staves.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The 15 level milestones spanning Lv. 1–60 (spaced every 3–5 levels).
pub const GEAR_TIER_LEVELS: [u8; 15] = [1, 5, 9, 13, 17, 21, 25, 30, 34, 38, 42, 46, 50, 55, 60];

/// Level at which graduated 2/3/4/5-piece set bonuses begin.
pub const SET_BONUS_START_LEVEL: u8 = 30;

/// Three primary armor weights in Fate of the Future.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ArmorWeight {
    Cloth,
    Leather,
    Plate,
}

impl ArmorWeight {
    /// Crafting profession responsible for producing this armor weight.
    pub const fn crafting_profession(self) -> &'static str {
        match self {
            Self::Cloth => "Weaving",
            Self::Leather => "Leatherworking",
            Self::Plate => "Blacksmithing",
        }
    }

    /// Base physical defense multiplier per armor weight.
    pub const fn defense_scale_bps(self) -> u32 {
        match self {
            Self::Cloth => 6_000,
            Self::Leather => 9_000,
            Self::Plate => 13_500,
        }
    }
}

/// Five core armor slots eligible for Lv. 30+ 2/3/4/5-piece matching set bonuses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ArmorSlot {
    Helm,
    Chest,
    Legs,
    Gloves,
    Boots,
}

pub const ALL_ARMOR_SLOTS: [ArmorSlot; 5] = [
    ArmorSlot::Helm,
    ArmorSlot::Chest,
    ArmorSlot::Legs,
    ArmorSlot::Gloves,
    ArmorSlot::Boots,
];

impl ArmorSlot {
    pub const fn slot_weight_bps(self) -> u32 {
        match self {
            Self::Chest => 12_500,
            Self::Legs => 11_000,
            Self::Helm => 9_500,
            Self::Gloves => 8_500,
            Self::Boots => 8_500,
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Helm => "Helm",
            Self::Chest => "Chestguard",
            Self::Legs => "Greaves",
            Self::Gloves => "Gauntlets",
            Self::Boots => "Boots",
        }
    }
}

/// All WoW × Lineage 2 weapon & offhand categories in Veldris.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum WeaponCategory {
    OneHandSword,
    TwoHandSword,
    Polearm,
    OneHandAxe,
    TwoHandAxe,
    OneHandMace,
    TwoHandMace,
    Dagger,
    Shield,
    Bow,
    Crossbow,
    OneHandStaff,
    TwoHandStaff,
}

pub const ALL_WEAPON_CATEGORIES: [WeaponCategory; 13] = [
    WeaponCategory::OneHandSword,
    WeaponCategory::TwoHandSword,
    WeaponCategory::Polearm,
    WeaponCategory::OneHandAxe,
    WeaponCategory::TwoHandAxe,
    WeaponCategory::OneHandMace,
    WeaponCategory::TwoHandMace,
    WeaponCategory::Dagger,
    WeaponCategory::Shield,
    WeaponCategory::Bow,
    WeaponCategory::Crossbow,
    WeaponCategory::OneHandStaff,
    WeaponCategory::TwoHandStaff,
];

impl WeaponCategory {
    /// Strict Blacksmithing vs. Woodworking boundary locked by design.
    pub const fn crafting_profession(self) -> &'static str {
        match self {
            Self::Bow | Self::Crossbow | Self::OneHandStaff | Self::TwoHandStaff => "Woodworking",
            Self::OneHandSword
            | Self::TwoHandSword
            | Self::Polearm
            | Self::OneHandAxe
            | Self::TwoHandAxe
            | Self::OneHandMace
            | Self::TwoHandMace
            | Self::Dagger
            | Self::Shield => "Blacksmithing",
        }
    }

    /// True if this weapon occupies both hands (cannot pair with a Shield or offhand).
    pub const fn is_two_handed(self) -> bool {
        matches!(
            self,
            Self::TwoHandSword
                | Self::Polearm
                | Self::TwoHandAxe
                | Self::TwoHandMace
                | Self::Bow
                | Self::Crossbow
                | Self::TwoHandStaff
        )
    }

    /// True if this weapon can be paired with an offhand `Shield` by eligible classes.
    pub const fn can_pair_with_shield(self) -> bool {
        matches!(
            self,
            Self::OneHandSword | Self::OneHandAxe | Self::OneHandMace | Self::OneHandStaff
        )
    }

    /// True if this is a bow or wooden staff (strictly Woodworking, never Blacksmithing).
    pub const fn is_wooden_ranged_or_staff(self) -> bool {
        matches!(
            self,
            Self::Bow | Self::Crossbow | Self::OneHandStaff | Self::TwoHandStaff
        )
    }
}

/// How an equipment item can be obtained in-game (zero pay-to-win).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AcquisitionSource {
    MonsterDrop,
    NpcVendor,
    PlayerCrafted,
    RaidBossDrop,
}

/// Flat combat stat block contributed by gear, enchants, set bonuses, or Boss Jewels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatBlock {
    pub physical_defense: u32,
    pub magic_defense: u32,
    pub attack_power: u32,
    pub spell_power: u32,
    pub max_hp: u32,
    pub max_mp: u32,
    pub crit_rating_bps: u32,
}

impl StatBlock {
    pub fn add_assign(&mut self, other: StatBlock) {
        self.physical_defense = self.physical_defense.saturating_add(other.physical_defense);
        self.magic_defense = self.magic_defense.saturating_add(other.magic_defense);
        self.attack_power = self.attack_power.saturating_add(other.attack_power);
        self.spell_power = self.spell_power.saturating_add(other.spell_power);
        self.max_hp = self.max_hp.saturating_add(other.max_hp);
        self.max_mp = self.max_mp.saturating_add(other.max_mp);
        self.crit_rating_bps = self.crit_rating_bps.saturating_add(other.crit_rating_bps);
    }

    pub const fn power_score(self) -> u64 {
        self.physical_defense as u64
            + self.magic_defense as u64
            + (self.attack_power as u64 * 2)
            + (self.spell_power as u64 * 2)
            + (self.max_hp as u64 / 4)
            + (self.max_mp as u64 / 4)
            + (self.crit_rating_bps as u64 / 10)
    }
}

/// Named Lv. 1–60 armor piece definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmorPiece {
    pub item_id: String,
    pub display_name: String,
    pub required_level: u8,
    pub tier_index: u8,
    pub weight: ArmorWeight,
    pub slot: ArmorSlot,
    pub set_id: Option<String>,
    pub base_stats: StatBlock,
    pub enchant_level: u8,
    pub sources: Vec<AcquisitionSource>,
    pub vendor_gold_price: u64,
    pub crafting_profession: String,
}

impl ArmorPiece {
    /// Effective stats including current Lineage 2 enchant bonus (`+1` upward).
    pub fn effective_stats(&self) -> StatBlock {
        let mut s = self.base_stats;
        if self.enchant_level > 0 {
            let e = u32::from(self.enchant_level);
            // Each enchant meaningfully raises defenses and HP without breaking balance.
            let def_bonus = e * (4 + u32::from(self.tier_index) * 2);
            s.physical_defense += def_bonus;
            s.magic_defense += def_bonus / 2;
            s.max_hp += e * (12 + u32::from(self.tier_index) * 4);
        }
        s
    }
}

/// Named Lv. 1–60 weapon or shield definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WeaponItem {
    pub item_id: String,
    pub display_name: String,
    pub required_level: u8,
    pub tier_index: u8,
    pub category: WeaponCategory,
    pub base_stats: StatBlock,
    pub enchant_level: u8,
    pub sources: Vec<AcquisitionSource>,
    pub vendor_gold_price: u64,
    pub crafting_profession: String,
}

impl WeaponItem {
    /// Effective weapon stats including Lineage 2 enchant level (`+1` upward).
    pub fn effective_stats(&self) -> StatBlock {
        let mut s = self.base_stats;
        if self.enchant_level > 0 {
            let e = u32::from(self.enchant_level);
            let scale = 6 + u32::from(self.tier_index) * 3;
            if matches!(
                self.category,
                WeaponCategory::OneHandStaff | WeaponCategory::TwoHandStaff
            ) {
                s.spell_power += e * scale;
                s.attack_power += e * (scale / 3);
            } else if self.category == WeaponCategory::Shield {
                s.physical_defense += e * scale;
                s.magic_defense += e * (scale / 2);
            } else {
                s.attack_power += e * scale;
            }
        }
        s
    }
}

/// Canonical named tier prefix for each of the 15 Lv. 1–60 tiers (3–5 levels apart).
pub fn tier_name_prefix(tier_index: usize, weight: ArmorWeight) -> &'static str {
    const CLOTH: [&str; 15] = [
        "Apprentice Linen",
        "Valenford Homespun",
        "Riverweave",
        "Briarwool",
        "Alderwatch Scholar",
        "Silverglade Silk",
        "Highspire Acolyte",
        "Mistweave",
        "Sunspun",
        "Mirrorwater Arcanist",
        "Thornwatch Mystic",
        "Duskveil Vestment",
        "Starthread Archmage",
        "Sovereign Magister",
        "Aetherion Regalia",
    ];
    const LEATHER: [&str; 15] = [
        "Worn Rawhide",
        "Outskirts Boarhide",
        "Pinewood Scout",
        "Creekrunner Pelt",
        "Alderwatch Ranger",
        "Oakhaven Brigandine",
        "Highspire Stalker",
        "Ironbark Shadowhide",
        "Sunsteppe Strider",
        "Blackwater Corsair",
        "Thornwatch Warden",
        "Nightstalker Wyrmhide",
        "Tempest Stalker",
        "Sovereign Pathwarden",
        "Vaelor Duskscale",
    ];
    const PLATE: [&str; 15] = [
        "Rusted Iron",
        "Valenford Militia",
        "Ironhollow Footman",
        "Durnwick Riveted",
        "Alderwatch Vanguard",
        "Redstone Knight",
        "Highspire Templar",
        "Bastion Steel",
        "Sunvault Gilded",
        "Ashencrown Basalt",
        "Mithril-Inlaid",
        "Dragonforged",
        "Runesteel Bulwark",
        "Sovereign Citadel",
        "Eternal Oathplate",
    ];
    let idx = tier_index.min(14);
    match weight {
        ArmorWeight::Cloth => CLOTH[idx],
        ArmorWeight::Leather => LEATHER[idx],
        ArmorWeight::Plate => PLATE[idx],
    }
}

/// Builds the complete canonical Lv. 1–60 armor catalog:
/// 15 tiers × 3 armor weights × 5 slots = **225 distinct armor pieces**.
/// Every piece from Lv. 30 onward belongs to a named 5-piece set (`set_id: Some(...)`).
pub fn default_armor_catalog() -> Vec<ArmorPiece> {
    let mut out = Vec::with_capacity(GEAR_TIER_LEVELS.len() * 3 * 5);

    for (tier_idx, &req_level) in GEAR_TIER_LEVELS.iter().enumerate() {
        let tier_u8 = (tier_idx + 1) as u8;
        for weight in [ArmorWeight::Cloth, ArmorWeight::Leather, ArmorWeight::Plate] {
            let prefix = tier_name_prefix(tier_idx, weight);
            let slug = prefix.to_ascii_lowercase().replace([' ', '-'], "_");
            let set_id = if req_level >= SET_BONUS_START_LEVEL {
                Some(format!("set_lv{req_level:02}_{slug}"))
            } else {
                None
            };

            let sources = if req_level >= 50 {
                vec![
                    AcquisitionSource::MonsterDrop,
                    AcquisitionSource::NpcVendor,
                    AcquisitionSource::PlayerCrafted,
                    AcquisitionSource::RaidBossDrop,
                ]
            } else {
                vec![
                    AcquisitionSource::MonsterDrop,
                    AcquisitionSource::NpcVendor,
                    AcquisitionSource::PlayerCrafted,
                ]
            };

            for slot in ALL_ARMOR_SLOTS {
                let lv = u32::from(req_level);
                let base_def = ((10 + u64::from(lv) * 5)
                    * u64::from(weight.defense_scale_bps())
                    * u64::from(slot.slot_weight_bps())
                    / 100_000_000) as u32;
                let magic_def = match weight {
                    ArmorWeight::Cloth => base_def * 2,
                    ArmorWeight::Leather => base_def,
                    ArmorWeight::Plate => base_def / 2 + 2,
                };
                let (attack_power, spell_power, max_hp, max_mp) = match weight {
                    ArmorWeight::Cloth => (0, 3 + lv * 2, 10 + lv * 4, 25 + lv * 8),
                    ArmorWeight::Leather => (3 + lv * 2, lv / 2, 16 + lv * 6, 10 + lv * 3),
                    ArmorWeight::Plate => (2 + lv, 0, 26 + lv * 9, 5 + lv),
                };

                let slot_slug = slot.display_name().to_ascii_lowercase();
                out.push(ArmorPiece {
                    item_id: format!("armor_lv{req_level:02}_{slug}_{slot_slug}"),
                    display_name: format!("{prefix} {}", slot.display_name()),
                    required_level: req_level,
                    tier_index: tier_u8,
                    weight,
                    slot,
                    set_id: set_id.clone(),
                    base_stats: StatBlock {
                        physical_defense: base_def.max(2),
                        magic_defense: magic_def.max(2),
                        attack_power,
                        spell_power,
                        max_hp,
                        max_mp,
                        crit_rating_bps: if weight == ArmorWeight::Leather {
                            lv * 6
                        } else {
                            lv * 2
                        },
                    },
                    enchant_level: 0,
                    sources: sources.clone(),
                    vendor_gold_price: 25 + u64::from(req_level).pow(2) * 3,
                    crafting_profession: weight.crafting_profession().to_string(),
                });
            }
        }
    }

    out
}

/// Builds the complete canonical Lv. 1–60 weapon & shield catalog:
/// 15 tiers × 13 weapon categories = **195 distinct weapons & shields**.
pub fn default_weapon_catalog() -> Vec<WeaponItem> {
    const TIER_MAT: [&str; 15] = [
        "Weathered",
        "Copper-Bound",
        "Iron",
        "Tempered Iron",
        "Alder Steel",
        "Silver-Edged",
        "Highspire",
        "Fine Steel",
        "Sunforged",
        "Basalt-Core",
        "Mithril",
        "Wyrmsteel",
        "Runesteel",
        "Sovereign",
        "Aetherion",
    ];
    let mut out = Vec::with_capacity(GEAR_TIER_LEVELS.len() * ALL_WEAPON_CATEGORIES.len());

    for (tier_idx, &req_level) in GEAR_TIER_LEVELS.iter().enumerate() {
        let tier_u8 = (tier_idx + 1) as u8;
        let mat = TIER_MAT[tier_idx];
        let lv = u32::from(req_level);

        for cat in ALL_WEAPON_CATEGORIES {
            let (label, slug) = match cat {
                WeaponCategory::OneHandSword => ("Arming Sword", "1h_sword"),
                WeaponCategory::TwoHandSword => ("Greatsword", "2h_sword"),
                WeaponCategory::Polearm => ("War Halberd", "polearm"),
                WeaponCategory::OneHandAxe => ("Bearded Axe", "1h_axe"),
                WeaponCategory::TwoHandAxe => ("Executioner Battleaxe", "2h_axe"),
                WeaponCategory::OneHandMace => ("Flanged Mace", "1h_mace"),
                WeaponCategory::TwoHandMace => ("Siege Warhammer", "2h_mace"),
                WeaponCategory::Dagger => ("Stiletto Dagger", "dagger"),
                WeaponCategory::Shield => ("Kite Shield", "shield"),
                WeaponCategory::Bow => ("Longbow", "bow"),
                WeaponCategory::Crossbow => ("Arbalest Crossbow", "crossbow"),
                WeaponCategory::OneHandStaff => ("Channeling Rod", "1h_staff"),
                WeaponCategory::TwoHandStaff => ("Archmage Greatstaff", "2h_staff"),
            };

            let two_hand_mult = if cat.is_two_handed() { 14 } else { 10 };
            let base_power = (12 + lv * 5) * two_hand_mult / 10;
            let base_stats = match cat {
                WeaponCategory::Shield => StatBlock {
                    physical_defense: 18 + lv * 6,
                    magic_defense: 8 + lv * 3,
                    max_hp: 20 + lv * 6,
                    ..StatBlock::default()
                },
                WeaponCategory::OneHandStaff | WeaponCategory::TwoHandStaff => StatBlock {
                    attack_power: base_power / 3,
                    spell_power: base_power,
                    max_mp: 30 + lv * 7,
                    crit_rating_bps: lv * 5,
                    ..StatBlock::default()
                },
                WeaponCategory::Bow | WeaponCategory::Crossbow | WeaponCategory::Dagger => {
                    StatBlock {
                        attack_power: base_power,
                        crit_rating_bps: 100 + lv * 8,
                        ..StatBlock::default()
                    }
                }
                _ => StatBlock {
                    attack_power: base_power,
                    max_hp: if cat.is_two_handed() { lv * 4 } else { lv * 2 },
                    crit_rating_bps: lv * 4,
                    ..StatBlock::default()
                },
            };

            out.push(WeaponItem {
                item_id: format!("wpn_lv{req_level:02}_{slug}"),
                display_name: format!("{mat} {label}"),
                required_level: req_level,
                tier_index: tier_u8,
                category: cat,
                base_stats,
                enchant_level: 0,
                sources: vec![
                    AcquisitionSource::MonsterDrop,
                    AcquisitionSource::NpcVendor,
                    AcquisitionSource::PlayerCrafted,
                ],
                vendor_gold_price: 40 + u64::from(req_level).pow(2) * 5,
                crafting_profession: cat.crafting_profession().to_string(),
            });
        }
    }

    out
}

/// Counts equipped matching pieces per `set_id` across a character's 5 armor slots.
pub fn count_equipped_set_pieces(equipped: &[&ArmorPiece]) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut seen_slots: BTreeMap<ArmorSlot, ()> = BTreeMap::new();
    for piece in equipped {
        // Prevent exploiting duplicate slot entries in a loadout snapshot.
        if seen_slots.insert(piece.slot, ()).is_some() {
            continue;
        }
        if let Some(set_id) = &piece.set_id {
            *counts.entry(set_id.clone()).or_insert(0) += 1;
        }
    }
    counts
}
