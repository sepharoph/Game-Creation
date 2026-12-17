//! Chess-Style ELO Ratings, Fantasy Named Ranks, and Tiered Matchmaking for Veldris Tavern Games.
//!
//! Each Tavern mini-game (`CardTournament`, `LaneBattle5v5`, `MedievalSkirmish6v6`)
//! maintains a strictly isolated rating track starting at `5000` ELO with 7
//! game-specific fantasy rank tiers, adaptive K-factors (`40` / `32` / `24`),
//! 1v1 and team-average ELO updates, and expanding-window tiered matchmaking.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Starting rating for every player in each independent Tavern game mode.
pub const STARTING_ELO: i32 = 5000;

/// Absolute floor below which a player's ELO can never drop.
pub const MIN_ELO: i32 = 1000;

/// Number of completed games below which a player receives the provisional K-factor (`40`).
pub const PROVISIONAL_GAMES_THRESHOLD: u32 = 10;

/// ELO threshold at or above which high-tier stability (`K = 24`) applies after provisional games.
pub const HIGH_TIER_ELO_THRESHOLD: i32 = 5800;

/// Provisional K-factor for players with fewer than `10` completed games.
pub const K_FACTOR_PROVISIONAL: f64 = 40.0;

/// Standard K-factor for established players below `5800` ELO.
pub const K_FACTOR_STANDARD: f64 = 32.0;

/// High-tier K-factor for established players at or above `5800` ELO.
pub const K_FACTOR_HIGH_TIER: f64 = 24.0;

/// Initial symmetric matchmaking ELO tolerance (`±150`) when a player enters queue.
pub const INITIAL_MATCHMAKING_WINDOW: i32 = 150;

/// ELO window expansion increment (`+50`) granted for each 15-second wait interval.
pub const MATCHMAKING_WINDOW_STEP: i32 = 50;

/// Seconds waited per matchmaking window expansion step.
pub const MATCHMAKING_STEP_INTERVAL_SECS: u32 = 15;

/// Maximum matchmaking ELO window (`±600`) to prevent dead queues while preserving balance.
pub const MAX_MATCHMAKING_WINDOW: i32 = 600;

/// Distinct ranked Tavern mini-games with isolated ELO ladders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TavernGameKind {
    CardTournament,
    LaneBattle5v5,
    MedievalSkirmish6v6,
}

impl TavernGameKind {
    /// Returns all three Tavern mini-game kinds in canonical order.
    pub const fn all() -> [Self; 3] {
        [
            Self::CardTournament,
            Self::LaneBattle5v5,
            Self::MedievalSkirmish6v6,
        ]
    }

    /// Standard number of players per side for this game mode.
    pub const fn team_size(self) -> usize {
        match self {
            Self::CardTournament => 1,
            Self::LaneBattle5v5 => 5,
            Self::MedievalSkirmish6v6 => 6,
        }
    }
}

/// Seven shared ELO bracket tiers mapped to unique fantasy titles per Tavern game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RankTier {
    /// `< 4200` ELO
    Tier1Novice,
    /// `4200..=4599` ELO
    Tier2Initiate,
    /// `4600..=4999` ELO
    Tier3Adept,
    /// `5000..=5399` ELO (starting tier at `5000` ELO)
    Tier4Silver,
    /// `5400..=5799` ELO
    Tier5Gilded,
    /// `5800..=6199` ELO
    Tier6Mythril,
    /// `6200+` ELO
    Tier7Sovereign,
}

impl RankTier {
    /// Resolves the `RankTier` corresponding to an ELO rating.
    pub const fn from_elo(elo: i32) -> Self {
        if elo < 4200 {
            Self::Tier1Novice
        } else if elo < 4600 {
            Self::Tier2Initiate
        } else if elo < 5000 {
            Self::Tier3Adept
        } else if elo < 5400 {
            Self::Tier4Silver
        } else if elo < 5800 {
            Self::Tier5Gilded
        } else if elo < 6200 {
            Self::Tier6Mythril
        } else {
            Self::Tier7Sovereign
        }
    }

