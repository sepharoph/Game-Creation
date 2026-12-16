//! 6v6 Period-Correct Medieval Skirmish Tavern Mini-Game (CS / CoD Tactical Style, ZERO Firearms).
//!
//! Strictly medieval arsenal (`Longbow`, `HeavyCrossbow`, `ThrowingJavelin`,
//! `BucklerAndShortSword`, `TwinDaggers`, `SmokeFlask` — zero guns or gunpowder
//! weapons), played first-to-7 rounds via tactical elimination or Citadel Banner
//! objective capture across 12 Tavern-trained players (6v6), settling 6v6 team
//! ELO and time-calibrated winner gold payouts.

use crate::cards::TavernGameLearner;
use crate::elo::{EloError, MatchOutcome, TavernEloRegistry, TavernGameKind, TeamEloResult};
use crate::rewards::{compute_winner_payout, RewardPayout};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Required players per side in a 6v6 Medieval Skirmish.
pub const SKIRMISH_TEAM_SIZE: usize = 6;

/// Total players required for a 6v6 Medieval Skirmish match.
pub const SKIRMISH_TOTAL_PLAYERS: usize = 12;

/// First team to win 7 tactical rounds wins the match.
pub const SKIRMISH_ROUNDS_TO_WIN: u8 = 7;

/// Maximum possible rounds in a first-to-7 match (`6-6` tie goes to Round 13).
pub const SKIRMISH_MAX_ROUNDS: u8 = 13;

/// Starting player health at the beginning of each round.
pub const SKIRMISH_PLAYER_MAX_HP: i32 = 100;

/// Objective banner capture progress required to win a round via objective capture.
pub const ROUND_OBJECTIVE_CAPTURE_GOAL: u32 = 100;

/// Hard guarantee that zero firearms exist anywhere in the Medieval Skirmish arsenal.
pub const ZERO_FIREARMS: bool = true;

/// Opposing squads in a 6v6 Veldris Medieval Skirmish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SkirmishTeam {
    Wardens,
    Raiders,
}

impl SkirmishTeam {
    /// Returns the opposing squad.
    pub const fn opponent(self) -> Self {
        match self {
            Self::Wardens => Self::Raiders,
            Self::Raiders => Self::Wardens,
        }
    }
}

/// Strictly period-correct medieval weapon and tactical utility catalog (ZERO firearms).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum MedievalWeapon {
    Longbow,
    HeavyCrossbow,
    ThrowingJavelin,
    BucklerAndShortSword,
    TwinDaggers,
    SmokeFlask,
}

/// Combat specification for a strictly medieval weapon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MedievalWeaponSpec {
    pub weapon: MedievalWeapon,
    pub display_name: &'static str,
    pub effective_range_meters: u16,
    pub base_damage: i32,
    pub is_ranged: bool,
    pub pierces_buckler: bool,
    pub passive_buckler_block: i32,
    pub is_utility_smoke: bool,
    pub is_firearm: bool,
}

impl MedievalWeapon {
    /// Returns all 6 legal zero-pay-to-win medieval weapons.
    pub const fn all() -> [Self; 6] {
        [
            Self::Longbow,
            Self::HeavyCrossbow,
            Self::ThrowingJavelin,
            Self::BucklerAndShortSword,
            Self::TwinDaggers,
            Self::SmokeFlask,
        ]
    }

    /// Always `false` — firearms are strictly forbidden in World of Veldris skirmishes.
    pub const fn is_firearm(self) -> bool {
        false
    }

    /// Always `true` — every weapon belongs to Veldris's period-correct medieval arsenal.
    pub const fn is_period_medieval(self) -> bool {
        true
    }

