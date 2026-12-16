//! GTA-style Living Town Quests for **Fate of the Future (World of Veldris)**.
//!
//! Zero generic "kill 10 rats" fetch-chore quests: every mission is a multi-stage
//! living-world encounter rooted in Valenford and Durnwick that visibly improves the
//! town while organically tracking how the player chooses to solve crises
//! (`VanguardShield` -> Tank, `FlankAndStrike` -> DPS, `MendAndProtect` -> Heals).

use crate::town_state::{TownId, TownImprovement, TownImprovementOutcome, TownLivingState, TownStateError};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Organic tactical resolution style chosen by the player at each quest stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum QuestResolutionStyle {
    /// Hold the line, draw aggro, shield civilians or carts -> Tank affinity.
    VanguardShield,
    /// Ambush raiders, strike flanks, dismantle threats swiftly -> DPS affinity.
    FlankAndStrike,
    /// Stabilize the wounded, ward allies, sustain townsfolk -> Heals affinity.
    MendAndProtect,
}

impl QuestResolutionStyle {
    /// Human-readable label for UI prompts and quest journals.
    pub const fn label(self) -> &'static str {
        match self {
            Self::VanguardShield => "Vanguard & Shield (Tank Affinity)",
            Self::FlankAndStrike => "Flank & Strike (DPS Affinity)",
            Self::MendAndProtect => "Mend & Protect (Heals Affinity)",
        }
    }
}

/// Non-chore narrative encounter archetype for each quest stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EncounterKind {
    CaravanDefense,
    CivicReconstruction,
    MilitiaDrill,
    UndercoverInvestigation,
    FieldTriage,
    TavernCommission,
    BeaconEscort,
    SawmillRestoration,
}

/// Three distinct tactical resolutions available on every living-world stage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageTactics {
    pub vanguard_shield: String,
    pub flank_and_strike: String,
    pub mend_and_protect: String,
}

impl StageTactics {
    /// Returns the tactical narrative text matching the chosen [`QuestResolutionStyle`].
    pub fn description_for(&self, style: QuestResolutionStyle) -> &str {
        match style {
            QuestResolutionStyle::VanguardShield => &self.vanguard_shield,
            QuestResolutionStyle::FlankAndStrike => &self.flank_and_strike,
            QuestResolutionStyle::MendAndProtect => &self.mend_and_protect,
        }
    }
}

/// A single playable step inside a multi-stage living town quest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestStage {
    pub stage_index: usize,
    pub title: String,
    pub location: String,
    pub npc_involved: String,
    pub encounter_kind: EncounterKind,
    pub encounter_brief: String,
    pub tactics: StageTactics,
}

/// A handcrafted, multi-stage GTA-style Living Town Quest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LivingTownQuest {
    pub id: String,
    pub title: String,
    pub town_id: TownId,
    pub narrative_hook: String,
    pub min_level: u32,
    pub stages: Vec<QuestStage>,
    pub town_improvement: TownImprovement,
    pub gold_reward: u32,
    pub xp_reward: u32,
}

impl LivingTownQuest {
    /// Number of sequential living-world stages in this mission.
    pub fn stage_count(&self) -> usize {
        self.stages.len()
    }
}

/// Tracks organic playstyle choices made across all resolved quest stages.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaystyleAffinity {
    pub vanguard_shield_count: u32,
    pub flank_and_strike_count: u32,
    pub mend_and_protect_count: u32,
}

impl PlaystyleAffinity {
    /// Records one resolved stage choice.
    pub fn record(&mut self, style: QuestResolutionStyle) {
        match style {
            QuestResolutionStyle::VanguardShield => self.vanguard_shield_count += 1,
            QuestResolutionStyle::FlankAndStrike => self.flank_and_strike_count += 1,
            QuestResolutionStyle::MendAndProtect => self.mend_and_protect_count += 1,
        }
    }

    /// Total number of quest stages resolved across all styles.
    pub const fn total_decisions(&self) -> u32 {
        self.vanguard_shield_count + self.flank_and_strike_count + self.mend_and_protect_count
    }

    /// Count recorded for a specific [`QuestResolutionStyle`].
    pub const fn count_for(&self, style: QuestResolutionStyle) -> u32 {
        match style {
            QuestResolutionStyle::VanguardShield => self.vanguard_shield_count,
            QuestResolutionStyle::FlankAndStrike => self.flank_and_strike_count,
            QuestResolutionStyle::MendAndProtect => self.mend_and_protect_count,
        }
    }