    /// Returns the unique fantasy-themed rank name for this tier in `game`.
    pub const fn named_rank(self, game: TavernGameKind) -> &'static str {
        match (game, self) {
            (TavernGameKind::CardTournament, Self::Tier1Novice) => "Tavern Novice",
            (TavernGameKind::CardTournament, Self::Tier2Initiate) => "Copper Scribe",
            (TavernGameKind::CardTournament, Self::Tier3Adept) => "Iron Dealer",
            (TavernGameKind::CardTournament, Self::Tier4Silver) => "Silver Chronicler",
            (TavernGameKind::CardTournament, Self::Tier5Gilded) => "Gilded Archivist",
            (TavernGameKind::CardTournament, Self::Tier6Mythril) => "Mythril Oracle",
            (TavernGameKind::CardTournament, Self::Tier7Sovereign) => "Grand Archon of the Table",

            (TavernGameKind::LaneBattle5v5, Self::Tier1Novice) => "Ash Scout",
            (TavernGameKind::LaneBattle5v5, Self::Tier2Initiate) => "Iron Vanguard",
            (TavernGameKind::LaneBattle5v5, Self::Tier3Adept) => "Bronze Tactician",
            (TavernGameKind::LaneBattle5v5, Self::Tier4Silver) => "Silver Commander",
            (TavernGameKind::LaneBattle5v5, Self::Tier5Gilded) => "Golden Warlord",
            (TavernGameKind::LaneBattle5v5, Self::Tier6Mythril) => "Mythril Strategos",
            (TavernGameKind::LaneBattle5v5, Self::Tier7Sovereign) => "Sovereign General",

            (TavernGameKind::MedievalSkirmish6v6, Self::Tier1Novice) => "Straw-Target Recruit",
            (TavernGameKind::MedievalSkirmish6v6, Self::Tier2Initiate) => "Fletcher's Hand",
            (TavernGameKind::MedievalSkirmish6v6, Self::Tier3Adept) => "Quiver-Guard",
            (TavernGameKind::MedievalSkirmish6v6, Self::Tier4Silver) => "Silver Marksman",
            (TavernGameKind::MedievalSkirmish6v6, Self::Tier5Gilded) => "Gilded Deadeye",
            (TavernGameKind::MedievalSkirmish6v6, Self::Tier6Mythril) => "Mythril Longbow",
            (TavernGameKind::MedievalSkirmish6v6, Self::Tier7Sovereign) => "Phantom Sovereign",
        }
    }
}

/// Resolves the `RankTier` for an ELO value.
pub const fn rank_tier(elo: i32) -> RankTier {
    RankTier::from_elo(elo)
}

/// Returns the fantasy-themed named rank string for `game` at `elo`.
pub const fn named_rank(game: TavernGameKind, elo: i32) -> &'static str {
    RankTier::from_elo(elo).named_rank(game)
}

/// Computes the standard Chess ELO expected score of player A (`rating_a`) against player B (`rating_b`).
pub fn expected_score(rating_a: i32, rating_b: i32) -> f64 {
    1.0 / (1.0 + 10.0_f64.powf((rating_b - rating_a) as f64 / 400.0))
}

/// Computes the adaptive Chess K-factor based on games played and current ELO.
///
/// - `K = 40` for provisional players (`games_played < 10`)
/// - `K = 24` for established high-tier players (`elo >= 5800`)
/// - `K = 32` for all other established players
pub const fn adaptive_k_factor(elo: i32, games_played: u32) -> f64 {
    if games_played < PROVISIONAL_GAMES_THRESHOLD {
        K_FACTOR_PROVISIONAL
    } else if elo >= HIGH_TIER_ELO_THRESHOLD {
        K_FACTOR_HIGH_TIER
    } else {
        K_FACTOR_STANDARD
    }
}

