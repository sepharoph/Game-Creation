//! 4 Hidden-Tier Estate Henchmen with anti-leakage public inspection.
//!
//! Guards appear identically as generic `"Estate Guard"` to outsiders until combat
//! begins, preventing robbers from trivially scouting whether a house holds cheap
//! Militia Watchmen or lethal stealth-piercing Shadow-Bane Elites.

use serde::{Deserialize, Serialize};

/// Generic display name shown for all unrevealed guards so tier is never leaked.
pub const UNREVEALED_GUARD_DISPLAY_NAME: &str = "Estate Guard";

/// Karma penalty immediately applied when estate guards ambush an intruder (Q1a = A).
pub const AMBUSH_KARMA_PENALTY: u32 = 250;

/// Intruder stealth classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum StealthTier {
    /// Fully visible, unstealthed intruder.
    None,
    /// Standard rogue/scout stealth.
    Basic,
    /// High-level master shadow stealth.
    Master,
}

/// The 4 hireable henchman tiers for player estates, guild halls, and castles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HenchmanTier {
    /// Hire: 500g, upkeep: 50g/day, HP: 180, ATK: 18, detects: StealthTier::None.
    MilitiaWatch,
    /// Hire: 2,500g, upkeep: 250g/day, HP: 420, ATK: 42, detects: StealthTier::None.
    VeteranMercenary,
    /// Hire: 12,000g, upkeep: 1,200g/day, HP: 650, ATK: 65, detects: StealthTier::Basic.
    ArcaneSentinel,
    /// Hire: 45,000g, upkeep: 4,500g/day, HP: 1,100, ATK: 105, detects: StealthTier::Master.
    ShadowBaneElite,
}

/// Combat and economic statistics for a `HenchmanTier`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HenchmanStats {
    pub hire_cost: u64,
    pub daily_upkeep: u64,
    pub max_hp: u32,
    pub attack: u32,
    pub detects_stealth: StealthTier,
    pub detection_rating: u32,
}

impl HenchmanTier {
    pub fn hire_cost(self) -> u64 {
        match self {
            Self::MilitiaWatch => 500,
            Self::VeteranMercenary => 2_500,
            Self::ArcaneSentinel => 12_000,
            Self::ShadowBaneElite => 45_000,
        }
    }

    pub fn daily_upkeep(self) -> u64 {
        match self {
            Self::MilitiaWatch => 50,
            Self::VeteranMercenary => 250,
            Self::ArcaneSentinel => 1_200,
            Self::ShadowBaneElite => 4_500,
        }
    }

    pub fn max_hp(self) -> u32 {
        match self {
            Self::MilitiaWatch => 180,
            Self::VeteranMercenary => 420,
            Self::ArcaneSentinel => 650,
            Self::ShadowBaneElite => 1_100,
        }
    }

    pub fn attack(self) -> u32 {
        match self {
            Self::MilitiaWatch => 18,
            Self::VeteranMercenary => 42,
            Self::ArcaneSentinel => 65,
            Self::ShadowBaneElite => 105,
        }
    }

    pub fn detects_stealth(self) -> StealthTier {
        match self {
            Self::MilitiaWatch => StealthTier::None,
            Self::VeteranMercenary => StealthTier::None,
            Self::ArcaneSentinel => StealthTier::Basic,
            Self::ShadowBaneElite => StealthTier::Master,
        }
    }

    /// Detection rating used when comparing against an intruder at the guard's maximum
    /// detectable stealth tier.
    pub fn detection_rating(self) -> u32 {
        match self {
            Self::MilitiaWatch => 25,
            Self::VeteranMercenary => 50,
            Self::ArcaneSentinel => 100,
            Self::ShadowBaneElite => 120,
        }
    }