    /// Fractional share (`0.0..=1.0`) for a specific style.
    pub fn share_for(&self, style: QuestResolutionStyle) -> f32 {
        let total = self.total_decisions();
        if total == 0 {
            return 0.0;
        }
        self.count_for(style) as f32 / total as f32
    }

    /// Returns the strictly leading [`QuestResolutionStyle`], or `None` if no decisions exist.
    /// If tied for highest, breaks ties deterministically: `VanguardShield` > `FlankAndStrike` > `MendAndProtect`.
    pub fn dominant_style(&self) -> Option<QuestResolutionStyle> {
        if self.total_decisions() == 0 {
            return None;
        }
        let candidates = [
            (QuestResolutionStyle::VanguardShield, self.vanguard_shield_count),
            (QuestResolutionStyle::FlankAndStrike, self.flank_and_strike_count),
            (QuestResolutionStyle::MendAndProtect, self.mend_and_protect_count),
        ];
        candidates
            .into_iter()
            .reduce(|best, next| if next.1 > best.1 { next } else { best })
            .map(|(style, _)| style)
    }
}

/// Active quest progress stored in [`QuestLog`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveQuestProgress {
    pub quest_id: String,
    pub current_stage: usize,
    pub stage_choices: Vec<QuestResolutionStyle>,
}

/// Completed quest audit record stored in [`QuestLog`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletedQuestRecord {
    pub quest_id: String,
    pub town_id: TownId,
    pub improvement_granted: TownImprovement,
    pub stage_choices: Vec<QuestResolutionStyle>,
    pub gold_awarded: u32,
    pub xp_awarded: u32,
}

/// Result returned when advancing a stage in [`QuestLog`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageAdvanceOutcome {
    pub quest_id: String,
    pub completed_stage_index: usize,
    pub style_used: QuestResolutionStyle,
    pub quest_completed: bool,
    pub gold_awarded: u32,
    pub xp_awarded: u32,
    pub town_outcome: Option<TownImprovementOutcome>,
}

/// Errors produced by [`QuestLog`] or quest catalog validation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum QuestError {
    #[error("quest '{quest_id}' requires level {required}, but player is level {actual}")]
    LevelTooLow {
        quest_id: String,
        required: u32,
        actual: u32,
    },
    #[error("quest '{0}' is already active")]
    AlreadyActive(String),
    #[error("quest '{0}' has already been completed")]
    AlreadyCompleted(String),
    #[error("quest '{0}' is not currently active")]
    NotActive(String),
    #[error("quest '{0}' has no playable stages")]
    EmptyQuestStages(String),
    #[error("quest catalog validation failed: {0}")]
    CatalogValidation(String),
    #[error(transparent)]
    TownState(#[from] TownStateError),
}

/// Per-player journal tracking active & completed living-town missions and organic playstyle affinity.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestLog {
    pub active_quests: BTreeMap<String, ActiveQuestProgress>,
    pub completed_quests: BTreeMap<String, CompletedQuestRecord>,
    pub affinity: PlaystyleAffinity,
    pub total_gold_earned: u32,
    pub total_xp_earned: u32,
}

impl QuestLog {
    /// Creates an empty quest log for a fresh adventurer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Accepts a living-town quest if the player meets `min_level` and has not started or finished it.
    pub fn accept_quest(
        &mut self,
        quest: &LivingTownQuest,
        player_level: u32,
    ) -> Result<(), QuestError> {
        if quest.stages.is_empty() {
            return Err(QuestError::EmptyQuestStages(quest.id.clone()));
        }
        if player_level < quest.min_level {
            return Err(QuestError::LevelTooLow {
                quest_id: quest.id.clone(),
                required: quest.min_level,
                actual: player_level,
            });
        }
        if self.completed_quests.contains_key(&quest.id) {
            return Err(QuestError::AlreadyCompleted(quest.id.clone()));
        }
        if self.active_quests.contains_key(&quest.id) {
            return Err(QuestError::AlreadyActive(quest.id.clone()));
        }

        self.active_quests.insert(
            quest.id.clone(),
            ActiveQuestProgress {
                quest_id: quest.id.clone(),
                current_stage: 0,
                stage_choices: Vec::with_capacity(quest.stages.len()),
            },
        );
        Ok(())
    }