/// Match result from a player's or team's perspective.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchOutcome {
    Win,
    Loss,
    Draw,
}

impl MatchOutcome {
    /// Numeric Chess score (`1.0` win, `0.5` draw, `0.0` loss).
    pub const fn score(self) -> f64 {
        match self {
            Self::Win => 1.0,
            Self::Draw => 0.5,
            Self::Loss => 0.0,
        }
    }

    /// Opposing perspective of this outcome.
    pub const fn inverse(self) -> Self {
        match self {
            Self::Win => Self::Loss,
            Self::Draw => Self::Draw,
            Self::Loss => Self::Win,
        }
    }
}

/// Isolated rating track for a single Tavern mini-game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameRating {
    pub elo: i32,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub games_played: u32,
    pub peak_elo: i32,
}

impl Default for GameRating {
    fn default() -> Self {
        Self {
            elo: STARTING_ELO,
            wins: 0,
            losses: 0,
            draws: 0,
            games_played: 0,
            peak_elo: STARTING_ELO,
        }
    }
}

impl GameRating {
    /// Creates a fresh rating starting at `STARTING_ELO` (`5000`).
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a rating initialized to a specific ELO (clamped at `MIN_ELO`).
    pub fn with_elo(elo: i32) -> Self {
        let clamped = elo.max(MIN_ELO);
        Self {
            elo: clamped,
            wins: 0,
            losses: 0,
            draws: 0,
            games_played: 0,
            peak_elo: clamped,
        }
    }

    /// Applies one completed match against `opponent_elo`, returning `(elo_before, elo_after, k_used)`.
    pub fn apply_match(&mut self, opponent_elo: i32, outcome: MatchOutcome) -> (i32, i32, u32) {
        self.apply_team_match(self.elo, opponent_elo, outcome)
    }

    /// Applies one team match using `own_team_avg` vs `opponent_team_avg` for expected win probability,
    /// preventing mixed-skill premade ELO distortion while preserving each player's adaptive K-factor.
    pub fn apply_team_match(
        &mut self,
        own_team_avg: i32,
        opponent_team_avg: i32,
        outcome: MatchOutcome,
    ) -> (i32, i32, u32) {
        let elo_before = self.elo;
        let k = adaptive_k_factor(elo_before, self.games_played);
        let expected = expected_score(own_team_avg, opponent_team_avg);
        let raw_delta = (k * (outcome.score() - expected)).round() as i32;
        let elo_after = (elo_before + raw_delta).max(MIN_ELO);

        self.elo = elo_after;
        self.games_played += 1;
        match outcome {
            MatchOutcome::Win => self.wins += 1,
            MatchOutcome::Loss => self.losses += 1,
            MatchOutcome::Draw => self.draws += 1,
        }
        if elo_after > self.peak_elo {
            self.peak_elo = elo_after;
        }

        (elo_before, elo_after, k as u32)
    }
}

/// Complete per-player rating profile isolating all three Tavern mini-game ladders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerTavernRatings {
    pub player_id: String,
    pub card_tournament: GameRating,
    pub lane_battle_5v5: GameRating,
    pub medieval_skirmish_6v6: GameRating,
}

impl PlayerTavernRatings {
    /// Creates a new player profile with `5000` starting ELO in every game.
    pub fn new(player_id: impl Into<String>) -> Self {
        Self {
            player_id: player_id.into(),
            card_tournament: GameRating::new(),
            lane_battle_5v5: GameRating::new(),
            medieval_skirmish_6v6: GameRating::new(),
        }
    }

    /// Returns an immutable reference to the rating track for `game`.
    pub fn rating(&self, game: TavernGameKind) -> &GameRating {
        match game {
            TavernGameKind::CardTournament => &self.card_tournament,
            TavernGameKind::LaneBattle5v5 => &self.lane_battle_5v5,
            TavernGameKind::MedievalSkirmish6v6 => &self.medieval_skirmish_6v6,
        }
    }

