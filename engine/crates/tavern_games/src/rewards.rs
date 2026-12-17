//! Time-Proportional In-Game Currency Payouts Calibrated to the Veldris Economy.
//!
//! Reference economic anchors in the World of Veldris:
//! - Militia Watch hire / minor patrol upkeep: ~500g
//! - Town Banker safe-zone cap: 10,000g
//! - Starter Cottage estate: 15,000g–25,000g
//!
//! Rewards strictly pay the **winning side** only (`loser_gold = 0`) using
//! active match duration clamped to anti-AFK / anti-stall bounds, plus a small
//! round-progress bonus and a modest rank prestige multiplier (`1.00..=1.25`).
//! Zero pay-to-win items or real-money shortcuts exist.

use crate::elo::{named_rank, rank_tier, RankTier, TavernGameKind};
use serde::{Deserialize, Serialize};

/// Matches shorter than 60 seconds are treated as AFK/instant-abandon (0 gold).
pub const ANTI_AFK_MIN_MATCH_SECONDS: u32 = 60;

/// Minimum and maximum active-time reward window for `CardTournament` (8–55 minutes).
pub const CARD_TOURNAMENT_MIN_SECONDS: u32 = 8 * 60;
pub const CARD_TOURNAMENT_MAX_SECONDS: u32 = 55 * 60;
pub const CARD_TOURNAMENT_GOLD_PER_MIN: u64 = 55;
pub const CARD_TOURNAMENT_ROUND_BONUS: u64 = 125;
pub const CARD_TOURNAMENT_MAX_BONUS_ROUNDS: u32 = 4;

/// Minimum and maximum active-time reward window for `LaneBattle5v5` (10–45 minutes).
pub const LANE_BATTLE_MIN_SECONDS: u32 = 10 * 60;
pub const LANE_BATTLE_MAX_SECONDS: u32 = 45 * 60;
pub const LANE_BATTLE_GOLD_PER_MIN: u64 = 50;
pub const LANE_BATTLE_ROUND_BONUS: u64 = 60;
pub const LANE_BATTLE_MAX_BONUS_ROUNDS: u32 = 3;

/// Minimum and maximum active-time reward window for `MedievalSkirmish6v6` (6–25 minutes).
pub const SKIRMISH_MIN_SECONDS: u32 = 6 * 60;
pub const SKIRMISH_MAX_SECONDS: u32 = 25 * 60;
pub const SKIRMISH_GOLD_PER_MIN: u64 = 55;
pub const SKIRMISH_ROUND_BONUS: u64 = 25;
pub const SKIRMISH_MAX_BONUS_ROUNDS: u32 = 7;

/// Minimum tier prestige multiplier (`1.00x`, stored in basis points).
pub const MIN_PRESTIGE_MULTIPLIER_BPS: u32 = 10_000;

/// Maximum tier prestige multiplier (`1.25x`, stored in basis points).
pub const MAX_PRESTIGE_MULTIPLIER_BPS: u32 = 12_500;

/// Per-game timing bounds and base gold rates preventing stall-farming inflation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameEconomyWindow {
    pub game: TavernGameKind,
    pub min_active_seconds: u32,
    pub max_active_seconds: u32,
    pub gold_per_minute: u64,
    pub bonus_per_round_won: u64,
    pub max_bonus_rounds: u32,
}

/// Returns the calibrated anti-stall economy window for `game`.
pub const fn economy_window(game: TavernGameKind) -> GameEconomyWindow {
    match game {
        TavernGameKind::CardTournament => GameEconomyWindow {
            game,
            min_active_seconds: CARD_TOURNAMENT_MIN_SECONDS,
            max_active_seconds: CARD_TOURNAMENT_MAX_SECONDS,
            gold_per_minute: CARD_TOURNAMENT_GOLD_PER_MIN,
            bonus_per_round_won: CARD_TOURNAMENT_ROUND_BONUS,
            max_bonus_rounds: CARD_TOURNAMENT_MAX_BONUS_ROUNDS,
        },
        TavernGameKind::LaneBattle5v5 => GameEconomyWindow {
            game,
            min_active_seconds: LANE_BATTLE_MIN_SECONDS,
            max_active_seconds: LANE_BATTLE_MAX_SECONDS,
            gold_per_minute: LANE_BATTLE_GOLD_PER_MIN,
            bonus_per_round_won: LANE_BATTLE_ROUND_BONUS,
            max_bonus_rounds: LANE_BATTLE_MAX_BONUS_ROUNDS,
        },
        TavernGameKind::MedievalSkirmish6v6 => GameEconomyWindow {
            game,
            min_active_seconds: SKIRMISH_MIN_SECONDS,
            max_active_seconds: SKIRMISH_MAX_SECONDS,
            gold_per_minute: SKIRMISH_GOLD_PER_MIN,
            bonus_per_round_won: SKIRMISH_ROUND_BONUS,
            max_bonus_rounds: SKIRMISH_MAX_BONUS_ROUNDS,
        },
    }
}

