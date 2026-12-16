//! 16-Player, 4-Round Single-Elimination Tournament Bracket for Chronicles of Veldris.
//!
//! Enforces Tavern NPC rule-learning prior to registration, auto-starts Round 1
//! when the 16th player joins, validates match results across all 4 rounds
//! (`8 -> 4 -> 2 -> 1`), and awards a non-pay-to-win Tavern Champion title and
//! in-game gold prize pool.

use crate::cards::{starter_veldris_deck, Deck, DeckError, TavernGameLearner};
use crate::match_sim::{CardMatch, MatchError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Exact entrant count required for a Chronicles of Veldris bracket tournament.
pub const TOURNAMENT_PLAYER_COUNT: usize = 16;

/// Exact number of single-elimination rounds for 16 entrants (`16 -> 8 -> 4 -> 2 -> 1`).
pub const TOURNAMENT_TOTAL_ROUNDS: u8 = 4;

/// Prestige title earned solely by winning a 16-player Tavern Card Tournament.
pub const TAVERN_CHAMPION_TITLE: &str = "Chronicles of Veldris Tavern Champion";

/// Default in-game gold prize pool distributed to the champion and runner-up.
pub const DEFAULT_TOURNAMENT_GOLD_POOL: u64 = 1_000;

/// Lifecycle state of a `CardTournament`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TournamentStatus {
    RegistrationOpen,
    InProgress { current_round: u8 },
    Completed,
}

/// Single bracket pairing inside a tournament round.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BracketMatch {
    pub match_id: String,
    pub round: u8,
    pub slot_index: usize,
    pub player_one: String,
    pub player_two: String,
    pub winner_id: Option<String>,
}

/// Confirmation returned when a player registers for a tournament.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TournamentRegistrationOutcome {
    pub player_id: String,
    pub registered_count: usize,
    pub auto_started: bool,
    pub current_round: Option<u8>,
}

/// Result returned when reporting a bracket match winner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoundProgress {
    pub match_id: String,
    pub round: u8,
    pub winner_id: String,
    pub round_completed: bool,
    pub advanced_to_round: Option<u8>,
    pub champion_crowned: Option<String>,
}

/// Non-pay-to-win prize distribution awarded upon tournament completion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TournamentPayout {
    pub champion_id: String,
    pub champion_title: String,
    pub champion_gold: u64,
    pub runner_up_id: String,
    pub runner_up_gold: u64,
    pub total_prize_pool: u64,
    pub zero_pay_to_win: bool,
}

/// Errors produced by `CardTournament` registration, scheduling, and bracket advancement.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum TournamentError {
    #[error(transparent)]
    InvalidDeck(#[from] DeckError),
    #[error(transparent)]
    MatchSetup(#[from] MatchError),
    #[error("player_id cannot be empty")]
    EmptyPlayerId,
    #[error("player '{0}' must learn Chronicles of Veldris from a Tavern NPC before entering tournaments")]
    PlayerNotTrainedByTavernNpc(String),
    #[error("player '{0}' is already registered in this tournament")]
    DuplicatePlayer(String),
    #[error("tournament registration is closed (already full or started)")]
    RegistrationClosed,
    #[error("tournament is not currently in progress")]
    TournamentNotInProgress,
    #[error("match '{0}' not found in tournament bracket")]
    MatchNotFound(String),
    #[error("match '{match_id}' belongs to round {match_round}, not active round {current_round}")]
    MatchNotInActiveRound {
        match_id: String,
        match_round: u8,
        current_round: u8,
    },
    #[error("match '{0}' has already reported a winner")]
    MatchAlreadyReported(String),
    #[error("'{winner_id}' is not one of the participants in match '{match_id}'")]
    InvalidMatchParticipant {
        match_id: String,
        winner_id: String,
    },
    #[error("card match '{0}' is not finished yet")]
    CardMatchNotFinished(String),
    #[error("card match participants ({match_p1}, {match_p2}) do not match bracket slot ({bracket_p1}, {bracket_p2})")]
    CardMatchParticipantsMismatch {
        match_p1: String,
        match_p2: String,
        bracket_p1: String,
        bracket_p2: String,
    },
}

/// Authoritative 16-player, 4-round single-elimination Tavern Card Tournament.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardTournament {
    pub tournament_id: String,
    pub name: String,
    pub status: TournamentStatus,
    pub gold_prize_pool: u64,
    pub participants: Vec<String>,
    pub participant_decks: BTreeMap<String, Deck>,
    pub matches: Vec<BracketMatch>,
    pub champion: Option<String>,
    pub champion_title: Option<String>,
    pub payout: Option<TournamentPayout>,
}

impl CardTournament {
    /// Creates a new tournament open for 16 player registrations.
    pub fn new(
        tournament_id: impl Into<String>,
        name: impl Into<String>,
        gold_prize_pool: u64,
    ) -> Self {
        Self {
            tournament_id: tournament_id.into(),
            name: name.into(),
            status: TournamentStatus::RegistrationOpen,
            gold_prize_pool,
            participants: Vec::with_capacity(TOURNAMENT_PLAYER_COUNT),
            participant_decks: BTreeMap::new(),
            matches: Vec::new(),
            champion: None,
            champion_title: None,
            payout: None,
        }
    }

