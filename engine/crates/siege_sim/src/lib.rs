//! Veldris Castle Siege, Alliance Diplomacy & Patron-Tax Economy Simulation.
//!
//! Models the *Lineage 2*-inspired territorial warfare and regional economic engine
//! for **Fate of the Future (World of Veldris)**:
//! 1. **10 Major Castles (7 Launch + 3 Expansion):** Paired with 80%-100% scale cities,
//!    all 10 referenced in continental lore from day one.
//! 2. **Guild & Alliance Sovereignty:** Single guilds are strictly capped at AT MOST 1 castle,
//!    while multi-guild Alliances may hold multiple castles (1 per member guild).
//! 3. **Patron-Paid Regional Economy & Protection Tax:** NPC shops, player crafters, and
//!    city Auctioneer NPCs charge patron-paid taxes (`0..=15%`) into the ruling castle's
//!    treasury, and in-town purchasable Guild Halls pay weekly town protection tax.
//! 4. **Bi-Weekly Castle & Monthly Guild Hall Sieges:** Weekend 14-day castle siege windows
//!    and 30-day conquerable Guild Hall timers with registration, gate breach, throne/altar
//!    sealing, and atomic ownership transfer.

use thiserror::Error;

pub mod alliance;
pub mod castle;
pub mod schedule;
pub mod taxes;

pub use alliance::{Alliance, Guild, GuildAllianceRegistry};
pub use castle::{
    all_castle_lore_references, castle_lore_summary, default_ten_castles, CastleLoreReference,
    CastleReleasePhase, CastleState, DEFAULT_CASTLE_GATE_HP, DEFAULT_CASTLE_TAX_RATE_PERCENT,
    MAX_CASTLE_TAX_RATE_PERCENT, MAX_CITY_SCALE_PERCENT, MIN_CASTLE_TAX_RATE_PERCENT,
    MIN_CITY_SCALE_PERCENT, THRONE_SEAL_DURATION_SEC,
};
pub use schedule::{
    advance_biweekly_siege_day, advance_monthly_hall_siege_day, is_biweekly_weekend_window_open,
    is_monthly_hall_window_open, transfer_castle_ownership, CastleCaptureOutcome,
    CastleSiegeSchedule, ConquerableHallSiege, HallCaptureOutcome, ServerTime, SiegeStatus,
    Weekday, BIWEEKLY_SIEGE_INTERVAL_DAYS, DEFAULT_HALL_GATE_HP, DEFAULT_SIEGE_DURATION_HOURS,
    DEFAULT_SIEGE_START_HOUR, HALL_ALTAR_SEAL_DURATION_SEC, MONTHLY_HALL_SIEGE_INTERVAL_DAYS,
};
pub use taxes::{
    collect_guild_hall_protection_tax, compute_guild_hall_protection_tax, compute_patron_tax,
    settle_city_trade_tax, CityTradeTaxReceipt, GuildHallKind, InTownGuildHall, PatronTaxBreakdown,
    ProtectionTaxReceipt, TradeVenue,
};