    /// Returns a mutable reference to the rating track for `game`.
    pub fn rating_mut(&mut self, game: TavernGameKind) -> &mut GameRating {
        match game {
            TavernGameKind::CardTournament => &mut self.card_tournament,
            TavernGameKind::LaneBattle5v5 => &mut self.lane_battle_5v5,
            TavernGameKind::MedievalSkirmish6v6 => &mut self.medieval_skirmish_6v6,
        }
    }

    /// Current `RankTier` for `game`.
    pub fn rank_tier(&self, game: TavernGameKind) -> RankTier {
        rank_tier(self.rating(game).elo)
    }

    /// Current fantasy rank title for `game`.
    pub fn named_rank(&self, game: TavernGameKind) -> &'static str {
        named_rank(game, self.rating(game).elo)
    }
}

/// Summary of an individual player's ELO transition from a single match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EloDeltaReport {
    pub player_id: String,
    pub game: TavernGameKind,
    pub elo_before: i32,
    pub elo_after: i32,
    pub delta: i32,
    pub k_factor: u32,
    pub rank_before: String,
    pub rank_after: String,
}

/// Summary of a team match's opposing average ELOs and all member rating updates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamEloResult {
    pub game: TavernGameKind,
    pub team_a_avg_elo_before: i32,
    pub team_b_avg_elo_before: i32,
    pub team_a_updates: Vec<EloDeltaReport>,
    pub team_b_updates: Vec<EloDeltaReport>,
}

/// Errors produced by ELO rating updates or matchmaking queue operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum EloError {
    #[error("player_id cannot be empty")]
    EmptyPlayerId,
    #[error("duplicate player '{0}' in match or queue")]
    DuplicatePlayer(String),
    #[error("cannot compute team ELO for an empty team")]
    EmptyTeam,
    #[error("team size mismatch for {game:?}: expected {expected} players per side, got {team_a} vs {team_b}")]
    InvalidTeamSize {
        game: TavernGameKind,
        expected: usize,
        team_a: usize,
        team_b: usize,
    },
}

/// Computes the rounded arithmetic mean ELO for a slice of ratings.
pub fn average_elo(elos: &[i32]) -> Result<i32, EloError> {
    if elos.is_empty() {
        return Err(EloError::EmptyTeam);
    }
    let sum: i64 = elos.iter().map(|&e| e as i64).sum();
    Ok((sum as f64 / elos.len() as f64).round() as i32)
}

fn validate_distinct_players<'a>(
    ids: impl IntoIterator<Item = &'a str>,
) -> Result<(), EloError> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if id.trim().is_empty() {
            return Err(EloError::EmptyPlayerId);
        }
        if !seen.insert(id) {
            return Err(EloError::DuplicatePlayer(id.to_string()));
        }
    }
    Ok(())
}

fn build_delta_report(
    player_id: &str,
    game: TavernGameKind,
    elo_before: i32,
    elo_after: i32,
    k_factor: u32,
) -> EloDeltaReport {
    EloDeltaReport {
        player_id: player_id.to_string(),
        game,
        elo_before,
        elo_after,
        delta: elo_after - elo_before,
        k_factor,
        rank_before: named_rank(game, elo_before).to_string(),
        rank_after: named_rank(game, elo_after).to_string(),
    }
}