    /// Registers a player using the free zero-pay-to-win Veldris starter deck.
    ///
    /// Rejects players who have not learned the rules from a Tavern/Inn NPC,
    /// rejects duplicates, and automatically starts Round 1 (8 matches) when
    /// the 16th player joins.
    pub fn register_player(
        &mut self,
        player_id: impl Into<String>,
        learner_registry: &TavernGameLearner,
    ) -> Result<TournamentRegistrationOutcome, TournamentError> {
        self.register_player_with_deck(player_id, starter_veldris_deck(), learner_registry)
    }

    /// Registers a player with an explicit validated deck while enforcing the
    /// Tavern NPC learning gate and 16-player bracket auto-start.
    pub fn register_player_with_deck(
        &mut self,
        player_id: impl Into<String>,
        deck: Deck,
        learner_registry: &TavernGameLearner,
    ) -> Result<TournamentRegistrationOutcome, TournamentError> {
        if self.status != TournamentStatus::RegistrationOpen
            || self.participants.len() >= TOURNAMENT_PLAYER_COUNT
        {
            return Err(TournamentError::RegistrationClosed);
        }

        let player_id = player_id.into();
        if player_id.trim().is_empty() {
            return Err(TournamentError::EmptyPlayerId);
        }

        if !learner_registry.has_learned(&player_id) {
            return Err(TournamentError::PlayerNotTrainedByTavernNpc(player_id));
        }

        if self.participants.contains(&player_id) {
            return Err(TournamentError::DuplicatePlayer(player_id));
        }

        deck.validate()?;

        self.participants.push(player_id.clone());
        self.participant_decks.insert(player_id.clone(), deck);

        let registered_count = self.participants.len();
        if registered_count == TOURNAMENT_PLAYER_COUNT {
            self.generate_round_matches(1, &self.participants.clone());
            self.status = TournamentStatus::InProgress { current_round: 1 };
            Ok(TournamentRegistrationOutcome {
                player_id,
                registered_count,
                auto_started: true,
                current_round: Some(1),
            })
        } else {
            Ok(TournamentRegistrationOutcome {
                player_id,
                registered_count,
                auto_started: false,
                current_round: None,
            })
        }
    }

    /// Reports the winner of a bracket match in the active round and seamlessly
    /// advances to the next round (or crowns the Champion after Round 4).
    pub fn report_match_result(
        &mut self,
        match_id: &str,
        winner_id: &str,
    ) -> Result<RoundProgress, TournamentError> {
        let current_round = match self.status {
            TournamentStatus::InProgress { current_round } => current_round,
            TournamentStatus::RegistrationOpen | TournamentStatus::Completed => {
                return Err(TournamentError::TournamentNotInProgress);
            }
        };

        let match_idx = self
            .matches
            .iter()
            .position(|m| m.match_id == match_id)
            .ok_or_else(|| TournamentError::MatchNotFound(match_id.to_string()))?;

        {
            let m = &self.matches[match_idx];
            if m.round != current_round {
                return Err(TournamentError::MatchNotInActiveRound {
                    match_id: match_id.to_string(),
                    match_round: m.round,
                    current_round,
                });
            }
            if m.winner_id.is_some() {
                return Err(TournamentError::MatchAlreadyReported(match_id.to_string()));
            }
            if m.player_one != winner_id && m.player_two != winner_id {
                return Err(TournamentError::InvalidMatchParticipant {
                    match_id: match_id.to_string(),
                    winner_id: winner_id.to_string(),
                });
            }
        }

        self.matches[match_idx].winner_id = Some(winner_id.to_string());

        let mut round_matches: Vec<&BracketMatch> = self
            .matches
            .iter()
            .filter(|m| m.round == current_round)
            .collect();
        round_matches.sort_by_key(|m| m.slot_index);

        let all_resolved = round_matches.iter().all(|m| m.winner_id.is_some());
        if !all_resolved {
            return Ok(RoundProgress {
                match_id: match_id.to_string(),
                round: current_round,
                winner_id: winner_id.to_string(),
                round_completed: false,
                advanced_to_round: None,
                champion_crowned: None,
            });
        }

        if current_round < TOURNAMENT_TOTAL_ROUNDS {
            let winners: Vec<String> = round_matches
                .into_iter()
                .filter_map(|m| m.winner_id.clone())
                .collect();
            let next_round = current_round + 1;
            self.generate_round_matches(next_round, &winners);
            self.status = TournamentStatus::InProgress {
                current_round: next_round,
            };

            Ok(RoundProgress {
                match_id: match_id.to_string(),
                round: current_round,
                winner_id: winner_id.to_string(),
                round_completed: true,
                advanced_to_round: Some(next_round),
                champion_crowned: None,
            })
        } else {
            // Round 4 Final completed — crown Tavern Champion & compute gold payout.
            let final_match = round_matches
                .first()
                .expect("round 4 final must contain 1 match");
            let runner_up_id = if final_match.player_one == winner_id {
                final_match.player_two.clone()
            } else {
                final_match.player_one.clone()
            };

            let runner_up_gold = self.gold_prize_pool * 30 / 100;
            let champion_gold = self.gold_prize_pool.saturating_sub(runner_up_gold);

            self.champion = Some(winner_id.to_string());
            self.champion_title = Some(TAVERN_CHAMPION_TITLE.to_string());
            self.payout = Some(TournamentPayout {
                champion_id: winner_id.to_string(),
                champion_title: TAVERN_CHAMPION_TITLE.to_string(),
                champion_gold,
                runner_up_id,
                runner_up_gold,
                total_prize_pool: self.gold_prize_pool,
                zero_pay_to_win: true,
            });
            self.status = TournamentStatus::Completed;

            Ok(RoundProgress {
                match_id: match_id.to_string(),
                round: current_round,
                winner_id: winner_id.to_string(),
                round_completed: true,
                advanced_to_round: None,
                champion_crowned: Some(winner_id.to_string()),
            })
        }
    }

