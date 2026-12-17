//! Lv. 30+ Graduated 2 / 3 / 4 / 5-Piece Armor Set Bonuses (`gear_raid_sim::set_bonuses`).
//!
//! - **Levels 1–29:** Zero set bonuses (clean standalone armor progression).
//! - **Starting at Lv. 30:** Minimal, tasteful set bonuses that gradually increase in
//!   importance and impact through Lv. 60 (`Lv. 30 → 34 → 38 → 42 → 46 → 50 → 55 → 60`).
//! - **2 / 3 / 4 / 5 Piece Incremental Continuity:** Every matching piece from 2 up to 5
//!   adds a distinct, rewarding step of bonus rather than an all-or-nothing 5-piece cliff.

use crate::equipment::{
    count_equipped_set_pieces, ArmorPiece, ArmorWeight, StatBlock, SET_BONUS_START_LEVEL,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A single incremental tier inside a 5-piece armor set (`2`, `3`, `4`, or `5` pieces).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetBonusTier {
    pub required_pieces: u8,
    pub bonus_stats: StatBlock,
    pub passive_label: String,
}

/// Complete 4-step (`2/3/4/5`) set bonus definition for a Lv. 30+ armor set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmorSetDefinition {
    pub set_id: String,
    pub set_name: String,
    pub required_level: u8,
    pub weight: ArmorWeight,
    pub tiers: [SetBonusTier; 4],
}

/// Evaluates the active cumulative set bonuses across a character's equipped armor slots.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveSetBonusSummary {
    pub active_sets: Vec<(String, usize)>,
    pub unlocked_labels: Vec<String>,
    pub total_bonus_stats: StatBlock,
}

/// Computes the smooth Lv. 30 -> Lv. 60 impact multiplier in basis points (`10_000 = 1.0x`).
///
/// - Lv. 30 starts modest (`1.0x`, minimal set impact).
/// - Scales smoothly upward to Lv. 60 (`4.0x`, major endgame set impact).
pub fn set_impact_scale_bps(required_level: u8) -> u32 {
    if required_level < SET_BONUS_START_LEVEL {
        return 0;
    }
    let delta = u32::from(required_level.saturating_sub(SET_BONUS_START_LEVEL)); // 0..=30
    // 1.00x at Lv.30 -> 2.00x at Lv.45 -> 4.00x at Lv.60 (quadratic ramp for steady endgame relevance)
    10_000 + (delta * 500) + (delta * delta * 17)
}

