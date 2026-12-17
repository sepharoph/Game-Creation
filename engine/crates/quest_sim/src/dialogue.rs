//! WoW Quest Markers (`!` / `?`) & SWTOR 3-Choice Cinematic Dialogue System
//! for **Fate of the Future (World of Veldris)**.
//!
//! Combines immediately readable World of Warcraft overhead quest markers
//! (`AvailableGoldBang`, `ClassBranchPurpleBang`, `InProgressSilverQuestion`,
//! `ReadyToTurnInGoldQuestion`) with Star Wars: The Old Republic's 3-option
//! cinematic dialogue wheel (`VanguardNoble`, `BoldTactical`, `CompassionateArcane`)
//! wired directly into [`QuestLog`], [`TownLivingState`], and [`LevelingProgress`].

use crate::branching::{PlaystyleRole, RoleBranchingState};
use crate::leveling_paths::{
    LevelBracketRoute, LevelUpSummary, LevelingPathKind, LevelingProgress,
};
use crate::quests::{
    veldris_living_town_quests, LivingTownQuest, QuestError, QuestLog, QuestResolutionStyle,
    StageAdvanceOutcome,
};
use crate::town_state::{TownId, TownLivingState};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Classic World of Warcraft overhead NPC quest indicator state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum NpcQuestMarker {
    /// No available quest, active turn-in, or role-branch prompt for the player's current state.
    None,
    /// Gold `!` — A living-town quest is available for pickup.
    AvailableGoldBang,
    /// Purple `!` — A Lv. 15–25 Role Narrowing / Class Branch milestone is available.
    ClassBranchPurpleBang,
    /// Silver `?` — A bound quest is currently active and awaiting field stage progression.
    InProgressSilverQuestion,
    /// Gold `?` — A bound quest has reached its final stage and is ready to conclude/turn in.
    ReadyToTurnInGoldQuestion,
}

impl NpcQuestMarker {
    /// Overhead glyph displayed above the NPC's head in the 3D world and minimap.
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::None => "",
            Self::AvailableGoldBang | Self::ClassBranchPurpleBang => "!",
            Self::InProgressSilverQuestion | Self::ReadyToTurnInGoldQuestion => "?",
        }
    }

    /// Human-readable HUD/tooltip label describing this marker state.
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "No Quest Marker",
            Self::AvailableGoldBang => "Available Living-Town Quest (!)",
            Self::ClassBranchPurpleBang => "Class Branch & Role Narrowing (!)",
            Self::InProgressSilverQuestion => "Quest In Progress (?)",
            Self::ReadyToTurnInGoldQuestion => "Ready to Turn In (?)",
        }
    }

    /// Returns `true` when the marker signals an active, available, or milestone interaction.
    pub const fn is_visible(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// SWTOR-style 3-slot dialogue wheel personality tone mapped directly to organic combat role affinity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DialogueTone {
    /// Shieldbearer / resolute defender posture -> [`QuestResolutionStyle::VanguardShield`] (Tank).
    VanguardNoble,
    /// Decisive striker / pragmatic tactician posture -> [`QuestResolutionStyle::FlankAndStrike`] (DPS).
    BoldTactical,
    /// Protective mender / empathetic arcanist posture -> [`QuestResolutionStyle::MendAndProtect`] (Heals).
    CompassionateArcane,
}

impl DialogueTone {
    /// Converts this dialogue tone into its corresponding living-town [`QuestResolutionStyle`].
    pub const fn resolution_style(self) -> QuestResolutionStyle {
        match self {
            Self::VanguardNoble => QuestResolutionStyle::VanguardShield,
            Self::BoldTactical => QuestResolutionStyle::FlankAndStrike,
            Self::CompassionateArcane => QuestResolutionStyle::MendAndProtect,
        }
    }

    /// Converts this dialogue tone into its matching Lv. 15–25 [`PlaystyleRole`].
    pub const fn playstyle_role(self) -> PlaystyleRole {
        PlaystyleRole::from_resolution_style(self.resolution_style())
    }

    /// Canonical wheel slot index (`0..=2`).
    pub const fn wheel_index(self) -> u8 {
        match self {
            Self::VanguardNoble => 0,
            Self::BoldTactical => 1,
            Self::CompassionateArcane => 2,
        }
    }

