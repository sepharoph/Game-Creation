//! Organic Lv. 15–25 Role Narrowing (`Dps`, `Heals`, `Tank`) from `BasicFighter` / `BasicMage`.
//!
//! Reads the player's actual quest resolution history (`VanguardShield` -> `Tank`,
//! `FlankAndStrike` -> `Dps`, `MendAndProtect` -> `Heals`) to recommend a role organically,
//! while allowing the player to confirm that recommendation or consciously choose their
//! preferred role once between Level 15 and Level 25—gating subsequent class transfer cleanly.

use crate::quests::{PlaystyleAffinity, QuestResolutionStyle};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use world_schema::BaseArchetype;

/// Minimum character level required to narrow into a combat role.
pub const ROLE_BRANCH_MIN_LEVEL: u32 = 15;
/// Maximum character level for completing the Lv. 15–25 role narrowing window.
pub const ROLE_BRANCH_MAX_LEVEL: u32 = 25;

/// Level 1 starting path (`BasicFighter` or `BasicMage`) before Lv. 15–25 role narrowing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StarterPath {
    BasicFighter,
    BasicMage,
}

impl From<BaseArchetype> for StarterPath {
    fn from(archetype: BaseArchetype) -> Self {
        match archetype {
            BaseArchetype::Fighter => Self::BasicFighter,
            BaseArchetype::Mage => Self::BasicMage,
        }
    }
}

impl StarterPath {
    /// Converts back to the shared `world_schema::BaseArchetype`.
    pub const fn into_base_archetype(self) -> BaseArchetype {
        match self {
            Self::BasicFighter => BaseArchetype::Fighter,
            Self::BasicMage => BaseArchetype::Mage,
        }
    }

    /// Display name for journals and class-transfer dialogs.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::BasicFighter => "Basic Fighter",
            Self::BasicMage => "Basic Mage",
        }
    }

    /// Default fallback role if a character reaches Lv. 15 with zero logged quest stage choices.
    pub const fn default_fallback_role(self) -> PlaystyleRole {
        match self {
            Self::BasicFighter => PlaystyleRole::Dps,
            Self::BasicMage => PlaystyleRole::Dps,
        }
    }
}

/// Narrowed Lv. 15–25 combat role gating race-specific class transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PlaystyleRole {
    Dps,
    Heals,
    Tank,
}

impl PlaystyleRole {
    /// Maps a living-town quest resolution style directly to its organic role affinity.
    pub const fn from_resolution_style(style: QuestResolutionStyle) -> Self {
        match style {
            QuestResolutionStyle::VanguardShield => Self::Tank,
            QuestResolutionStyle::FlankAndStrike => Self::Dps,
            QuestResolutionStyle::MendAndProtect => Self::Heals,
        }
    }

    /// Human-readable role label.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Dps => "DPS",
            Self::Heals => "Heals",
            Self::Tank => "Tank",
        }
    }

    /// Narrative branch title combining the Lv. 1 starter path and narrowed role.
    pub const fn branch_title(self, starter_path: StarterPath) -> &'static str {
        match (starter_path, self) {
            (StarterPath::BasicFighter, Self::Tank) => "Vanguard Shieldbearer",
            (StarterPath::BasicFighter, Self::Dps) => "Skirmisher Blade",
            (StarterPath::BasicFighter, Self::Heals) => "Oath-Mender Warden",
            (StarterPath::BasicMage, Self::Dps) => "Arcane Evoker",
            (StarterPath::BasicMage, Self::Heals) => "Sanctum Mender",
            (StarterPath::BasicMage, Self::Tank) => "Aegis Battlemage",
        }
    }
}

/// Organic recommendation calculated from a player's living-town quest resolution history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoleRecommendation {
    pub recommended_role: PlaystyleRole,
    pub based_on_quest_history: bool,
    pub affinity_breakdown: PlaystyleAffinity,
    pub tank_share: f32,
    pub dps_share: f32,
    pub heals_share: f32,
    pub rationale: String,
}

/// Locked-in Lv. 15–25 role narrowing decision gating class transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleBranchDecision {
    pub starter_path: StarterPath,
    pub chosen_role: PlaystyleRole,
    pub recommended_role: PlaystyleRole,
    pub matched_recommendation: bool,
    pub decided_at_level: u32,
    pub branch_title: String,
}

/// Errors enforcing the Lv. 15–25 organic role branching and class-transfer gate.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum BranchingError {
    #[error("role narrowing requires at least level {min_level} (current level: {level})")]
    LevelTooLow { level: u32, min_level: u32 },
    #[error("Lv. 15-25 role narrowing window closed past level {max_level} (current level: {level})")]
    WindowClosed { level: u32, max_level: u32 },
    #[error("role already narrowed to {existing_role:?} at level {decided_at_level}; branching is once per character")]
    AlreadyBranched {
        existing_role: PlaystyleRole,
        decided_at_level: u32,
    },
    #[error("class transfer locked until Lv. 15-25 role narrowing is completed")]
    RoleNarrowingRequired,
    #[error("class transfer for {requested_role:?} blocked: character narrowed into {narrowed_role:?}")]
    ClassTransferRoleMismatch {
        narrowed_role: PlaystyleRole,
        requested_role: PlaystyleRole,
    },
}

/// Per-character Lv. 15–25 role narrowing state machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoleBranchingState {
    pub starter_path: StarterPath,
    pub decision: Option<RoleBranchDecision>,
}