/// Updates two players' ratings in `game` using true 1v1 Chess ELO math.
pub fn update_1v1(
    player_a: &mut PlayerTavernRatings,
    player_b: &mut PlayerTavernRatings,
    game: TavernGameKind,
    outcome_for_a: MatchOutcome,
) -> Result<(EloDeltaReport, EloDeltaReport), EloError> {
    validate_distinct_players([player_a.player_id.as_str(), player_b.player_id.as_str()])?;

    let elo_a_before = player_a.rating(game).elo;
    let elo_b_before = player_b.rating(game).elo;

    let (a_before, a_after, a_k) = player_a
        .rating_mut(game)
        .apply_match(elo_b_before, outcome_for_a);
    let (b_before, b_after, b_k) = player_b
        .rating_mut(game)
        .apply_match(elo_a_before, outcome_for_a.inverse());

    Ok((
        build_delta_report(&player_a.player_id, game, a_before, a_after, a_k),
        build_delta_report(&player_b.player_id, game, b_before, b_after, b_k),
    ))
}

/// Updates every member of two opposing teams using the opposing team's average ELO.
pub fn update_team_match(
    team_a: &mut [PlayerTavernRatings],
    team_b: &mut [PlayerTavernRatings],
    game: TavernGameKind,
    outcome_for_a: MatchOutcome,
) -> Result<TeamEloResult, EloError> {
    let expected = game.team_size();
    if team_a.len() != expected || team_b.len() != expected {
        return Err(EloError::InvalidTeamSize {
            game,
            expected,
            team_a: team_a.len(),
            team_b: team_b.len(),
        });
    }

    validate_distinct_players(
        team_a
            .iter()
            .chain(team_b.iter())
            .map(|p| p.player_id.as_str()),
    )?;

    let team_a_elos: Vec<i32> = team_a.iter().map(|p| p.rating(game).elo).collect();
    let team_b_elos: Vec<i32> = team_b.iter().map(|p| p.rating(game).elo).collect();
    let team_a_avg = average_elo(&team_a_elos)?;
    let team_b_avg = average_elo(&team_b_elos)?;

    let team_a_updates = team_a
        .iter_mut()
        .map(|player| {
            let (before, after, k) = player.rating_mut(game).apply_match(team_b_avg, outcome_for_a);
            build_delta_report(&player.player_id, game, before, after, k)
        })
        .collect();

    let team_b_updates = team_b
        .iter_mut()
        .map(|player| {
            let (before, after, k) = player
                .rating_mut(game)
                .apply_match(team_a_avg, outcome_for_a.inverse());
            build_delta_report(&player.player_id, game, before, after, k)
        })
        .collect();

    Ok(TeamEloResult {
        game,
        team_a_avg_elo_before: team_a_avg,
        team_b_avg_elo_before: team_b_avg,
        team_a_updates,
        team_b_updates,
    })
}

/// Persistent multi-player ELO registry tracking isolated ladders per `TavernGameKind`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TavernEloRegistry {
    players: BTreeMap<String, PlayerTavernRatings>,
}

impl TavernEloRegistry {
    /// Creates an empty Tavern ELO registry.
    pub fn new() -> Self {
        Self {
            players: BTreeMap::new(),
        }
    }

    /// Returns a player's full rating profile if registered.
    pub fn get(&self, player_id: &str) -> Option<&PlayerTavernRatings> {
        self.players.get(player_id)
    }

    /// Returns a player's current ELO for `game` (defaults to `STARTING_ELO` if unseen).
    pub fn elo_of(&self, player_id: &str, game: TavernGameKind) -> i32 {
        self.players
            .get(player_id)
            .map(|r| r.rating(game).elo)
            .unwrap_or(STARTING_ELO)
    }

    /// Returns a mutable reference to `player_id`'s ratings, creating a `5000` ELO entry if absent.
    pub fn get_or_create_mut(
        &mut self,
        player_id: &str,
    ) -> Result<&mut PlayerTavernRatings, EloError> {
        if player_id.trim().is_empty() {
            return Err(EloError::EmptyPlayerId);
        }
        Ok(self
            .players
            .entry(player_id.to_string())
            .or_insert_with(|| PlayerTavernRatings::new(player_id)))
    }