/// Builds the canonical 2 / 3 / 4 / 5 piece set bonus definition for any Lv. 30+ set.
pub fn build_set_definition(
    set_id: impl Into<String>,
    set_name: impl Into<String>,
    required_level: u8,
    weight: ArmorWeight,
) -> Option<ArmorSetDefinition> {
    if required_level < SET_BONUS_START_LEVEL {
        return None;
    }

    let set_id = set_id.into();
    let set_name = set_name.into();
    let scale = set_impact_scale_bps(required_level);
    let scaled = |base: u32| -> u32 { ((base * scale) + 5_000) / 10_000 };

    let tiers = match weight {
        ArmorWeight::Cloth => [
            SetBonusTier {
                required_pieces: 2,
                bonus_stats: StatBlock {
                    max_mp: scaled(35),
                    ..StatBlock::default()
                },
                passive_label: format!("{set_name} (2/5): +{} Max MP", scaled(35)),
            },
            SetBonusTier {
                required_pieces: 3,
                bonus_stats: StatBlock {
                    spell_power: scaled(6),
                    magic_defense: scaled(8),
                    ..StatBlock::default()
                },
                passive_label: format!(
                    "{set_name} (3/5): +{} Spell Power, +{} Magic Def",
                    scaled(6),
                    scaled(8)
                ),
            },
            SetBonusTier {
                required_pieces: 4,
                bonus_stats: StatBlock {
                    spell_power: scaled(10),
                    crit_rating_bps: scaled(60),
                    ..StatBlock::default()
                },
                passive_label: format!(
                    "{set_name} (4/5): +{} Spell Power, +{} bps Spell Crit",
                    scaled(10),
                    scaled(60)
                ),
            },
            SetBonusTier {
                required_pieces: 5,
                bonus_stats: StatBlock {
                    spell_power: scaled(16),
                    max_mp: scaled(85),
                    magic_defense: scaled(14),
                    crit_rating_bps: scaled(90),
                    ..StatBlock::default()
                },
                passive_label: format!(
                    "{set_name} (5/5): Sovereign Arcane Flow (+{} SP, +{} MP)",
                    scaled(16),
                    scaled(85)
                ),
            },
        ],
        ArmorWeight::Leather => [
            SetBonusTier {
                required_pieces: 2,
                bonus_stats: StatBlock {
                    crit_rating_bps: scaled(45),
                    ..StatBlock::default()
                },
                passive_label: format!("{set_name} (2/5): +{} bps Crit", scaled(45)),
            },
            SetBonusTier {
                required_pieces: 3,
                bonus_stats: StatBlock {
                    attack_power: scaled(6),
                    physical_defense: scaled(8),
                    ..StatBlock::default()
                },
                passive_label: format!(
                    "{set_name} (3/5): +{} Attack Power, +{} Phys Def",
                    scaled(6),
                    scaled(8)
                ),
            },
            SetBonusTier {
                required_pieces: 4,
                bonus_stats: StatBlock {
                    attack_power: scaled(11),
                    max_hp: scaled(55),
                    ..StatBlock::default()
                },
                passive_label: format!(
                    "{set_name} (4/5): +{} Attack Power, +{} HP",
                    scaled(11),
                    scaled(55)
                ),
            },
            SetBonusTier {
                required_pieces: 5,
                bonus_stats: StatBlock {
                    attack_power: scaled(18),
                    crit_rating_bps: scaled(110),
                    max_hp: scaled(90),
                    ..StatBlock::default()
                },
                passive_label: format!(
                    "{set_name} (5/5): Hunter's Continuity (+{} AP, +{} bps Crit)",
                    scaled(18),
                    scaled(110)
                ),
            },
        ],
        ArmorWeight::Plate => [
            SetBonusTier {
                required_pieces: 2,
                bonus_stats: StatBlock {
                    physical_defense: scaled(12),
                    ..StatBlock::default()
                },
                passive_label: format!("{set_name} (2/5): +{} Phys Def", scaled(12)),
            },
            SetBonusTier {
                required_pieces: 3,
                bonus_stats: StatBlock {
                    max_hp: scaled(70),
                    magic_defense: scaled(6),
                    ..StatBlock::default()
                },
                passive_label: format!(
                    "{set_name} (3/5): +{} Max HP, +{} Magic Def",
                    scaled(70),
                    scaled(6)
                ),
            },
            SetBonusTier {
                required_pieces: 4,
                bonus_stats: StatBlock {
                    physical_defense: scaled(18),
                    attack_power: scaled(8),
                    ..StatBlock::default()
                },
                passive_label: format!(
                    "{set_name} (4/5): +{} Phys Def, +{} Attack Power",
                    scaled(18),
                    scaled(8)
                ),
            },
            SetBonusTier {
                required_pieces: 5,
                bonus_stats: StatBlock {
                    physical_defense: scaled(28),
                    magic_defense: scaled(14),
                    max_hp: scaled(160),
                    attack_power: scaled(12),
                    ..StatBlock::default()
                },
                passive_label: format!(
                    "{set_name} (5/5): Citadel Bastion (+{} Def, +{} HP)",
                    scaled(28),
                    scaled(160)
                ),
            },
        ],
    };

    Some(ArmorSetDefinition {
        set_id,
        set_name,
        required_level,
        weight,
        tiers,
    })
}

/// Evaluates all active 2/3/4/5-piece set bonuses for a player's equipped armor pieces.
pub fn evaluate_equipped_set_bonuses(equipped: &[&ArmorPiece]) -> ActiveSetBonusSummary {
    let counts = count_equipped_set_pieces(equipped);
    let mut meta_by_set: BTreeMap<String, (u8, ArmorWeight)> = BTreeMap::new();
    for piece in equipped {
        if let Some(set_id) = &piece.set_id {
            meta_by_set
                .entry(set_id.clone())
                .or_insert((piece.required_level, piece.weight));
        }
    }

    let mut summary = ActiveSetBonusSummary::default();
    for (set_id, count) in counts {
        if count < 2 {
            continue;
        }
        let Some(&(req_level, weight)) = meta_by_set.get(&set_id) else {
            continue;
        };
        let Some(def) = build_set_definition(&set_id, &set_id, req_level, weight) else {
            continue;
        };
        summary.active_sets.push((set_id, count));
        for tier in &def.tiers {
            if count >= usize::from(tier.required_pieces) {
                summary.total_bonus_stats.add_assign(tier.bonus_stats);
                summary.unlocked_labels.push(tier.passive_label.clone());
            }
        }
    }
    summary
}