    /// Resolves the current active stage of `quest` using `style`, recording organic playstyle
    /// affinity and applying `quest.town_improvement` to `town_state` once the final stage finishes.
    pub fn advance_stage(
        &mut self,
        quest: &LivingTownQuest,
        style: QuestResolutionStyle,
        town_state: &mut TownLivingState,
    ) -> Result<StageAdvanceOutcome, QuestError> {
        let Some(progress) = self.active_quests.get_mut(&quest.id) else {
            return Err(QuestError::NotActive(quest.id.clone()));
        };

        let completed_stage_index = progress.current_stage;
        progress.stage_choices.push(style);
        progress.current_stage += 1;
        self.affinity.record(style);

        let finished = progress.current_stage >= quest.stages.len();
        if !finished {
            return Ok(StageAdvanceOutcome {
                quest_id: quest.id.clone(),
                completed_stage_index,
                style_used: style,
                quest_completed: false,
                gold_awarded: 0,
                xp_awarded: 0,
                town_outcome: None,
            });
        }

        let town_outcome = town_state.apply_improvement(quest.town_id, quest.town_improvement)?;
        let finished_progress = self
            .active_quests
            .remove(&quest.id)
            .expect("quest was verified active");

        self.total_gold_earned += quest.gold_reward;
        self.total_xp_earned += quest.xp_reward;

        self.completed_quests.insert(
            quest.id.clone(),
            CompletedQuestRecord {
                quest_id: quest.id.clone(),
                town_id: quest.town_id,
                improvement_granted: quest.town_improvement,
                stage_choices: finished_progress.stage_choices,
                gold_awarded: quest.gold_reward,
                xp_awarded: quest.xp_reward,
            },
        );

        Ok(StageAdvanceOutcome {
            quest_id: quest.id.clone(),
            completed_stage_index,
            style_used: style,
            quest_completed: true,
            gold_awarded: quest.gold_reward,
            xp_awarded: quest.xp_reward,
            town_outcome: Some(town_outcome),
        })
    }

    /// Returns `true` if `quest_id` is currently in progress.
    pub fn is_active(&self, quest_id: &str) -> bool {
        self.active_quests.contains_key(quest_id)
    }

    /// Returns `true` if `quest_id` has been completed.
    pub fn is_completed(&self, quest_id: &str) -> bool {
        self.completed_quests.contains_key(quest_id)
    }

    /// Number of completed living-town quests.
    pub fn completed_count(&self) -> usize {
        self.completed_quests.len()
    }
}

/// Validates that a living-town quest catalog contains zero chore filler and covers distinct improvements.
pub fn validate_living_quest_catalog(quests: &[LivingTownQuest]) -> Result<(), QuestError> {
    const FORBIDDEN_CHORE_PATTERNS: [&str; 4] = ["kill 10", "kill 20", "collect 10", "fetch 10"];

    let mut seen_ids = BTreeSet::new();
    let mut seen_improvements = BTreeSet::new();

    for quest in quests {
        if !seen_ids.insert(quest.id.as_str()) {
            return Err(QuestError::CatalogValidation(format!(
                "duplicate quest id '{}'",
                quest.id
            )));
        }
        if quest.stages.len() < 3 {
            return Err(QuestError::CatalogValidation(format!(
                "quest '{}' must have at least 3 multi-step living-world stages",
                quest.id
            )));
        }
        if quest.town_improvement.town() != quest.town_id {
            return Err(QuestError::CatalogValidation(format!(
                "quest '{}' improvement {:?} does not belong to {:?}",
                quest.id, quest.town_improvement, quest.town_id
            )));
        }
        if !seen_improvements.insert(quest.town_improvement) {
            return Err(QuestError::CatalogValidation(format!(
                "duplicate town improvement {:?}",
                quest.town_improvement
            )));
        }

        let hook_lower = quest.narrative_hook.to_ascii_lowercase();
        let title_lower = quest.title.to_ascii_lowercase();
        for pattern in FORBIDDEN_CHORE_PATTERNS {
            if hook_lower.contains(pattern) || title_lower.contains(pattern) {
                return Err(QuestError::CatalogValidation(format!(
                    "quest '{}' contains chore filler pattern '{}'",
                    quest.id, pattern
                )));
            }
        }
        for (idx, stage) in quest.stages.iter().enumerate() {
            if stage.stage_index != idx {
                return Err(QuestError::CatalogValidation(format!(
                    "quest '{}' stage index mismatch at position {idx}",
                    quest.id
                )));
            }
            let brief_lower = stage.encounter_brief.to_ascii_lowercase();
            for pattern in FORBIDDEN_CHORE_PATTERNS {
                if brief_lower.contains(pattern) {
                    return Err(QuestError::CatalogValidation(format!(
                        "quest '{}' stage {idx} contains chore filler pattern '{}'",
                        quest.id, pattern
                    )));
                }
            }
        }
    }

    Ok(())
}

