//! Veldris Housing, Hard-Capped Town Banker, Hidden-Tier Henchmen & Lockpicking Simulation.
//!
//! Enforces the locked architectural rules:
//! 1. Safe-zone Town Bankers are hard-capped at 10,000 gold and 40 item slots.
//! 2. Player Estates, Guild Halls, and Castle Vaults hold unlimited-gold Physical Safes
//!    that physically expand in 3D space as wealth grows, constrained by room floor area.
//! 3. 4 tiers of Estate Henchmen hide their true tier until combat begins (anti-scouting),
//!    with Arcane Sentinels revealing Basic stealth and Shadow-Bane Elites revealing Master stealth.
//! 4. Server-authoritative Skyrim-style lockpicking keeps `sweet_spot_deg` strictly private
//!    and issues instant criminal flags + Karma penalties on pick break or failed estate intrusion.

pub mod banker;
pub mod estate;
pub mod henchmen;
pub mod lockpick;

pub use banker::{
    BankerError, StoredItem, TownBankAccount, BANKER_GOLD_CAP, BANKER_ITEM_SLOT_CAP,
};
pub use estate::{Estate, EstateError, PhysicalSafe, PropertyKind, MIN_LORE_BOOK_PAGES};
pub use henchmen::{
    HenchmanStats, HenchmanTier, HiredHenchman, InfiltrationOutcome, PublicHenchmanView,
    StealthTier, AMBUSH_KARMA_PENALTY, UNREVEALED_GUARD_DISPLAY_NAME,
};
pub use lockpick::{
    LockDifficulty, LockpickFeedback, LockpickSession, LOCKPICK_FAIL_KARMA_PENALTY,
    PICK_MAX_DURABILITY, UNLOCK_TENSION_THRESHOLD,
};

use world_schema::PvpFlagState;