    /// Records a 1v1 match outcome in `game`, creating default `5000` ELO profiles if needed.
    pub fn record_1v1(
        &mut self,
        game: TavernGameKind,
        player_a_id: &str,
        player_b_id: &str,
        outcome_for_a: MatchOutcome,
    ) -> Result<(EloDeltaReport, EloDeltaReport), EloError> {
        validate_distinct_players([player_a_id, player_b_id])?;
        let elo_a_before = self.get_or_create_mut(player_a_id)?.rating(game).elo;
        let elo_b_before = self.get_or_create_mut(player_b_id)?.rating(game).elo;

        let (a_before, a_after, a_k) = self
            .get_or_create_mut(player_a_id)?
            .rating_mut(game)
            .apply_match(elo_b_before, outcome_for_a);
        let (b_before, b_after, b_k) = self
            .get_or_create_mut(player_b_id)?
            .rating_mut(game)
            .apply_match(elo_a_before, outcome_for_a.inverse());

        Ok((
            build_delta_report(player_a_id, game, a_before, a_after, a_k),
            build_delta_report(player_b_id, game, b_before, b_after, b_k),
        ))
    }

    /// Records a team match outcome in `game` using opposing team average ELOs.
    pub fn record_team_match(
        &mut self,
        game: TavernGameKind,
        team_a_ids: &[String],
        team_b_ids: &[String],
        outcome_for_a: MatchOutcome,
    ) -> Result<TeamEloResult, EloError> {
        let expected = game.team_size();
        if team_a_ids.len() != expected || team_b_ids.len() != expected {
            return Err(EloError::InvalidTeamSize {
                game,
                expected,
                team_a: team_a_ids.len(),
                team_b: team_b_ids.len(),
            });
        }
        validate_distinct_players(team_a_ids.iter().chain(team_b_ids.iter()).map(String::as_str))?;

        let mut team_a_elos = Vec::with_capacity(team_a_ids.len());
        for pid in team_a_ids {
            team_a_elos.push(self.get_or_create_mut(pid)?.rating(game).elo);
        }
        let mut team_b_elos = Vec::with_capacity(team_b_ids.len());
        for pid in team_b_ids {
            team_b_elos.push(self.get_or_create_mut(pid)?.rating(game).elo);
        }

        let team_a_avg = average_elo(&team_a_elos)?;
        let team_b_avg = average_elo(&team_b_elos)?;

        let mut team_a_updates = Vec::with_capacity(team_a_ids.len());
        for pid in team_a_ids {
            let (before, after, k) = self
                .get_or_create_mut(pid)?
                .rating_mut(game)
                .apply_team_match(team_a_avg, team_b_avg, outcome_for_a);
            team_a_updates.push(build_delta_report(pid, game, before, after, k));
        }

        let mut team_b_updates = Vec::with_capacity(team_b_ids.len());
        for pid in team_b_ids {
            let (before, after, k) = self
                .get_or_create_mut(pid)?
                .rating_mut(game)
                .apply_team_match(team_b_avg, team_a_avg, outcome_for_a.inverse());
            team_b_updates.push(build_delta_report(pid, game, before, after, k));
        }

        Ok(TeamEloResult {
            game,
            team_a_avg_elo_before: team_a_avg,
            team_b_avg_elo_before: team_b_avg,
            team_a_updates,
            team_b_updates,
        })
    }

    /// Total number of tracked player profiles.
    pub fn player_count(&self) -> usize {
        self.players.len()
    }
}

/// Player entry waiting inside `TieredMatchmaker`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedPlayer {
    pub player_id: String,
    pub game: TavernGameKind,
    pub elo: i32,
    pub waited_seconds: u32,
}

/// Balanced match formed by `TieredMatchmaker`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchedTeams {
    pub game: TavernGameKind,
    pub team_a: Vec<QueuedPlayer>,
    pub team_b: Vec<QueuedPlayer>,
    pub team_a_avg_elo: i32,
    pub team_b_avg_elo: i32,
    pub max_elo_spread: i32,
}