    pub fn display_title(self) -> &'static str {
        match self {
            Self::MilitiaWatch => "Militia Watch",
            Self::VeteranMercenary => "Veteran Mercenary",
            Self::ArcaneSentinel => "Arcane Sentinel",
            Self::ShadowBaneElite => "Shadow-Bane Elite",
        }
    }

    pub fn stats(self) -> HenchmanStats {
        HenchmanStats {
            hire_cost: self.hire_cost(),
            daily_upkeep: self.daily_upkeep(),
            max_hp: self.max_hp(),
            attack: self.attack(),
            detects_stealth: self.detects_stealth(),
            detection_rating: self.detection_rating(),
        }
    }

    /// Evaluate whether this guard tier detects an intruder with `(stealth_tier, stealth_rating)`.
    pub fn can_detect(self, stealth_tier: StealthTier, stealth_rating: u32) -> bool {
        match stealth_tier {
            StealthTier::None => true,
            StealthTier::Basic => match self.detects_stealth() {
                StealthTier::None => false,
                StealthTier::Basic => stealth_rating <= self.detection_rating(),
                StealthTier::Master => true,
            },
            StealthTier::Master => match self.detects_stealth() {
                StealthTier::Master => stealth_rating <= self.detection_rating(),
                _ => false,
            },
        }
    }
}

/// Wire-safe view of a stationed guard. Never leaks tier or stats before combat/ownership.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicHenchmanView {
    pub guard_id: String,
    pub display_name: String,
    pub tier_revealed: bool,
    pub revealed_tier: Option<HenchmanTier>,
    pub revealed_stats: Option<HenchmanStats>,
}

/// Server-authoritative stationed estate henchman record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HiredHenchman {
    pub guard_id: String,
    pub tier: HenchmanTier,
    pub current_hp: u32,
    /// Intruders this specific guard has already engaged in combat (tier stays revealed to them).
    pub engaged_intruders: Vec<String>,
}

impl HiredHenchman {
    pub fn new(guard_id: impl Into<String>, tier: HenchmanTier) -> Self {
        Self {
            guard_id: guard_id.into(),
            tier,
            current_hp: tier.max_hp(),
            engaged_intruders: Vec::new(),
        }
    }

    pub fn has_engaged(&self, intruder_id: &str) -> bool {
        self.engaged_intruders.iter().any(|id| id == intruder_id)
    }

    pub fn mark_engaged(&mut self, intruder_id: impl Into<String>) {
        let id = intruder_id.into();
        if !self.has_engaged(&id) {
            self.engaged_intruders.push(id);
        }
    }

    pub fn clear_engaged(&mut self, intruder_id: &str) {
        self.engaged_intruders.retain(|id| id != intruder_id);
    }

    /// Project this guard into a wire-safe `PublicHenchmanView`.
    /// When `reveal_tier == false`, strictly masks name as `"Estate Guard"` and sets tier/stats to `None`.
    pub fn to_public_view(&self, reveal_tier: bool) -> PublicHenchmanView {
        if reveal_tier {
            PublicHenchmanView {
                guard_id: self.guard_id.clone(),
                display_name: self.tier.display_title().to_string(),
                tier_revealed: true,
                revealed_tier: Some(self.tier),
                revealed_stats: Some(self.tier.stats()),
            }
        } else {
            PublicHenchmanView {
                guard_id: self.guard_id.clone(),
                display_name: UNREVEALED_GUARD_DISPLAY_NAME.to_string(),
                tier_revealed: false,
                revealed_tier: None,
                revealed_stats: None,
            }
        }
    }
}

/// Result of an intruder attempting to infiltrate a guarded estate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum InfiltrationOutcome {
    /// One or more guards detected the intruder, revealing themselves and triggering instant criminal flag.
    Ambushed {
        revealed_guards: Vec<PublicHenchmanView>,
        criminal_flag_triggered: bool,
        karma_penalty: u32,
    },
    /// All stationed guards failed to detect the intruder; their tiers remain hidden.
    Undetected { active_guard_count: usize },
}