    /// Authoritative non-P2W combat specification for this weapon.
    pub const fn spec(self) -> MedievalWeaponSpec {
        match self {
            Self::Longbow => MedievalWeaponSpec {
                weapon: self,
                display_name: "Yew Longbow",
                effective_range_meters: 70,
                base_damage: 55,
                is_ranged: true,
                pierces_buckler: false,
                passive_buckler_block: 0,
                is_utility_smoke: false,
                is_firearm: false,
            },
            Self::HeavyCrossbow => MedievalWeaponSpec {
                weapon: self,
                display_name: "Steel-Prod Heavy Crossbow",
                effective_range_meters: 48,
                base_damage: 70,
                is_ranged: true,
                pierces_buckler: true,
                passive_buckler_block: 0,
                is_utility_smoke: false,
                is_firearm: false,
            },
            Self::ThrowingJavelin => MedievalWeaponSpec {
                weapon: self,
                display_name: "Barbed Throwing Javelin",
                effective_range_meters: 30,
                base_damage: 60,
                is_ranged: true,
                pierces_buckler: false,
                passive_buckler_block: 0,
                is_utility_smoke: false,
                is_firearm: false,
            },
            Self::BucklerAndShortSword => MedievalWeaponSpec {
                weapon: self,
                display_name: "Iron Buckler & Short Sword",
                effective_range_meters: 3,
                base_damage: 45,
                is_ranged: false,
                pierces_buckler: false,
                passive_buckler_block: 15,
                is_utility_smoke: false,
                is_firearm: false,
            },
            Self::TwinDaggers => MedievalWeaponSpec {
                weapon: self,
                display_name: "Twin Assassin Daggers",
                effective_range_meters: 2,
                base_damage: 65,
                is_ranged: false,
                pierces_buckler: false,
                passive_buckler_block: 0,
                is_utility_smoke: false,
                is_firearm: false,
            },
            Self::SmokeFlask => MedievalWeaponSpec {
                weapon: self,
                display_name: "Alchemical Pitch Smoke Flask",
                effective_range_meters: 22,
                base_damage: 0,
                is_ranged: true,
                pierces_buckler: false,
                passive_buckler_block: 0,
                is_utility_smoke: true,
                is_firearm: false,
            },
        }
    }
}

/// How an individual tactical round was decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RoundWinReason {
    Elimination,
    ObjectiveCaptured,
}

/// Completed summary of a single tactical round.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkirmishRoundSummary {
    pub round_number: u8,
    pub winning_team: SkirmishTeam,
    pub reason: RoundWinReason,
    pub wardens_alive_end: usize,
    pub raiders_alive_end: usize,
}

/// Per-player state within a 6v6 Medieval Skirmish.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkirmishPlayerState {
    pub player_id: String,
    pub team: SkirmishTeam,
    pub equipped_weapon: MedievalWeapon,
    pub hp: i32,
    pub alive: bool,
    pub kills: u32,
    pub deaths: u32,
    pub objectives_captured: u32,
    pub smoke_flasks_used: u32,
}

impl SkirmishPlayerState {
    fn new(player_id: String, team: SkirmishTeam, default_weapon: MedievalWeapon) -> Self {
        Self {
            player_id,
            team,
            equipped_weapon: default_weapon,
            hp: SKIRMISH_PLAYER_MAX_HP,
            alive: true,
            kills: 0,
            deaths: 0,
            objectives_captured: 0,
            smoke_flasks_used: 0,
        }
    }
}

/// Overall lifecycle state of a `SkirmishMatch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkirmishStatus {
    InProgress { current_round: u8 },
    Completed {
        winning_team: SkirmishTeam,
        losing_team: SkirmishTeam,
    },
}

/// Outcome returned when a player strikes an opponent with a medieval weapon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkirmishStrikeOutcome {
    pub round_number: u8,
    pub weapon_used: MedievalWeapon,
    pub damage_dealt: i32,
    pub target_remaining_hp: i32,
    pub target_eliminated: bool,
    pub round_completed: bool,
    pub round_winner: Option<SkirmishTeam>,
    pub match_winner: Option<SkirmishTeam>,
}

/// Outcome returned when a player advances the Citadel Banner objective.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectiveCaptureOutcome {
    pub round_number: u8,
    pub team: SkirmishTeam,
    pub capture_progress: u32,
    pub round_completed: bool,
    pub match_winner: Option<SkirmishTeam>,
}

/// Authoritative post-match settlement combining 6v6 team ELO and winner gold payouts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkirmishSettlement {
    pub match_id: String,
    pub winning_team: SkirmishTeam,
    pub losing_team: SkirmishTeam,
    pub wardens_rounds: u8,
    pub raiders_rounds: u8,
    pub elapsed_seconds: u32,
    pub elo_result: TeamEloResult,
    pub winner_payout: RewardPayout,
    pub per_player_gold: BTreeMap<String, u64>,
    pub zero_pay_to_win: bool,
    pub zero_firearms: bool,
}

