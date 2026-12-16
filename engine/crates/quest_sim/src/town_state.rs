//! Living town state for **Fate of the Future (World of Veldris)**.
//!
//! Tracks visible, persistent improvements across towns (`Valenford`, `Durnwick`)
//! earned through GTA-style narrative missions—updating prosperity (`0..=100`),
//! merchant discounts (`0..=15%`), militia strength multipliers, and unlocked
//! world features (shortcuts, tavern tournaments, safer roads).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Starting baseline prosperity for an unimproved settlement (`0..=100`).
pub const BASELINE_TOWN_PROSPERITY: u8 = 20;
/// Maximum prosperity score for any living town.
pub const MAX_TOWN_PROSPERITY: u8 = 100;
/// Maximum local merchant discount percentage earned via town-helping missions.
pub const MAX_MERCHANT_DISCOUNT_PERCENT: u8 = 15;
/// Starting militia combat strength multiplier before local improvements.
pub const BASELINE_MILITIA_MULTIPLIER: f32 = 1.0;

/// Major settlements currently simulated by the Living Town Quest Engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TownId {
    Valenford,
    Durnwick,
}

impl TownId {
    /// All towns tracked by default in [`TownLivingState`].
    pub const fn all() -> [TownId; 2] {
        [TownId::Valenford, TownId::Durnwick]
    }

    /// Human-readable town name.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Valenford => "Valenford",
            Self::Durnwick => "Durnwick",
        }
    }

    /// Adjacent castle that governs and taxes this town.
    pub const fn adjacent_castle(self) -> &'static str {
        match self {
            Self::Valenford => "Highspire Citadel",
            Self::Durnwick => "Ironhollow Keep",
        }
    }
}

/// Tangible, visible town improvement unlocked by completing a living-world mission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TownImprovement {
    BridgeRepaired,
    OreRoadSecured,
    MilitiaTrained,
    ThiefRingDisbanded,
    TavernBardStageBuilt,
    LumberMillRestored,
    ApothecaryRestocked,
    WatchtowerLit,
}

impl TownImprovement {
    /// All 8 living-town improvements across Valenford and Durnwick.
    pub const fn all() -> [TownImprovement; 8] {
        [
            Self::BridgeRepaired,
            Self::OreRoadSecured,
            Self::MilitiaTrained,
            Self::ThiefRingDisbanded,
            Self::TavernBardStageBuilt,
            Self::LumberMillRestored,
            Self::ApothecaryRestocked,
            Self::WatchtowerLit,
        ]
    }

    /// Town where this improvement manifests visibly in the world.
    pub const fn town(self) -> TownId {
        match self {
            Self::BridgeRepaired
            | Self::MilitiaTrained
            | Self::ThiefRingDisbanded
            | Self::TavernBardStageBuilt => TownId::Valenford,
            Self::OreRoadSecured
            | Self::LumberMillRestored
            | Self::ApothecaryRestocked
            | Self::WatchtowerLit => TownId::Durnwick,
        }
    }

    /// Prosperity points contributed by this improvement (4 per town x 20 + 20 base = 100).
    pub const fn prosperity_bonus(self) -> u8 {
        20
    }

    /// Merchant discount percentage points contributed by this improvement (capped at 15%).
    pub const fn merchant_discount_bonus_pct(self) -> u8 {
        match self {
            Self::BridgeRepaired
            | Self::OreRoadSecured
            | Self::ThiefRingDisbanded
            | Self::LumberMillRestored
            | Self::TavernBardStageBuilt
            | Self::ApothecaryRestocked => 4,
            Self::MilitiaTrained | Self::WatchtowerLit => 3,
        }
    }

    /// Additive militia strength multiplier bonus contributed by this improvement.
    pub const fn militia_multiplier_bonus(self) -> f32 {
        match self {
            Self::MilitiaTrained => 0.35,
            Self::WatchtowerLit => 0.30,
            Self::OreRoadSecured => 0.20,
            Self::ThiefRingDisbanded => 0.20,
            Self::ApothecaryRestocked => 0.15,
            Self::BridgeRepaired => 0.10,
            Self::LumberMillRestored => 0.10,
            Self::TavernBardStageBuilt => 0.05,
        }
    }

