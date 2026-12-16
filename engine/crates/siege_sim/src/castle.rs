//! Ten Major Castles & Adjacent Cities of Veldris (7 Launch + 3 Expansion).
//!
//! All 10 castles and their paired 80%-100% scale regional economies are seeded in
//! world lore from day one. Seven launch immediately as active conflict hubs; three
//! remain sealed until their corresponding expansion unlocks.

use crate::SiegeError;
use serde::{Deserialize, Serialize};

/// Minimum city scale percentage relative to Valenford (100%).
pub const MIN_CITY_SCALE_PERCENT: u8 = 80;

/// Maximum city scale percentage (Highspire Citadel & Valenford).
pub const MAX_CITY_SCALE_PERCENT: u8 = 100;

/// Minimum castle tax rate percentage.
pub const MIN_CASTLE_TAX_RATE_PERCENT: u8 = 0;

/// Maximum castle tax rate percentage (Lineage 2-inspired 15% cap).
pub const MAX_CASTLE_TAX_RATE_PERCENT: u8 = 15;

/// Default castle tax rate percentage applied at realm launch.
pub const DEFAULT_CASTLE_TAX_RATE_PERCENT: u8 = 8;

/// Default structural hit points for a castle's outer siege gate.
pub const DEFAULT_CASTLE_GATE_HP: u32 = 100_000;

/// Seconds an attacker guild leader must channel to complete the Throne Seal.
pub const THRONE_SEAL_DURATION_SEC: f32 = 120.0;

/// Release cadence phase for each of the 10 major Veldris castles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CastleReleasePhase {
    /// Available and active at launch (7 major castles).
    Launch,
    /// Slow-rolled in Expansion 1 (Frostspire Hold & Karngard).
    Expansion1,
    /// Slow-rolled in Expansion 2 (Duskveil Citadel & Grimhollow).
    Expansion2,
    /// Slow-rolled in Expansion 3 (Cinderfall Keep & Vaelor's Anvil).
    Expansion3,
}

impl CastleReleasePhase {
    /// Returns true if this phase is active at server launch.
    pub fn is_launch(self) -> bool {
        matches!(self, Self::Launch)
    }

    /// Returns true if a castle in `self` phase is unlocked at `current_phase`.
    pub fn is_unlocked_at(self, current_phase: CastleReleasePhase) -> bool {
        self <= current_phase
    }
}

/// Authoritative state for one of Veldris's 10 major castles and its adjacent city.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CastleState {
    pub castle_id: String,
    pub name: String,
    pub adjacent_city_name: String,
    /// Scale of the adjacent city relative to Valenford (`80..=100`).
    pub city_scale_percent: u8,
    pub release_phase: CastleReleasePhase,
    /// False for sealed expansion castles until their release phase arrives.
    pub is_active: bool,
    pub owner_guild_id: Option<String>,
    /// Regional tax rate applied to patrons (`0..=15`%).
    pub tax_rate_percent: u8,
    pub treasury_gold: u64,
    pub gate_hp: u32,
    pub throne_seal_progress_sec: f32,
}

impl CastleState {
    /// Construct a new castle state, clamping `city_scale_percent` to `80..=100`
    /// and setting `is_active` based on whether `release_phase` is `Launch`.
    pub fn new(
        castle_id: impl Into<String>,
        name: impl Into<String>,
        adjacent_city_name: impl Into<String>,
        city_scale_percent: u8,
        release_phase: CastleReleasePhase,
    ) -> Self {
        Self {
            castle_id: castle_id.into(),
            name: name.into(),
            adjacent_city_name: adjacent_city_name.into(),
            city_scale_percent: city_scale_percent
                .clamp(MIN_CITY_SCALE_PERCENT, MAX_CITY_SCALE_PERCENT),
            release_phase,
            is_active: release_phase.is_launch(),
            owner_guild_id: None,
            tax_rate_percent: DEFAULT_CASTLE_TAX_RATE_PERCENT,
            treasury_gold: 0,
            gate_hp: DEFAULT_CASTLE_GATE_HP,
            throne_seal_progress_sec: 0.0,
        }
    }

    /// Builder helper to initialize a custom tax rate clamped to `0..=15`%.
    pub fn with_tax_rate(mut self, rate_percent: u8) -> Self {
        self.tax_rate_percent = Self::clamp_tax_rate(rate_percent);
        self
    }

    /// Clamp any raw tax percentage into the valid `0..=15`% range.
    pub fn clamp_tax_rate(rate_percent: u8) -> u8 {
        rate_percent.clamp(MIN_CASTLE_TAX_RATE_PERCENT, MAX_CASTLE_TAX_RATE_PERCENT)
    }

    /// Ensure this castle is active before performing economic or siege operations.
    pub fn ensure_active(&self) -> Result<(), SiegeError> {
        if !self.is_active {
            return Err(SiegeError::CastleInactive {
                castle_id: self.castle_id.clone(),
                release_phase: self.release_phase,
            });
        }
        Ok(())
    }