/// Errors produced by `SkirmishMatch` setup, tactical combat, objectives, and settlement.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SkirmishError {
    #[error(transparent)]
    Elo(#[from] EloError),
    #[error("match_id cannot be empty")]
    EmptyMatchId,
    #[error("player_id cannot be empty")]
    EmptyPlayerId,
    #[error("duplicate player '{0}' in skirmish match")]
    DuplicatePlayer(String),
    #[error("player '{0}' must learn Tavern games from an Inn/Tavern NPC before joining 6v6 Medieval Skirmish")]
    PlayerNotTrainedByTavernNpc(String),
    #[error("6v6 skirmish requires exactly 6 players per squad (got Wardens={wardens}, Raiders={raiders})")]
    InvalidTeamCount { wardens: usize, raiders: usize },
    #[error("player '{0}' is not in this skirmish match")]
    UnknownPlayer(String),
    #[error("skirmish match '{0}' is already completed")]
    MatchAlreadyCompleted(String),
    #[error("skirmish match '{0}' is not completed yet")]
    MatchNotCompleted(String),
    #[error("player '{0}' is already eliminated for this round")]
    PlayerEliminated(String),
    #[error("cannot target teammate '{1}' with friendly fire from '{0}'")]
    FriendlyFire(String, String),
    #[error("SmokeFlask is a tactical smoke utility; call throw_smoke_flask instead of direct strike")]
    UtilityWeaponCannotStrike,
    #[error("progress value must be positive (got {0})")]
    NonPositiveProgress(u32),
    #[error("skirmish match '{0}' has already settled ELO and gold rewards")]
    AlreadySettled(String),
}

/// Authoritative 6v6 first-to-7 Medieval Tactical Skirmish simulation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkirmishMatch {
    pub match_id: String,
    pub status: SkirmishStatus,
    pub elapsed_seconds: u32,
    pub wardens_rounds: u8,
    pub raiders_rounds: u8,
    pub wardens_capture_progress: u32,
    pub raiders_capture_progress: u32,
    pub wardens_smoke_active: bool,
    pub raiders_smoke_active: bool,
    pub wardens_players: Vec<SkirmishPlayerState>,
    pub raiders_players: Vec<SkirmishPlayerState>,
    pub round_history: Vec<SkirmishRoundSummary>,
    pub settled: bool,
}

impl SkirmishMatch {
    /// Creates a new 6v6 Medieval Skirmish match in Round 1, validating 12 unique
    /// Tavern-trained players and equipping balanced default medieval gear.
    pub fn new(
        match_id: impl Into<String>,
        wardens_ids: Vec<String>,
        raiders_ids: Vec<String>,
        learner_registry: &TavernGameLearner,
    ) -> Result<Self, SkirmishError> {
        let match_id = match_id.into();
        if match_id.trim().is_empty() {
            return Err(SkirmishError::EmptyMatchId);
        }
        if wardens_ids.len() != SKIRMISH_TEAM_SIZE || raiders_ids.len() != SKIRMISH_TEAM_SIZE {
            return Err(SkirmishError::InvalidTeamCount {
                wardens: wardens_ids.len(),
                raiders: raiders_ids.len(),
            });
        }

        let mut seen = BTreeSet::new();
        for pid in wardens_ids.iter().chain(raiders_ids.iter()) {
            if pid.trim().is_empty() {
                return Err(SkirmishError::EmptyPlayerId);
            }
            if !seen.insert(pid.clone()) {
                return Err(SkirmishError::DuplicatePlayer(pid.clone()));
            }
            if !learner_registry.has_learned(pid) {
                return Err(SkirmishError::PlayerNotTrainedByTavernNpc(pid.clone()));
            }
        }

        let default_loadout = [
            MedievalWeapon::Longbow,
            MedievalWeapon::HeavyCrossbow,
            MedievalWeapon::ThrowingJavelin,
            MedievalWeapon::BucklerAndShortSword,
            MedievalWeapon::TwinDaggers,
            MedievalWeapon::BucklerAndShortSword,
        ];

        let wardens_players = wardens_ids
            .into_iter()
            .enumerate()
            .map(|(i, id)| SkirmishPlayerState::new(id, SkirmishTeam::Wardens, default_loadout[i]))
            .collect();
        let raiders_players = raiders_ids
            .into_iter()
            .enumerate()
            .map(|(i, id)| SkirmishPlayerState::new(id, SkirmishTeam::Raiders, default_loadout[i]))
            .collect();

        Ok(Self {
            match_id,
            status: SkirmishStatus::InProgress { current_round: 1 },
            elapsed_seconds: 0,
            wardens_rounds: 0,
            raiders_rounds: 0,
            wardens_capture_progress: 0,
            raiders_capture_progress: 0,
            wardens_smoke_active: false,
            raiders_smoke_active: false,
            wardens_players,
            raiders_players,
            round_history: Vec::new(),
            settled: false,
        })
    }

