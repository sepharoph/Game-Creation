//! GTA-Style Living Town Quest Engine & Organic Lv. 15–25 Role Narrowing
//! for **Fate of the Future (World of Veldris)**.
//!
//! Eliminates chore "kill 10 rats" MMO busywork in favor of multi-step living-world
//! missions across **Valenford** and **Durnwick** that visibly transform towns
//! (prosperity, merchant discounts, militia strength, shortcuts, tavern tournaments,
//! and safer roads) while organically guiding `BasicFighter` and `BasicMage` players
//! into **Tank**, **DPS**, or **Heals** between Level 15 and Level 25.

pub mod branching;
pub mod quests;
pub mod town_state;

pub use branching::{
    BranchingError, PlaystyleRole, RoleBranchDecision, RoleBranchingState, RoleRecommendation,
    StarterPath, ROLE_BRANCH_MAX_LEVEL, ROLE_BRANCH_MIN_LEVEL,
};
pub use quests::{
    validate_living_quest_catalog, veldris_living_town_quests, ActiveQuestProgress,
    CompletedQuestRecord, EncounterKind, LivingTownQuest, PlaystyleAffinity, QuestError, QuestLog,
    QuestResolutionStyle, QuestStage, StageAdvanceOutcome, StageTactics,
};
pub use town_state::{
    TownId, TownImprovement, TownImprovementOutcome, TownLivingState, TownSnapshot,
    TownStateError, WorldFeature, WorldFeatureCategory, BASELINE_MILITIA_MULTIPLIER,
    BASELINE_TOWN_PROSPERITY, MAX_MERCHANT_DISCOUNT_PERCENT, MAX_TOWN_PROSPERITY,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use world_schema::BaseArchetype;

    fn complete_quest_with_style(
        log: &mut QuestLog,
        quest: &LivingTownQuest,
        player_level: u32,
        style: QuestResolutionStyle,
        town_state: &mut TownLivingState,
    ) -> StageAdvanceOutcome {
        log.accept_quest(quest, player_level)
            .expect("quest accept should succeed");
        let mut last = None;
        for _ in 0..quest.stage_count() {
            last = Some(
                log.advance_stage(quest, style, town_state)
                    .expect("stage advance should succeed"),
            );
        }
        last.expect("every quest has at least one stage")
    }

    #[test]
    fn catalog_has_eight_distinct_zero_chore_living_town_quests() {
        let quests = veldris_living_town_quests();
        assert_eq!(quests.len(), 8);
        validate_living_quest_catalog(&quests)
            .expect("all 8 living-town quests must pass zero-chore validation");

        let valenford_count = quests
            .iter()
            .filter(|q| q.town_id == TownId::Valenford)
            .count();
        let durnwick_count = quests
            .iter()
            .filter(|q| q.town_id == TownId::Durnwick)
            .count();
        assert_eq!(valenford_count, 4);
        assert_eq!(durnwick_count, 4);

        let improvements: BTreeSet<TownImprovement> =
            quests.iter().map(|q| q.town_improvement).collect();
        assert_eq!(improvements.len(), 8);
        for imp in TownImprovement::all() {
            assert!(improvements.contains(&imp));
        }

        // Verify iconic signature missions are present with multi-step tactics.
        assert!(quests.iter().any(|q| q.id == "dw_torin_ore_cart"));
        assert!(quests.iter().any(|q| q.id == "vf_burned_bridge"));
        assert!(quests.iter().any(|q| q.id == "vf_estate_burglars"));
        assert!(quests.iter().any(|q| q.id == "dw_wounded_scouts"));
        for q in &quests {
            assert!(q.stages.len() >= 3);
            for stage in &q.stages {
                assert!(!stage.tactics.description_for(QuestResolutionStyle::VanguardShield).is_empty());
                assert!(!stage.tactics.description_for(QuestResolutionStyle::FlankAndStrike).is_empty());
                assert!(!stage.tactics.description_for(QuestResolutionStyle::MendAndProtect).is_empty());
            }
        }
    }

    #[test]
    fn town_improvements_update_prosperity_discount_militia_and_world_features() {
        let quests = veldris_living_town_quests();
        let mut town_state = TownLivingState::new();
        let mut log = QuestLog::new();

        // Baseline checks for Valenford & Durnwick.
        let vf_base = town_state.town(TownId::Valenford);
        assert_eq!(vf_base.prosperity, BASELINE_TOWN_PROSPERITY);
        assert_eq!(vf_base.merchant_discount_percent, 0);
        assert!((vf_base.militia_strength_multiplier - 1.0).abs() < f32::EPSILON);
        assert!(!town_state.has_shortcut_unlocked(TownId::Valenford));
        assert!(!town_state.has_tavern_tournaments_unlocked(TownId::Valenford));
        assert!(!town_state.has_safer_roads(TownId::Durnwick));

        // Complete all 4 Valenford quests and verify full visible transformation.
        for quest in quests.iter().filter(|q| q.town_id == TownId::Valenford) {
            let outcome = complete_quest_with_style(
                &mut log,
                quest,
                20,
                QuestResolutionStyle::VanguardShield,
                &mut town_state,
            );
            assert!(outcome.quest_completed);
            assert!(outcome.town_outcome.is_some());
        }

        let vf = town_state.town(TownId::Valenford);
        assert_eq!(vf.prosperity, MAX_TOWN_PROSPERITY);
        assert_eq!(vf.merchant_discount_percent, MAX_MERCHANT_DISCOUNT_PERCENT);
        assert_eq!(vf.discounted_price(1_000), 850);
        assert!(vf.militia_strength_multiplier > 1.65);
        assert!(town_state.has_shortcut_unlocked(TownId::Valenford));
        assert!(town_state.has_tavern_tournaments_unlocked(TownId::Valenford));
        assert!(vf.has_feature(WorldFeature::NorthernFordBridgeShortcut));
        assert!(vf.has_feature(WorldFeature::GildedStagTavernTournaments));
        assert_eq!(vf.visible_world_changes.len(), 4);

        // Durnwick remains unaffected until its own missions are completed.
        assert_eq!(town_state.town(TownId::Durnwick).prosperity, BASELINE_TOWN_PROSPERITY);
        assert_eq!(town_state.average_prosperity(), 60);

        // Complete all 4 Durnwick quests.
        for quest in quests.iter().filter(|q| q.town_id == TownId::Durnwick) {
            complete_quest_with_style(
                &mut log,
                quest,
                20,
                QuestResolutionStyle::MendAndProtect,
                &mut town_state,
            );
        }

        let dw = town_state.town(TownId::Durnwick);
        assert_eq!(dw.prosperity, MAX_TOWN_PROSPERITY);
        assert_eq!(dw.merchant_discount_percent, MAX_MERCHANT_DISCOUNT_PERCENT);
        assert_eq!(dw.discounted_price(2_000), 1_700);
        assert!(town_state.has_safer_roads(TownId::Durnwick));
        assert!(dw.has_feature(WorldFeature::SaferRedridgeOreRoad));
        assert!(dw.has_feature(WorldFeature::IronhollowSignalBeacon));
        assert_eq!(town_state.all_unlocked_features().len(), 8);
        assert_eq!(town_state.average_prosperity(), 100);
    }

    #[test]
    fn town_state_rejects_wrong_town_improvement_and_is_idempotent() {
        let mut town_state = TownLivingState::new();

        // Attempting to apply a Durnwick improvement to Valenford must fail cleanly.
        let err = town_state
            .apply_improvement(TownId::Valenford, TownImprovement::OreRoadSecured)
            .unwrap_err();
        assert_eq!(
            err,
            TownStateError::ImprovementTownMismatch {
                improvement: TownImprovement::OreRoadSecured,
                expected: TownId::Durnwick,
                provided: TownId::Valenford,
            }
        );

        // Applying the same improvement twice is idempotent and never double-counts.
        let first = town_state
            .apply_improvement(TownId::Durnwick, TownImprovement::OreRoadSecured)
            .unwrap();
        assert!(first.newly_applied);
        assert_eq!(first.prosperity_before, 20);
        assert_eq!(first.prosperity_after, 40);

        let second = town_state
            .apply_improvement(TownId::Durnwick, TownImprovement::OreRoadSecured)
            .unwrap();
        assert!(!second.newly_applied);
        assert_eq!(second.prosperity_before, 40);
        assert_eq!(second.prosperity_after, 40);
        assert_eq!(second.merchant_discount_percent, first.merchant_discount_percent);
        assert!(
            (second.militia_strength_multiplier - first.militia_strength_multiplier).abs()
                < f32::EPSILON
        );
    }

    #[test]
    fn quest_log_enforces_level_gates_active_state_and_no_recompletion() {
        let quests = veldris_living_town_quests();
        let beacon_quest = quests
            .iter()
            .find(|q| q.id == "dw_ironhollow_beacon")
            .unwrap();
        let mut log = QuestLog::new();
        let mut town_state = TownLivingState::new();

        // Too low level (min_level is 19).
        assert_eq!(
            log.accept_quest(beacon_quest, 14),
            Err(QuestError::LevelTooLow {
                quest_id: "dw_ironhollow_beacon".into(),
                required: 19,
                actual: 14,
            })
        );

        // Cannot advance a quest not yet accepted.
        assert_eq!(
            log.advance_stage(
                beacon_quest,
                QuestResolutionStyle::FlankAndStrike,
                &mut town_state
            ),
            Err(QuestError::NotActive("dw_ironhollow_beacon".into()))
        );

        // Accept at Lv. 19 -> duplicate accept fails.
        log.accept_quest(beacon_quest, 19).unwrap();
        assert!(log.is_active("dw_ironhollow_beacon"));
        assert_eq!(
            log.accept_quest(beacon_quest, 19),
            Err(QuestError::AlreadyActive("dw_ironhollow_beacon".into()))
        );

        // Advance stages 0, 1, 2 -> completes on final stage.
        let s0 = log
            .advance_stage(
                beacon_quest,
                QuestResolutionStyle::VanguardShield,
                &mut town_state,
            )
            .unwrap();
        assert!(!s0.quest_completed);
        assert!(s0.town_outcome.is_none());

        let s1 = log
            .advance_stage(
                beacon_quest,
                QuestResolutionStyle::VanguardShield,
                &mut town_state,
            )
            .unwrap();
        assert!(!s1.quest_completed);

        let s2 = log
            .advance_stage(
                beacon_quest,
                QuestResolutionStyle::FlankAndStrike,
                &mut town_state,
            )
            .unwrap();
        assert!(s2.quest_completed);
        assert_eq!(s2.gold_awarded, beacon_quest.gold_reward);
        assert_eq!(s2.xp_awarded, beacon_quest.xp_reward);
        assert!(!log.is_active("dw_ironhollow_beacon"));
        assert!(log.is_completed("dw_ironhollow_beacon"));

        // Re-accepting a completed quest is rejected.
        assert_eq!(
            log.accept_quest(beacon_quest, 20),
            Err(QuestError::AlreadyCompleted("dw_ironhollow_beacon".into()))
        );
    }

    #[test]
    fn organic_playstyle_affinity_tracks_tank_dps_and_heals_accurately() {
        let quests = veldris_living_town_quests();
        let bridge = &quests[0];
        let ore_cart = &quests[1];

        // 1. Tank-leaning player
        let mut tank_log = QuestLog::new();
        let mut town_a = TownLivingState::new();
        complete_quest_with_style(
            &mut tank_log,
            bridge,
            10,
            QuestResolutionStyle::VanguardShield,
            &mut town_a,
        );
        tank_log.accept_quest(ore_cart, 10).unwrap();
        tank_log
            .advance_stage(ore_cart, QuestResolutionStyle::VanguardShield, &mut town_a)
            .unwrap();
        tank_log
            .advance_stage(ore_cart, QuestResolutionStyle::FlankAndStrike, &mut town_a)
            .unwrap();
        let fighter_branch = RoleBranchingState::new(StarterPath::BasicFighter);
        let tank_rec = fighter_branch.recommend_role(&tank_log.affinity);
        assert!(tank_rec.based_on_quest_history);
        assert_eq!(tank_rec.recommended_role, PlaystyleRole::Tank);
        assert!((tank_rec.tank_share - 0.8).abs() < 1e-5);

        // 2. DPS-leaning player
        let mut dps_log = QuestLog::new();
        let mut town_b = TownLivingState::new();
        complete_quest_with_style(
            &mut dps_log,
            bridge,
            10,
            QuestResolutionStyle::FlankAndStrike,
            &mut town_b,
        );
        let mage_branch = RoleBranchingState::new(StarterPath::BasicMage);
        let dps_rec = mage_branch.recommend_role(&dps_log.affinity);
        assert_eq!(dps_rec.recommended_role, PlaystyleRole::Dps);
        assert!((dps_rec.dps_share - 1.0).abs() < 1e-5);

        // 3. Heals-leaning player
        let mut heals_log = QuestLog::new();
        let mut town_c = TownLivingState::new();
        complete_quest_with_style(
            &mut heals_log,
            ore_cart,
            10,
            QuestResolutionStyle::MendAndProtect,
            &mut town_c,
        );
        let heals_rec = mage_branch.recommend_role(&heals_log.affinity);
        assert_eq!(heals_rec.recommended_role, PlaystyleRole::Heals);
        assert!((heals_rec.heals_share - 1.0).abs() < 1e-5);
    }

    #[test]
    fn branching_enforces_lv15_to_lv25_window_single_choice_and_class_transfer_gate() {
        let mut affinity = PlaystyleAffinity::default();
        affinity.record(QuestResolutionStyle::VanguardShield);
        affinity.record(QuestResolutionStyle::VanguardShield);
        affinity.record(QuestResolutionStyle::FlankAndStrike);

        let mut branch = RoleBranchingState::from_base_archetype(BaseArchetype::Fighter);
        assert_eq!(branch.starter_path, StarterPath::BasicFighter);
        assert!(!branch.is_class_transfer_unlocked());

        // Class transfer gate rejects before narrowing.
        assert_eq!(
            branch.require_class_transfer_gate(PlaystyleRole::Tank),
            Err(BranchingError::RoleNarrowingRequired)
        );

        // Lv. 14 is too early; Lv. 26 is past the Lv. 15-25 window.
        assert!(!RoleBranchingState::is_within_branch_window(14));
        assert!(RoleBranchingState::is_within_branch_window(15));
        assert!(RoleBranchingState::is_within_branch_window(25));
        assert!(!RoleBranchingState::is_within_branch_window(26));

        assert_eq!(
            branch.confirm_recommended_role(14, &affinity),
            Err(BranchingError::LevelTooLow {
                level: 14,
                min_level: ROLE_BRANCH_MIN_LEVEL,
            })
        );
        assert_eq!(
            branch.confirm_recommended_role(26, &affinity),
            Err(BranchingError::WindowClosed {
                level: 26,
                max_level: ROLE_BRANCH_MAX_LEVEL,
            })
        );

        // Confirm organic recommendation at Lv. 15 -> locks Tank.
        let decision = branch.confirm_recommended_role(15, &affinity).unwrap();
        assert_eq!(decision.chosen_role, PlaystyleRole::Tank);
        assert_eq!(decision.recommended_role, PlaystyleRole::Tank);
        assert!(decision.matched_recommendation);
        assert_eq!(decision.decided_at_level, 15);
        assert_eq!(decision.branch_title, "Vanguard Shieldbearer");
        assert!(branch.is_class_transfer_unlocked());

        // Attempting to change role later at Lv. 20 is rejected (once per character).
        assert_eq!(
            branch.choose_role(20, PlaystyleRole::Dps, &affinity),
            Err(BranchingError::AlreadyBranched {
                existing_role: PlaystyleRole::Tank,
                decided_at_level: 15,
            })
        );

        // Class transfer gate unlocks Tank and blocks mismatched DPS/Heals.
        assert!(branch.require_class_transfer_gate(PlaystyleRole::Tank).is_ok());
        assert_eq!(
            branch.require_class_transfer_gate(PlaystyleRole::Dps),
            Err(BranchingError::ClassTransferRoleMismatch {
                narrowed_role: PlaystyleRole::Tank,
                requested_role: PlaystyleRole::Dps,
            })
        );
    }

    #[test]
    fn player_can_consciously_choose_role_overriding_organic_recommendation() {
        let mut affinity = PlaystyleAffinity::default();
        affinity.record(QuestResolutionStyle::FlankAndStrike);
        affinity.record(QuestResolutionStyle::FlankAndStrike);
        affinity.record(QuestResolutionStyle::MendAndProtect);

        let mut mage_branch = RoleBranchingState::from_base_archetype(BaseArchetype::Mage);
        assert_eq!(
            mage_branch.starter_path.into_base_archetype(),
            BaseArchetype::Mage
        );

        // Organic history leans DPS, yet the player consciously chooses Heals at Lv. 22.
        let rec = mage_branch.recommend_role(&affinity);
        assert_eq!(rec.recommended_role, PlaystyleRole::Dps);

        let decision = mage_branch
            .choose_role(22, PlaystyleRole::Heals, &affinity)
            .unwrap();
        assert_eq!(decision.chosen_role, PlaystyleRole::Heals);
        assert_eq!(decision.recommended_role, PlaystyleRole::Dps);
        assert!(!decision.matched_recommendation);
        assert_eq!(decision.branch_title, "Sanctum Mender");
        assert!(mage_branch
            .require_class_transfer_gate(PlaystyleRole::Heals)
            .is_ok());
    }

    #[test]
    fn empty_affinity_recommendation_falls_back_gracefully() {
        let branch = RoleBranchingState::new(StarterPath::BasicFighter);
        let empty = PlaystyleAffinity::default();
        let rec = branch.recommend_role(&empty);

        assert!(!rec.based_on_quest_history);
        assert_eq!(rec.recommended_role, PlaystyleRole::Dps);
        assert_eq!(rec.tank_share, 0.0);
        assert_eq!(rec.dps_share, 0.0);
        assert_eq!(rec.heals_share, 0.0);
        assert!(!rec.rationale.is_empty());
    }

    #[test]
    fn end_to_end_living_world_campaign_valenford_and_durnwick() {
        let quests = veldris_living_town_quests();
        let mut town_state = TownLivingState::new();
        let mut log = QuestLog::new();
        let mut branch = RoleBranchingState::new(StarterPath::BasicMage);

        // Lv. 6: Repair Valenford bridge & rescue Blacksmith Torin's ore cart.
        let bridge = quests.iter().find(|q| q.id == "vf_burned_bridge").unwrap();
        let torin = quests.iter().find(|q| q.id == "dw_torin_ore_cart").unwrap();
        complete_quest_with_style(
            &mut log,
            bridge,
            6,
            QuestResolutionStyle::MendAndProtect,
            &mut town_state,
        );
        complete_quest_with_style(
            &mut log,
            torin,
            8,
            QuestResolutionStyle::MendAndProtect,
            &mut town_state,
        );

        // Lv. 16: Expose Valenford estate burglar ring & heal Durnwick wounded scouts.
        let burglars = quests.iter().find(|q| q.id == "vf_estate_burglars").unwrap();
        let scouts = quests.iter().find(|q| q.id == "dw_wounded_scouts").unwrap();
        complete_quest_with_style(
            &mut log,
            burglars,
            16,
            QuestResolutionStyle::FlankAndStrike,
            &mut town_state,
        );
        complete_quest_with_style(
            &mut log,
            scouts,
            17,
            QuestResolutionStyle::MendAndProtect,
            &mut town_state,
        );

        assert_eq!(log.completed_count(), 4);
        assert_eq!(
            log.total_gold_earned,
            bridge.gold_reward + torin.gold_reward + burglars.gold_reward + scouts.gold_reward
        );
        assert_eq!(town_state.town(TownId::Valenford).prosperity, 60);
        assert_eq!(town_state.town(TownId::Durnwick).prosperity, 60);
        assert_eq!(town_state.town(TownId::Valenford).merchant_discount_percent, 8);
        assert_eq!(town_state.town(TownId::Durnwick).merchant_discount_percent, 8);
        assert!(town_state.has_shortcut_unlocked(TownId::Valenford));
        assert!(town_state.has_safer_roads(TownId::Durnwick));

        // 9 MendAndProtect vs 3 FlankAndStrike -> recommends Heals at Lv. 18.
        let decision = branch
            .confirm_recommended_role(18, &log.affinity)
            .expect("Lv. 18 confirmation must succeed");
        assert_eq!(decision.chosen_role, PlaystyleRole::Heals);
        assert!(decision.matched_recommendation);
        assert!(branch
            .require_class_transfer_gate(PlaystyleRole::Heals)
            .is_ok());
    }

    #[test]
    fn json_roundtrip_preserves_quests_town_state_quest_log_and_branching() {
        let quests = veldris_living_town_quests();
        let mut town_state = TownLivingState::new();
        let mut log = QuestLog::new();
        let mut branch = RoleBranchingState::new(StarterPath::BasicFighter);

        complete_quest_with_style(
            &mut log,
            &quests[0],
            12,
            QuestResolutionStyle::VanguardShield,
            &mut town_state,
        );
        // Leave a second quest mid-way through stage 1 to verify active progress serialization.
        log.accept_quest(&quests[1], 15).unwrap();
        log.advance_stage(
            &quests[1],
            QuestResolutionStyle::FlankAndStrike,
            &mut town_state,
        )
        .unwrap();
        branch
            .confirm_recommended_role(17, &log.affinity)
            .unwrap();

        let quests_json = serde_json::to_string_pretty(&quests).unwrap();
        let parsed_quests: Vec<LivingTownQuest> = serde_json::from_str(&quests_json).unwrap();
        assert_eq!(parsed_quests, quests);

        let town_json = serde_json::to_string_pretty(&town_state).unwrap();
        let parsed_town: TownLivingState = serde_json::from_str(&town_json).unwrap();
        assert_eq!(parsed_town, town_state);

        let log_json = serde_json::to_string_pretty(&log).unwrap();
        let parsed_log: QuestLog = serde_json::from_str(&log_json).unwrap();
        assert_eq!(parsed_log, log);

        let branch_json = serde_json::to_string_pretty(&branch).unwrap();
        let parsed_branch: RoleBranchingState = serde_json::from_str(&branch_json).unwrap();
        assert_eq!(parsed_branch, branch);
    }
}