    /// Unlock this castle if `current_phase` has reached or passed `self.release_phase`.
    /// Returns `true` if the castle transitioned from sealed to active.
    pub fn unlock_if_phase_reached(&mut self, current_phase: CastleReleasePhase) -> bool {
        if !self.is_active && self.release_phase.is_unlocked_at(current_phase) {
            self.is_active = true;
            return true;
        }
        false
    }

    /// Set the castle's regional tax rate, clamped to `0..=15`%.
    pub fn set_tax_rate(&mut self, rate_percent: u8) -> Result<u8, SiegeError> {
        self.ensure_active()?;
        self.tax_rate_percent = Self::clamp_tax_rate(rate_percent);
        Ok(self.tax_rate_percent)
    }

    /// Credit collected tax gold into the castle treasury.
    pub fn deposit_tax(&mut self, gold: u64) -> Result<u64, SiegeError> {
        self.ensure_active()?;
        self.treasury_gold = self
            .treasury_gold
            .checked_add(gold)
            .ok_or(SiegeError::GoldOverflow)?;
        Ok(self.treasury_gold)
    }

    /// Withdraw gold from the castle treasury (e.g. guild payout or defense upkeep).
    pub fn withdraw_treasury(&mut self, gold: u64) -> Result<u64, SiegeError> {
        self.ensure_active()?;
        if gold > self.treasury_gold {
            return Err(SiegeError::InsufficientTreasuryGold {
                castle_id: self.castle_id.clone(),
                available: self.treasury_gold,
                requested: gold,
            });
        }
        self.treasury_gold -= gold;
        Ok(self.treasury_gold)
    }

    /// Returns `true` when the castle's outer siege gate has been breached (`gate_hp == 0`).
    pub fn is_gate_destroyed(&self) -> bool {
        self.gate_hp == 0
    }

    /// Apply siege damage to the castle's outer gate, returning remaining HP.
    pub fn damage_gate(&mut self, damage: u32) -> Result<u32, SiegeError> {
        self.ensure_active()?;
        self.gate_hp = self.gate_hp.saturating_sub(damage);
        Ok(self.gate_hp)
    }

    /// Advance the Throne Seal channel once the outer gate is breached.
    /// Returns `true` when the seal reaches `THRONE_SEAL_DURATION_SEC`.
    pub fn advance_throne_seal(&mut self, delta_sec: f32) -> Result<bool, SiegeError> {
        self.ensure_active()?;
        if !self.is_gate_destroyed() {
            return Err(SiegeError::GateStillIntact {
                castle_id: self.castle_id.clone(),
                remaining_gate_hp: self.gate_hp,
            });
        }
        let step = delta_sec.max(0.0);
        self.throne_seal_progress_sec =
            (self.throne_seal_progress_sec + step).min(THRONE_SEAL_DURATION_SEC);
        Ok(self.is_throne_sealed())
    }

    /// Returns `true` if the Throne Seal channel is complete.
    pub fn is_throne_sealed(&self) -> bool {
        self.throne_seal_progress_sec >= THRONE_SEAL_DURATION_SEC
    }

    /// Restore the castle's outer gate and reset partial seal progress after a siege concludes.
    pub fn reset_siege_defenses(&mut self) {
        self.gate_hp = DEFAULT_CASTLE_GATE_HP;
        self.throne_seal_progress_sec = 0.0;
    }
}

/// Launch-day lore entry referencing one of the 10 major castles (active or expansion).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastleLoreReference {
    pub castle_id: &'static str,
    pub name: &'static str,
    pub adjacent_city_name: &'static str,
    pub release_phase: CastleReleasePhase,
    pub economy_identity: &'static str,
}