    /// Visible world feature unlocked by completing this improvement.
    pub const fn unlocked_feature(self) -> WorldFeature {
        match self {
            Self::BridgeRepaired => WorldFeature::NorthernFordBridgeShortcut,
            Self::OreRoadSecured => WorldFeature::SaferRedridgeOreRoad,
            Self::MilitiaTrained => WorldFeature::ReinforcedRiverGatePatrols,
            Self::ThiefRingDisbanded => WorldFeature::EstateWatchVigilance,
            Self::TavernBardStageBuilt => WorldFeature::GildedStagTavernTournaments,
            Self::LumberMillRestored => WorldFeature::RestoredCragTimberSupply,
            Self::ApothecaryRestocked => WorldFeature::AlpineApothecaryElixirs,
            Self::WatchtowerLit => WorldFeature::IronhollowSignalBeacon,
        }
    }

    /// Narrative description of the visible change players see in town.
    pub const fn visible_world_change(self) -> &'static str {
        match self {
            Self::BridgeRepaired => {
                "Valenford's northern timber bridge spans the river again, reopening the Timberwatch cart shortcut."
            }
            Self::OreRoadSecured => {
                "Patrol lanterns and iron-shod pickets guard the Redridge switchback, keeping Blacksmith Torin's ore carts moving."
            }
            Self::MilitiaTrained => {
                "Drilled River-Gate militia hold tight shield walls along Valenford's stone approaches."
            }
            Self::ThiefRingDisbanded => {
                "With the Velvet-Pin burglar ring broken, Valenford's cottages and Guild Hall safes enjoy calmer nights."
            }
            Self::TavernBardStageBuilt => {
                "A carved oak bard stage and tourney tables pack The Gilded Stag Tavern with minstrels and card players."
            }
            Self::LumberMillRestored => {
                "Durnwick's waterfall-driven crag sawmill turns steadily again, stacking fresh pit-props and bridge beams."
            }
            Self::ApothecaryRestocked => {
                "Apothecary Ylva's alpine shelves brim with highland frost-moss salves for wounded scouts and travelers."
            }
            Self::WatchtowerLit => {
                "The Ironhollow Crag signal brazier burns through the mountain mist, warning Durnwick of night raiders."
            }
        }
    }
}

/// Broad classification for unlocked world features.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum WorldFeatureCategory {
    Shortcut,
    SaferRoad,
    TavernTournament,
    TownDefense,
    MerchantSupply,
}

/// Concrete gameplay and world-state features unlocked by helping towns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum WorldFeature {
    NorthernFordBridgeShortcut,
    SaferRedridgeOreRoad,
    ReinforcedRiverGatePatrols,
    EstateWatchVigilance,
    GildedStagTavernTournaments,
    RestoredCragTimberSupply,
    AlpineApothecaryElixirs,
    IronhollowSignalBeacon,
}

impl WorldFeature {
    /// Category of gameplay change provided by this unlocked world feature.
    pub const fn category(self) -> WorldFeatureCategory {
        match self {
            Self::NorthernFordBridgeShortcut => WorldFeatureCategory::Shortcut,
            Self::SaferRedridgeOreRoad | Self::IronhollowSignalBeacon => {
                WorldFeatureCategory::SaferRoad
            }
            Self::GildedStagTavernTournaments => WorldFeatureCategory::TavernTournament,
            Self::ReinforcedRiverGatePatrols | Self::EstateWatchVigilance => {
                WorldFeatureCategory::TownDefense
            }
            Self::RestoredCragTimberSupply | Self::AlpineApothecaryElixirs => {
                WorldFeatureCategory::MerchantSupply
            }
        }
    }