    /// Spawns a playable deterministic `CardMatch` instance for the given bracket `match_id`.
    pub fn spawn_card_match(
        &self,
        match_id: &str,
        seed: u64,
    ) -> Result<CardMatch, TournamentError> {
        let bracket = self
            .get_match(match_id)
            .ok_or_else(|| TournamentError::MatchNotFound(match_id.to_string()))?;

        let deck_one = self
            .participant_decks
            .get(&bracket.player_one)
            .cloned()
            .unwrap_or_else(starter_veldris_deck);
        let deck_two = self
            .participant_decks
            .get(&bracket.player_two)
            .cloned()
            .unwrap_or_else(starter_veldris_deck);

        let card_match = CardMatch::new(
            bracket.match_id.clone(),
            bracket.player_one.clone(),
            deck_one,
            bracket.player_two.clone(),
            deck_two,
            seed,
        )?;
        Ok(card_match)
    }

    /// Validates a completed `CardMatch` against the bracket slot and reports its winner.
    pub fn report_card_match(
        &mut self,
        match_id: &str,
        card_match: &CardMatch,
    ) -> Result<RoundProgress, TournamentError> {
        let bracket = self
            .get_match(match_id)
            .ok_or_else(|| TournamentError::MatchNotFound(match_id.to_string()))?;

        if card_match.player_one.player_id != bracket.player_one
            || card_match.player_two.player_id != bracket.player_two
        {
            return Err(TournamentError::CardMatchParticipantsMismatch {
                match_p1: card_match.player_one.player_id.clone(),
                match_p2: card_match.player_two.player_id.clone(),
                bracket_p1: bracket.player_one.clone(),
                bracket_p2: bracket.player_two.clone(),
            });
        }

        let winner_id = card_match
            .winner_id()
            .ok_or_else(|| TournamentError::CardMatchNotFinished(match_id.to_string()))?;
        self.report_match_result(match_id, winner_id)
    }

    /// Returns all bracket matches belonging to a specific round (`1..=4`).
    pub fn matches_for_round(&self, round: u8) -> Vec<&BracketMatch> {
        let mut list: Vec<&BracketMatch> =
            self.matches.iter().filter(|m| m.round == round).collect();
        list.sort_by_key(|m| m.slot_index);
        list
    }

    /// Returns all bracket matches in the currently active round, or empty if not in progress.
    pub fn current_round_matches(&self) -> Vec<&BracketMatch> {
        match self.status {
            TournamentStatus::InProgress { current_round } => self.matches_for_round(current_round),
            TournamentStatus::RegistrationOpen | TournamentStatus::Completed => Vec::new(),
        }
    }

    /// Returns the active round number if the tournament is currently in progress.
    pub fn active_round(&self) -> Option<u8> {
        match self.status {
            TournamentStatus::InProgress { current_round } => Some(current_round),
            TournamentStatus::RegistrationOpen | TournamentStatus::Completed => None,
        }
    }

    /// Looks up a specific `BracketMatch` by `match_id`.
    pub fn get_match(&self, match_id: &str) -> Option<&BracketMatch> {
        self.matches.iter().find(|m| m.match_id == match_id)
    }

    /// Returns the registered player IDs in signup order.
    pub fn registered_players(&self) -> &[String] {
        &self.participants
    }

    /// Returns the non-P2W payout details once the tournament is completed.
    pub fn champion_payout(&self) -> Option<&TournamentPayout> {
        self.payout.as_ref()
    }

    fn generate_round_matches(&mut self, round: u8, entrants: &[String]) {
        for (slot_index, [player_one, player_two]) in entrants.as_chunks::<2>().0.iter().enumerate()
        {
            let match_id = format!("{}_r{}_m{}", self.tournament_id, round, slot_index + 1);
            self.matches.push(BracketMatch {
                match_id,
                round,
                slot_index,
                player_one: player_one.clone(),
                player_two: player_two.clone(),
                winner_id: None,
            });
        }
    }
}