/// Errors produced across castle governance, guild alliances, taxation, and sieges.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum SiegeError {
    #[error(
        "guild '{guild_id}' already holds castle '{existing_castle_id}' and cannot hold '{attempted_castle_id}' (max 1 castle per guild)"
    )]
    GuildAlreadyHoldsCastle {
        guild_id: String,
        existing_castle_id: String,
        attempted_castle_id: String,
    },
    #[error("guild '{0}' not found")]
    GuildNotFound(String),
    #[error("guild '{0}' is already registered")]
    DuplicateGuildId(String),
    #[error("alliance '{0}' not found")]
    AllianceNotFound(String),
    #[error("alliance '{0}' already exists")]
    DuplicateAllianceId(String),
    #[error("guild '{guild_id}' already belongs to alliance '{existing_alliance_id}'")]
    GuildAlreadyInAlliance {
        guild_id: String,
        existing_alliance_id: String,
    },
    #[error("guild '{guild_id}' is not a member of alliance '{alliance_id}'")]
    GuildNotInAlliance {
        guild_id: String,
        alliance_id: String,
    },
    #[error("castle '{0}' not found")]
    CastleNotFound(String),
    #[error("castle '{castle_id}' is sealed until {release_phase:?}")]
    CastleInactive {
        castle_id: String,
        release_phase: CastleReleasePhase,
    },
    #[error("castle '{castle_id}' currently has no owning guild")]
    CastleUnowned { castle_id: String },
    #[error(
        "insufficient gold in castle '{castle_id}' treasury (available: {available}, requested: {requested})"
    )]
    InsufficientTreasuryGold {
        castle_id: String,
        available: u64,
        requested: u64,
    },
    #[error("castle treasury gold overflow")]
    GoldOverflow,
    #[error("guild hall '{hall_id}' belongs to castle '{hall_castle_id}', not '{castle_id}'")]
    GuildHallCastleMismatch {
        hall_id: String,
        hall_castle_id: String,
        castle_id: String,
    },
    #[error("siege window is closed at day {day} {hour:02}:00")]
    SiegeWindowClosed { day: u64, hour: u8 },
    #[error("siege for '{target_id}' is not currently active")]
    SiegeNotInProgress { target_id: String },
    #[error("siege for '{target_id}' is already active")]
    SiegeAlreadyInProgress { target_id: String },
    #[error("guild '{guild_id}' is already registered for siege on '{target_id}'")]
    GuildAlreadyRegisteredForSiege { guild_id: String, target_id: String },
    #[error("guild '{guild_id}' cannot register as an attacker against its own holding '{target_id}'")]
    DefenderCannotAttackOwnHolding { guild_id: String, target_id: String },
    #[error(
        "guild '{attacker_guild_id}' cannot attack allied guild '{defender_guild_id}' in alliance '{alliance_id}' for '{target_id}'"
    )]
    AllyCannotAttackAllyHolding {
        attacker_guild_id: String,
        defender_guild_id: String,
        alliance_id: String,
        target_id: String,
    },
    #[error("guild '{guild_id}' is not registered as an attacker for '{target_id}'")]
    GuildNotRegisteredAttacker { guild_id: String, target_id: String },
    #[error("castle '{castle_id}' outer gate is still intact ({remaining_gate_hp} HP remaining)")]
    GateStillIntact {
        castle_id: String,
        remaining_gate_hp: u32,
    },
    #[error(
        "throne seal on '{castle_id}' is incomplete ({progress_sec:.1}/{required_sec:.1}s)"
    )]
    ThroneSealIncomplete {
        castle_id: String,
        progress_sec: f32,
        required_sec: f32,
    },
    #[error("no attacker guild has completed sealing '{target_id}'")]
    NoSealingGuild { target_id: String },
    #[error("scheduled siege day {day} must be a Saturday or Sunday")]
    SiegeDayMustBeWeekend { day: u64 },
    #[error("invalid siege window hours (start={start_hour}, duration={duration_hours})")]
    InvalidSiegeWindow { start_hour: u8, duration_hours: u8 },
}

/// Serialize a list of castle states to plain-text JSON for AI-Agent inspection or persistence.
pub fn castles_to_json(castles: &[CastleState]) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(castles)
}