    /// Short human-readable summary of what this feature unlocks in the world.
    pub const fn description(self) -> &'static str {
        match self {
            Self::NorthernFordBridgeShortcut => {
                "Direct river-bridge shortcut between Valenford and the Northern Fords."
            }
            Self::SaferRedridgeOreRoad => {
                "Reduced bandit ambush frequency along Durnwick's Redridge ore switchback."
            }
            Self::ReinforcedRiverGatePatrols => {
                "Stronger Valenford militia patrols and faster chaotic-PK response at town gates."
            }
            Self::EstateWatchVigilance => {
                "Sharper neighborhood watch across Valenford's housing quarter and merchant stalls."
            }
            Self::GildedStagTavernTournaments => {
                "Unlocks live bard performances and tavern tournament tables at The Gilded Stag."
            }
            Self::RestoredCragTimberSupply => {
                "Steady supply of highland timber beams and mine pit-props in Durnwick."
            }
            Self::AlpineApothecaryElixirs => {
                "Expanded frost-moss healing salves and antidote stock at Durnwick's apothecary."
            }
            Self::IronhollowSignalBeacon => {
                "Nighttime raid warnings across the Ironhollow Pass, making mountain approaches safer."
            }
        }
    }
}

/// Per-town snapshot of active improvements, prosperity, economic perks, and world changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TownSnapshot {
    pub town: TownId,
    pub active_improvements: BTreeSet<TownImprovement>,
    pub prosperity: u8,
    pub merchant_discount_percent: u8,
    pub militia_strength_multiplier: f32,
    pub unlocked_features: BTreeSet<WorldFeature>,
    pub visible_world_changes: Vec<String>,
}

impl TownSnapshot {
    /// Creates a baseline town snapshot before player-driven improvements.
    pub fn new(town: TownId) -> Self {
        Self {
            town,
            active_improvements: BTreeSet::new(),
            prosperity: BASELINE_TOWN_PROSPERITY,
            merchant_discount_percent: 0,
            militia_strength_multiplier: BASELINE_MILITIA_MULTIPLIER,
            unlocked_features: BTreeSet::new(),
            visible_world_changes: Vec::new(),
        }
    }

    /// Recomputes all derived town metrics deterministically from `active_improvements`.
    fn recompute_derived(&mut self) {
        let mut prosperity_sum: u16 = u16::from(BASELINE_TOWN_PROSPERITY);
        let mut discount_sum: u16 = 0;
        let mut militia_mult: f32 = BASELINE_MILITIA_MULTIPLIER;
        let mut features = BTreeSet::new();
        let mut changes = Vec::with_capacity(self.active_improvements.len());

        for improvement in &self.active_improvements {
            prosperity_sum += u16::from(improvement.prosperity_bonus());
            discount_sum += u16::from(improvement.merchant_discount_bonus_pct());
            militia_mult += improvement.militia_multiplier_bonus();
            features.insert(improvement.unlocked_feature());
            changes.push(improvement.visible_world_change().to_string());
        }

        self.prosperity = prosperity_sum.min(u16::from(MAX_TOWN_PROSPERITY)) as u8;
        self.merchant_discount_percent =
            discount_sum.min(u16::from(MAX_MERCHANT_DISCOUNT_PERCENT)) as u8;
        // Round to two decimal places to avoid floating-point drift across serializations.
        self.militia_strength_multiplier = (militia_mult * 100.0).round() / 100.0;
        self.unlocked_features = features;
        self.visible_world_changes = changes;
    }

    /// Calculates the gold price a patron pays after this town's earned merchant discount.
    pub fn discounted_price(&self, base_gold: u32) -> u32 {
        let discount_pct = u64::from(self.merchant_discount_percent.min(MAX_MERCHANT_DISCOUNT_PERCENT));
        let kept_pct = 100u64 - discount_pct;
        ((u64::from(base_gold) * kept_pct) / 100) as u32
    }

    /// Returns `true` if a specific [`TownImprovement`] is currently active in this town.
    pub fn has_improvement(&self, improvement: TownImprovement) -> bool {
        self.active_improvements.contains(&improvement)
    }

    /// Returns `true` if a specific [`WorldFeature`] is unlocked in this town.
    pub fn has_feature(&self, feature: WorldFeature) -> bool {
        self.unlocked_features.contains(&feature)
    }

    /// Returns `true` if at least one unlocked feature belongs to `category`.
    pub fn has_feature_category(&self, category: WorldFeatureCategory) -> bool {
        self.unlocked_features
            .iter()
            .any(|feature| feature.category() == category)
    }
}