/// Balanced ELO-tiered matchmaking queue for all three Tavern mini-games.
///
/// Starts at `±150` ELO and expands by `+50` per `15` seconds waited up to `±600`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TieredMatchmaker {
    queues: BTreeMap<TavernGameKind, Vec<QueuedPlayer>>,
}

impl TieredMatchmaker {
    /// Creates an empty tiered matchmaker.
    pub fn new() -> Self {
        Self {
            queues: BTreeMap::new(),
        }
    }

    /// Allowed ELO window (`±150` initially, `+50` per `15s` waited, capped at `±600`).
    pub fn allowed_elo_window(waited_seconds: u32) -> i32 {
        let steps = (waited_seconds / MATCHMAKING_STEP_INTERVAL_SECS) as i32;
        (INITIAL_MATCHMAKING_WINDOW + steps.saturating_mul(MATCHMAKING_WINDOW_STEP))
            .min(MAX_MATCHMAKING_WINDOW)
    }

    /// Enqueues `player_id` into `game` at their current `elo` and wait duration.
    pub fn enqueue(
        &mut self,
        player_id: impl Into<String>,
        game: TavernGameKind,
        elo: i32,
        waited_seconds: u32,
    ) -> Result<(), EloError> {
        let player_id = player_id.into();
        if player_id.trim().is_empty() {
            return Err(EloError::EmptyPlayerId);
        }
        let queue = self.queues.entry(game).or_default();
        if queue.iter().any(|q| q.player_id == player_id) {
            return Err(EloError::DuplicatePlayer(player_id));
        }
        queue.push(QueuedPlayer {
            player_id,
            game,
            elo: elo.max(MIN_ELO),
            waited_seconds,
        });
        Ok(())
    }

    /// Enqueues `player_id` reading their `game`-specific ELO from `registry`.
    pub fn enqueue_from_registry(
        &mut self,
        player_id: impl Into<String>,
        game: TavernGameKind,
        registry: &TavernEloRegistry,
        waited_seconds: u32,
    ) -> Result<(), EloError> {
        let player_id = player_id.into();
        let elo = registry.elo_of(&player_id, game);
        self.enqueue(player_id, game, elo, waited_seconds)
    }

    /// Removes `player_id` from `game`'s queue, returning `true` if present.
    pub fn dequeue(&mut self, game: TavernGameKind, player_id: &str) -> bool {
        let Some(queue) = self.queues.get_mut(&game) else {
            return false;
        };
        if let Some(pos) = queue.iter().position(|q| q.player_id == player_id) {
            queue.remove(pos);
            true
        } else {
            false
        }
    }

    /// Advances wait timers for every player currently waiting in all queues.
    pub fn advance_wait_time(&mut self, seconds: u32) {
        for queue in self.queues.values_mut() {
            for player in queue {
                player.waited_seconds = player.waited_seconds.saturating_add(seconds);
            }
        }
    }

    /// Number of players currently queued for `game`.
    pub fn queue_len(&self, game: TavernGameKind) -> usize {
        self.queues.get(&game).map(Vec::len).unwrap_or(0)
    }

    /// Attempts to form a balanced match for `game` (`1v1`, `5v5`, or `6v6`).
    pub fn try_match(&mut self, game: TavernGameKind) -> Option<MatchedTeams> {
        let team_size = game.team_size();
        let needed = team_size * 2;
        let selected = self.pop_best_window(game, needed)?;

        let max_elo_spread = selected.last().map(|p| p.elo).unwrap_or(0)
            - selected.first().map(|p| p.elo).unwrap_or(0);

        let (team_a, team_b) = split_balanced_teams(selected, team_size);
        let team_a_elos: Vec<i32> = team_a.iter().map(|p| p.elo).collect();
        let team_b_elos: Vec<i32> = team_b.iter().map(|p| p.elo).collect();
        let team_a_avg_elo = average_elo(&team_a_elos).unwrap_or(STARTING_ELO);
        let team_b_avg_elo = average_elo(&team_b_elos).unwrap_or(STARTING_ELO);

        Some(MatchedTeams {
            game,
            team_a,
            team_b,
            team_a_avg_elo,
            team_b_avg_elo,
            max_elo_spread,
        })
    }