    /// Display label for dialogue wheel tooltips.
    pub const fn label(self) -> &'static str {
        match self {
            Self::VanguardNoble => "Vanguard Noble (Tank)",
            Self::BoldTactical => "Bold Tactical (DPS)",
            Self::CompassionateArcane => "Compassionate Arcane (Heals)",
        }
    }
}

/// Mechanical action triggered when the player picks a [`SwtorDialogueChoice`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DialogueAction {
    AcceptQuest,
    AdvanceStage,
    TurnInQuest,
    OpenLevelingPaths,
    Close,
}

/// A single option on the 3-choice SWTOR cinematic dialogue wheel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwtorDialogueChoice {
    pub index: u8,
    pub wheel_label: String,
    pub full_spoken_reply: String,
    pub tone: DialogueTone,
    pub resolution_style: QuestResolutionStyle,
    pub action: DialogueAction,
}

/// Dynamic cinematic dialogue frame presented when interacting with an [`NpcQuestGiver`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwtorDialogueNode {
    pub npc_id: String,
    pub npc_name: String,
    pub npc_title: String,
    pub marker: NpcQuestMarker,
    pub quest_id: Option<String>,
    pub spoken_line: String,
    pub choices: [SwtorDialogueChoice; 3],
}

/// Result returned when processing a player's choice via [`NpcQuestGiver::choose_dialogue_option`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DialogueChoiceOutcome {
    pub npc_id: String,
    pub chosen_index: u8,
    pub chosen_tone: DialogueTone,
    pub resolution_style: QuestResolutionStyle,
    pub action_taken: DialogueAction,
    pub spoken_reply: String,
    pub quest_id: Option<String>,
    pub stage_outcome: Option<StageAdvanceOutcome>,
    pub level_up: Option<LevelUpSummary>,
    pub leveling_routes: Option<Vec<LevelBracketRoute>>,
    pub next_marker: NpcQuestMarker,
}

/// Errors returned when validating or executing an NPC dialogue choice.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DialogueError {
    #[error("dialogue choice index {0} is out of range (expected 0..=2)")]
    InvalidChoiceIndex(u8),
    #[error("dialogue action {0:?} requires an associated quest, but none was present on this node")]
    MissingQuestContext(DialogueAction),
    #[error("quest '{0}' is not bound to this NPC quest giver")]
    UnknownNpcQuest(String),
    #[error(transparent)]
    Quest(#[from] QuestError),
}

