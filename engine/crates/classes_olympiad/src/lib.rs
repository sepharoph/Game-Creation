//! Authoritative 50-Class Progression, Monthly Olympiad Heroes & Top 10% Sovereign Chat
//! for **Fate of the Future (World of Veldris)**.
//!
//! Covers three interlocking progression and prestige pillars from `CLASSES.md` and `DESIGN.md`:
//! 1. [`classes`]: All 9 playable races (with standard & off-meta passives), the Lv. 1 ->
//!    Lv. 15-25 -> Lv. 35-40 -> Lv. 55-60 progression funnel, all 50 unique race-named classes,
//!    elemental/alignment magic locks, and asymmetric stat-targeted party buffs.
//! 2. [`olympiad`]: Level 60 1v1 Class-Grouped and Open Olympiad bouts, crowning up to 50
//!    distinct `(Race, ClassId)` Heroes per cycle with luminous Hero Weapons & Hero Abilities.
//! 3. [`sovereign_chat`]: *Last Kingdom*-inspired Top 10% (`ceil(0.10 * population)`) global
//!    broadcast gating for Top 10% realm players and Olympiad Heroes, with strict cooldowns and
//!    zero pay-to-win enforcement.

pub mod classes;
pub mod olympiad;
pub mod sovereign_chat;