/// Deserialize a list of castle states from plain-text JSON.
pub fn castles_from_json(json: &str) -> Result<Vec<CastleState>, serde_json::Error> {
    serde_json::from_str(json)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup_guilds_and_castles() -> (Vec<CastleState>, GuildAllianceRegistry) {
        let castles = default_ten_castles();
        let mut guilds = GuildAllianceRegistry::new();
        guilds
            .register_guild(Guild::new("guild_dawn", "Order of the Dawn", "leader_aldric"))
            .unwrap();
        guilds
            .register_guild(Guild::new("guild_anvil", "Ironbrow Brotherhood", "leader_durgan"))
            .unwrap();
        guilds
            .register_guild(Guild::new("guild_sun", "Sunspire Syndicate", "leader_sora"))
            .unwrap();
        guilds
            .register_guild(Guild::new("guild_shadow", "Nyxspire Blades", "leader_vel"))
            .unwrap();
        (castles, guilds)
    }

    #[test]
    fn ten_castles_match_design_doc_seven_launch_and_three_expansion() {
        let mut castles = default_ten_castles();
        assert_eq!(castles.len(), 10);

        let active_launch: Vec<&CastleState> = castles.iter().filter(|c| c.is_active).collect();
        let sealed_expansion: Vec<&CastleState> = castles.iter().filter(|c| !c.is_active).collect();

        assert_eq!(active_launch.len(), 7);
        assert_eq!(sealed_expansion.len(), 3);

        // Verify all 7 launch pairs match DESIGN.md names, cities, and 85%-100% scale.
        let expected_launch = [
            ("highspire_citadel", "Highspire Citadel", "Valenford", 100),
            ("ironhollow_keep", "Ironhollow Keep", "Durnwick", 95),
            ("sunvault_keep", "Sunvault Keep", "Solmere", 95),
            ("thornwatch_bastion", "Thornwatch Bastion", "Elowen Reach", 90),
            ("ashencrown_fortress", "Ashencrown Fortress", "Blackwater Crossing", 90),
            ("mirrorwater_citadel", "Mirrorwater Citadel", "Lyrhaven", 90),
            ("redstone_bastion", "Redstone Bastion", "Oakhaven", 85),
        ];
        for (idx, (id, name, city, scale)) in expected_launch.iter().enumerate() {
            let c = active_launch[idx];
            assert_eq!(c.castle_id, *id);
            assert_eq!(c.name, *name);
            assert_eq!(c.adjacent_city_name, *city);
            assert_eq!(c.city_scale_percent, *scale);
            assert_eq!(c.release_phase, CastleReleasePhase::Launch);
            assert!(c.is_active);
        }

        // Verify all 3 expansion castles match DESIGN.md and start sealed.
        assert_eq!(sealed_expansion[0].castle_id, "frostspire_hold");
        assert_eq!(sealed_expansion[0].adjacent_city_name, "Karngard");
        assert_eq!(sealed_expansion[0].city_scale_percent, 85);
        assert_eq!(sealed_expansion[0].release_phase, CastleReleasePhase::Expansion1);

        assert_eq!(sealed_expansion[1].castle_id, "duskveil_citadel");
        assert_eq!(sealed_expansion[1].adjacent_city_name, "Grimhollow");
        assert_eq!(sealed_expansion[1].city_scale_percent, 80);
        assert_eq!(sealed_expansion[1].release_phase, CastleReleasePhase::Expansion2);

        assert_eq!(sealed_expansion[2].castle_id, "cinderfall_keep");
        assert_eq!(sealed_expansion[2].adjacent_city_name, "Vaelor's Anvil");
        assert_eq!(sealed_expansion[2].city_scale_percent, 80);
        assert_eq!(sealed_expansion[2].release_phase, CastleReleasePhase::Expansion3);

        // All 10 castles (including the 3 sealed expansion castles) have launch-day lore entries.
        let lore = all_castle_lore_references();
        assert_eq!(lore.len(), 10);
        for castle in &castles {
            assert!(castle_lore_summary(&castle.castle_id).is_some());
        }

        // Unlocking Expansion1 activates Frostspire Hold while leaving Expansion2 & 3 sealed.
        let unlocked_count: usize = castles
            .iter_mut()
            .map(|c| usize::from(c.unlock_if_phase_reached(CastleReleasePhase::Expansion1)))
            .sum();
        assert_eq!(unlocked_count, 1);
        assert!(castles[7].is_active);
        assert!(!castles[8].is_active);
        assert!(!castles[9].is_active);
    }

    #[test]
    fn castle_clamps_city_scale_tax_rate_and_blocks_sealed_operations() {
        let too_small = CastleState::new(
            "tiny_keep",
            "Tiny Keep",
            "Tinyville",
            42,
            CastleReleasePhase::Launch,
        );
        assert_eq!(too_small.city_scale_percent, MIN_CITY_SCALE_PERCENT);

        let too_big = CastleState::new(
            "mega_keep",
            "Mega Keep",
            "Megacity",
            200,
            CastleReleasePhase::Launch,
        )
        .with_tax_rate(99);
        assert_eq!(too_big.city_scale_percent, MAX_CITY_SCALE_PERCENT);
        assert_eq!(too_big.tax_rate_percent, MAX_CASTLE_TAX_RATE_PERCENT);

        let mut castles = default_ten_castles();
        assert_eq!(castles[0].set_tax_rate(25).unwrap(), 15);
        assert_eq!(castles[0].set_tax_rate(0).unwrap(), 0);

        // Sealed expansion castle rejects tax changes, deposits, and ownership transfer.
        let sealed = &mut castles[8];
        assert!(!sealed.is_active);
        assert_eq!(
            sealed.set_tax_rate(10).unwrap_err(),
            SiegeError::CastleInactive {
                castle_id: "duskveil_citadel".to_string(),
                release_phase: CastleReleasePhase::Expansion2,
            }
        );
        assert!(matches!(
            sealed.deposit_tax(500),
            Err(SiegeError::CastleInactive { .. })
        ));
    }

    #[test]
    fn single_guild_strictly_capped_at_one_castle_and_atomic_on_error() {
        let (mut castles, mut guilds) = setup_guilds_and_castles();

        // Guild Dawn claims Highspire Citadel.
        assert_eq!(
            transfer_castle_ownership(&mut castles[0], "guild_dawn", &mut guilds).unwrap(),
            None
        );
        assert_eq!(
            castles[0].owner_guild_id.as_deref(),
            Some("guild_dawn")
        );
        assert_eq!(
            guilds.get_guild("guild_dawn").unwrap().owned_castle_id.as_deref(),
            Some("highspire_citadel")
        );

        // Guild Anvil claims Ironhollow Keep.
        transfer_castle_ownership(&mut castles[1], "guild_anvil", &mut guilds).unwrap();

        // Guild Dawn attempts to ALSO claim Ironhollow Keep -> strictly rejected!
        let err = transfer_castle_ownership(&mut castles[1], "guild_dawn", &mut guilds).unwrap_err();
        assert_eq!(
            err,
            SiegeError::GuildAlreadyHoldsCastle {
                guild_id: "guild_dawn".to_string(),
                existing_castle_id: "highspire_citadel".to_string(),
                attempted_castle_id: "ironhollow_keep".to_string(),
            }
        );

        // Atomic guarantee: Ironhollow Keep must still belong to Guild Anvil, untouched.
        assert_eq!(
            castles[1].owner_guild_id.as_deref(),
            Some("guild_anvil")
        );
        assert_eq!(
            guilds.get_guild("guild_anvil").unwrap().owned_castle_id.as_deref(),
            Some("ironhollow_keep")
        );
    }

    #[test]
    fn alliance_can_hold_multiple_castles_one_per_member_guild() {
        let (mut castles, mut guilds) = setup_guilds_and_castles();

        guilds
            .create_alliance("crown_pact", "Crown Pact", "guild_dawn")
            .unwrap();
        guilds
            .add_guild_to_alliance("crown_pact", "guild_anvil")
            .unwrap();
        guilds
            .add_guild_to_alliance("crown_pact", "guild_sun")
            .unwrap();

        assert!(guilds.are_allied("guild_dawn", "guild_anvil"));
        assert!(!guilds.are_allied("guild_dawn", "guild_shadow"));

        // Each of the 3 allied guilds takes 1 distinct castle.
        transfer_castle_ownership(&mut castles[0], "guild_dawn", &mut guilds).unwrap();
        transfer_castle_ownership(&mut castles[1], "guild_anvil", &mut guilds).unwrap();
        transfer_castle_ownership(&mut castles[2], "guild_sun", &mut guilds).unwrap();

        let alliance_castles = guilds.alliance_castles("crown_pact").unwrap();
        assert_eq!(alliance_castles.len(), 3);
        assert_eq!(guilds.alliance_castle_count("crown_pact").unwrap(), 3);
        assert_eq!(
            alliance_castles,
            vec![
                "highspire_citadel".to_string(),
                "ironhollow_keep".to_string(),
                "sunvault_keep".to_string(),
            ]
        );

        // Still impossible for any individual guild in the alliance to hold a 2nd castle.
        assert!(matches!(
            transfer_castle_ownership(&mut castles[3], "guild_sun", &mut guilds),
            Err(SiegeError::GuildAlreadyHoldsCastle { .. })
        ));
    }

    #[test]
    fn patron_paid_tax_covers_npc_shop_crafter_and_auction_house() {
        // Pure tax formula check: 1,000g sale @ 8% -> patron pays 1,080g, seller gets 1,000g, castle gets 80g.
        let quote = compute_patron_tax(1_000, 8);
        assert_eq!(quote.sale_price, 1_000);
        assert_eq!(quote.tax_rate_percent, 8);
        assert_eq!(quote.tax_gold, 80);
        assert_eq!(quote.total_patron_paid, 1_080);
        assert_eq!(quote.seller_receives, 1_000);
        assert_eq!(quote.castle_treasury_receives, 80);

        // Half-up rounding & 15% clamp checks.
        assert_eq!(compute_patron_tax(55, 10).tax_gold, 6);
        let clamped = compute_patron_tax(1_000, 40);
        assert_eq!(clamped.tax_rate_percent, 15);
        assert_eq!(clamped.tax_gold, 150);

        // Regional competition across Valenford (Highspire @ 12%) vs Solmere (Sunvault @ 5%).
        let mut castles = default_ten_castles();
        castles[0].set_tax_rate(12).unwrap(); // Highspire Citadel / Valenford
        castles[2].set_tax_rate(5).unwrap(); // Sunvault Keep / Solmere

        let npc_receipt =
            settle_city_trade_tax(&mut castles[0], TradeVenue::NpcShop, 2_000).unwrap();
        assert_eq!(npc_receipt.breakdown.total_patron_paid, 2_240);
        assert_eq!(npc_receipt.breakdown.seller_receives, 2_000);
        assert_eq!(npc_receipt.breakdown.castle_treasury_receives, 240);

        let crafter_receipt =
            settle_city_trade_tax(&mut castles[0], TradeVenue::PlayerCrafterShop, 5_000).unwrap();
        assert_eq!(crafter_receipt.breakdown.total_patron_paid, 5_600);
        assert_eq!(crafter_receipt.breakdown.seller_receives, 5_000);
        assert_eq!(castles[0].treasury_gold, 840);

        // Auction House trade placed via Solmere's Auctioneer NPC uses Sunvault Keep's 5% tax.
        let ah_receipt =
            settle_city_trade_tax(&mut castles[2], TradeVenue::AuctionHouse, 10_000).unwrap();
        assert_eq!(ah_receipt.city_name, "Solmere");
        assert_eq!(ah_receipt.breakdown.tax_gold, 500);
        assert_eq!(ah_receipt.breakdown.total_patron_paid, 10_500);
        assert_eq!(ah_receipt.breakdown.seller_receives, 10_000);
        assert_eq!(castles[2].treasury_gold, 500);
    }

    #[test]
    fn town_protection_tax_charges_in_town_halls_and_exempts_conquerable_halls() {
        let (mut castles, mut guilds) = setup_guilds_and_castles();
        let valenford_hall = InTownGuildHall::new(
            "hall_dawn_valenford",
            "guild_sun",
            "Valenford",
            "highspire_citadel",
            GuildHallKind::InTownPurchasable,
            500_000,
        );

        // Unowned castle cannot collect protection tax for a castle-owning guild yet.
        assert_eq!(
            collect_guild_hall_protection_tax(&valenford_hall, &mut castles[0]).unwrap_err(),
            SiegeError::CastleUnowned {
                castle_id: "highspire_citadel".to_string(),
            }
        );

        // Guild Dawn conquers Highspire Citadel and sets tax to 10%.
        transfer_castle_ownership(&mut castles[0], "guild_dawn", &mut guilds).unwrap();
        castles[0].set_tax_rate(10).unwrap();

        let receipt = collect_guild_hall_protection_tax(&valenford_hall, &mut castles[0]).unwrap();
        assert_eq!(receipt.payer_guild_id, "guild_sun");
        assert_eq!(receipt.recipient_guild_id.as_deref(), Some("guild_dawn"));
        assert_eq!(receipt.tax_rate_percent, 10);
        assert_eq!(receipt.tax_gold, 50_000);
        assert_eq!(castles[0].treasury_gold, 50_000);

        // Conquerable stronghold Guild Hall is exempt from town protection tax.
        let stronghold_hall = InTownGuildHall::new(
            "hall_fortress_wild",
            "guild_shadow",
            "Valenford",
            "highspire_citadel",
            GuildHallKind::ConquerableStronghold,
            500_000,
        );
        let exempt_receipt =
            collect_guild_hall_protection_tax(&stronghold_hall, &mut castles[0]).unwrap();
        assert_eq!(exempt_receipt.tax_gold, 0);
        assert_eq!(exempt_receipt.recipient_guild_id, None);
        assert_eq!(castles[0].treasury_gold, 50_000);

        // Castle mismatch is rejected cleanly.
        assert!(matches!(
            collect_guild_hall_protection_tax(&valenford_hall, &mut castles[1]),
            Err(SiegeError::GuildHallCastleMismatch { .. })
        ));
    }

    #[test]
    fn biweekly_weekend_castle_siege_window_and_schedule_cadence() {
        assert_eq!(BIWEEKLY_SIEGE_INTERVAL_DAYS, 14);

        // Day 0 = Monday, Day 5 = Saturday, Day 6 = Sunday.
        assert_eq!(Weekday::from_epoch_day(0), Weekday::Monday);
        assert_eq!(Weekday::from_epoch_day(4), Weekday::Friday);
        assert_eq!(Weekday::from_epoch_day(5), Weekday::Saturday);
        assert_eq!(Weekday::from_epoch_day(6), Weekday::Sunday);

        // Scheduling on a weekday must fail.
        assert_eq!(
            CastleSiegeSchedule::new("highspire_citadel", 4, 18, 2).unwrap_err(),
            SiegeError::SiegeDayMustBeWeekend { day: 4 }
        );

        let schedule = CastleSiegeSchedule::new(
            "highspire_citadel",
            5,
            DEFAULT_SIEGE_START_HOUR,
            DEFAULT_SIEGE_DURATION_HOURS,
        )
        .unwrap();

        // Day 5 (Saturday) 18:30 -> open.
        assert!(schedule.is_window_open(ServerTime::new(5, 18, 30)));
        // Day 5 before 18:00 or at 20:00 -> closed.
        assert!(!schedule.is_window_open(ServerTime::new(5, 17, 59)));
        assert!(!schedule.is_window_open(ServerTime::new(5, 20, 0)));
        // Off-week Saturday (Day 12, only 7 days later) -> closed!
        assert!(!schedule.is_window_open(ServerTime::new(12, 18, 30)));
        // Bi-weekly Saturday (Day 19 = 5 + 14) -> open!
        assert!(schedule.is_window_open(ServerTime::new(19, 19, 15)));
        // Weekday (Day 14) -> closed!
        assert!(!schedule.is_window_open(ServerTime::new(14, 18, 30)));

        let next_day = advance_biweekly_siege_day(5);
        assert_eq!(next_day, 19);
        assert_eq!(Weekday::from_epoch_day(next_day), Weekday::Saturday);
    }

    #[test]
    fn full_castle_siege_registration_gate_breach_throne_seal_and_capture() {
        let (mut castles, mut guilds) = setup_guilds_and_castles();
        guilds
            .create_alliance("dawn_coalition", "Dawn Coalition", "guild_dawn")
            .unwrap();
        guilds
            .add_guild_to_alliance("dawn_coalition", "guild_anvil")
            .unwrap();

        // Guild Dawn currently owns Highspire Citadel; Guild Sun owns Sunvault Keep.
        transfer_castle_ownership(&mut castles[0], "guild_dawn", &mut guilds).unwrap();
        transfer_castle_ownership(&mut castles[2], "guild_sun", &mut guilds).unwrap();

        let mut schedule = CastleSiegeSchedule::new("highspire_citadel", 5, 18, 2).unwrap();

        // Owner and allied guild cannot register as attackers against Highspire Citadel.
        assert!(matches!(
            schedule.register_attacker("guild_dawn", &castles[0], &guilds),
            Err(SiegeError::DefenderCannotAttackOwnHolding { .. })
        ));
        assert!(matches!(
            schedule.register_attacker("guild_anvil", &castles[0], &guilds),
            Err(SiegeError::AllyCannotAttackAllyHolding { .. })
        ));

        // Guild Anvil registers as defender; Guild Shadow and Guild Sun register as attackers.
        schedule
            .register_defender("guild_anvil", &castles[0], &guilds)
            .unwrap();
        schedule
            .register_attacker("guild_shadow", &castles[0], &guilds)
            .unwrap();
        schedule
            .register_attacker("guild_sun", &castles[0], &guilds)
            .unwrap();
        assert_eq!(
            schedule.effective_defenders(&castles[0]),
            vec!["guild_dawn".to_string(), "guild_anvil".to_string()]
        );

        // Cannot start outside weekend siege window.
        assert!(matches!(
            schedule.start_siege(&mut castles[0], ServerTime::new(4, 18, 0)),
            Err(SiegeError::SiegeWindowClosed { .. })
        ));

        // Start during Saturday 18:00 window.
        schedule
            .start_siege(&mut castles[0], ServerTime::new(5, 18, 0))
            .unwrap();
        assert_eq!(schedule.status, SiegeStatus::Active);

        // Sealing throne BEFORE gate destruction fails.
        assert!(matches!(
            schedule.channel_throne_seal(&mut castles[0], "guild_shadow", 30.0),
            Err(SiegeError::GateStillIntact { .. })
        ));

        // Destroy the outer gate.
        assert_eq!(
            schedule
                .damage_castle_gate(&mut castles[0], "guild_shadow", 60_000)
                .unwrap(),
            40_000
        );
        assert_eq!(
            schedule
                .damage_castle_gate(&mut castles[0], "guild_shadow", 50_000)
                .unwrap(),
            0
        );
        assert!(castles[0].is_gate_destroyed());

        // If Guild Sun (which already holds Sunvault Keep!) channels the seal to 100%,
        // completing capture MUST STILL fail due to the 1-castle-per-guild hard cap!
        assert!(schedule
            .channel_throne_seal(&mut castles[0], "guild_sun", THRONE_SEAL_DURATION_SEC)
            .unwrap());
        assert!(matches!(
            schedule.complete_castle_siege_capture(&mut castles[0], &mut guilds),
            Err(SiegeError::GuildAlreadyHoldsCastle { .. })
        ));

        // Switching channeler to Guild Shadow resets seal progress and lets Shadow capture!
        assert!(!schedule
            .channel_throne_seal(&mut castles[0], "guild_shadow", 60.0)
            .unwrap());
        assert!(schedule
            .channel_throne_seal(&mut castles[0], "guild_shadow", 60.0)
            .unwrap());

        let outcome = schedule
            .complete_castle_siege_capture(&mut castles[0], &mut guilds)
            .unwrap();
        assert_eq!(outcome.castle_id, "highspire_citadel");
        assert_eq!(outcome.new_owner_guild_id, "guild_shadow");
        assert_eq!(outcome.previous_owner_guild_id.as_deref(), Some("guild_dawn"));
        assert_eq!(outcome.next_siege_day, 19);

        // Verify ownership transferred cleanly and defenses + schedule reset for +14 days.
        assert_eq!(
            castles[0].owner_guild_id.as_deref(),
            Some("guild_shadow")
        );
        assert_eq!(guilds.get_guild("guild_dawn").unwrap().owned_castle_id, None);
        assert_eq!(
            guilds.get_guild("guild_shadow").unwrap().owned_castle_id.as_deref(),
            Some("highspire_citadel")
        );
        assert_eq!(castles[0].gate_hp, DEFAULT_CASTLE_GATE_HP);
        assert_eq!(schedule.status, SiegeStatus::Scheduled);
        assert_eq!(schedule.next_siege_day, 19);

        // Two weeks later (Day 19), defenders hold the castle until time expires.
        schedule
            .register_attacker("guild_dawn", &castles[0], &guilds)
            .unwrap();
        schedule
            .start_siege(&mut castles[0], ServerTime::new(19, 18, 0))
            .unwrap();
        let next_after_defense = schedule.conclude_siege_defended(&mut castles[0]).unwrap();
        assert_eq!(next_after_defense, 33);
        assert_eq!(
            castles[0].owner_guild_id.as_deref(),
            Some("guild_shadow")
        );
    }

    #[test]
    fn monthly_conquerable_guild_hall_siege_cadence_and_capture() {
        assert_eq!(MONTHLY_HALL_SIEGE_INTERVAL_DAYS, 30);

        let (_, guilds) = setup_guilds_and_castles();
        let mut hall = ConquerableHallSiege::new(
            "hall_crimson_bastion",
            "Crimson Keep Hall",
            "Redridge",
            10,
            19,
            2,
        )
        .unwrap();

        // Day 24 (14 days later) is NOT a monthly hall siege window.
        assert!(!hall.is_window_open(ServerTime::new(24, 19, 0)));
        // Day 10 and Day 40 (30 days later) ARE open at 19:00..21:00.
        assert!(hall.is_window_open(ServerTime::new(10, 19, 30)));
        assert!(hall.is_window_open(ServerTime::new(40, 20, 45)));

        hall.register_attacker("guild_anvil", &guilds).unwrap();
        hall.start_siege(ServerTime::new(10, 19, 0)).unwrap();

        assert_eq!(
            hall.damage_hall_gate("guild_anvil", DEFAULT_HALL_GATE_HP)
                .unwrap(),
            0
        );
        assert!(hall
            .channel_altar_seal("guild_anvil", HALL_ALTAR_SEAL_DURATION_SEC)
            .unwrap());

        let outcome = hall.complete_hall_capture().unwrap();
        assert_eq!(outcome.hall_id, "hall_crimson_bastion");
        assert_eq!(outcome.new_owner_guild_id, "guild_anvil");
        assert_eq!(outcome.previous_owner_guild_id, None);
        assert_eq!(outcome.next_siege_day, 40);
        assert_eq!(hall.owner_guild_id.as_deref(), Some("guild_anvil"));
        assert_eq!(hall.gate_hp, DEFAULT_HALL_GATE_HP);
        assert_eq!(hall.status, SiegeStatus::Scheduled);
    }

    #[test]
    fn serde_json_roundtrip_for_castles_alliances_and_schedules() {
        let (castles, guilds) = setup_guilds_and_castles();
        let castles_json = castles_to_json(&castles).unwrap();
        let parsed_castles = castles_from_json(&castles_json).unwrap();
        assert_eq!(parsed_castles, castles);

        let guilds_json = serde_json::to_string(&guilds).unwrap();
        let parsed_guilds: GuildAllianceRegistry = serde_json::from_str(&guilds_json).unwrap();
        assert_eq!(parsed_guilds, guilds);

        let schedule = CastleSiegeSchedule::new("highspire_citadel", 5, 18, 2).unwrap();
        let sched_json = serde_json::to_string(&schedule).unwrap();
        let parsed_sched: CastleSiegeSchedule = serde_json::from_str(&sched_json).unwrap();
        assert_eq!(parsed_sched, schedule);
    }
}