/// Internal focus target resolved from an NPC's bound quests and the player's current state.
enum FocusedQuest<'a> {
    ReadyToTurnIn(&'a LivingTownQuest, usize),
    InProgress(&'a LivingTownQuest, usize),
    Available(&'a LivingTownQuest),
    None,
}

/// A living-world Veldris NPC who computes live WoW quest markers and drives SWTOR 3-choice dialogue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NpcQuestGiver {
    pub npc_id: String,
    pub npc_name: String,
    pub npc_title: String,
    pub home_town: TownId,
    pub greeting_line: String,
    pub offers_class_branch: bool,
    pub quests: Vec<LivingTownQuest>,
}

impl NpcQuestGiver {
    /// Resolves which bound quest currently has priority for this NPC.
    fn resolve_focus<'a>(
        &'a self,
        quest_log: &QuestLog,
        player_level: u8,
    ) -> FocusedQuest<'a> {
        // 1. Highest priority: an active quest already on its final stage (ready to turn in).
        for quest in &self.quests {
            if let Some(progress) = quest_log.active_quests.get(&quest.id) {
                if progress.current_stage + 1 >= quest.stage_count() {
                    return FocusedQuest::ReadyToTurnIn(quest, progress.current_stage);
                }
            }
        }

        // 2. Next priority: an active quest still mid-way through its field stages.
        for quest in &self.quests {
            if let Some(progress) = quest_log.active_quests.get(&quest.id) {
                return FocusedQuest::InProgress(quest, progress.current_stage);
            }
        }

        // 3. Next priority: first uncompleted quest whose level requirement is satisfied.
        let level_u32 = u32::from(player_level);
        for quest in &self.quests {
            if !quest_log.is_completed(&quest.id) && level_u32 >= quest.min_level {
                return FocusedQuest::Available(quest);
            }
        }

        FocusedQuest::None
    }

    /// Computes the live WoW overhead [`NpcQuestMarker`] for `player_level` against `quest_log`.
    pub fn compute_marker(&self, quest_log: &QuestLog, player_level: u8) -> NpcQuestMarker {
        self.compute_marker_with_branching(quest_log, player_level, None)
    }

    /// Computes the live [`NpcQuestMarker`], optionally consulting [`RoleBranchingState`] so
    /// [`NpcQuestMarker::ClassBranchPurpleBang`] clears automatically once role narrowing is locked.
    pub fn compute_marker_with_branching(
        &self,
        quest_log: &QuestLog,
        player_level: u8,
        branching: Option<&RoleBranchingState>,
    ) -> NpcQuestMarker {
        let in_branch_window =
            RoleBranchingState::is_within_branch_window(u32::from(player_level));
        let branch_pending = self.offers_class_branch
            && in_branch_window
            && branching.map_or(true, |b| !b.is_class_transfer_unlocked());

        match self.resolve_focus(quest_log, player_level) {
            FocusedQuest::ReadyToTurnIn(_, _) => NpcQuestMarker::ReadyToTurnInGoldQuestion,
            FocusedQuest::InProgress(_, _) => NpcQuestMarker::InProgressSilverQuestion,
            FocusedQuest::Available(_) => {
                if branch_pending {
                    NpcQuestMarker::ClassBranchPurpleBang
                } else {
                    NpcQuestMarker::AvailableGoldBang
                }
            }
            FocusedQuest::None => {
                if branch_pending {
                    NpcQuestMarker::ClassBranchPurpleBang
                } else {
                    NpcQuestMarker::None
                }
            }
        }
    }

    /// Builds the dynamic SWTOR 3-choice cinematic dialogue node for interacting with this NPC.
    pub fn interact(&self, quest_log: &QuestLog, player_level: u8) -> SwtorDialogueNode {
        let marker = self.compute_marker(quest_log, player_level);
        match self.resolve_focus(quest_log, player_level) {
            FocusedQuest::ReadyToTurnIn(quest, stage_idx) => {
                let stage = &quest.stages[stage_idx.min(quest.stages.len() - 1)];
                let spoken_line = format!(
                    "You made it back for '{}' ({})! {} How do we bring '{}' home for {}?",
                    stage.title,
                    stage.location,
                    stage.encounter_brief,
                    quest.title,
                    quest.town_id.display_name(),
                );
                let choices = [
                    SwtorDialogueChoice {
                        index: 0,
                        wheel_label: "Hold the line and finish this.".into(),
                        full_spoken_reply: stage
                            .tactics
                            .description_for(QuestResolutionStyle::VanguardShield)
                            .to_string(),
                        tone: DialogueTone::VanguardNoble,
                        resolution_style: QuestResolutionStyle::VanguardShield,
                        action: DialogueAction::TurnInQuest,
                    },
                    SwtorDialogueChoice {
                        index: 1,
                        wheel_label: "Break their line decisively.".into(),
                        full_spoken_reply: stage
                            .tactics
                            .description_for(QuestResolutionStyle::FlankAndStrike)
                            .to_string(),
                        tone: DialogueTone::BoldTactical,
                        resolution_style: QuestResolutionStyle::FlankAndStrike,
                        action: DialogueAction::TurnInQuest,
                    },
                    SwtorDialogueChoice {
                        index: 2,
                        wheel_label: "Keep our people standing.".into(),
                        full_spoken_reply: stage
                            .tactics
                            .description_for(QuestResolutionStyle::MendAndProtect)
                            .to_string(),
                        tone: DialogueTone::CompassionateArcane,
                        resolution_style: QuestResolutionStyle::MendAndProtect,
                        action: DialogueAction::TurnInQuest,
                    },
                ];
                SwtorDialogueNode {
                    npc_id: self.npc_id.clone(),
                    npc_name: self.npc_name.clone(),
                    npc_title: self.npc_title.clone(),
                    marker,
                    quest_id: Some(quest.id.clone()),
                    spoken_line,
                    choices,
                }
            }
            FocusedQuest::InProgress(quest, stage_idx) => {
                let stage = &quest.stages[stage_idx.min(quest.stages.len() - 1)];
                let spoken_line = format!(
                    "Stage {} of '{}' — {} at {}: {} Tell me your approach.",
                    stage_idx + 1,
                    quest.title,
                    stage.title,
                    stage.location,
                    stage.encounter_brief,
                );
                let choices = [
                    SwtorDialogueChoice {
                        index: 0,
                        wheel_label: "Anchor the front with shield.".into(),
                        full_spoken_reply: stage
                            .tactics
                            .description_for(QuestResolutionStyle::VanguardShield)
                            .to_string(),
                        tone: DialogueTone::VanguardNoble,
                        resolution_style: QuestResolutionStyle::VanguardShield,
                        action: DialogueAction::AdvanceStage,
                    },
                    SwtorDialogueChoice {
                        index: 1,
                        wheel_label: "Flank hard and strike first.".into(),
                        full_spoken_reply: stage
                            .tactics
                            .description_for(QuestResolutionStyle::FlankAndStrike)
                            .to_string(),
                        tone: DialogueTone::BoldTactical,
                        resolution_style: QuestResolutionStyle::FlankAndStrike,
                        action: DialogueAction::AdvanceStage,
                    },
                    SwtorDialogueChoice {
                        index: 2,
                        wheel_label: "Ward and mend our allies.".into(),
                        full_spoken_reply: stage
                            .tactics
                            .description_for(QuestResolutionStyle::MendAndProtect)
                            .to_string(),
                        tone: DialogueTone::CompassionateArcane,
                        resolution_style: QuestResolutionStyle::MendAndProtect,
                        action: DialogueAction::AdvanceStage,
                    },
                ];
                SwtorDialogueNode {
                    npc_id: self.npc_id.clone(),
                    npc_name: self.npc_name.clone(),
                    npc_title: self.npc_title.clone(),
                    marker,
                    quest_id: Some(quest.id.clone()),
                    spoken_line,
                    choices,
                }
            }
            FocusedQuest::Available(quest) => {
                if marker == NpcQuestMarker::ClassBranchPurpleBang {
                    let spoken_line = format!(
                        "Level {} marks your turning point between Tank, DPS, and Heals—and {} still needs help with '{}': {}",
                        player_level,
                        quest.town_id.display_name(),
                        quest.title,
                        quest.narrative_hook,
                    );
                    let choices = [
                        SwtorDialogueChoice {
                            index: 0,
                            wheel_label: format!("Accept '{}' now.", quest.title),
                            full_spoken_reply: format!(
                                "Count on my shield—I'll take on '{}' and prove my mettle for {}.",
                                quest.title,
                                quest.town_id.display_name(),
                            ),
                            tone: DialogueTone::VanguardNoble,
                            resolution_style: QuestResolutionStyle::VanguardShield,
                            action: DialogueAction::AcceptQuest,
                        },
                        SwtorDialogueChoice {
                            index: 1,
                            wheel_label: "Chart my 4 paths to Lv. 60.".into(),
                            full_spoken_reply: "Show me where all four leveling paths lead from here so I can plan my climb to Level 60.".into(),
                            tone: DialogueTone::BoldTactical,
                            resolution_style: QuestResolutionStyle::FlankAndStrike,
                            action: DialogueAction::OpenLevelingPaths,
                        },
                        SwtorDialogueChoice {
                            index: 2,
                            wheel_label: "I'll reflect and return.".into(),
                            full_spoken_reply: "Give me a moment to consider my calling; I will return shortly.".into(),
                            tone: DialogueTone::CompassionateArcane,
                            resolution_style: QuestResolutionStyle::MendAndProtect,
                            action: DialogueAction::Close,
                        },
                    ];
                    SwtorDialogueNode {
                        npc_id: self.npc_id.clone(),
                        npc_name: self.npc_name.clone(),
                        npc_title: self.npc_title.clone(),
                        marker,
                        quest_id: Some(quest.id.clone()),
                        spoken_line,
                        choices,
                    }
                } else {
                    let spoken_line = format!(
                        "{} — {} Will you step in for {}?",
                        quest.title,
                        quest.narrative_hook,
                        quest.town_id.display_name(),
                    );
                    let choices = [
                        SwtorDialogueChoice {
                            index: 0,
                            wheel_label: "I'll stand watch—count me in.".into(),
                            full_spoken_reply: format!(
                                "Stand steady, {}. I will hold the line and see '{}' through.",
                                self.npc_name, quest.title,
                            ),
                            tone: DialogueTone::VanguardNoble,
                            resolution_style: QuestResolutionStyle::VanguardShield,
                            action: DialogueAction::AcceptQuest,
                        },
                        SwtorDialogueChoice {
                            index: 1,
                            wheel_label: "Point me at the target.".into(),
                            full_spoken_reply: format!(
                                "Give me the coordinates and get out of the way—'{}' ends today.",
                                quest.title,
                            ),
                            tone: DialogueTone::BoldTactical,
                            resolution_style: QuestResolutionStyle::FlankAndStrike,
                            action: DialogueAction::AcceptQuest,
                        },
                        SwtorDialogueChoice {
                            index: 2,
                            wheel_label: "I'll keep the townsfolk safe.".into(),
                            full_spoken_reply: format!(
                                "No one in {} gets left behind—I'll take '{}' and protect your people.",
                                quest.town_id.display_name(),
                                quest.title,
                            ),
                            tone: DialogueTone::CompassionateArcane,
                            resolution_style: QuestResolutionStyle::MendAndProtect,
                            action: DialogueAction::AcceptQuest,
                        },
                    ];
                    SwtorDialogueNode {
                        npc_id: self.npc_id.clone(),
                        npc_name: self.npc_name.clone(),
                        npc_title: self.npc_title.clone(),
                        marker,
                        quest_id: Some(quest.id.clone()),
                        spoken_line,
                        choices,
                    }
                }
            }
            FocusedQuest::None => {
                let spoken_line = if marker == NpcQuestMarker::ClassBranchPurpleBang {
                    format!(
                        "{} You stand within the Level 15-25 Role Narrowing window—ready to review your Tank, DPS, or Heals calling and your four routes to Level 60?",
                        self.greeting_line
                    )
                } else {
                    self.greeting_line.clone()
                };
                let choices = [
                    SwtorDialogueChoice {
                        index: 0,
                        wheel_label: "Show the 4 Lv. 1-60 paths.".into(),
                        full_spoken_reply: "Lay out the campaign, wilderness grind, artisan frontier, and PvP/tavern routes for my level.".into(),
                        tone: DialogueTone::VanguardNoble,
                        resolution_style: QuestResolutionStyle::VanguardShield,
                        action: DialogueAction::OpenLevelingPaths,
                    },
                    SwtorDialogueChoice {
                        index: 1,
                        wheel_label: "Where's the fiercest frontier?".into(),
                        full_spoken_reply: "Tell me where the highest-stakes camps, caravans, and ranked brackets are right now.".into(),
                        tone: DialogueTone::BoldTactical,
                        resolution_style: QuestResolutionStyle::FlankAndStrike,
                        action: DialogueAction::OpenLevelingPaths,
                    },
                    SwtorDialogueChoice {
                        index: 2,
                        wheel_label: "Stay well—I'll return later.".into(),
                        full_spoken_reply: format!(
                            "Keep {} safe, {}. I'll check back as soon as the road brings me home.",
                            self.home_town.display_name(),
                            self.npc_name,
                        ),
                        tone: DialogueTone::CompassionateArcane,
                        resolution_style: QuestResolutionStyle::MendAndProtect,
                        action: DialogueAction::Close,
                    },
                ];
                SwtorDialogueNode {
                    npc_id: self.npc_id.clone(),
                    npc_name: self.npc_name.clone(),
                    npc_title: self.npc_title.clone(),
                    marker,
                    quest_id: None,
                    spoken_line,
                    choices,
                }
            }
        }
    }

    /// Processes the player's selected SWTOR wheel slot (`0..=2`), mutating [`QuestLog`],
    /// [`TownLivingState`], and [`LevelingProgress`] atomically and returning the full outcome.
    pub fn choose_dialogue_option(
        &self,
        choice_index: u8,
        quest_log: &mut QuestLog,
        town_state: &mut TownLivingState,
        leveling: &mut LevelingProgress,
    ) -> Result<DialogueChoiceOutcome, DialogueError> {
        if choice_index > 2 {
            return Err(DialogueError::InvalidChoiceIndex(choice_index));
        }

        let node = self.interact(quest_log, leveling.level);
        let choice = &node.choices[usize::from(choice_index)];

        let mut stage_outcome = None;
        let mut level_up = None;
        let mut leveling_routes = None;

        match choice.action {
            DialogueAction::AcceptQuest => {
                let quest_id = node
                    .quest_id
                    .as_deref()
                    .ok_or(DialogueError::MissingQuestContext(choice.action))?;
                let quest = self
                    .find_bound_quest(quest_id)
                    .ok_or_else(|| DialogueError::UnknownNpcQuest(quest_id.to_string()))?;
                quest_log.accept_quest(quest, u32::from(leveling.level))?;
            }
            DialogueAction::AdvanceStage | DialogueAction::TurnInQuest => {
                let quest_id = node
                    .quest_id
                    .as_deref()
                    .ok_or(DialogueError::MissingQuestContext(choice.action))?;
                let quest = self
                    .find_bound_quest(quest_id)
                    .ok_or_else(|| DialogueError::UnknownNpcQuest(quest_id.to_string()))?;
                let outcome =
                    quest_log.advance_stage(quest, choice.resolution_style, town_state)?;
                if outcome.xp_awarded > 0 {
                    level_up = Some(leveling.award_xp(
                        LevelingPathKind::LivingTownCampaign,
                        u64::from(outcome.xp_awarded),
                    ));
                }
                stage_outcome = Some(outcome);
            }
            DialogueAction::OpenLevelingPaths => {
                leveling_routes = Some(leveling.active_routes_all_paths().to_vec());
            }
            DialogueAction::Close => {}
        }

        let next_marker = self.compute_marker(quest_log, leveling.level);

        Ok(DialogueChoiceOutcome {
            npc_id: self.npc_id.clone(),
            chosen_index: choice_index,
            chosen_tone: choice.tone,
            resolution_style: choice.resolution_style,
            action_taken: choice.action,
            spoken_reply: choice.full_spoken_reply.clone(),
            quest_id: node.quest_id,
            stage_outcome,
            level_up,
            leveling_routes,
            next_marker,
        })
    }

    fn find_bound_quest(&self, quest_id: &str) -> Option<&LivingTownQuest> {
        self.quests.iter().find(|q| q.id == quest_id)
    }
}