/// Summary returned when applying a [`TownImprovement`] to [`TownLivingState`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TownImprovementOutcome {
    pub town: TownId,
    pub improvement: TownImprovement,
    pub newly_applied: bool,
    pub prosperity_before: u8,
    pub prosperity_after: u8,
    pub merchant_discount_percent: u8,
    pub militia_strength_multiplier: f32,
    pub unlocked_feature: WorldFeature,
}

/// Errors produced when mutating living town state.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TownStateError {
    #[error("improvement {improvement:?} belongs to {expected:?}, not {provided:?}")]
    ImprovementTownMismatch {
        improvement: TownImprovement,
        expected: TownId,
        provided: TownId,
    },
}

/// Authoritative per-town living world state across Valenford and Durnwick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TownLivingState {
    towns: BTreeMap<TownId, TownSnapshot>,
}

impl Default for TownLivingState {
    fn default() -> Self {
        Self::new()
    }
}

impl TownLivingState {
    /// Initializes Valenford and Durnwick at baseline prosperity, zero discount, and 1.0x militia.
    pub fn new() -> Self {
        let mut towns = BTreeMap::new();
        for town in TownId::all() {
            towns.insert(town, TownSnapshot::new(town));
        }
        Self { towns }
    }

    /// Returns the immutable [`TownSnapshot`] for `town`.
    pub fn town(&self, town: TownId) -> &TownSnapshot {
        self.towns
            .get(&town)
            .expect("all TownId variants are initialized in TownLivingState")
    }

    /// Applies a visible [`TownImprovement`] to `town`, updating prosperity, merchant discount,
    /// militia multiplier, and unlocked world features. Applying an already-active improvement is
    /// idempotent (`newly_applied: false`) and never double-counts bonuses.
    pub fn apply_improvement(
        &mut self,
        town: TownId,
        improvement: TownImprovement,
    ) -> Result<TownImprovementOutcome, TownStateError> {
        let expected = improvement.town();
        if expected != town {
            return Err(TownStateError::ImprovementTownMismatch {
                improvement,
                expected,
                provided: town,
            });
        }

        let snapshot = self
            .towns
            .entry(town)
            .or_insert_with(|| TownSnapshot::new(town));
        let prosperity_before = snapshot.prosperity;
        let newly_applied = snapshot.active_improvements.insert(improvement);
        snapshot.recompute_derived();

        Ok(TownImprovementOutcome {
            town,
            improvement,
            newly_applied,
            prosperity_before,
            prosperity_after: snapshot.prosperity,
            merchant_discount_percent: snapshot.merchant_discount_percent,
            militia_strength_multiplier: snapshot.militia_strength_multiplier,
            unlocked_feature: improvement.unlocked_feature(),
        })
    }

    /// Returns every unlocked [`WorldFeature`] across all simulated towns.
    pub fn all_unlocked_features(&self) -> BTreeSet<WorldFeature> {
        self.towns
            .values()
            .flat_map(|snap| snap.unlocked_features.iter().copied())
            .collect()
    }

    /// Returns `true` if `town` has unlocked a travel shortcut (e.g. Valenford's repaired bridge).
    pub fn has_shortcut_unlocked(&self, town: TownId) -> bool {
        self.town(town)
            .has_feature_category(WorldFeatureCategory::Shortcut)
    }

    /// Returns `true` if `town` has unlocked live tavern tournaments.
    pub fn has_tavern_tournaments_unlocked(&self, town: TownId) -> bool {
        self.town(town)
            .has_feature_category(WorldFeatureCategory::TavernTournament)
    }

    /// Returns `true` if `town` has secured safer roads or pass warning beacons.
    pub fn has_safer_roads(&self, town: TownId) -> bool {
        self.town(town)
            .has_feature_category(WorldFeatureCategory::SaferRoad)
    }

    /// Average prosperity (`0..=100`) across all tracked towns.
    pub fn average_prosperity(&self) -> u8 {
        if self.towns.is_empty() {
            return 0;
        }
        let sum: u32 = self.towns.values().map(|t| u32::from(t.prosperity)).sum();
        (sum / self.towns.len() as u32) as u8
    }
}