    /// Equips one of the 6 period-correct medieval weapons for `player_id`.
    pub fn equip_weapon(
        &mut self,
        player_id: &str,
        weapon: MedievalWeapon,
    ) -> Result<(), SkirmishError> {
        self.active_round()?;
        self.player_mut(player_id)?.equipped_weapon = weapon;
        Ok(())
    }

    /// Deploys an alchemical `SmokeFlask` screen obscuring enemy ranged attacks against the thrower's squad.
    pub fn throw_smoke_flask(
        &mut self,
        player_id: &str,
        seconds_elapsed: u32,
    ) -> Result<(), SkirmishError> {
        self.active_round()?;
        let team = {
            let p = self.player_mut(player_id)?;
            if !p.alive {
                return Err(SkirmishError::PlayerEliminated(player_id.to_string()));
            }
            p.smoke_flasks_used += 1;
            p.team
        };
        match team {
            SkirmishTeam::Wardens => self.wardens_smoke_active = true,
            SkirmishTeam::Raiders => self.raiders_smoke_active = true,
        }
        self.elapsed_seconds = self.elapsed_seconds.saturating_add(seconds_elapsed);
        Ok(())
    }

    /// Strikes an opposing alive player using a lethal medieval weapon (`Longbow`, `HeavyCrossbow`,
    /// `ThrowingJavelin`, `BucklerAndShortSword`, or `TwinDaggers`).
    pub fn attack_player(
        &mut self,
        attacker_id: &str,
        target_id: &str,
        weapon_used: MedievalWeapon,
        seconds_elapsed: u32,
    ) -> Result<SkirmishStrikeOutcome, SkirmishError> {
        let round_number = self.active_round()?;
        let spec = weapon_used.spec();
        if spec.is_utility_smoke {
            return Err(SkirmishError::UtilityWeaponCannotStrike);
        }

        let attacker_team = {
            let a = self.player(attacker_id)?;
            if !a.alive {
                return Err(SkirmishError::PlayerEliminated(attacker_id.to_string()));
            }
            a.team
        };
        let (target_team, target_weapon) = {
            let t = self.player(target_id)?;
            if !t.alive {
                return Err(SkirmishError::PlayerEliminated(target_id.to_string()));
            }
            (t.team, t.equipped_weapon)
        };
        if attacker_team == target_team {
            return Err(SkirmishError::FriendlyFire(
                attacker_id.to_string(),
                target_id.to_string(),
            ));
        }

        let mut damage = spec.base_damage;
        let block = target_weapon.spec().passive_buckler_block;
        if block > 0 {
            let effective_block = if spec.pierces_buckler {
                block / 2
            } else {
                block
            };
            damage = (damage - effective_block).max(10);
        }

        let target_has_smoke = match target_team {
            SkirmishTeam::Wardens => self.wardens_smoke_active,
            SkirmishTeam::Raiders => self.raiders_smoke_active,
        };
        if spec.is_ranged && target_has_smoke {
            damage = (damage / 2).max(10);
        }

        self.player_mut(attacker_id)?.equipped_weapon = weapon_used;
        let (target_remaining_hp, target_eliminated) = {
            let target = self.player_mut(target_id)?;
            target.hp = (target.hp - damage).max(0);
            let died = target.hp == 0;
            if died {
                target.alive = false;
                target.deaths += 1;
            }
            (target.hp, died)
        };

        if target_eliminated {
            self.player_mut(attacker_id)?.kills += 1;
        }
        self.elapsed_seconds = self.elapsed_seconds.saturating_add(seconds_elapsed);

        let target_alive_count = self
            .team_players(target_team)
            .iter()
            .filter(|p| p.alive)
            .count();

        let (round_completed, round_winner, match_winner) = if target_alive_count == 0 {
            let winner_of_match = self.conclude_round(attacker_team, RoundWinReason::Elimination);
            (true, Some(attacker_team), winner_of_match)
        } else {
            (false, None, None)
        };

        Ok(SkirmishStrikeOutcome {
            round_number,
            weapon_used,
            damage_dealt: damage,
            target_remaining_hp,
            target_eliminated,
            round_completed,
            round_winner,
            match_winner,
        })
    }