pub use classes::{
    validate_class_catalog, Alignment, BuffStackChannel, BuffTarget, CharacterProgression,
    ClassError, ClassId, ClassRoleBadge, ClassSpec, MagicSchool, PartyBuffEntry,
    PartyBuffEvaluation, PartyBuffProfile, ProgressionStage, Race, RaceSpec, RacialPassive,
    RoleNarrowing, ALL_CLASS_SPECS, FIRST_TRANSFER_MIN_LEVEL,
    FIRST_TRANSFER_RECOMMENDED_MAX_LEVEL, MASTERY_MIN_LEVEL, MAX_LEVEL, OLYMPIAD_ELIGIBLE_LEVEL,
    RACE_SPECS, SECOND_TRANSFER_MIN_LEVEL, SECOND_TRANSFER_RECOMMENDED_MAX_LEVEL, TOTAL_CLASSES,
    TOTAL_RACES, TOTAL_RACIAL_ARCHERS, TOTAL_STEALTH_HEIST_CLASSES,
};
pub use olympiad::{
    all_fifty_hero_weapons, hero_abilities_for_class, hero_weapon_for_class, BoutOutcome,
    BoutRecord, HeroAbilitySpec, HeroWeaponSpec, OlympiadContender, OlympiadCycle,
    OlympiadError, OlympiadHero, OlympiadMatchKind, MAX_BOUT_POINT_STAKE, MIN_BOUT_POINT_STAKE,
    MIN_WINS_FOR_HERO, STARTING_OLYMPIAD_POINTS,
};
pub use sovereign_chat::{
    top_ten_percent_slot_count, RealmStandingEntry, SovereignAccessBadge, SovereignBroadcast,
    SovereignChatChannel, SovereignChatConfig, SovereignChatError, TopTenThresholdSnapshot,
    DEFAULT_HERO_COOLDOWN_SECS, DEFAULT_HISTORY_CAPACITY, DEFAULT_TOP_TEN_COOLDOWN_SECS,
    MAX_SOVEREIGN_MESSAGE_CHARS,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use world_schema::BaseArchetype;

    #[test]
    fn exact_nine_races_and_fifty_unique_classes_match_classes_md() {
        validate_class_catalog().expect("all 50 classes must pass exclusivity & uniqueness validation");

        let races = Race::all();
        assert_eq!(races.len(), 9);

        let all_classes = ClassId::all();
        assert_eq!(all_classes.len(), 50);

        let unique_ids: BTreeSet<ClassId> = all_classes.iter().copied().collect();
        let unique_names: BTreeSet<&str> = all_classes.iter().map(|c| c.name()).collect();
        assert_eq!(unique_ids.len(), 50);
        assert_eq!(unique_names.len(), 50);

        // Verify exact class counts per race from CLASSES.md:
        // Humans(6), HighElf(6), StonekinDwarf(5), IronhideOrc(5), Draken(5),
        // Brackenfolk(5), Duskborn(6), Hellbound(6), Graveborn(6) => 50.
        let expected_counts = [
            (Race::Human, Alignment::Good, 6),
            (Race::HighElf, Alignment::Good, 6),
            (Race::StonekinDwarf, Alignment::Good, 5),
            (Race::IronhideOrc, Alignment::Neutral, 5),
            (Race::Draken, Alignment::Neutral, 5),
            (Race::Brackenfolk, Alignment::Neutral, 5),
            (Race::Duskborn, Alignment::Evil, 6),
            (Race::Hellbound, Alignment::Evil, 6),
            (Race::Graveborn, Alignment::Evil, 6),
        ];

        let mut total = 0usize;
        for (race, alignment, count) in expected_counts {
            assert_eq!(race.alignment(), alignment);
            assert_eq!(race.classes().len(), count);
            assert_eq!(race.spec().class_count, count);

            // Every race has 1 standard passive and 1 off-meta quirky passive.
            let passives = race.passives();
            assert!(!passives[0].is_off_meta_quirk);
            assert!(passives[1].is_off_meta_quirk);
            total += count;
        }
        assert_eq!(total, 50);
    }

    #[test]
    fn elemental_alignment_healer_archer_and_stealth_locks_enforced() {
        // 1. Water = HighElf ONLY
        let water_users: Vec<ClassId> = ClassId::all()
            .into_iter()
            .filter(|c| c.uses_school(MagicSchool::Water))
            .collect();
        assert_eq!(
            water_users,
            vec![ClassId::Tideweaver, ClassId::SpringKeeper]
        );
        assert!(water_users.iter().all(|c| c.race() == Race::HighElf));

        // 2. Wind = Duskborn ONLY
        let wind_users: Vec<ClassId> = ClassId::all()
            .into_iter()
            .filter(|c| c.uses_school(MagicSchool::Wind))
            .collect();
        assert_eq!(wind_users, vec![ClassId::TempestHowler]);
        assert!(wind_users.iter().all(|c| c.race() == Race::Duskborn));

        // 3. Fire = Human ONLY
        let fire_users: Vec<ClassId> = ClassId::all()
            .into_iter()
            .filter(|c| c.uses_school(MagicSchool::Fire))
            .collect();
        assert_eq!(fire_users, vec![ClassId::SolarPyromancer]);
        assert!(fire_users.iter().all(|c| c.race() == Race::Human));

        // 4. Light = Good & Neutral ONLY (never Evil)
        for class_id in ClassId::all() {
            if class_id.uses_school(MagicSchool::Light) {
                assert!(
                    matches!(class_id.race().alignment(), Alignment::Good | Alignment::Neutral),
                    "{:?} must not use Light magic",
                    class_id
                );
            }
            if class_id.uses_school(MagicSchool::Dark) {
                assert!(
                    matches!(class_id.race().alignment(), Alignment::Neutral | Alignment::Evil),
                    "{:?} must not use Dark magic",
                    class_id
                );
            }
        }

        // 5. Healing = ALL 9 races have a distinct cultural healer
        let healer_races: BTreeSet<Race> = ClassId::all()
            .into_iter()
            .filter(|c| c.uses_school(MagicSchool::Healing))
            .map(|c| c.race())
            .collect();
        assert_eq!(healer_races.len(), 9);

        // 6. Exactly 5 Racial Archers (Human, HighElf, IronhideOrc, Duskborn, Graveborn)
        let archer_races: BTreeSet<Race> = ClassId::all()
            .into_iter()
            .filter(|c| c.spec().is_racial_archer)
            .map(|c| c.race())
            .collect();
        assert_eq!(
            archer_races,
            BTreeSet::from([
                Race::Human,
                Race::HighElf,
                Race::IronhideOrc,
                Race::Duskborn,
                Race::Graveborn,
            ])
        );

        // 7. Exactly 5 [STEALTH HEIST] classes
        let stealth_classes: Vec<ClassId> = ClassId::all()
            .into_iter()
            .filter(|c| c.spec().is_stealth_heist)
            .collect();
        assert_eq!(
            stealth_classes,
            vec![
                ClassId::VaultSpoiler,
                ClassId::NightBurglar,
                ClassId::NightBlade,
                ClassId::AshInfiltrator,
                ClassId::CrimsonStalker,
            ]
        );
    }

    #[test]
    fn progression_funnel_enforces_levels_race_archetype_and_role_narrowing() {
        let mut chara = CharacterProgression::new(Race::HighElf, BaseArchetype::Fighter);
        assert_eq!(chara.stage(), ProgressionStage::Starter);

        // Cannot transfer at level 10.
        chara.set_level(10).unwrap();
        assert_eq!(
            chara.perform_first_transfer(RoleNarrowing::Dps),
            Err(ClassError::FirstTransferLevelTooLow(10))
        );

        // At Lv. 18, HighElf Fighter narrows into DPS (unlocking Blade-Cantor & Starbow Sentinel).
        chara.set_level(18).unwrap();
        let unlocked = chara.perform_first_transfer(RoleNarrowing::Dps).unwrap();
        assert_eq!(unlocked.len(), 2);
        assert_eq!(chara.stage(), ProgressionStage::RoleNarrowed);

        // Cannot skip Lv. 35 for 2nd transfer.
        assert_eq!(
            chara.perform_second_transfer(ClassId::BladeCantor),
            Err(ClassError::SecondTransferLevelTooLow(18))
        );

        chara.set_level(36).unwrap();
        // Cross-race or wrong-role or wrong-base transfers are strictly rejected.
        assert!(matches!(
            chara.perform_second_transfer(ClassId::ShadowDancer),
            Err(ClassError::RaceMismatch { .. })
        ));
        assert!(matches!(
            chara.perform_second_transfer(ClassId::SilverWarder),
            Err(ClassError::NarrowedRoleMismatch { .. })
        ));
        assert!(matches!(
            chara.perform_second_transfer(ClassId::Tideweaver),
            Err(ClassError::BaseArchetypeMismatch { .. })
        ));

        // Valid HighElf Fighter -> DPS -> Blade-Cantor specialization succeeds.
        let spec = chara.perform_second_transfer(ClassId::BladeCantor).unwrap();
        assert_eq!(spec.name, "Blade-Cantor");
        assert_eq!(chara.stage(), ProgressionStage::Specialized);
        assert!(!chara.is_olympiad_eligible());

        // Capstone unlocks at Lv. 55+, Olympiad opens at Lv. 60.
        chara.set_level(55).unwrap();
        let cap = chara.unlock_mastery_capstone().unwrap();
        assert_eq!(cap, "Tide-Hymn of Silvermere");
        assert_eq!(chara.stage(), ProgressionStage::Master);
        assert!(!chara.is_olympiad_eligible());

        chara.set_level(60).unwrap();
        assert!(chara.is_olympiad_eligible());
    }

    #[test]
    fn blade_cantor_and_shadow_dancer_provide_unique_stacking_martial_support_buffs() {
        let cantor = ClassId::BladeCantor.spec();
        let dancer = ClassId::ShadowDancer.spec();

        assert!(cantor.is_martial_support);
        assert!(dancer.is_martial_support);
        assert_eq!(cantor.role_badge, ClassRoleBadge::MartialSupport);
        assert_eq!(dancer.role_badge, ClassRoleBadge::MartialSupport);
        assert_ne!(cantor.narrowed_role, RoleNarrowing::Tank);
        assert_ne!(dancer.narrowed_role, RoleNarrowing::Tank);

        // Asymmetric stat targets: Blade-Cantor = defensive/evasive Hymns; Shadow-Dancer = offensive War-Dances.
        assert_ne!(cantor.party_buff.stack_channel, dancer.party_buff.stack_channel);
        assert_eq!(cantor.party_buff.stack_channel, BuffStackChannel::SwordHymn);
        assert_eq!(dancer.party_buff.stack_channel, BuffStackChannel::WarDance);

        let mixed_party = PartyBuffEvaluation::evaluate(&[
            ClassId::BladeCantor,
            ClassId::ShadowDancer,
            ClassId::SanctumBishop,
        ]);
        assert!(mixed_party.bonus_for(BuffTarget::PhysicalDefensePercent) > 0.0);
        assert!(mixed_party.bonus_for(BuffTarget::EvasionPercent) > 0.0);
        assert!(mixed_party.bonus_for(BuffTarget::PhysicalAttackPercent) > 0.0);
        assert!(mixed_party.bonus_for(BuffTarget::CritDamagePercent) > 0.0);
        assert!(mixed_party.bonus_for(BuffTarget::Focus) > 0.0);
        assert!(mixed_party.bonus_for(BuffTarget::MaxHpPercent) > 0.0);
        assert_eq!(
            mixed_party.active_channels,
            vec![
                BuffStackChannel::SwordHymn,
                BuffStackChannel::WarDance,
                BuffStackChannel::HealerBlessing,
            ]
        );
        // Combined party covers more distinct stats than either single class alone.
        let solo_cantor = PartyBuffEvaluation::evaluate(&[ClassId::BladeCantor]);
        assert!(mixed_party.distinct_targets_covered > solo_cantor.distinct_targets_covered);
    }

    #[test]
    fn olympiad_enforces_lv60_class_grouping_and_crowns_all_50_race_class_heroes() {
        let mut cycle = OlympiadCycle::new("veldris_month_01", 1);

        // Under-level 60 and race/class mismatch rejected.
        assert!(matches!(
            cycle.register_contender("lowbie", "Lowbie", Race::Human, ClassId::OathboundPaladin, 59),
            Err(OlympiadError::LevelNotMax { .. })
        ));
        assert!(matches!(
            cycle.register_contender("wrong_race", "Vex", Race::Human, ClassId::ShadowDancer, 60),
            Err(OlympiadError::RaceClassMismatch { .. })
        ));
        // Zero Pay-to-Win: paid point injection rejected.
        assert_eq!(
            cycle.attempt_paid_point_grant("p1", 999),
            Err(OlympiadError::ZeroPayToWinViolation)
        );

        // Register 2 contenders for EVERY single one of the 50 race-classes (100 contenders total),
        // run a ClassGrouped 1v1 bout in each bracket, and verify 50 distinct Heroes are crowned!
        let all_classes = ClassId::all();
        for (idx, class_id) in all_classes.iter().enumerate() {
            let race = class_id.race();
            let a = format!("champ_a_{idx:02}");
            let b = format!("rival_b_{idx:02}");
            cycle
                .register_contender(&a, format!("Champ {}", class_id.name()), race, *class_id, 60)
                .unwrap();
            cycle
                .register_contender(&b, format!("Rival {}", class_id.name()), race, *class_id, 60)
                .unwrap();

            let bout = cycle
                .evaluate_bout(
                    OlympiadMatchKind::ClassGrouped,
                    &a,
                    &b,
                    BoutOutcome::Victory {
                        winner_id: a.clone(),
                        duration_secs: 92,
                    },
                )
                .unwrap();
            assert_eq!(bout.winner_id.as_deref(), Some(a.as_str()));
            assert_eq!(bout.points_transferred, 10);
        }

        // Cross-class ClassGrouped bout must be rejected, while Open bout succeeds.
        assert!(matches!(
            cycle.evaluate_bout(
                OlympiadMatchKind::ClassGrouped,
                "champ_a_00",
                "champ_a_07",
                BoutOutcome::Draw { duration_secs: 180 },
            ),
            Err(OlympiadError::ClassMismatchForGroupedBout { .. })
        ));
        let open_bout = cycle
            .evaluate_bout(
                OlympiadMatchKind::Open,
                "champ_a_00",
                "champ_a_07",
                BoutOutcome::Victory {
                    winner_id: "champ_a_07".to_string(),
                    duration_secs: 115,
                },
            )
            .unwrap();
        assert_eq!(open_bout.kind, OlympiadMatchKind::Open);

        let heroes = cycle.finalize_cycle().unwrap();
        assert_eq!(heroes.len(), 50);

        let weapon_names: BTreeSet<&str> =
            heroes.iter().map(|h| h.weapon.weapon_name.as_str()).collect();
        assert_eq!(weapon_names.len(), 50);

        for (idx, class_id) in all_classes.iter().enumerate() {
            let hero = cycle
                .hero_for_race_class(class_id.race(), *class_id)
                .expect("every one of 50 race-classes must have 1 Hero");
            assert_eq!(hero.player_id, format!("champ_a_{idx:02}"));
            assert!(hero.weapon.non_tradeable);
            assert!(hero.weapon.expires_with_cycle);
            assert!(hero.weapon.zero_pay_to_win);
            assert_eq!(hero.abilities.len(), 3);
        }
    }

    #[test]
    fn olympiad_hero_requires_at_least_one_win_and_breaks_ties_deterministically() {
        let mut cycle = OlympiadCycle::with_min_bouts("veldris_tiebreak", 2, 1);
        for id in ["duelist_alpha", "duelist_beta", "duelist_gamma"] {
            cycle
                .register_contender(id, id, Race::Duskborn, ClassId::ShadowDancer, 60)
                .unwrap();
        }
        // Alpha beats Gamma; Beta beats Gamma in Open => Alpha & Beta tie at 60 pts & 1 win,
        // Alpha wins tiebreak via class_grouped_bouts (1 vs 0).
        cycle
            .evaluate_bout(
                OlympiadMatchKind::ClassGrouped,
                "duelist_alpha",
                "duelist_gamma",
                BoutOutcome::Victory {
                    winner_id: "duelist_alpha".into(),
                    duration_secs: 70,
                },
            )
            .unwrap();

        // Register an Ironhide Orc opponent for Beta's Open bout.
        cycle
            .register_contender("orc_rival", "Orc", Race::IronhideOrc, ClassId::DreadTitan, 60)
            .unwrap();
        cycle
            .evaluate_bout(
                OlympiadMatchKind::Open,
                "duelist_beta",
                "orc_rival",
                BoutOutcome::Victory {
                    winner_id: "duelist_beta".into(),
                    duration_secs: 65,
                },
            )
            .unwrap();

        let heroes = cycle.finalize_cycle().unwrap();
        // Only ShadowDancer has a Hero (DreadTitan lost and has 0 wins!).
        assert_eq!(heroes.len(), 1);
        assert_eq!(heroes[0].class_id, ClassId::ShadowDancer);
        assert_eq!(heroes[0].player_id, "duelist_alpha");
        assert!(cycle.hero_for_race_class(Race::IronhideOrc, ClassId::DreadTitan).is_none());
    }

    #[test]
    fn sovereign_chat_computes_exact_top_ten_percent_threshold() {
        // Exact ceil(0.10 * N) across edge cases.
        assert_eq!(top_ten_percent_slot_count(0), 0);
        assert_eq!(top_ten_percent_slot_count(1), 1);
        assert_eq!(top_ten_percent_slot_count(9), 1);
        assert_eq!(top_ten_percent_slot_count(10), 1);
        assert_eq!(top_ten_percent_slot_count(11), 2);
        assert_eq!(top_ten_percent_slot_count(100), 10);
        assert_eq!(top_ten_percent_slot_count(25_000), 2_500);

        let mut chat = SovereignChatChannel::default();
        // Populate 21 players with scores 100, 200, ..., 2100.
        // ceil(0.10 * 21) = 3 slots -> top 3 scores are 2100, 2000, 1900 (threshold = 1900).
        for i in 1..=21u64 {
            chat.upsert_player(RealmStandingEntry {
                player_id: format!("p_{i:02}"),
                player_name: format!("Citizen {i}"),
                race: Race::Human,
                class_id: Some(ClassId::CrownMarksman),
                level: 60,
                earned_standing_score: i * 100,
                olympiad_points: 50,
            })
            .unwrap();
        }

        let snap = chat.threshold_snapshot();
        assert_eq!(snap.active_population, 21);
        assert_eq!(snap.top_ten_slots, 3);
        assert_eq!(snap.threshold_score, 1900);
        assert_eq!(
            snap.qualifying_top_ten_ids,
            vec!["p_21".to_string(), "p_20".to_string(), "p_19".to_string()]
        );

        // Rank 3 (p_19) passes; Rank 4 (p_18, score 1800) is denied.
        assert!(matches!(
            chat.evaluate_access("p_19"),
            Ok(SovereignAccessBadge::TopTenPercent { rank: 3, top_slots: 3 })
        ));
        assert!(matches!(
            chat.evaluate_access("p_18"),
            Err(SovereignChatError::AccessDenied {
                rank: 4,
                population: 21,
                top_slots: 3,
                score: 1800,
                threshold_score: 1900,
                ..
            })
        ));
    }

    #[test]
    fn sovereign_chat_allows_olympiad_heroes_enforces_cooldowns_and_blocks_p2w() {
        let mut cycle = OlympiadCycle::new("veldris_m3", 3);
        cycle
            .register_contender("hero_bone", "Veyl-Cantor", Race::Graveborn, ClassId::BoneCantor, 60)
            .unwrap();
        cycle
            .register_contender("rival_bone", "Rival", Race::Graveborn, ClassId::BoneCantor, 60)
            .unwrap();
        cycle
            .evaluate_bout(
                OlympiadMatchKind::ClassGrouped,
                "hero_bone",
                "rival_bone",
                BoutOutcome::Victory {
                    winner_id: "hero_bone".into(),
                    duration_secs: 80,
                },
            )
            .unwrap();
        cycle.finalize_cycle().unwrap();

        let mut chat = SovereignChatChannel::default();
        chat.sync_olympiad_heroes(&cycle);

        // 15 realm players; hero_bone has a modest general score (rank 15), yet gets Sovereign access via Hero crown!
        for i in 1..=14u64 {
            chat.upsert_player(RealmStandingEntry {
                player_id: format!("top_{i:02}"),
                player_name: format!("Master {i}"),
                race: Race::Human,
                class_id: Some(ClassId::SolarPyromancer),
                level: 60,
                earned_standing_score: 10_000 - i * 100,
                olympiad_points: 50,
            })
            .unwrap();
        }
        chat.upsert_player(RealmStandingEntry {
            player_id: "hero_bone".into(),
            player_name: "Veyl-Cantor".into(),
            race: Race::Graveborn,
            class_id: Some(ClassId::BoneCantor),
            level: 60,
            earned_standing_score: 100,
            olympiad_points: 60,
        })
        .unwrap();

        // Top 10% of 15 = 2 slots (top_01, top_02).
        // top_03 is denied; paid megaphone bypass is strictly forbidden.
        assert!(matches!(
            chat.send_global_message("top_03", "Buy my iron!", 1_000),
            Err(SovereignChatError::AccessDenied { .. })
        ));
        assert_eq!(
            chat.attempt_paid_broadcast_bypass("top_03"),
            Err(SovereignChatError::ZeroPayToWinViolation)
        );

        // top_01 broadcasts at t=1000 -> cooldown 60s active until t=1060.
        let b1 = chat
            .send_global_message("top_01", "Siege muster at Highspire West Gate!", 1_000)
            .unwrap();
        assert_eq!(b1.sequence, 1);
        assert_eq!(
            chat.send_global_message("top_01", "Second ping too soon", 1_045),
            Err(SovereignChatError::CooldownActive {
                player_id: "top_01".into(),
                remaining_secs: 15,
            })
        );
        let b2 = chat
            .send_global_message("top_01", "Gate breach in 2 minutes!", 1_060)
            .unwrap();
        assert_eq!(b2.sequence, 2);

        // Olympiad Hero broadcasts despite rank 15/15, with 30s Hero cooldown!
        let h1 = chat
            .send_global_message("hero_bone", "Bone-Cantor parley at Aerindel's Arch.", 2_000)
            .unwrap();
        assert!(matches!(
            h1.badge,
            SovereignAccessBadge::OlympiadHero {
                race: Race::Graveborn,
                class_id: ClassId::BoneCantor
            }
        ));
        assert_eq!(
            chat.send_global_message("hero_bone", "Echo too fast", 2_020),
            Err(SovereignChatError::CooldownActive {
                player_id: "hero_bone".into(),
                remaining_secs: 10,
            })
        );
        assert!(chat
            .send_global_message("hero_bone", "Onward!", 2_030)
            .is_ok());
    }

    #[test]
    fn json_roundtrip_and_hero_weapon_catalog_integrity() {
        let weapons = all_fifty_hero_weapons();
        assert_eq!(weapons.len(), 50);
        let names: BTreeSet<&str> = weapons.iter().map(|w| w.weapon_name.as_str()).collect();
        assert_eq!(names.len(), 50);

        let mut prog = CharacterProgression::new(Race::Duskborn, BaseArchetype::Fighter);
        prog.set_level(20).unwrap();
        prog.perform_first_transfer(RoleNarrowing::Dps).unwrap();
        prog.set_level(40).unwrap();
        prog.perform_second_transfer(ClassId::ShadowDancer).unwrap();
        prog.set_level(60).unwrap();
        prog.unlock_mastery_capstone().unwrap();

        let json = serde_json::to_string_pretty(&prog).unwrap();
        let parsed: CharacterProgression = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, prog);
        assert_eq!(Race::from_name("Dragon-Blooded"), Some(Race::Draken));
        assert_eq!(Race::from_name("Aelari"), Some(Race::HighElf));
        assert_eq!(ClassId::from_name("Blade-Cantor"), Some(ClassId::BladeCantor));
    }
}