/// Returns the 4 flagship living-world NPC quest givers (`Captain Elara`, `Blacksmith Torin`,
/// `Chronicler Maelis`, and `Sentinel Varen`) bound across all 8 Valenford & Durnwick missions.
pub fn veldris_npc_quest_givers() -> Vec<NpcQuestGiver> {
    let catalog = veldris_living_town_quests();
    let pick = |ids: &[&str]| -> Vec<LivingTownQuest> {
        ids.iter()
            .filter_map(|id| catalog.iter().find(|q| q.id == *id).cloned())
            .collect()
    };

    vec![
        NpcQuestGiver {
            npc_id: "captain_elara".into(),
            npc_name: "Captain Elara".into(),
            npc_title: "Garrison Commander of Valenford".into(),
            home_town: TownId::Valenford,
            greeting_line: "Highspire's banners fly cleanly over Valenford today, traveler. What road do you ride?".into(),
            offers_class_branch: false,
            quests: pick(&["vf_burned_bridge", "vf_militia_muster", "vf_estate_burglars"]),
        },
        NpcQuestGiver {
            npc_id: "blacksmith_torin".into(),
            npc_name: "Blacksmith Torin".into(),
            npc_title: "Master Forge-Smith of Durnwick".into(),
            home_town: TownId::Durnwick,
            greeting_line: "The anvils of Durnwick sing bright thanks to honest steel and clear mountain roads.".into(),
            offers_class_branch: false,
            quests: pick(&["dw_torin_ore_cart", "dw_highland_sawmill"]),
        },
        NpcQuestGiver {
            npc_id: "chronicler_maelis".into(),
            npc_name: "Chronicler Maelis".into(),
            npc_title: "Keeper of the Four Paths & Role Archivist".into(),
            home_town: TownId::Valenford,
            greeting_line: "Four roads climb from Veldris's villages to Level 60—towns, wilds, craft, and blooded steel.".into(),
            offers_class_branch: true,
            quests: pick(&["vf_gilded_stag_stage"]),
        },
        NpcQuestGiver {
            npc_id: "sentinel_varen".into(),
            npc_name: "Sentinel Varen".into(),
            npc_title: "Ironhollow Pass Watch Commander".into(),
            home_town: TownId::Durnwick,
            greeting_line: "Keep your eyes on the alpine mist, friend—the borderland beacons never rest for long.".into(),
            offers_class_branch: false,
            quests: pick(&["dw_wounded_scouts", "dw_ironhollow_beacon"]),
        },
    ]
}

/// Convenience helper to locate one of Veldris's flagship [`NpcQuestGiver`]s by `npc_id`.
pub fn find_veldris_npc(npc_id: &str) -> Option<NpcQuestGiver> {
    veldris_npc_quest_givers()
        .into_iter()
        .find(|npc| npc.npc_id == npc_id)
}