    /// Advances the Citadel Banner objective capture for `player_id`'s squad in the current round.
    pub fn advance_objective_capture(
        &mut self,
        player_id: &str,
        progress: u32,
        seconds_elapsed: u32,
    ) -> Result<ObjectiveCaptureOutcome, SkirmishError> {
        let round_number = self.active_round()?;
        if progress == 0 {
            return Err(SkirmishError::NonPositiveProgress(progress));
        }

        let team = {
            let p = self.player(player_id)?;
            if !p.alive {
                return Err(SkirmishError::PlayerEliminated(player_id.to_string()));
            }
            p.team
        };

        let smoke_bonus = match team {
            SkirmishTeam::Wardens if self.wardens_smoke_active => 25,
            SkirmishTeam::Raiders if self.raiders_smoke_active => 25,
            _ => 0,
        };

        let new_progress = {
            let cap = match team {
                SkirmishTeam::Wardens => &mut self.wardens_capture_progress,
                SkirmishTeam::Raiders => &mut self.raiders_capture_progress,
            };
            *cap = (*cap + progress + smoke_bonus).min(ROUND_OBJECTIVE_CAPTURE_GOAL);
            *cap
        };

        self.elapsed_seconds = self.elapsed_seconds.saturating_add(seconds_elapsed);

        let (round_completed, match_winner) = if new_progress >= ROUND_OBJECTIVE_CAPTURE_GOAL {
            self.player_mut(player_id)?.objectives_captured += 1;
            let winner_of_match = self.conclude_round(team, RoundWinReason::ObjectiveCaptured);
            (true, winner_of_match)
        } else {
            (false, None)
        };

        Ok(ObjectiveCaptureOutcome {
            round_number,
            team,
            capture_progress: new_progress,
            round_completed,
            match_winner,
        })
    }

    /// Returns the winning squad once first-to-7 rounds is reached.
    pub fn winner_team(&self) -> Option<SkirmishTeam> {
        match self.status {
            SkirmishStatus::Completed { winning_team, .. } => Some(winning_team),
            SkirmishStatus::InProgress { .. } => None,
        }
    }

    /// Updates 6v6 team ELO via `elo.rs` and computes time-calibrated winner gold via `rewards.rs`.
    pub fn settle_match(
        &mut self,
        registry: &mut TavernEloRegistry,
    ) -> Result<SkirmishSettlement, SkirmishError> {
        let (winning_team, losing_team) = match self.status {
            SkirmishStatus::Completed {
                winning_team,
                losing_team,
            } => (winning_team, losing_team),
            SkirmishStatus::InProgress { .. } => {
                return Err(SkirmishError::MatchNotCompleted(self.match_id.clone()));
            }
        };

        if self.settled {
            return Err(SkirmishError::AlreadySettled(self.match_id.clone()));
        }

        let winner_ids: Vec<String> = self
            .team_players(winning_team)
            .iter()
            .map(|p| p.player_id.clone())
            .collect();
        let loser_ids: Vec<String> = self
            .team_players(losing_team)
            .iter()
            .map(|p| p.player_id.clone())
            .collect();

        let elo_result = registry.record_team_match(
            TavernGameKind::MedievalSkirmish6v6,
            &winner_ids,
            &loser_ids,
            MatchOutcome::Win,
        )?;

        let rounds_won = match winning_team {
            SkirmishTeam::Wardens => self.wardens_rounds as u32,
            SkirmishTeam::Raiders => self.raiders_rounds as u32,
        };
        let winner_payout = compute_winner_payout(
            TavernGameKind::MedievalSkirmish6v6,
            self.elapsed_seconds,
            elo_result.team_a_avg_elo_before,
            rounds_won,
        );

        let mut per_player_gold = BTreeMap::new();
        for pid in &winner_ids {
            per_player_gold.insert(pid.clone(), winner_payout.winner_gold);
        }
        for pid in &loser_ids {
            per_player_gold.insert(pid.clone(), winner_payout.loser_gold);
        }

        self.settled = true;

        Ok(SkirmishSettlement {
            match_id: self.match_id.clone(),
            winning_team,
            losing_team,
            wardens_rounds: self.wardens_rounds,
            raiders_rounds: self.raiders_rounds,
            elapsed_seconds: self.elapsed_seconds,
            elo_result,
            winner_payout,
            per_player_gold,
            zero_pay_to_win: true,
            zero_firearms: ZERO_FIREARMS,
        })
    }