impl RoleBranchingState {
    /// Creates a new Lv. 1 character branching state for `BasicFighter` or `BasicMage`.
    pub const fn new(starter_path: StarterPath) -> Self {
        Self {
            starter_path,
            decision: None,
        }
    }

    /// Creates a new branching state directly from a `world_schema::BaseArchetype`.
    pub fn from_base_archetype(archetype: BaseArchetype) -> Self {
        Self::new(StarterPath::from(archetype))
    }

    /// Returns `true` when `level` is within the Lv. 15–25 role narrowing window.
    pub const fn is_within_branch_window(level: u32) -> bool {
        level >= ROLE_BRANCH_MIN_LEVEL && level <= ROLE_BRANCH_MAX_LEVEL
    }

    /// Computes an organic [`RoleRecommendation`] from the player's actual quest resolution history.
    pub fn recommend_role(&self, affinity: &PlaystyleAffinity) -> RoleRecommendation {
        let tank_share = affinity.share_for(QuestResolutionStyle::VanguardShield);
        let dps_share = affinity.share_for(QuestResolutionStyle::FlankAndStrike);
        let heals_share = affinity.share_for(QuestResolutionStyle::MendAndProtect);

        match affinity.dominant_style() {
            Some(dominant_style) => {
                let recommended_role = PlaystyleRole::from_resolution_style(dominant_style);
                let rationale = format!(
                    "Across {} living-town mission stages, you favored {} ({}x VanguardShield, {}x FlankAndStrike, {}x MendAndProtect), aligning naturally with {} ({}).",
                    affinity.total_decisions(),
                    dominant_style.label(),
                    affinity.vanguard_shield_count,
                    affinity.flank_and_strike_count,
                    affinity.mend_and_protect_count,
                    recommended_role.display_name(),
                    recommended_role.branch_title(self.starter_path),
                );
                RoleRecommendation {
                    recommended_role,
                    based_on_quest_history: true,
                    affinity_breakdown: *affinity,
                    tank_share,
                    dps_share,
                    heals_share,
                    rationale,
                }
            }
            None => {
                let recommended_role = self.starter_path.default_fallback_role();
                let rationale = format!(
                    "No living-town mission stages logged yet; defaulting {} suggestion to {} ({}), though you may freely choose Tank, DPS, or Heals.",
                    self.starter_path.display_name(),
                    recommended_role.display_name(),
                    recommended_role.branch_title(self.starter_path),
                );
                RoleRecommendation {
                    recommended_role,
                    based_on_quest_history: false,
                    affinity_breakdown: *affinity,
                    tank_share,
                    dps_share,
                    heals_share,
                    rationale,
                }
            }
        }
    }

    /// Validates whether the player can currently commit their one-time Lv. 15–25 role choice.
    pub fn can_choose_role(&self, player_level: u32) -> Result<(), BranchingError> {
        if let Some(existing) = &self.decision {
            return Err(BranchingError::AlreadyBranched {
                existing_role: existing.chosen_role,
                decided_at_level: existing.decided_at_level,
            });
        }
        if player_level < ROLE_BRANCH_MIN_LEVEL {
            return Err(BranchingError::LevelTooLow {
                level: player_level,
                min_level: ROLE_BRANCH_MIN_LEVEL,
            });
        }
        if player_level > ROLE_BRANCH_MAX_LEVEL {
            return Err(BranchingError::WindowClosed {
                level: player_level,
                max_level: ROLE_BRANCH_MAX_LEVEL,
            });
        }
        Ok(())
    }

    /// Confirms the organically recommended role derived from the player's quest history.
    pub fn confirm_recommended_role(
        &mut self,
        player_level: u32,
        affinity: &PlaystyleAffinity,
    ) -> Result<RoleBranchDecision, BranchingError> {
        let recommendation = self.recommend_role(affinity);
        self.choose_role(player_level, recommendation.recommended_role, affinity)
    }

    /// Commits the player's chosen [`PlaystyleRole`] once between Level 15 and Level 25,
    /// allowing either confirmation of the organic recommendation or a conscious override.
    pub fn choose_role(
        &mut self,
        player_level: u32,
        chosen_role: PlaystyleRole,
        affinity: &PlaystyleAffinity,
    ) -> Result<RoleBranchDecision, BranchingError> {
        self.can_choose_role(player_level)?;
        let recommendation = self.recommend_role(affinity);
        let decision = RoleBranchDecision {
            starter_path: self.starter_path,
            chosen_role,
            recommended_role: recommendation.recommended_role,
            matched_recommendation: chosen_role == recommendation.recommended_role,
            decided_at_level: player_level,
            branch_title: chosen_role.branch_title(self.starter_path).to_string(),
        };
        self.decision = Some(decision.clone());
        Ok(decision)
    }

    /// Returns `true` once the character has completed Lv. 15–25 role narrowing.
    pub const fn is_class_transfer_unlocked(&self) -> bool {
        self.decision.is_some()
    }

    /// Gates subsequent class transfer: requires a completed role narrowing matching `target_role`.
    pub fn require_class_transfer_gate(
        &self,
        target_role: PlaystyleRole,
    ) -> Result<&RoleBranchDecision, BranchingError> {
        let Some(decision) = &self.decision else {
            return Err(BranchingError::RoleNarrowingRequired);
        };
        if decision.chosen_role != target_role {
            return Err(BranchingError::ClassTransferRoleMismatch {
                narrowed_role: decision.chosen_role,
                requested_role: target_role,
            });
        }
        Ok(decision)
    }
}
