//! Fate of the Future (World of Veldris) — Lv. 1–60 Gear Progression, Lv. 30+ Set Bonuses,
//! WoW × Lineage 2 Weapons & Weapon Proficiency, Zero-Safe-Floor High-Stakes Enchanting,
//! and Multi-Day Epic Raid Bosses (`gear_raid_sim`).

pub mod enchanting;
pub mod equipment;
pub mod raid_bosses;
pub mod set_bonuses;
pub mod weapons;

pub use enchanting::{
    attempt_enchant, break_chance_bps, crystals_on_break, preview_enchant_odds, CrystalGrade,
    EnchantError, EnchantOdds, EnchantOutcome, EnchantScrollSource, MAX_ENCHANT_LEVEL,
};
pub use equipment::{
    count_equipped_set_pieces, default_armor_catalog, default_weapon_catalog, tier_name_prefix,
    AcquisitionSource, ArmorPiece, ArmorSlot, ArmorWeight, StatBlock, WeaponCategory, WeaponItem,
    ALL_ARMOR_SLOTS, ALL_WEAPON_CATEGORIES, GEAR_TIER_LEVELS, SET_BONUS_START_LEVEL,
};
pub use raid_bosses::{
    default_veldris_raid_bosses, resolve_raid_boss_kill, validate_lair_entry, BossJewelDef,
    BossJewelSlot, RaidBossDef, RaidBossError, RaidBossState, RaidBossTier, RaidKillLoot,
};
pub use set_bonuses::{
    build_set_definition, evaluate_equipped_set_bonuses, set_impact_scale_bps,
    ActiveSetBonusSummary, ArmorSetDefinition, SetBonusTier,
};
pub use weapons::{
    validate_weapon_loadout, ClassWeaponArchetype, ProficiencyCombatBonus, WeaponLoadoutError,
    WeaponProficiencyLedger, MAX_WEAPON_SKILL, WEAPON_SKILL_POINTS_PER_LEVEL,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn armor_and_weapons_progress_every_3_to_5_levels_with_strict_crafting_split() {
        for pair in GEAR_TIER_LEVELS.windows(2) {
            let step = pair[1] - pair[0];
            assert!(
                (3..=5).contains(&step),
                "gear tier step {}..{} = {} outside 3..=5 range",
                pair[0],
                pair[1],
                step
            );
        }

        let armor = default_armor_catalog();
        assert_eq!(armor.len(), 15 * 3 * 5); // 225 pieces across Cloth, Leather, Plate

        // Below Lv. 30: zero set IDs; Lv. 30+: every piece belongs to a 5-piece set!
        assert!(armor
            .iter()
            .filter(|a| a.required_level < 30)
            .all(|a| a.set_id.is_none()));
        assert!(armor
            .iter()
            .filter(|a| a.required_level >= 30)
            .all(|a| a.set_id.is_some()));

        // Every piece is obtainable via drops, vendors, AND player crafting.
        for piece in &armor {
            assert!(piece.sources.contains(&AcquisitionSource::MonsterDrop));
            assert!(piece.sources.contains(&AcquisitionSource::NpcVendor));
            assert!(piece.sources.contains(&AcquisitionSource::PlayerCrafted));
        }

        let weapons = default_weapon_catalog();
        assert_eq!(weapons.len(), 15 * 13); // 195 weapons including 2H Swords, Polearms, Bows, Staves, Shields
        for w in &weapons {
            if w.category.is_wooden_ranged_or_staff() {
                assert_eq!(w.crafting_profession, "Woodworking");
            } else {
                assert_eq!(w.crafting_profession, "Blacksmithing");
            }
        }
        assert!(weapons.iter().any(|w| w.category == WeaponCategory::TwoHandSword));
        assert!(weapons.iter().any(|w| w.category == WeaponCategory::Polearm));
    }

    #[test]
    fn lv30_plus_set_bonuses_scale_incrementally_across_2_3_4_5_pieces_and_ramp_to_lv60() {
        let catalog = default_armor_catalog();

        // Lv. 25 Plate gives 0 set bonus even with all 5 pieces equipped.
        let lv25_plate: Vec<&ArmorPiece> = catalog
            .iter()
            .filter(|a| a.required_level == 25 && a.weight == ArmorWeight::Plate)
            .collect();
        assert_eq!(lv25_plate.len(), 5);
        let lv25_summary = evaluate_equipped_set_bonuses(&lv25_plate);
        assert_eq!(lv25_summary.total_bonus_stats.power_score(), 0);

        // Lv. 30 Plate scales strictly upward at 2 -> 3 -> 4 -> 5 matching pieces.
        let lv30_plate: Vec<&ArmorPiece> = catalog
            .iter()
            .filter(|a| a.required_level == 30 && a.weight == ArmorWeight::Plate)
            .collect();
        let s1 = evaluate_equipped_set_bonuses(&lv30_plate[..1]).total_bonus_stats.power_score();
        let s2 = evaluate_equipped_set_bonuses(&lv30_plate[..2]).total_bonus_stats.power_score();
        let s3 = evaluate_equipped_set_bonuses(&lv30_plate[..3]).total_bonus_stats.power_score();
        let s4 = evaluate_equipped_set_bonuses(&lv30_plate[..4]).total_bonus_stats.power_score();
        let s5 = evaluate_equipped_set_bonuses(&lv30_plate[..5]).total_bonus_stats.power_score();
        assert_eq!(s1, 0);
        assert!(s2 > 0 && s3 > s2 && s4 > s3 && s5 > s4);

        // Lv. 60 Plate 5-piece set bonus is substantially more impactful than minimal Lv. 30 bonus!
        let lv60_plate: Vec<&ArmorPiece> = catalog
            .iter()
            .filter(|a| a.required_level == 60 && a.weight == ArmorWeight::Plate)
            .collect();
        let s5_lv60 = evaluate_equipped_set_bonuses(&lv60_plate).total_bonus_stats.power_score();
        assert!(s5_lv60 >= s5 * 3);
    }

    #[test]
    fn wow_weapon_proficiency_and_l2_class_weapon_locks_work_together() {
        // Archer tied to Bow/Crossbow (+ Dagger backup, NO Shield, NO 2H Sword).
        assert!(validate_weapon_loadout(ClassWeaponArchetype::ArcherRanger, WeaponCategory::Bow, false).is_ok());
        assert!(validate_weapon_loadout(ClassWeaponArchetype::ArcherRanger, WeaponCategory::Crossbow, false).is_ok());
        assert!(ClassWeaponArchetype::ArcherRanger.satisfies_signature_weapon_lock(WeaponCategory::Bow));
        assert!(!ClassWeaponArchetype::ArcherRanger.satisfies_signature_weapon_lock(WeaponCategory::Dagger));
        assert!(validate_weapon_loadout(ClassWeaponArchetype::ArcherRanger, WeaponCategory::TwoHandSword, false).is_err());

        // Mages wield 1H Staff, 2H Staff, and Dagger (no Shield).
        assert!(validate_weapon_loadout(ClassWeaponArchetype::ArcaneMage, WeaponCategory::TwoHandStaff, false).is_ok());
        assert!(validate_weapon_loadout(ClassWeaponArchetype::ArcaneMage, WeaponCategory::OneHandStaff, false).is_ok());
        assert!(validate_weapon_loadout(ClassWeaponArchetype::ArcaneMage, WeaponCategory::Dagger, false).is_ok());
        assert!(validate_weapon_loadout(ClassWeaponArchetype::ArcaneMage, WeaponCategory::OneHandStaff, true).is_err());

        // Tanks & Armored Healers pair appropriate 1H weapons with Shields; 2H Polearm/2H Sword cannot pair with Shield.
        assert!(validate_weapon_loadout(ClassWeaponArchetype::VanguardTank, WeaponCategory::OneHandSword, true).is_ok());
        assert!(validate_weapon_loadout(ClassWeaponArchetype::ArmoredHealer, WeaponCategory::OneHandStaff, true).is_ok());
        assert!(validate_weapon_loadout(ClassWeaponArchetype::MeleeKnightLancer, WeaponCategory::Polearm, false).is_ok());
        assert!(validate_weapon_loadout(ClassWeaponArchetype::MeleeKnightLancer, WeaponCategory::Polearm, true).is_err());

        // WoW per-weapon proficiency levels up as the character uses THAT weapon.
        let mut ledger = WeaponProficiencyLedger::new();
        assert_eq!(ledger.skill_of(WeaponCategory::TwoHandSword), 1);
        let before = ledger.combat_bonus(WeaponCategory::TwoHandSword, 20);
        let gained = ledger.record_combat_usage(WeaponCategory::TwoHandSword, 20, 600);
        assert!(gained > 50);
        assert_eq!(ledger.skill_of(WeaponCategory::TwoHandSword), 100); // capped at Lv.20 * 5
        assert_eq!(ledger.skill_of(WeaponCategory::Polearm), 1); // switching weapon starts untrained!
        let after = ledger.combat_bonus(WeaponCategory::TwoHandSword, 20);
        assert!(after.hit_modifier_bps > before.hit_modifier_bps);
        assert!(after.glancing_damage_bps > before.glancing_damage_bps);
        assert!(after.crit_bonus_bps > before.crit_bonus_bps);
    }

    #[test]
    fn high_stakes_enchanting_has_zero_safe_floor_and_shatters_into_crystals() {
        // Strictly NON-ZERO break chance right at +0 -> +1, monotonically increasing!
        let mut prev_break = 0u16;
        for lv in 0..MAX_ENCHANT_LEVEL {
            let b = break_chance_bps(lv);
            assert!(b > prev_break, "break chance must rise strictly at +{lv}");
            prev_break = b;
        }
        assert!(break_chance_bps(0) > 0); // NO safe +1..+3 floor!

        // Roll 9_900 (>= 9_500 success threshold) BREAKS even a +0 -> +1 enchant into Crystals!
        let broken_at_plus_one = attempt_enchant(
            "armor_lv60_eternal_oathplate_chestguard",
            60,
            0,
            EnchantScrollSource::MonsterDrop,
            9_900,
        )
        .unwrap();
        match broken_at_plus_one {
            EnchantOutcome::BrokenIntoCrystals {
                crystal_grade,
                crystals_recovered,
                ..
            } => {
                assert_eq!(crystal_grade, CrystalGrade::SovereignCrystal);
                assert!(crystals_recovered > 0);
            }
            other => panic!("expected +0 -> +1 break on high roll, got {other:?}"),
        }

        // Roll 100 succeeds cleanly to +1.
        let ok = attempt_enchant(
            "wpn_lv60_2h_sword",
            60,
            0,
            EnchantScrollSource::CastleSiegeReward,
            100,
        )
        .unwrap();
        assert!(matches!(ok, EnchantOutcome::Succeeded { new_enchant_level: 1, .. }));
    }

    #[test]
    fn multi_day_raid_bosses_enforce_attunement_timers_and_scale_loot() {
        let bosses = default_veldris_raid_bosses();
        assert_eq!(bosses.len(), 5);

        let ash_king = bosses
            .iter()
            .find(|b| b.boss_id == "boss_ash_king_vaelor")
            .unwrap();
        assert!(ash_king.min_respawn_hours >= 192); // 8+ day timer
        assert!(ash_king.iconic_jewel.zero_pay_to_win);
        assert!(ash_king.contested_pvp_lair);

        // Unattuned player is blocked from entering Grand/Calamity Boss lair.
        let mut quests = BTreeSet::new();
        let mut items = BTreeSet::new();
        assert!(matches!(
            validate_lair_entry(ash_king, "hero_1", &quests, &items),
            Err(RaidBossError::MissingEntryQuest { .. })
        ));
        quests.insert("quest_chronicle_of_the_ash_king".into());
        assert!(matches!(
            validate_lair_entry(ash_king, "hero_1", &quests, &items),
            Err(RaidBossError::MissingLairKey { .. })
        ));
        items.insert("item_ashen_blood_ward".into());
        assert!(validate_lair_entry(ash_king, "hero_1", &quests, &items).is_ok());

        // Under-sized raid rejected; full multi-party raid succeeds and scales loot & sets multi-day respawn timer!
        let mut state = RaidBossState {
            boss_id: ash_king.boss_id.clone(),
            is_alive: true,
            last_killed_at_sec: None,
            next_spawn_at_sec: None,
            total_kills: 0,
        };
        assert!(matches!(
            resolve_raid_boss_kill(ash_king, &mut state, 1_000, 9, 100, 7),
            Err(RaidBossError::InsufficientRaidSize { .. })
        ));

        let loot = resolve_raid_boss_kill(ash_king, &mut state, 1_000, 90, 100, 12).unwrap();
        assert!(loot.iconic_jewel_dropped.is_some());
        assert!(loot.set_pieces_dropped > ash_king.base_set_piece_drops);
        assert!((ash_king.min_respawn_hours..=ash_king.max_respawn_hours).contains(&loot.next_respawn_hours));

        // Attempting to re-kill before multi-day respawn elapses is blocked.
        assert!(matches!(
            resolve_raid_boss_kill(ash_king, &mut state, 1_000 + 3600, 90, 100, 3),
            Err(RaidBossError::BossOnRespawnTimer { .. })
        ));
    }
}