/// Return all 10 major Veldris castles from `DESIGN.md`:
/// 7 active at `Launch`, plus 3 sealed castles slated for `Expansion1`..`Expansion3`.
pub fn default_ten_castles() -> Vec<CastleState> {
    vec![
        // 7 Launch Castles
        CastleState::new(
            "highspire_citadel",
            "Highspire Citadel",
            "Valenford",
            100,
            CastleReleasePhase::Launch,
        )
        .with_tax_rate(8),
        CastleState::new(
            "ironhollow_keep",
            "Ironhollow Keep",
            "Durnwick",
            95,
            CastleReleasePhase::Launch,
        )
        .with_tax_rate(7),
        CastleState::new(
            "sunvault_keep",
            "Sunvault Keep",
            "Solmere",
            95,
            CastleReleasePhase::Launch,
        )
        .with_tax_rate(8),
        CastleState::new(
            "thornwatch_bastion",
            "Thornwatch Bastion",
            "Elowen Reach",
            90,
            CastleReleasePhase::Launch,
        )
        .with_tax_rate(8),
        CastleState::new(
            "ashencrown_fortress",
            "Ashencrown Fortress",
            "Blackwater Crossing",
            90,
            CastleReleasePhase::Launch,
        )
        .with_tax_rate(9),
        CastleState::new(
            "mirrorwater_citadel",
            "Mirrorwater Citadel",
            "Lyrhaven",
            90,
            CastleReleasePhase::Launch,
        )
        .with_tax_rate(8),
        CastleState::new(
            "redstone_bastion",
            "Redstone Bastion",
            "Oakhaven",
            85,
            CastleReleasePhase::Launch,
        )
        .with_tax_rate(7),
        // 3 Planned Expansion Castles (sealed at launch, referenced in lore from day one)
        CastleState::new(
            "frostspire_hold",
            "Frostspire Hold",
            "Karngard",
            85,
            CastleReleasePhase::Expansion1,
        )
        .with_tax_rate(8),
        CastleState::new(
            "duskveil_citadel",
            "Duskveil Citadel",
            "Grimhollow",
            80,
            CastleReleasePhase::Expansion2,
        )
        .with_tax_rate(8),
        CastleState::new(
            "cinderfall_keep",
            "Cinderfall Keep",
            "Vaelor's Anvil",
            80,
            CastleReleasePhase::Expansion3,
        )
        .with_tax_rate(8),
    ]
}

/// Launch-day continental lore roster covering all 10 major castles (including the 3 sealed ones).
pub fn all_castle_lore_references() -> Vec<CastleLoreReference> {
    vec![
        CastleLoreReference {
            castle_id: "highspire_citadel",
            name: "Highspire Citadel",
            adjacent_city_name: "Valenford",
            release_phase: CastleReleasePhase::Launch,
            economy_identity: "Continental trade crossroads, caravan exchange, and guild halls",
        },
        CastleLoreReference {
            castle_id: "ironhollow_keep",
            name: "Ironhollow Keep",
            adjacent_city_name: "Durnwick",
            release_phase: CastleReleasePhase::Launch,
            economy_identity: "Heavy mining, rare ore smelting, and master forging",
        },
        CastleLoreReference {
            castle_id: "sunvault_keep",
            name: "Sunvault Keep",
            adjacent_city_name: "Solmere",
            release_phase: CastleReleasePhase::Launch,
            economy_identity: "Gem-cutting, fine jewelry, silks, dyes, spices, and oasis caravans",
        },
        CastleLoreReference {
            castle_id: "thornwatch_bastion",
            name: "Thornwatch Bastion",
            adjacent_city_name: "Elowen Reach",
            release_phase: CastleReleasePhase::Launch,
            economy_identity: "Enchanted timber, alchemy, bowyery, herbalism, and relic lore",
        },
        CastleLoreReference {
            castle_id: "ashencrown_fortress",
            name: "Ashencrown Fortress",
            adjacent_city_name: "Blackwater Crossing",
            release_phase: CastleReleasePhase::Launch,
            economy_identity: "Maritime shipping, mercenary contracts, and deep-sea rare goods",
        },
        CastleLoreReference {
            castle_id: "mirrorwater_citadel",
            name: "Mirrorwater Citadel",
            adjacent_city_name: "Lyrhaven",
            release_phase: CastleReleasePhase::Launch,
            economy_identity: "Arcane scrolls, enchanting supplies, fine glasswork, and barges",
        },
        CastleLoreReference {
            castle_id: "redstone_bastion",
            name: "Redstone Bastion",
            adjacent_city_name: "Oakhaven",
            release_phase: CastleReleasePhase::Launch,
            economy_identity: "Mount breeding, grain provisions, leathercraft, and cavalry arms",
        },
        CastleLoreReference {
            castle_id: "frostspire_hold",
            name: "Frostspire Hold",
            adjacent_city_name: "Karngard",
            release_phase: CastleReleasePhase::Expansion1,
            economy_identity: "Cold-forged steel, heavy furs, monster-hunting trophies, northern beasts",
        },
        CastleLoreReference {
            castle_id: "duskveil_citadel",
            name: "Duskveil Citadel",
            adjacent_city_name: "Grimhollow",
            release_phase: CastleReleasePhase::Expansion2,
            economy_identity: "Shadow reagents, swamp alchemy, dark enchanting, and bounty contracts",
        },
        CastleLoreReference {
            castle_id: "cinderfall_keep",
            name: "Cinderfall Keep",
            adjacent_city_name: "Vaelor's Anvil",
            release_phase: CastleReleasePhase::Expansion3,
            economy_identity: "Endgame volcanic ores, master enchanting catalysts, and siege supplies",
        },
    ]
}

/// Look up a castle's lore summary by `castle_id` (always present for all 10 castles).
pub fn castle_lore_summary(castle_id: &str) -> Option<&'static str> {
    all_castle_lore_references()
        .into_iter()
        .find(|entry| entry.castle_id == castle_id)
        .map(|entry| entry.economy_identity)
}