/// Returns the 8 handcrafted, zero-chore Living Town Quests across **Valenford** and **Durnwick**.
pub fn veldris_living_town_quests() -> Vec<LivingTownQuest> {
    vec![
        // 1. Valenford — BridgeRepaired
        LivingTownQuest {
            id: "vf_burned_bridge".into(),
            title: "Beams Over the Valen".into(),
            town_id: TownId::Valenford,
            narrative_hook: "Raiders torched Valenford's northern timber bridge before dawn, cutting off Timberwatch lumberjacks and forcing caravans onto a treacherous detour.".into(),
            min_level: 5,
            town_improvement: TownImprovement::BridgeRepaired,
            gold_reward: 650,
            xp_reward: 1_200,
            stages: vec![
                QuestStage {
                    stage_index: 0,
                    title: "Hold the Charred Abutment".into(),
                    location: "Valenford North Pier".into(),
                    npc_involved: "Bridgewright Halek".into(),
                    encounter_kind: EncounterKind::CivicReconstruction,
                    encounter_brief: "River-skiff arsonists return to finish off the stone piers while Halek measures the load-bearing arches.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Lock shields in front of Halek and shove boarding arsonists back into the current.".into(),
                        flank_and_strike: "Leap onto the burning skiff and cut down the torch-throwers before they land.".into(),
                        mend_and_protect: "Douse ember burns on Halek's apprentices and ward the timber pilings.".into(),
                    },
                },
                QuestStage {
                    stage_index: 1,
                    title: "Timberwatch Beam Convoy".into(),
                    location: "Valenford Northern Fords".into(),
                    npc_involved: "Lumberjack Foreman Orren".into(),
                    encounter_kind: EncounterKind::CaravanDefense,
                    encounter_brief: "Escort Foreman Orren's highland fir beams—hauled by lumberjacks in vulnerable Timber-Garb—across the river ford.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Anchor the front axle against ambushers charging out of the reeds.".into(),
                        flank_and_strike: "Circle behind the riverbank archers and break their firing line.".into(),
                        mend_and_protect: "Keep Orren's unarmored lumberjacks upright through arrow volleys.".into(),
                    },
                },
                QuestStage {
                    stage_index: 2,
                    title: "Raising the King-Truss".into(),
                    location: "Valenford Timber Span".into(),
                    npc_involved: "Bridgewright Halek".into(),
                    encounter_kind: EncounterKind::CivicReconstruction,
                    encounter_brief: "Defend the crane crew while the final iron-pinned timber beams lock into place above the rushing Valen River.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Barricade the winch platform and absorb the raider captain's charge.".into(),
                        flank_and_strike: "Vault across the half-laid planks to strike down the sapper carrying oil jars.".into(),
                        mend_and_protect: "Rally exhausted carpenters with restorative chants until the last bolt seats.".into(),
                    },
                },
            ],
        },
        // 2. Durnwick — OreRoadSecured
        LivingTownQuest {
            id: "dw_torin_ore_cart".into(),
            title: "Torin's Iron Run".into(),
            town_id: TownId::Durnwick,
            narrative_hook: "Blacksmith Torin's high-carbon ore cart is pinned halfway down the misty Redridge switchback by crag-raiders; if the shipment falls, Durnwick's forges go cold.".into(),
            min_level: 6,
            town_improvement: TownImprovement::OreRoadSecured,
            gold_reward: 720,
            xp_reward: 1_400,
            stages: vec![
                QuestStage {
                    stage_index: 0,
                    title: "Ambush on the Switchback".into(),
                    location: "Redridge Ore Switchback".into(),
                    npc_involved: "Blacksmith Torin".into(),
                    encounter_kind: EncounterKind::CaravanDefense,
                    encounter_brief: "Raiders spiked the granite wheel-ruts and closed in on Torin's stalled iron wagon.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Plant yourself beside the draft oxen and take the brunt of the axe-raiders' rush.".into(),
                        flank_and_strike: "Drop from the upper ledge onto the raider spotters signaling from the rocks.".into(),
                        mend_and_protect: "Staunch Torin's bruised forearm and shield the panicked pack-handlers.".into(),
                    },
                },
                QuestStage {
                    stage_index: 1,
                    title: "Axle Swap Under Fire".into(),
                    location: "Durgan's Shaft Overlook".into(),
                    npc_involved: "Blacksmith Torin".into(),
                    encounter_kind: EncounterKind::CaravanDefense,
                    encounter_brief: "Torin and two miners in Miner's Outfits must wedge a spare oak axle beneath the loaded ore bed while skirmishers probe the mist.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Hold the narrow switchback choke so no blade reaches the kneeling miners.".into(),
                        flank_and_strike: "Hunt down the sling-skirmishers harrying the wagon from the waterfall rocks.".into(),
                        mend_and_protect: "Channel steady protective wards over the vulnerable miners until the linchpin locks.".into(),
                    },
                },
                QuestStage {
                    stage_index: 2,
                    title: "Breaking Durgan's Blockade".into(),
                    location: "Durgan's Arch".into(),
                    npc_involved: "Blacksmith Torin".into(),
                    encounter_kind: EncounterKind::CaravanDefense,
                    encounter_brief: "A timber barricade blocks the final arch before Durnwick's slate-roofed forge gate.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Ram through the spiked gate shield-first to open a lane for the rolling ore cart.".into(),
                        flank_and_strike: "Cut the counterweight ropes and eliminate the raider reeve commanding the arch.".into(),
                        mend_and_protect: "Keep Torin and the Durnwick gate pickets standing through the final clash.".into(),
                    },
                },
            ],
        },
        // 3. Valenford — MilitiaTrained
        LivingTownQuest {
            id: "vf_militia_muster".into(),
            title: "Steel at the River Gate".into(),
            town_id: TownId::Valenford,
            narrative_hook: "Captain Sera Vance's fresh recruits broke ranks during a dusk border raid; she needs an adventurer to forge them into a steady shield-line before market week.".into(),
            min_level: 9,
            town_improvement: TownImprovement::MilitiaTrained,
            gold_reward: 900,
            xp_reward: 1_850,
            stages: vec![
                QuestStage {
                    stage_index: 0,
                    title: "Live Sparring in the Outer Yard".into(),
                    location: "Valenford Muster Yard".into(),
                    npc_involved: "Captain Sera Vance".into(),
                    encounter_kind: EncounterKind::MilitiaDrill,
                    encounter_brief: "Run real-tempo drills with nervous town volunteers so they stop flinching at polearms and spells.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Brace the center of the recruit shield-wall and show them how to absorb impact.".into(),
                        flank_and_strike: "Play the aggressive raider feint so recruits learn to pivot against fast flankers.".into(),
                        mend_and_protect: "Patch training bruises immediately and coach the squad's field-medic cadence.".into(),
                    },
                },
                QuestStage {
                    stage_index: 1,
                    title: "The Rope-Trap on River Road".into(),
                    location: "Valenford West Causeway".into(),
                    npc_involved: "Captain Sera Vance".into(),
                    encounter_kind: EncounterKind::MilitiaDrill,
                    encounter_brief: "Lead the recruits' first live field patrol straight into highwaymen rigging a trip-cable for merchant coaches.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Step ahead of the green halberdiers and soak the ambushers' opening volley.".into(),
                        flank_and_strike: "Sprint up the culvert to sever the ambush leader's signal horn before reinforcements join.".into(),
                        mend_and_protect: "Stabilize two struck recruits and keep the line calm while the coach clears danger.".into(),
                    },
                },
                QuestStage {
                    stage_index: 2,
                    title: "Stand at the River Gate".into(),
                    location: "Valenford River Gate".into(),
                    npc_involved: "Captain Sera Vance".into(),
                    encounter_kind: EncounterKind::MilitiaDrill,
                    encounter_brief: "A furious bandit lieutenant charges the gate causeway in retaliation, testing whether the new militia holds.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Duel the charging lieutenant shield-to-shield at the arch until the militia encircles him.".into(),
                        flank_and_strike: "Exploit the lieutenant's overextension to shatter his vanguard before they reach the gate.".into(),
                        mend_and_protect: "Weave healing light across the militia line so not a single townsman falls.".into(),
                    },
                },
            ],
        },
        // 4. Durnwick — LumberMillRestored
        LivingTownQuest {
            id: "dw_highland_sawmill".into(),
            title: "Wheel of the Crag Mill".into(),
            town_id: TownId::Durnwick,
            narrative_hook: "A midnight rockslide jammed Durnwick's waterfall-driven lumber mill, choking off the heavy pit-props that keep the mountain mines from collapsing.".into(),
            min_level: 11,
            town_improvement: TownImprovement::LumberMillRestored,
            gold_reward: 1_050,
            xp_reward: 2_150,
            stages: vec![
                QuestStage {
                    stage_index: 0,
                    title: "Clearing the Granite Sluice".into(),
                    location: "Durnwick Upper Waterfall".into(),
                    npc_involved: "Sawyer Breda".into(),
                    encounter_kind: EncounterKind::SawmillRestoration,
                    encounter_brief: "Dislodge wedged boulders above the millrace while territorial crag-stalkers prowl the spray-slick ledge.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Body-block the stalking beasts on the narrow rock shelf while Breda levers the keystone free.".into(),
                        flank_and_strike: "Drive the crag-stalkers back into the gorge with aggressive burst strikes.".into(),
                        mend_and_protect: "Keep Sawyer Breda warm and mended against the icy spray and claw grazes.".into(),
                    },
                },
                QuestStage {
                    stage_index: 1,
                    title: "Iron Drive-Pins from the Forge".into(),
                    location: "Durnwick Lower Switchback".into(),
                    npc_involved: "Blacksmith Torin".into(),
                    encounter_kind: EncounterKind::SawmillRestoration,
                    encounter_brief: "Rush freshly quenched iron drive-pins from Torin's forge past rival claim-jumpers hoping to buy the crippled mill cheap.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Shoulder through the hired thugs blocking the alley without dropping the heavy iron crate.".into(),
                        flank_and_strike: "Outmaneuver the claim-jumpers across the slate rooftops and scatter their lookout crew.".into(),
                        mend_and_protect: "Shield Breda's apprentice courier and cleanse the blinding ash-dust thrown at you.".into(),
                    },
                },
                QuestStage {
                    stage_index: 2,
                    title: "Roar of the Waterwheel".into(),
                    location: "Crag Mill Yard".into(),
                    npc_involved: "Sawyer Breda".into(),
                    encounter_kind: EncounterKind::SawmillRestoration,
                    encounter_brief: "When the great waterwheel groans back to life, the sabotage syndicate's enforcers storm the timber yard.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Guard the main axle housing and stonewall the enforcers' sledgehammers.".into(),
                        flank_and_strike: "Cut the enforcers' flank along the log-chute before they can jam the saw-blade.".into(),
                        mend_and_protect: "Sustain the mill-hands operating the brake levers until the enforcers break and flee.".into(),
                    },
                },
            ],
        },
        // 5. Valenford — TavernBardStageBuilt
        LivingTownQuest {
            id: "vf_gilded_stag_stage".into(),
            title: "Ballads of the Gilded Stag".into(),
            town_id: TownId::Valenford,
            narrative_hook: "Innkeeper Maren wants The Gilded Stag Tavern to host Chronicles of Veldris tournaments and traveling bards, but a crooked dock broker impounded her oak stage timber.".into(),
            min_level: 12,
            town_improvement: TownImprovement::TavernBardStageBuilt,
            gold_reward: 1_100,
            xp_reward: 2_300,
            stages: vec![
                QuestStage {
                    stage_index: 0,
                    title: "Impounded Oak at the River-Port".into(),
                    location: "Valenford River-Port Quay".into(),
                    npc_involved: "Master Carpenter Dain".into(),
                    encounter_kind: EncounterKind::TavernCommission,
                    encounter_brief: "Confront the crooked toll-thugs holding Dain's seasoned oak stage planks hostage on Pier Four.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Stand immovable between the dock bruisers and Dain's timber cart until they back down.".into(),
                        flank_and_strike: "Disarm the pier boss in a sharp duel and send his toughs scrambling off the quay.".into(),
                        mend_and_protect: "Treat a beaten dockhand and rally witnesses to expose the broker's extortion.".into(),
                    },
                },
                QuestStage {
                    stage_index: 1,
                    title: "Safe Passage for the Minstrels".into(),
                    location: "Valenford Auction Square".into(),
                    npc_involved: "Lute-Master Selene".into(),
                    encounter_kind: EncounterKind::TavernCommission,
                    encounter_brief: "Escort Selene's wandering troupe and their tournament card-chests through hecklers hired to drive them out of town.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Form a protective barrier around the instruments as thugs press in from the arcade.".into(),
                        flank_and_strike: "Intercept the knife-wielding agitators slipping through the market awnings.".into(),
                        mend_and_protect: "Soothe rattled musicians and mend a sprained wrist so Selene can still play.".into(),
                    },
                },
                QuestStage {
                    stage_index: 2,
                    title: "Opening Night at the Stag".into(),
                    location: "The Gilded Stag Tavern".into(),
                    npc_involved: "Innkeeper Maren".into(),
                    encounter_kind: EncounterKind::TavernCommission,
                    encounter_brief: "As the first card-tournament bracket fills, the humiliated dock broker's heavies crash the courtyard to smash the new stage.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Hold the tavern doorway shoulder-to-shoulder with Maren's bouncers.".into(),
                        flank_and_strike: "Drop the heavies cleanly in the courtyard before a single mug spills inside.".into(),
                        mend_and_protect: "Keep tavern patrons and bards unharmed while the watch drags the culprits away.".into(),
                    },
                },
            ],
        },
        // 6. Durnwick — ApothecaryRestocked
        LivingTownQuest {
            id: "dw_wounded_scouts".into(),
            title: "Salve for the Border Watch".into(),
            town_id: TownId::Durnwick,
            narrative_hook: "Three alpine border scouts staggered into a ridge shelter with poisoned bolt wounds, and Apothecary Ylva's frost-moss panniers were raided on the mountain trail.".into(),
            min_level: 15,
            town_improvement: TownImprovement::ApothecaryRestocked,
            gold_reward: 1_450,
            xp_reward: 3_100,
            stages: vec![
                QuestStage {
                    stage_index: 0,
                    title: "Triage at Whispering Crag".into(),
                    location: "Whispering Crag Shelter".into(),
                    npc_involved: "Scout Sergeant Halvar".into(),
                    encounter_kind: EncounterKind::FieldTriage,
                    encounter_brief: "Night-prowlers circle the stone shelter where Halvar's poisoned border scouts are clinging to consciousness.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Seal the cave mouth with your body and shield so nothing crosses the threshold.".into(),
                        flank_and_strike: "Stalk out into the pines and break the night-prowlers' pack before they rush the shelter.".into(),
                        mend_and_protect: "Draw the venom from Halvar's wounds and stabilize every scout before shock sets in.".into(),
                    },
                },
                QuestStage {
                    stage_index: 1,
                    title: "Ylva's Stolen Panniers".into(),
                    location: "Smugglers' Ravine Camp".into(),
                    npc_involved: "Apothecary Ylva".into(),
                    encounter_kind: EncounterKind::FieldTriage,
                    encounter_brief: "Reclaim Ylva's sealed highland frost-moss chests from ravine smugglers before they ruin the fragile cold-bloom herbs.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Draw the entire camp's attention at the firepit so Ylva can secure the unbroken chests.".into(),
                        flank_and_strike: "Sweep through the ravine lookouts with decisive precision and seize the panniers intact.".into(),
                        mend_and_protect: "Counter the smugglers' choking smoke bombs and protect Ylva as she packs the vials.".into(),
                    },
                },
                QuestStage {
                    stage_index: 2,
                    title: "Descent to the Hearth".into(),
                    location: "Durnwick Apothecary Lane".into(),
                    npc_involved: "Apothecary Ylva".into(),
                    encounter_kind: EncounterKind::FieldTriage,
                    encounter_brief: "Guide the walking wounded down the slick mountain switchback while straggler ambushers try to finish the scouts off.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Walk rear-guard and absorb every lunge aimed at the stretcher bearers.".into(),
                        flank_and_strike: "Clear each hairpin turn ahead of the litter so no ambusher gets a clean shot.".into(),
                        mend_and_protect: "Sustain the injured scouts step by step with restorative salves all the way to Ylva's door.".into(),
                    },
                },
            ],
        },
        // 7. Valenford — ThiefRingDisbanded
        LivingTownQuest {
            id: "vf_estate_burglars".into(),
            title: "Shadows Behind the Safe".into(),
            town_id: TownId::Valenford,
            narrative_hook: "A disciplined housebreaking ring is using forged Estate Guard rosters to case Valenford cottages and Guild Hall safes; Master Mason Aldric wants their ledger exposed.".into(),
            min_level: 16,
            town_improvement: TownImprovement::ThiefRingDisbanded,
            gold_reward: 1_650,
            xp_reward: 3_400,
            stages: vec![
                QuestStage {
                    stage_index: 0,
                    title: "Tampered Pins in the Manor Quarter".into(),
                    location: "Valenford Housing Quarter".into(),
                    npc_involved: "Master Mason Aldric".into(),
                    encounter_kind: EncounterKind::UndercoverInvestigation,
                    encounter_brief: "Inspect scratched safe tumblers across three townhouses and interview rattled Estate Guards to uncover the forged watch tally.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Stand post beside the targeted cottage safe to bait out the lookout testing the door.".into(),
                        flank_and_strike: "Chase down the rooftop spotter the instant he flees across the limestone eaves.".into(),
                        mend_and_protect: "Revive a drugged Estate Guard with smelling salts so he can identify the forged seal.".into(),
                    },
                },
                QuestStage {
                    stage_index: 1,
                    title: "Dusk Drop at the Canal Cellar".into(),
                    location: "Valenford Canal Vaults".into(),
                    npc_involved: "Watch Investigator Corin".into(),
                    encounter_kind: EncounterKind::UndercoverInvestigation,
                    encounter_brief: "Tail the courier carrying stolen estate floorplans to the Velvet-Pin fence beneath the old canal bridge.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Pin the cellar exit shut when the cutthroats spring their lantern-blackout trap.".into(),
                        flank_and_strike: "Neutralize the ring's blade-men in the shadows before the courier escapes with the plans.".into(),
                        mend_and_protect: "Keep Investigator Corin standing after a hidden crossbow bolt grazes his shoulder.".into(),
                    },
                },
                QuestStage {
                    stage_index: 2,
                    title: "The Velvet-Pin Cistern".into(),
                    location: "Old Limestone Cistern".into(),
                    npc_involved: "Master Mason Aldric".into(),
                    encounter_kind: EncounterKind::UndercoverInvestigation,
                    encounter_brief: "Corner the Velvet-Pin ringleader before they torch the stolen safe blueprints and frame innocent watchmen.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Weather the ringleader's smoke-and-dagger barrage to force a clean surrender.".into(),
                        flank_and_strike: "Beat the ringleader to the brazier and disarm them before a single page catches fire.".into(),
                        mend_and_protect: "Free and mend the bound homeowner hostages held inside the cistern chamber.".into(),
                    },
                },
            ],
        },
        // 8. Durnwick — WatchtowerLit
        LivingTownQuest {
            id: "dw_ironhollow_beacon".into(),
            title: "Fire on Ironhollow Crag".into(),
            town_id: TownId::Durnwick,
            narrative_hook: "Storm-raiders snuffed out Durnwick's upper mountain signal tower, leaving Ironhollow Keep blind to nighttime convoy raids along the alpine pass.".into(),
            min_level: 19,
            town_improvement: TownImprovement::WatchtowerLit,
            gold_reward: 1_950,
            xp_reward: 4_100,
            stages: vec![
                QuestStage {
                    stage_index: 0,
                    title: "Pitch Barrels Up the Cliff Stair".into(),
                    location: "Ironhollow Cliff Steps".into(),
                    npc_involved: "Beacon-Keeper Korran".into(),
                    encounter_kind: EncounterKind::BeaconEscort,
                    encounter_brief: "Escort Korran and his oil-pitch casks up the sleet-lashed cliff stair while raiders try to roll stones down the pass.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Deflect falling debris and hold the narrow switchback landing for Korran.".into(),
                        flank_and_strike: "Scale the crag buttress and clear the stone-rollers off the overhang.".into(),
                        mend_and_protect: "Ward Korran against frostbite and mend battered arms as you climb into the gale.".into(),
                    },
                },
                QuestStage {
                    stage_index: 1,
                    title: "Clearing the Wind-Shutters".into(),
                    location: "Ironhollow Signal Tower".into(),
                    npc_involved: "Beacon-Keeper Korran".into(),
                    encounter_kind: EncounterKind::BeaconEscort,
                    encounter_brief: "Storm-raiders occupy the dark watchtower parapet and have jammed the bronze wind-shutters around the brazier.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Claim the circular parapet stairs and draw every raider onto your guard.".into(),
                        flank_and_strike: "Shatter the raider captain's hold on the tower roof with swift lethal strikes.".into(),
                        mend_and_protect: "Keep Korran shielded from arrow bursts while he pries free the frozen bronze shutters.".into(),
                    },
                },
                QuestStage {
                    stage_index: 2,
                    title: "Answer From the Keep".into(),
                    location: "Ironhollow Signal Brazier".into(),
                    npc_involved: "Beacon-Keeper Korran".into(),
                    encounter_kind: EncounterKind::BeaconEscort,
                    encounter_brief: "Hold the blazing watchtower against a desperate final counter-assault until Ironhollow Keep answers with twin signal flares.".into(),
                    tactics: StageTactics {
                        vanguard_shield: "Stand unyielding in front of the roaring brazier until the keep's horns echo back.".into(),
                        flank_and_strike: "Break the final raider wave on the battlements before they can douse the fire.".into(),
                        mend_and_protect: "Sustain Korran and the arriving Durnwick relief scouts until the valley flares bright.".into(),
                    },
                },
            ],
        },
    ]
}