/// Returns the tier prestige multiplier in basis points (`10_000 = 1.00x`, `12_500 = 1.25x`).
pub const fn tier_prestige_multiplier_bps(elo: i32) -> u32 {
    match rank_tier(elo) {
        RankTier::Tier1Novice => 10_000,
        RankTier::Tier2Initiate => 10_400,
        RankTier::Tier3Adept => 10_800,
        RankTier::Tier4Silver => 11_200,
        RankTier::Tier5Gilded => 11_600,
        RankTier::Tier6Mythril => 12_000,
        RankTier::Tier7Sovereign => 12_500,
    }
}

/// Returns the tier prestige multiplier as a floating-point factor in `1.00..=1.25`.
pub fn tier_prestige_multiplier(elo: i32) -> f64 {
    tier_prestige_multiplier_bps(elo) as f64 / 10_000.0
}

/// Full breakdown of a winning side's in-game currency reward.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RewardPayout {
    pub game: TavernGameKind,
    pub winner_gold: u64,
    pub loser_gold: u64,
    pub base_time_gold: u64,
    pub round_bonus_gold: u64,
    pub prestige_multiplier_bps: u32,
    pub rank_tier: RankTier,
    pub rank_title: String,
    pub raw_duration_seconds: u32,
    pub effective_seconds: u32,
    pub rounds_counted: u32,
    pub was_anti_afk_blocked: bool,
    pub was_anti_stall_clamped: bool,
    pub zero_pay_to_win: bool,
}

impl RewardPayout {
    /// Returns the applied prestige multiplier (`1.00..=1.25`).
    pub fn prestige_multiplier(&self) -> f64 {
        self.prestige_multiplier_bps as f64 / 10_000.0
    }
}

/// Computes the time-calibrated in-game gold payout per winning player.
///
/// - Matches under `60` seconds pay `0` gold (`was_anti_afk_blocked = true`).
/// - Active durations are clamped between each mode's `[min, max]` window to
///   prevent stall-farming inflation while rewarding legitimate fast victories.
/// - Losers always receive `0` gold (`loser_gold = 0`).
pub fn compute_winner_payout(
    game: TavernGameKind,
    duration_seconds: u32,
    winner_elo: i32,
    rounds_won: u32,
) -> RewardPayout {
    let window = economy_window(game);
    let tier = rank_tier(winner_elo);
    let rank_title = named_rank(game, winner_elo).to_string();
    let prestige_multiplier_bps = tier_prestige_multiplier_bps(winner_elo);

    if duration_seconds < ANTI_AFK_MIN_MATCH_SECONDS {
        return RewardPayout {
            game,
            winner_gold: 0,
            loser_gold: 0,
            base_time_gold: 0,
            round_bonus_gold: 0,
            prestige_multiplier_bps,
            rank_tier: tier,
            rank_title,
            raw_duration_seconds: duration_seconds,
            effective_seconds: 0,
            rounds_counted: 0,
            was_anti_afk_blocked: true,
            was_anti_stall_clamped: false,
            zero_pay_to_win: true,
        };
    }

    // Strictly proportional to actual active match time (never upward-clamped to min_active_seconds,
    // which would allow 60-second collusion matches to print 8-10 minute payouts).
    let effective_seconds = duration_seconds.min(window.max_active_seconds);
    let was_anti_stall_clamped = duration_seconds > window.max_active_seconds;
    let base_time_gold = (effective_seconds as u64 * window.gold_per_minute) / 60;
    let rounds_counted = rounds_won.min(window.max_bonus_rounds);
    let round_bonus_gold = rounds_counted as u64 * window.bonus_per_round_won;

    let subtotal = base_time_gold + round_bonus_gold;
    let winner_gold = (subtotal * prestige_multiplier_bps as u64 + 5_000) / 10_000;

    RewardPayout {
        game,
        winner_gold,
        loser_gold: 0,
        base_time_gold,
        round_bonus_gold,
        prestige_multiplier_bps,
        rank_tier: tier,
        rank_title,
        raw_duration_seconds: duration_seconds,
        effective_seconds,
        rounds_counted,
        was_anti_afk_blocked: false,
        was_anti_stall_clamped,
        zero_pay_to_win: true,
    }
}