    fn conclude_round(
        &mut self,
        winning_team: SkirmishTeam,
        reason: RoundWinReason,
    ) -> Option<SkirmishTeam> {
        let round_number = match self.status {
            SkirmishStatus::InProgress { current_round } => current_round,
            SkirmishStatus::Completed { winning_team, .. } => return Some(winning_team),
        };

        let wardens_alive_end = self.wardens_players.iter().filter(|p| p.alive).count();
        let raiders_alive_end = self.raiders_players.iter().filter(|p| p.alive).count();

        match winning_team {
            SkirmishTeam::Wardens => self.wardens_rounds += 1,
            SkirmishTeam::Raiders => self.raiders_rounds += 1,
        }

        self.round_history.push(SkirmishRoundSummary {
            round_number,
            winning_team,
            reason,
            wardens_alive_end,
            raiders_alive_end,
        });

        let winner_score = match winning_team {
            SkirmishTeam::Wardens => self.wardens_rounds,
            SkirmishTeam::Raiders => self.raiders_rounds,
        };

        if winner_score >= SKIRMISH_ROUNDS_TO_WIN {
            self.status = SkirmishStatus::Completed {
                winning_team,
                losing_team: winning_team.opponent(),
            };
            Some(winning_team)
        } else {
            self.reset_for_next_round(round_number + 1);
            None
        }
    }

    fn reset_for_next_round(&mut self, next_round: u8) {
        self.status = SkirmishStatus::InProgress {
            current_round: next_round,
        };
        self.wardens_capture_progress = 0;
        self.raiders_capture_progress = 0;
        self.wardens_smoke_active = false;
        self.raiders_smoke_active = false;
        for p in self
            .wardens_players
            .iter_mut()
            .chain(self.raiders_players.iter_mut())
        {
            p.hp = SKIRMISH_PLAYER_MAX_HP;
            p.alive = true;
        }
    }

    fn active_round(&self) -> Result<u8, SkirmishError> {
        match self.status {
            SkirmishStatus::InProgress { current_round } => Ok(current_round),
            SkirmishStatus::Completed { .. } => {
                Err(SkirmishError::MatchAlreadyCompleted(self.match_id.clone()))
            }
        }
    }

    fn team_players(&self, team: SkirmishTeam) -> &[SkirmishPlayerState] {
        match team {
            SkirmishTeam::Wardens => &self.wardens_players,
            SkirmishTeam::Raiders => &self.raiders_players,
        }
    }

    fn player(&self, player_id: &str) -> Result<&SkirmishPlayerState, SkirmishError> {
        self.wardens_players
            .iter()
            .chain(self.raiders_players.iter())
            .find(|p| p.player_id == player_id)
            .ok_or_else(|| SkirmishError::UnknownPlayer(player_id.to_string()))
    }

    fn player_mut(&mut self, player_id: &str) -> Result<&mut SkirmishPlayerState, SkirmishError> {
        self.wardens_players
            .iter_mut()
            .chain(self.raiders_players.iter_mut())
            .find(|p| p.player_id == player_id)
            .ok_or_else(|| SkirmishError::UnknownPlayer(player_id.to_string()))
    }
}
