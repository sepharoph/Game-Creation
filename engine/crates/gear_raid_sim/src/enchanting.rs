//! High-Stakes Lineage 2 Enchanting — ZERO Safe `+1..+3` Floor (`gear_raid_sim::enchanting`).
//!
//! Locked Design Rules (`3A`):
//! - **No Safe Floor:** Unlike Lineage 2's safe `+1..+3`, **every single Enchant Scroll starting
//!   at `+0 -> +1`** carries a small, steadily growing chance to break the item!
//! - **Classic L2 Economy Sink (Locked 3A):** When an enchant fails and breaks the item, the
//!   item is permanently destroyed and shatters into **Enchantment Crystals / Shards**
//!   proportional to the item's tier and current enchant level so crafters stay rich and relevant.
//! - **Server-Authoritative & Zero Pay-to-Win:** Enchant Scrolls come strictly from in-game
//!   monster drops, dungeons, sieges, Olympiad, and crafting — never real-money shops.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum enchant level supported (`+15` mythic glow cap).
pub const MAX_ENCHANT_LEVEL: u8 = 15;

/// Origin of an Enchant Scroll — strictly in-game (zero pay-to-win).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EnchantScrollSource {
    MonsterDrop,
    DungeonChest,
    CastleSiegeReward,
    OlympiadReward,
    PlayerCraftedFromShards,
}

/// Crystal/Shard grade yielded when an item breaks during enchanting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CrystalGrade {
    /// Lv. 1–17 items
    IronShard,
    /// Lv. 21–34 items
    SilverCrystal,
    /// Lv. 38–46 items
    MithrilCrystal,
    /// Lv. 50–60 items
    SovereignCrystal,
}

impl CrystalGrade {
    pub const fn for_item_level(required_level: u8) -> Self {
        match required_level {
            0..=17 => Self::IronShard,
            18..=34 => Self::SilverCrystal,
            35..=46 => Self::MithrilCrystal,
            _ => Self::SovereignCrystal,
        }
    }

    pub const fn item_id(self) -> &'static str {
        match self {
            Self::IronShard => "mat_enchant_iron_shard",
            Self::SilverCrystal => "mat_enchant_silver_crystal",
            Self::MithrilCrystal => "mat_enchant_mithril_crystal",
            Self::SovereignCrystal => "mat_enchant_sovereign_crystal",
        }
    }
}

/// Transparent pre-enchant odds shown to the player before committing the scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnchantOdds {
    pub current_level: u8,
    pub target_level: u8,
    /// Break probability in basis points (`500` = `5.00%` break chance at `+0 -> +1`).
    pub break_chance_bps: u16,
    /// Success probability in basis points (`10_000 - break_chance_bps`).
    pub success_chance_bps: u16,
    /// Guaranteed crystal yield if the item shatters (Locked 3A economy sink).
    pub crystal_grade: CrystalGrade,
    pub crystal_yield_on_break: u32,
}

/// Result of a server-authoritative enchant gamble (committed via Class A WAL).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EnchantOutcome {
    Succeeded {
        item_id: String,
        new_enchant_level: u8,
        roll_bps: u16,
        odds: EnchantOdds,
    },
    BrokenIntoCrystals {
        destroyed_item_id: String,
        previous_enchant_level: u8,
        crystal_grade: CrystalGrade,
        crystal_item_id: String,
        crystals_recovered: u32,
        roll_bps: u16,
        odds: EnchantOdds,
    },
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum EnchantError {
    #[error("item '{item_id}' is already at maximum enchant level +{max_level}")]
    AlreadyMaxEnchant { item_id: String, max_level: u8 },
}

/// Returns the break chance in basis points (`0..=10_000`) when enchanting from
/// `current_level` to `current_level + 1`.
///
/// Strictly NON-ZERO starting right at `+0 -> +1` (`500` bps = `5%` break risk) and
/// monotonically increasing at every single enchant step!
pub const fn break_chance_bps(current_level: u8) -> u16 {
    match current_level {
        0 => 500,   // +0 -> +1 : 5.0% break  (95.0% success) — NO safe +1..+3 floor!
        1 => 900,   // +1 -> +2 : 9.0% break  (91.0% success)
        2 => 1_400, // +2 -> +3 : 14.0% break (86.0% success)
        3 => 2_000, // +3 -> +4 : 20.0% break (80.0% success)
        4 => 2_700, // +4 -> +5 : 27.0% break (73.0% success)
        5 => 3_500, // +5 -> +6 : 35.0% break (65.0% success)
        6 => 4_300, // +6 -> +7 : 43.0% break (57.0% success)
        7 => 5_100, // +7 -> +8 : 51.0% break (49.0% success)
        8 => 5_900, // +8 -> +9 : 59.0% break (41.0% success)
        9 => 6_700, // +9 -> +10: 67.0% break (33.0% success)
        10 => 7_400,
        11 => 8_000,
        12 => 8_500,
        13 => 8_900,
        _ => 9_200, // +14 -> +15: 92.0% break (8.0% legendary success)
    }
}

/// Computes how many Enchantment Crystals/Shards an item shatters into upon breaking.
pub const fn crystals_on_break(required_level: u8, current_enchant: u8) -> u32 {
    let base = 4 + (required_level as u32 / 5) * 3;
    base + (current_enchant as u32 * 5)
}

/// Previews exact break/success odds and crystal salvage for any item before applying a scroll.
pub fn preview_enchant_odds(
    required_level: u8,
    current_level: u8,
) -> Result<EnchantOdds, EnchantError> {
    if current_level >= MAX_ENCHANT_LEVEL {
        return Err(EnchantError::AlreadyMaxEnchant {
            item_id: String::new(),
            max_level: MAX_ENCHANT_LEVEL,
        });
    }
    let break_bps = break_chance_bps(current_level);
    Ok(EnchantOdds {
        current_level,
        target_level: current_level + 1,
        break_chance_bps: break_bps,
        success_chance_bps: 10_000 - break_bps,
        crystal_grade: CrystalGrade::for_item_level(required_level),
        crystal_yield_on_break: crystals_on_break(required_level, current_level),
    })
}

/// Executes a deterministic server-authoritative enchant roll (`roll_bps` in `0..10_000`).
///
/// - If `roll_bps < odds.success_chance_bps`: item advances to `current_level + 1`.
/// - Otherwise: item is permanently destroyed and shatters into `CrystalGrade` shards (`Locked 3A`).
pub fn attempt_enchant(
    item_id: &str,
    required_level: u8,
    current_level: u8,
    _scroll_source: EnchantScrollSource,
    roll_bps: u16,
) -> Result<EnchantOutcome, EnchantError> {
    if current_level >= MAX_ENCHANT_LEVEL {
        return Err(EnchantError::AlreadyMaxEnchant {
            item_id: item_id.to_string(),
            max_level: MAX_ENCHANT_LEVEL,
        });
    }
    let odds = preview_enchant_odds(required_level, current_level)?;
    let clamped_roll = roll_bps % 10_000;

    if clamped_roll < odds.success_chance_bps {
        Ok(EnchantOutcome::Succeeded {
            item_id: item_id.to_string(),
            new_enchant_level: current_level + 1,
            roll_bps: clamped_roll,
            odds,
        })
    } else {
        Ok(EnchantOutcome::BrokenIntoCrystals {
            destroyed_item_id: item_id.to_string(),
            previous_enchant_level: current_level,
            crystal_grade: odds.crystal_grade,
            crystal_item_id: odds.crystal_grade.item_id().to_string(),
            crystals_recovered: odds.crystal_yield_on_break,
            roll_bps: clamped_roll,
            odds,
        })
    }
}