/// Apply an estate-robbery or lockpick-failure criminal Karma penalty to a player's
/// `world_schema::PvpFlagState`, immediately marking them Chaotic (Red) per Q1a = A.
pub fn apply_criminal_karma(current_state: PvpFlagState, karma_penalty: u32) -> PvpFlagState {
    if karma_penalty == 0 {
        return current_state;
    }
    match current_state {
        PvpFlagState::Chaotic { karma, pk_count } => PvpFlagState::Chaotic {
            karma: karma.saturating_add(karma_penalty),
            pk_count,
        },
        PvpFlagState::Neutral | PvpFlagState::Flagged { .. } => PvpFlagState::Chaotic {
            karma: karma_penalty,
            pk_count: 0,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use world_schema::LoreBook;

    fn sample_lore_book(id: &str, page_count: usize) -> LoreBook {
        LoreBook {
            id: id.to_string(),
            title: format!("Chronicle {id}"),
            author: "Archivist Halen".to_string(),
            era_years_ago: 420,
            region_tag: "Valenford".to_string(),
            quest_clue_tag: Some("vault_cipher".to_string()),
            pages: (1..=page_count)
                .map(|p| format!("Page {p} of {id}"))
                .collect(),
        }
    }

    #[test]
    fn banker_enforces_strict_10k_gold_cap_and_withdrawals() {
        let mut bank = TownBankAccount::new("player_aria");
        assert_eq!(bank.remaining_gold_capacity(), BANKER_GOLD_CAP);
        assert_eq!(BANKER_GOLD_CAP, 10_000);

        assert_eq!(bank.deposit_gold(6_500).unwrap(), 6_500);
        assert_eq!(bank.remaining_gold_capacity(), 3_500);

        // Exceeding 10,000g must fail cleanly without mutating balance.
        let err = bank.deposit_gold(3_501).unwrap_err();
        assert_eq!(
            err,
            BankerError::GoldCapExceeded {
                current: 6_500,
                attempted_add: 3_501,
                cap: 10_000,
            }
        );
        assert_eq!(bank.gold, 6_500);

        // Exact cap deposit succeeds.
        assert_eq!(bank.deposit_gold(3_500).unwrap(), 10_000);
        assert_eq!(bank.remaining_gold_capacity(), 0);

        // Overflow deposit is also rejected cleanly.
        assert!(matches!(
            bank.deposit_gold(u64::MAX),
            Err(BankerError::GoldCapExceeded { .. })
        ));

        // Withdrawals work and reject over-withdrawal.
        assert_eq!(bank.withdraw_gold(4_000).unwrap(), 6_000);
        assert_eq!(
            bank.withdraw_gold(6_001).unwrap_err(),
            BankerError::InsufficientGold {
                available: 6_000,
                requested: 6_001,
            }
        );
    }

    #[test]
    fn banker_enforces_strict_40_item_slot_cap() {
        let mut bank = TownBankAccount::new("player_durn");
        assert_eq!(BANKER_ITEM_SLOT_CAP, 40);
        assert_eq!(bank.remaining_item_slots(), 40);

        for i in 0..40 {
            let count = bank
                .deposit_item(StoredItem::new(format!("ore_{i}"), "Iron Ingot", 5))
                .unwrap();
            assert_eq!(count, i + 1);
        }
        assert_eq!(bank.remaining_item_slots(), 0);

        // 41st item must be rejected.
        let err = bank
            .deposit_item(StoredItem::new("ore_40", "Iron Ingot", 1))
            .unwrap_err();
        assert_eq!(
            err,
            BankerError::ItemSlotCapExceeded {
                current: 40,
                cap: 40,
            }
        );

        // Withdrawing an item frees a slot; missing item returns ItemNotFound.
        let removed = bank.withdraw_item("ore_12").unwrap();
        assert_eq!(removed.item_id, "ore_12");
        assert_eq!(bank.remaining_item_slots(), 1);
        assert_eq!(
            bank.withdraw_item("ore_12").unwrap_err(),
            BankerError::ItemNotFound("ore_12".to_string())
        );

        // Now a new item fits in the freed slot.
        assert_eq!(
            bank.deposit_item(StoredItem::new("gem_1", "Sapphire", 1))
                .unwrap(),
            40
        );
    }

    #[test]
    fn physical_safe_scales_monotonically_and_respects_property_room_limits() {
        let mut cottage = Estate::new("est_1", "owner_kael", PropertyKind::Cottage);
        let initial_footprint = cottage.safe.safe_footprint_m2();
        let initial_scale = cottage.safe.safe_scale_3d();

        // 50,000g exceeds town banker 5x over, yet fits inside a starter Cottage.
        cottage.deposit_gold(50_000).unwrap();
        let bigger_footprint = cottage.safe.safe_footprint_m2();
        let bigger_scale = cottage.safe.safe_scale_3d();
        assert!(bigger_footprint > initial_footprint);
        assert!(bigger_scale[0] > initial_scale[0]);
        assert!(bigger_scale[1] > initial_scale[1]);
        assert!(bigger_scale[2] > initial_scale[2]);

        // Depositing a massive fortune overflows Cottage room capacity.
        let err = cottage.deposit_gold(500_000).unwrap_err();
        assert!(matches!(
            err,
            EstateError::SafeExceedsRoomCapacity {
                property_kind: PropertyKind::Cottage,
                ..
            }
        ));
        // Failed deposit leaves safe gold unchanged.
        assert_eq!(cottage.safe.gold, 50_000);

        // Larger properties support progressively huge fortunes.
        let mut townhouse = Estate::new("est_2", "owner_kael", PropertyKind::Townhouse);
        townhouse.deposit_gold(1_000_000).unwrap();

        let mut manor = Estate::new("est_3", "owner_kael", PropertyKind::Manor);
        manor.deposit_gold(10_000_000).unwrap();

        let mut guild_hall = Estate::new("est_4", "guild_leader", PropertyKind::PurchasableGuildHall)
            .with_guild("iron_crown")
            .with_adjacent_castle("highspire_citadel", 0.12);
        guild_hall.deposit_gold(100_000_000).unwrap();
        assert_eq!(guild_hall.weekly_protection_tax_due(500_000), 60_000);

        let mut conquer_hall =
            Estate::new("est_5", "guild_leader", PropertyKind::ConquerableGuildHall);
        conquer_hall.deposit_gold(300_000_000).unwrap();
        assert_eq!(conquer_hall.weekly_protection_tax_due(500_000), 0);

        let mut castle = Estate::new("est_6", "king_valen", PropertyKind::CastleVault);
        castle.deposit_gold(2_000_000_000).unwrap();

        // Property tiers scale monotonically in room area, henchmen, and bookshelves.
        let tiers = [
            PropertyKind::Cottage,
            PropertyKind::Townhouse,
            PropertyKind::Manor,
            PropertyKind::PurchasableGuildHall,
            PropertyKind::ConquerableGuildHall,
            PropertyKind::CastleVault,
        ];
        for pair in tiers.windows(2) {
            assert!(pair[1].max_safe_footprint_m2() > pair[0].max_safe_footprint_m2());
            assert!(pair[1].max_henchman_slots() > pair[0].max_henchman_slots());
            assert!(pair[1].bookshelf_capacity() > pair[0].bookshelf_capacity());
        }
    }

    #[test]
    fn estate_bookshelves_enforce_10_page_minimum_and_capacity() {
        let mut cottage = Estate::new("est_lib", "scholar", PropertyKind::Cottage);

        let pamphlet = sample_lore_book("short_note", 9);
        assert!(matches!(
            cottage.shelve_lore_book(&pamphlet),
            Err(EstateError::LoreBookTooShort {
                page_count: 9,
                min_pages: 10,
                ..
            })
        ));

        for i in 0..PropertyKind::Cottage.bookshelf_capacity() {
            let book = sample_lore_book(&format!("tome_{i}"), 12);
            assert_eq!(cottage.shelve_lore_book(&book).unwrap(), i + 1);
        }

        // Duplicate rejected
        let dup = sample_lore_book("tome_0", 12);
        assert_eq!(
            cottage.shelve_lore_book(&dup).unwrap_err(),
            EstateError::BookAlreadyShelved("tome_0".to_string())
        );

        // Overflow rejected
        let extra = sample_lore_book("tome_overflow", 15);
        assert!(matches!(
            cottage.shelve_lore_book(&extra),
            Err(EstateError::BookshelfFull {
                current: 15,
                max: 15
            })
        ));
    }

    #[test]
    fn henchman_tier_stats_match_locked_specification() {
        let m = HenchmanTier::MilitiaWatch.stats();
        assert_eq!(
            (m.hire_cost, m.daily_upkeep, m.max_hp, m.attack, m.detects_stealth),
            (500, 50, 180, 18, StealthTier::None)
        );

        let v = HenchmanTier::VeteranMercenary.stats();
        assert_eq!(
            (v.hire_cost, v.daily_upkeep, v.max_hp, v.attack, v.detects_stealth),
            (2_500, 250, 420, 42, StealthTier::None)
        );

        let a = HenchmanTier::ArcaneSentinel.stats();
        assert_eq!(
            (a.hire_cost, a.daily_upkeep, a.max_hp, a.attack, a.detects_stealth),
            (12_000, 1_200, 650, 65, StealthTier::Basic)
        );

        let s = HenchmanTier::ShadowBaneElite.stats();
        assert_eq!(
            (s.hire_cost, s.daily_upkeep, s.max_hp, s.attack, s.detects_stealth),
            (45_000, 4_500, 1_100, 105, StealthTier::Master)
        );
    }

    #[test]
    fn henchmen_never_leak_tier_to_outsiders_before_combat() {
        let mut manor = Estate::new("manor_01", "lord_ren", PropertyKind::Manor);
        manor.add_co_owner("lady_sara");
        assert_eq!(
            manor
                .hire_henchman("g_militia", HenchmanTier::MilitiaWatch)
                .unwrap(),
            500
        );
        assert_eq!(
            manor
                .hire_henchman("g_shadow", HenchmanTier::ShadowBaneElite)
                .unwrap(),
            45_000
        );
        assert_eq!(manor.total_daily_henchman_upkeep(), 4_550);

        // Outsider scouting before combat MUST see generic "Estate Guard" and None tier/stats.
        let scout_view = manor.inspect_guards("scout_vex", false);
        assert_eq!(scout_view.len(), 2);
        for g in &scout_view {
            assert_eq!(g.display_name, UNREVEALED_GUARD_DISPLAY_NAME);
            assert!(!g.tier_revealed);
            assert_eq!(g.revealed_tier, None);
            assert_eq!(g.revealed_stats, None);
        }
        // Serialized payload sent over wire must not leak any tier name.
        let wire_json = serde_json::to_string(&scout_view).unwrap();
        assert!(!wire_json.contains("ShadowBaneElite"));
        assert!(!wire_json.contains("MilitiaWatch"));
        assert!(!wire_json.contains("1100"));

        // Owner and co-owner see full real tiers.
        let owner_view = manor.inspect_guards("lord_ren", false);
        assert!(owner_view.iter().all(|g| g.tier_revealed));
        assert_eq!(owner_view[1].revealed_tier, Some(HenchmanTier::ShadowBaneElite));

        let co_owner_view = manor.inspect_guards("lady_sara", false);
        assert!(co_owner_view.iter().all(|g| g.tier_revealed));

        // Active combat reveals tiers even to an outsider.
        let combat_view = manor.inspect_guards("scout_vex", true);
        assert!(combat_view.iter().all(|g| g.tier_revealed));
        assert_eq!(
            combat_view[1].revealed_tier,
            Some(HenchmanTier::ShadowBaneElite)
        );
    }

    #[test]
    fn infiltration_stealth_detection_and_criminal_ambush_rules() {
        // 1. Estate with MilitiaWatch + VeteranMercenary catches unstealthed, misses Basic stealth.
        let mut townhouse = Estate::new("th_1", "merchant", PropertyKind::Townhouse);
        townhouse
            .hire_henchman("g1", HenchmanTier::MilitiaWatch)
            .unwrap();
        townhouse
            .hire_henchman("g2", HenchmanTier::VeteranMercenary)
            .unwrap();

        let basic_sneak = townhouse.evaluate_infiltration("rogue_1", StealthTier::Basic, 50);
        assert_eq!(
            basic_sneak,
            InfiltrationOutcome::Undetected {
                active_guard_count: 2
            }
        );
        assert!(!townhouse.in_combat);
        // Tiers still hidden after undetected infiltration!
        assert!(townhouse
            .inspect_guards("rogue_1", false)
            .iter()
            .all(|g| !g.tier_revealed && g.revealed_tier.is_none()));

        let unstealthed = townhouse.evaluate_infiltration("bandit_1", StealthTier::None, 0);
        match unstealthed {
            InfiltrationOutcome::Ambushed {
                revealed_guards,
                criminal_flag_triggered,
                karma_penalty,
            } => {
                assert_eq!(revealed_guards.len(), 2);
                assert!(criminal_flag_triggered);
                assert_eq!(karma_penalty, 250);
            }
            other => panic!("expected Ambushed, got {other:?}"),
        }
        assert!(townhouse.in_combat);

        // 2. ArcaneSentinel reveals Basic stealth, but misses Master stealth.
        let mut manor = Estate::new("m_1", "archmage", PropertyKind::Manor);
        manor
            .hire_henchman("arc_1", HenchmanTier::ArcaneSentinel)
            .unwrap();

        assert_eq!(
            manor.evaluate_infiltration("assassin_master", StealthTier::Master, 70),
            InfiltrationOutcome::Undetected {
                active_guard_count: 1
            }
        );

        let caught_basic = manor.evaluate_infiltration("thief_basic", StealthTier::Basic, 65);
        match caught_basic {
            InfiltrationOutcome::Ambushed {
                revealed_guards,
                criminal_flag_triggered,
                karma_penalty,
            } => {
                assert_eq!(revealed_guards.len(), 1);
                assert_eq!(
                    revealed_guards[0].revealed_tier,
                    Some(HenchmanTier::ArcaneSentinel)
                );
                assert!(criminal_flag_triggered);
                assert_eq!(karma_penalty, 250);
            }
            other => panic!("expected Ambushed by ArcaneSentinel, got {other:?}"),
        }
        // Engaged intruder sees that guard revealed, while an uninvolved bystander still does not!
        assert_eq!(
            manor.inspect_guards("thief_basic", false)[0].revealed_tier,
            Some(HenchmanTier::ArcaneSentinel)
        );
        assert_eq!(
            manor.inspect_guards("unrelated_scout", false)[0].revealed_tier,
            None
        );

        // 3. ShadowBaneElite reveals Master stealth!
        let mut castle = Estate::new("c_1", "sovereign", PropertyKind::CastleVault);
        castle
            .hire_henchman("sb_1", HenchmanTier::ShadowBaneElite)
            .unwrap();

        let caught_master = castle.evaluate_infiltration("assassin_master", StealthTier::Master, 95);
        match caught_master {
            InfiltrationOutcome::Ambushed {
                revealed_guards,
                criminal_flag_triggered,
                karma_penalty,
            } => {
                assert_eq!(revealed_guards.len(), 1);
                assert_eq!(
                    revealed_guards[0].revealed_tier,
                    Some(HenchmanTier::ShadowBaneElite)
                );
                assert!(criminal_flag_triggered);
                assert_eq!(karma_penalty, 250);
            }
            other => panic!("expected Ambushed by ShadowBaneElite, got {other:?}"),
        }
    }

    #[test]
    fn skyrim_lockpicking_hides_sweet_spot_unlocks_and_flags_on_break() {
        let mut session = LockpickSession::new(LockDifficulty::Masterwork, 123.5);

        // sweet_spot_deg MUST NEVER serialize over the wire!
        let json = serde_json::to_string(&session).unwrap();
        assert!(!json.contains("sweet_spot"));
        assert!(!json.contains("123.5"));

        // Probing gently inside sweet spot rotates smoothly without unlocking or snapping.
        let probe = session.attempt_turn(125.0, 0.50, 40);
        assert!(!probe.unlocked);
        assert!(!probe.pick_broke);
        assert!(!probe.resistance_hit);
        assert!((probe.rotation_progress - 0.50).abs() < 1e-5);
        assert_eq!(probe.pick_durability, PICK_MAX_DURABILITY);

        // Turning >= 0.85 inside sweet spot unlocks!
        let open = session.attempt_turn(124.0, 0.90, 40);
        assert!(open.unlocked);
        assert_eq!(open.rotation_progress, 1.0);
        assert!(!open.criminal_flag_triggered);
        assert_eq!(open.karma_penalty, 0);

        // Forcing far away from sweet spot damages durability until pick breaks & triggers criminal flag!
        let mut hard_session = LockpickSession::new(LockDifficulty::Reinforced, 140.0);
        let mut broke_feedback = None;
        for _ in 0..10 {
            let fb = hard_session.attempt_turn(10.0, 1.0, 10);
            assert!(!fb.unlocked);
            assert!(fb.resistance_hit);
            if fb.pick_broke {
                broke_feedback = Some(fb);
                break;
            }
        }
        let broke = broke_feedback.expect("pick must snap when forced far from sweet spot");
        assert_eq!(broke.pick_durability, 0.0);
        assert!(broke.alarm_triggered);
        assert!(broke.criminal_flag_triggered);
        assert_eq!(broke.karma_penalty, 200);

        // Explicit fail_attempt_alarm immediately triggers instant criminal flag + 200 Karma.
        let mut forced = LockpickSession::from_seed(LockDifficulty::GrandVault, 999);
        let alarm = forced.fail_attempt_alarm();
        assert!(alarm.pick_broke);
        assert!(alarm.alarm_triggered);
        assert!(alarm.criminal_flag_triggered);
        assert_eq!(alarm.karma_penalty, 200);

        // Karma helper transitions Neutral -> Chaotic cleanly.
        let chaotic = apply_criminal_karma(PvpFlagState::Neutral, alarm.karma_penalty);
        assert_eq!(
            chaotic,
            PvpFlagState::Chaotic {
                karma: 200,
                pk_count: 0
            }
        );
        let stacked = apply_criminal_karma(chaotic, AMBUSH_KARMA_PENALTY);
        assert_eq!(
            stacked,
            PvpFlagState::Chaotic {
                karma: 450,
                pk_count: 0
            }
        );
    }

    #[test]
    fn estate_enforces_henchman_slot_limits_and_safe_item_withdrawals() {
        let mut cottage = Estate::new("cot_9", "owner_1", PropertyKind::Cottage);
        cottage
            .hire_henchman("g1", HenchmanTier::MilitiaWatch)
            .unwrap();
        assert_eq!(
            cottage
                .hire_henchman("g1", HenchmanTier::VeteranMercenary)
                .unwrap_err(),
            EstateError::DuplicateGuardId("g1".to_string())
        );
        cottage
            .hire_henchman("g2", HenchmanTier::ArcaneSentinel)
            .unwrap();
        assert_eq!(
            cottage
                .hire_henchman("g3", HenchmanTier::ShadowBaneElite)
                .unwrap_err(),
            EstateError::HenchmanSlotsFull { current: 2, max: 2 }
        );

        // Safe withdrawal shrinks footprint and item storage works cleanly.
        cottage.deposit_gold(80_000).unwrap();
        let full_fp = cottage.safe.safe_footprint_m2();
        cottage.withdraw_gold(70_000).unwrap();
        assert!(cottage.safe.safe_footprint_m2() < full_fp);
        assert!(matches!(
            cottage.withdraw_gold(10_001),
            Err(EstateError::InsufficientSafeGold {
                available: 10_000,
                requested: 10_001
            })
        ));

        cottage.deposit_item(StoredItem::new("relic_1", "Crown Shard", 1));
        assert_eq!(cottage.withdraw_item("relic_1").unwrap().name, "Crown Shard");
        assert_eq!(
            cottage.withdraw_item("relic_1").unwrap_err(),
            EstateError::ItemNotFound("relic_1".to_string())
        );
    }

    #[test]
    fn lockpicking_skill_widens_tolerance_and_mitigates_stress() {
        let mut novice = LockpickSession::new(LockDifficulty::Sturdy, 90.0);
        let mut master = LockpickSession::new(LockDifficulty::Sturdy, 90.0);

        // Angle 112.0 is 22 deg away from sweet spot: outside Sturdy base tolerance (15 deg),
        // but inside skill 80 tolerance (15 + 9.6 = 24.6 deg).
        let novice_fb = novice.attempt_turn(112.0, 0.90, 0);
        let master_fb = master.attempt_turn(112.0, 0.90, 80);
        assert!(!novice_fb.unlocked);
        assert!(novice_fb.pick_durability < PICK_MAX_DURABILITY);
        assert!(master_fb.unlocked);
        assert_eq!(master_fb.pick_durability, PICK_MAX_DURABILITY);

        // Fresh pick resets durability after snap while preserving attempt history.
        let mut sess = LockpickSession::new(LockDifficulty::GrandVault, 150.0);
        sess.fail_attempt_alarm();
        assert_eq!(sess.pick_durability, 0.0);
        sess.insert_fresh_pick();
        assert_eq!(sess.pick_durability, PICK_MAX_DURABILITY);
        assert!(sess.alarm_triggered);
    }
}