    /// Attempts to pop 16 similarly-ranked `CardTournament` entrants for a bracket pod.
    pub fn try_match_tournament_pod(&mut self) -> Option<Vec<QueuedPlayer>> {
        self.pop_best_window(TavernGameKind::CardTournament, 16)
    }

    fn pop_best_window(&mut self, game: TavernGameKind, group_size: usize) -> Option<Vec<QueuedPlayer>> {
        let queue = self.queues.get_mut(&game)?;
        if queue.len() < group_size || group_size == 0 {
            return None;
        }

        queue.sort_by(|a, b| {
            a.elo
                .cmp(&b.elo)
                .then_with(|| b.waited_seconds.cmp(&a.waited_seconds))
                .then_with(|| a.player_id.cmp(&b.player_id))
        });

        let mut best: Option<(usize, u64, i32)> = None;
        for start in 0..=(queue.len() - group_size) {
            let window = &queue[start..start + group_size];
            let spread = window[group_size - 1].elo - window[0].elo;
            // Use the widest expanded tolerance in the candidate window so long-waiting
            // high-ELO veterans are never starved by a newly-arrived player's initial ±150 cap.
            let max_allowed = window
                .iter()
                .map(|p| Self::allowed_elo_window(p.waited_seconds))
                .max()
                .unwrap_or(INITIAL_MATCHMAKING_WINDOW);

            if spread <= max_allowed {
                let total_wait: u64 = window.iter().map(|p| p.waited_seconds as u64).sum();
                let replace = match best {
                    None => true,
                    Some((_, best_wait, best_spread)) => {
                        total_wait > best_wait
                            || (total_wait == best_wait && spread < best_spread)
                    }
                };
                if replace {
                    best = Some((start, total_wait, spread));
                }
            }
        }

        let (best_start, _, _) = best?;
        let popped: Vec<QueuedPlayer> = queue.drain(best_start..best_start + group_size).collect();
        Some(popped)
    }
}

/// Splits `2 * team_size` players into two teams minimizing average ELO difference.
fn split_balanced_teams(
    players: Vec<QueuedPlayer>,
    team_size: usize,
) -> (Vec<QueuedPlayer>, Vec<QueuedPlayer>) {
    if team_size <= 1 {
        let mut iter = players.into_iter();
        let a = iter.next().into_iter().collect();
        let b = iter.next().into_iter().collect();
        return (a, b);
    }

    let n = players.len();
    let total_elo: i64 = players.iter().map(|p| p.elo as i64).sum();
    let mut best_mask: u32 = 0;
    let mut best_diff = i64::MAX;

    // Exact search over all balanced subsets containing player 0 (symmetry breaks in half).
    let limit = 1u32 << n;
    for mask in 1u32..limit {
        if (mask & 1) == 0 || mask.count_ones() as usize != team_size {
            continue;
        }
        let mut sum_a: i64 = 0;
        for (idx, p) in players.iter().enumerate() {
            if (mask & (1u32 << idx)) != 0 {
                sum_a += p.elo as i64;
            }
        }
        let sum_b = total_elo - sum_a;
        let diff = (sum_a - sum_b).abs();
        if diff < best_diff {
            best_diff = diff;
            best_mask = mask;
            if diff == 0 {
                break;
            }
        }
    }

    let mut team_a = Vec::with_capacity(team_size);
    let mut team_b = Vec::with_capacity(team_size);
    for (idx, player) in players.into_iter().enumerate() {
        if (best_mask & (1u32 << idx)) != 0 {
            team_a.push(player);
        } else {
            team_b.push(player);
        }
    }
    (team_a, team_b)
}
