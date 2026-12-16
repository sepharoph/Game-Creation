//! 5v5 Lane Battle Tavern Mini-Game (Dota 2 / LoL Style, Zero Pay-to-Win).
//!
//! Players learn the rules from a Veldris Tavern/Inn NPC, draft unique heroes
//! from an equal-budget zero-pay-to-win hero roster, battle across 3 lanes
//! (`Top`, `Mid`, `Bot`), breach Outer and Inner Towers to expose and destroy the
//! enemy Ancient Keep, and settle 5v5 team ELO plus time-calibrated winner gold.

use crate::cards::TavernGameLearner;
use crate::elo::{EloError, MatchOutcome, TavernEloRegistry, TavernGameKind, TeamEloResult};
use crate::rewards::{compute_winner_payout, RewardPayout};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Required players per side in a 5v5 Lane Battle.
pub const LANE_BATTLE_TEAM_SIZE: usize = 5;

/// Total players required for a 5v5 Lane Battle match.
pub const LANE_BATTLE_TOTAL_PLAYERS: usize = 10;

/// Starting HP of each Outer Lane Tower.
pub const OUTER_TOWER_MAX_HP: i32 = 1_000;

/// Starting HP of each Inner Lane Tower.
pub const INNER_TOWER_MAX_HP: i32 = 1_400;

/// Starting HP of each team's Ancient Keep.
pub const ANCIENT_KEEP_MAX_HP: i32 = 3_000;

/// Opposing sides in a 5v5 Veldris Lane Battle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LaneTeam {
    Dawn,
    Dusk,
}

impl LaneTeam {
    /// Returns the opposing team.
    pub const fn opponent(self) -> Self {
        match self {
            Self::Dawn => Self::Dusk,
            Self::Dusk => Self::Dawn,
        }
    }
}

/// Three tactical lanes connecting the Dawn and Dusk citadels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LaneId {
    Top,
    Mid,
    Bot,
}

impl LaneId {
    /// Returns all three lanes in canonical order.
    pub const fn all() -> [Self; 3] {
        [Self::Top, Self::Mid, Self::Bot]
    }

    const fn index(self) -> usize {
        match self {
            Self::Top => 0,
            Self::Mid => 1,
            Self::Bot => 2,
        }
    }
}

/// Defensive tower tier within a single lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TowerTier {
    Outer,
    Inner,
}

/// Balanced tactical hero archetype.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HeroRole {
    Vanguard,
    Arcanist,
    Ranger,
    Shadowblade,
    Warden,
}

/// Non-pay-to-win hero definition available equally to all Tavern-trained players.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneHeroDef {
    pub id: String,
    pub name: String,
    pub role: HeroRole,
    pub max_hp: i32,
    pub attack_power: i32,
    pub ability_power: i32,
    pub armor: i32,
    pub zero_pay_to_win: bool,
}

fn hero(
    id: &str,
    name: &str,
    role: HeroRole,
    max_hp: i32,
    attack_power: i32,
    ability_power: i32,
    armor: i32,
) -> LaneHeroDef {
    LaneHeroDef {
        id: id.to_string(),
        name: name.to_string(),
        role,
        max_hp,
        attack_power,
        ability_power,
        armor,
        zero_pay_to_win: true,
    }
}

/// Returns the official zero-pay-to-win 12-hero Veldris Lane Battle draft roster.
pub fn veldris_lane_hero_roster() -> Vec<LaneHeroDef> {
    vec![
        hero("kaelen_dawnblade", "Kaelen Dawnblade", HeroRole::Vanguard, 720, 62, 20, 34),
        hero("thorin_ironbark", "Thorin Ironbark", HeroRole::Vanguard, 760, 56, 22, 38),
        hero("seraphina_frostweaver", "Seraphina Frostweaver", HeroRole::Arcanist, 540, 28, 86, 18),
        hero("ignis_cinderpact", "Ignis Cinderpact", HeroRole::Arcanist, 530, 24, 90, 16),
        hero("lyra_galebow", "Lyra Galebow", HeroRole::Ranger, 560, 78, 22, 20),
        hero("rowan_windpiercer", "Rowan Windpiercer", HeroRole::Ranger, 550, 82, 20, 18),
        hero("vespera_shadowveil", "Vespera Shadowveil", HeroRole::Shadowblade, 570, 80, 30, 20),
        hero("corvus_dreadlance", "Corvus Dreadlance", HeroRole::Shadowblade, 590, 76, 26, 24),
        hero("aurelia_sunwarden", "Aurelia Sunwarden", HeroRole::Warden, 660, 44, 58, 30),
        hero("sylva_mistwalker", "Sylva Mistwalker", HeroRole::Warden, 630, 40, 64, 26),
        hero("durgan_stonebreaker", "Durgan Stonebreaker", HeroRole::Vanguard, 740, 60, 18, 36),
        hero("nyx_starcaller", "Nyx Starcaller", HeroRole::Arcanist, 550, 30, 82, 20),
    ]
}

/// Tower health state for one lane of a team's citadel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneDefenseState {
    pub lane: LaneId,
    pub outer_tower_hp: i32,
    pub inner_tower_hp: i32,
}

impl LaneDefenseState {
    fn new(lane: LaneId) -> Self {
        Self {
            lane,
            outer_tower_hp: OUTER_TOWER_MAX_HP,
            inner_tower_hp: INNER_TOWER_MAX_HP,
        }
    }

    /// Returns `true` if both Outer and Inner towers in this lane have been destroyed.
    pub fn is_breached(&self) -> bool {
        self.outer_tower_hp == 0 && self.inner_tower_hp == 0
    }
}

/// Complete defensive structure state (3 lanes x 2 towers + Ancient Keep) for one side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamCitadelState {
    pub team: LaneTeam,
    pub lanes: [LaneDefenseState; 3],
    pub ancient_keep_hp: i32,
}

impl TeamCitadelState {
    fn new(team: LaneTeam) -> Self {
        Self {
            team,
            lanes: [
                LaneDefenseState::new(LaneId::Top),
                LaneDefenseState::new(LaneId::Mid),
                LaneDefenseState::new(LaneId::Bot),
            ],
            ancient_keep_hp: ANCIENT_KEEP_MAX_HP,
        }
    }

    /// Immutable reference to the lane defense state for `lane`.
    pub fn lane(&self, lane: LaneId) -> &LaneDefenseState {
        &self.lanes[lane.index()]
    }

    fn lane_mut(&mut self, lane: LaneId) -> &mut LaneDefenseState {
        &mut self.lanes[lane.index()]
    }

    /// Number of lanes where both Outer and Inner towers have fallen.
    pub fn breached_lane_count(&self) -> u32 {
        self.lanes.iter().filter(|l| l.is_breached()).count() as u32
    }

    /// Ancient Keep becomes vulnerable as soon as at least one lane is breached.
    pub fn is_keep_vulnerable(&self) -> bool {
        self.breached_lane_count() > 0
    }
}

/// Per-player match stats and drafted hero state inside a `LaneBattleMatch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanePlayerState {
    pub player_id: String,
    pub team: LaneTeam,
    pub drafted_hero: Option<LaneHeroDef>,
    pub assigned_lane: Option<LaneId>,
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub towers_destroyed: u32,
    pub hero_damage_dealt: u64,
    pub structure_damage_dealt: u64,
    pub alive: bool,
}

impl LanePlayerState {
    fn new(player_id: String, team: LaneTeam) -> Self {
        Self {
            player_id,
            team,
            drafted_hero: None,
            assigned_lane: None,
            kills: 0,
            deaths: 0,
            assists: 0,
            towers_destroyed: 0,
            hero_damage_dealt: 0,
            structure_damage_dealt: 0,
            alive: true,
        }
    }
}

/// Lifecycle state of a 5v5 Lane Battle match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LaneBattleStatus {
    HeroDraft,
    InProgress,
    Completed {
        winning_team: LaneTeam,
        losing_team: LaneTeam,
    },
}

/// Outcome returned when attacking an enemy lane tower.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TowerDamageOutcome {
    pub target_team: LaneTeam,
    pub lane: LaneId,
    pub tier_hit: TowerTier,
    pub damage_applied: i32,
    pub remaining_hp: i32,
    pub tower_destroyed: bool,
}

/// Outcome returned when attacking an enemy Ancient Keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeepDamageOutcome {
    pub target_team: LaneTeam,
    pub damage_applied: i32,
    pub remaining_hp: i32,
    pub keep_destroyed: bool,
}

/// Authoritative post-match settlement combining ELO updates and time-calibrated winner gold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneBattleSettlement {
    pub match_id: String,
    pub winning_team: LaneTeam,
    pub losing_team: LaneTeam,
    pub elapsed_seconds: u32,
    pub elo_result: TeamEloResult,
    pub winner_payout: RewardPayout,
    pub per_player_gold: BTreeMap<String, u64>,
    pub zero_pay_to_win: bool,
}

/// Errors produced by `LaneBattleMatch` validation, drafting, combat, and settlement.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LaneBattleError {
    #[error(transparent)]
    Elo(#[from] EloError),
    #[error("match_id cannot be empty")]
    EmptyMatchId,
    #[error("player_id cannot be empty")]
    EmptyPlayerId,
    #[error("duplicate player '{0}' in lane battle match")]
    DuplicatePlayer(String),
    #[error("player '{0}' must learn Tavern games from an Inn/Tavern NPC before entering 5v5 Lane Battle")]
    PlayerNotTrainedByTavernNpc(String),
    #[error("5v5 lane battle requires exactly 5 players per team (got Dawn={dawn}, Dusk={dusk})")]
    InvalidTeamCount { dawn: usize, dusk: usize },
    #[error("player '{0}' is not a participant in this match")]
    UnknownPlayer(String),
    #[error("action invalid while match is in state {0:?}")]
    InvalidMatchState(LaneBattleStatus),
    #[error("hero '{0}' does not exist in the balanced Veldris draft roster")]
    UnknownHero(String),
    #[error("hero '{0}' has already been drafted in this match")]
    HeroAlreadyDrafted(String),
    #[error("player '{0}' has already drafted a hero")]
    PlayerAlreadyDrafted(String),
    #[error("killer '{0}' and victim '{1}' must belong to opposing teams")]
    FriendlyFireKill(String, String),
    #[error("player '{0}' is currently defeated and awaiting respawn")]
    PlayerNotAlive(String),
    #[error("damage must be strictly positive (got {0})")]
    NonPositiveDamage(i32),
    #[error("all towers in {0:?} lane are already destroyed")]
    LaneTowersAlreadyDestroyed(LaneId),
    #[error("enemy Ancient Keep is invulnerable until at least one lane's Outer and Inner towers are destroyed")]
    KeepProtectedByTowers,
    #[error("match '{0}' has already settled ELO and gold rewards")]
    AlreadySettled(String),
}

/// Authoritative 5v5 Dota 2 / LoL-style Lane Battle match simulation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneBattleMatch {
    pub match_id: String,
    pub status: LaneBattleStatus,
    pub elapsed_seconds: u32,
    pub dawn_players: Vec<LanePlayerState>,
    pub dusk_players: Vec<LanePlayerState>,
    pub dawn_citadel: TeamCitadelState,
    pub dusk_citadel: TeamCitadelState,
    pub settled: bool,
}

impl LaneBattleMatch {
    /// Creates a new 5v5 Lane Battle in `HeroDraft` phase, validating that all
    /// 10 unique players have learned the rules from a Tavern/Inn NPC.
    pub fn new(
        match_id: impl Into<String>,
        dawn_player_ids: Vec<String>,
        dusk_player_ids: Vec<String>,
        learner_registry: &TavernGameLearner,
    ) -> Result<Self, LaneBattleError> {
        let match_id = match_id.into();
        if match_id.trim().is_empty() {
            return Err(LaneBattleError::EmptyMatchId);
        }
        if dawn_player_ids.len() != LANE_BATTLE_TEAM_SIZE
            || dusk_player_ids.len() != LANE_BATTLE_TEAM_SIZE
        {
            return Err(LaneBattleError::InvalidTeamCount {
                dawn: dawn_player_ids.len(),
                dusk: dusk_player_ids.len(),
            });
        }

        let mut seen = BTreeSet::new();
        for pid in dawn_player_ids.iter().chain(dusk_player_ids.iter()) {
            if pid.trim().is_empty() {
                return Err(LaneBattleError::EmptyPlayerId);
            }
            if !seen.insert(pid.clone()) {
                return Err(LaneBattleError::DuplicatePlayer(pid.clone()));
            }
            if !learner_registry.has_learned(pid) {
                return Err(LaneBattleError::PlayerNotTrainedByTavernNpc(pid.clone()));
            }
        }

        Ok(Self {
            match_id,
            status: LaneBattleStatus::HeroDraft,
            elapsed_seconds: 0,
            dawn_players: dawn_player_ids
                .into_iter()
                .map(|id| LanePlayerState::new(id, LaneTeam::Dawn))
                .collect(),
            dusk_players: dusk_player_ids
                .into_iter()
                .map(|id| LanePlayerState::new(id, LaneTeam::Dusk))
                .collect(),
            dawn_citadel: TeamCitadelState::new(LaneTeam::Dawn),
            dusk_citadel: TeamCitadelState::new(LaneTeam::Dusk),
            settled: false,
        })
    }

    /// Drafts a unique zero-pay-to-win hero and lane assignment for `player_id`.
    ///
    /// Returns `Ok(true)` when the 10th player finishes drafting and the match
    /// transitions automatically to `LaneBattleStatus::InProgress`.
    pub fn draft_hero(
        &mut self,
        player_id: &str,
        hero_id: &str,
        lane: LaneId,
    ) -> Result<bool, LaneBattleError> {
        if self.status != LaneBattleStatus::HeroDraft {
            return Err(LaneBattleError::InvalidMatchState(self.status));
        }

        let hero_def = veldris_lane_hero_roster()
            .into_iter()
            .find(|h| h.id == hero_id)
            .ok_or_else(|| LaneBattleError::UnknownHero(hero_id.to_string()))?;

        let hero_taken = self
            .all_players()
            .any(|p| p.drafted_hero.as_ref().map(|h| h.id.as_str()) == Some(hero_id));
        if hero_taken {
            return Err(LaneBattleError::HeroAlreadyDrafted(hero_id.to_string()));
        }

        let player = self.player_mut(player_id)?;
        if player.drafted_hero.is_some() {
            return Err(LaneBattleError::PlayerAlreadyDrafted(player_id.to_string()));
        }
        player.drafted_hero = Some(hero_def);
        player.assigned_lane = Some(lane);

        let all_drafted = self.all_players().all(|p| p.drafted_hero.is_some());
        if all_drafted {
            self.status = LaneBattleStatus::InProgress;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Convenience helper that drafts remaining undrafted players with unique
    /// balanced roster heroes across `Top`, `Mid`, and `Bot` lanes.
    pub fn auto_draft_remaining(&mut self) -> Result<(), LaneBattleError> {
        if self.status != LaneBattleStatus::HeroDraft {
            return Err(LaneBattleError::InvalidMatchState(self.status));
        }

        let roster = veldris_lane_hero_roster();
        let taken: BTreeSet<String> = self
            .all_players()
            .filter_map(|p| p.drafted_hero.as_ref().map(|h| h.id.clone()))
            .collect();

        let available: Vec<String> = roster
            .into_iter()
            .map(|h| h.id)
            .filter(|id| !taken.contains(id))
            .collect();

        let lane_cycle = [LaneId::Top, LaneId::Mid, LaneId::Bot, LaneId::Bot, LaneId::Top];
        let mut pending: Vec<(String, LaneId)> = Vec::new();
        for (idx, p) in self.dawn_players.iter().enumerate() {
            if p.drafted_hero.is_none() {
                pending.push((p.player_id.clone(), lane_cycle[idx % lane_cycle.len()]));
            }
        }
        for (idx, p) in self.dusk_players.iter().enumerate() {
            if p.drafted_hero.is_none() {
                pending.push((p.player_id.clone(), lane_cycle[idx % lane_cycle.len()]));
            }
        }

        for ((pid, lane), hero_id) in pending.into_iter().zip(available.into_iter()) {
            self.draft_hero(&pid, &hero_id, lane)?;
        }
        Ok(())
    }

    /// Advances active match clock (`elapsed_seconds`) and respawns defeated heroes.
    pub fn advance_time(&mut self, seconds: u32) -> Result<u32, LaneBattleError> {
        self.ensure_in_progress()?;
        self.elapsed_seconds = self.elapsed_seconds.saturating_add(seconds);
        if seconds > 0 {
            for p in self.dawn_players.iter_mut().chain(self.dusk_players.iter_mut()) {
                p.alive = true;
            }
        }
        Ok(self.elapsed_seconds)
    }

    /// Revives a defeated hero cleanly back into battle.
    pub fn respawn_player(&mut self, player_id: &str) -> Result<(), LaneBattleError> {
        self.ensure_in_progress()?;
        self.player_mut(player_id)?.alive = true;
        Ok(())
    }

    /// Records a PvP hero takedown, updating KDA, damage dealt, and active match time.
    pub fn record_hero_kill(
        &mut self,
        killer_id: &str,
        victim_id: &str,
        assist_ids: &[String],
        damage_dealt: i32,
        seconds_elapsed: u32,
    ) -> Result<(), LaneBattleError> {
        self.ensure_in_progress()?;
        if damage_dealt <= 0 {
            return Err(LaneBattleError::NonPositiveDamage(damage_dealt));
        }

        let killer_team = self.player_team(killer_id)?;
        let victim_team = self.player_team(victim_id)?;
        if killer_team == victim_team {
            return Err(LaneBattleError::FriendlyFireKill(
                killer_id.to_string(),
                victim_id.to_string(),
            ));
        }
        if !self.player(killer_id)?.alive {
            return Err(LaneBattleError::PlayerNotAlive(killer_id.to_string()));
        }
        if !self.player(victim_id)?.alive {
            return Err(LaneBattleError::PlayerNotAlive(victim_id.to_string()));
        }

        for assist_id in assist_ids {
            let team = self.player_team(assist_id)?;
            if team != killer_team {
                return Err(LaneBattleError::FriendlyFireKill(
                    assist_id.clone(),
                    victim_id.to_string(),
                ));
            }
        }

        let unique_assists: BTreeSet<&str> = assist_ids
            .iter()
            .map(String::as_str)
            .filter(|id| *id != killer_id)
            .collect();

        {
            let killer = self.player_mut(killer_id)?;
            killer.kills += 1;
            killer.hero_damage_dealt = killer.hero_damage_dealt.saturating_add(damage_dealt as u64);
        }
        {
            let victim = self.player_mut(victim_id)?;
            victim.deaths += 1;
            victim.alive = false;
        }
        for aid in unique_assists {
            self.player_mut(aid)?.assists += 1;
        }

        self.elapsed_seconds = self.elapsed_seconds.saturating_add(seconds_elapsed);
        Ok(())
    }

    /// Attacks the enemy team's frontmost standing tower (`Outer` before `Inner`) in `lane`.
    pub fn damage_tower(
        &mut self,
        attacker_id: &str,
        lane: LaneId,
        damage: i32,
        seconds_elapsed: u32,
    ) -> Result<TowerDamageOutcome, LaneBattleError> {
        self.ensure_in_progress()?;
        if damage <= 0 {
            return Err(LaneBattleError::NonPositiveDamage(damage));
        }
        let attacker = self.player(attacker_id)?;
        if !attacker.alive {
            return Err(LaneBattleError::PlayerNotAlive(attacker_id.to_string()));
        }
        let target_team = attacker.team.opponent();

        let (tier_hit, damage_applied, remaining_hp, tower_destroyed) = {
            let lane_state = self.citadel_mut(target_team).lane_mut(lane);
            if lane_state.outer_tower_hp > 0 {
                let before = lane_state.outer_tower_hp;
                lane_state.outer_tower_hp = (before - damage).max(0);
                (
                    TowerTier::Outer,
                    before - lane_state.outer_tower_hp,
                    lane_state.outer_tower_hp,
                    lane_state.outer_tower_hp == 0,
                )
            } else if lane_state.inner_tower_hp > 0 {
                let before = lane_state.inner_tower_hp;
                lane_state.inner_tower_hp = (before - damage).max(0);
                (
                    TowerTier::Inner,
                    before - lane_state.inner_tower_hp,
                    lane_state.inner_tower_hp,
                    lane_state.inner_tower_hp == 0,
                )
            } else {
                return Err(LaneBattleError::LaneTowersAlreadyDestroyed(lane));
            }
        };

        let attacker_mut = self.player_mut(attacker_id)?;
        attacker_mut.structure_damage_dealt = attacker_mut
            .structure_damage_dealt
            .saturating_add(damage_applied as u64);
        if tower_destroyed {
            attacker_mut.towers_destroyed += 1;
        }
        self.elapsed_seconds = self.elapsed_seconds.saturating_add(seconds_elapsed);

        Ok(TowerDamageOutcome {
            target_team,
            lane,
            tier_hit,
            damage_applied,
            remaining_hp,
            tower_destroyed,
        })
    }

    /// Attacks the enemy Ancient Keep (requires at least one breached lane) and ends the match at `0` HP.
    pub fn damage_ancient_keep(
        &mut self,
        attacker_id: &str,
        damage: i32,
        seconds_elapsed: u32,
    ) -> Result<KeepDamageOutcome, LaneBattleError> {
        self.ensure_in_progress()?;
        if damage <= 0 {
            return Err(LaneBattleError::NonPositiveDamage(damage));
        }
        let attacker = self.player(attacker_id)?;
        if !attacker.alive {
            return Err(LaneBattleError::PlayerNotAlive(attacker_id.to_string()));
        }
        let attacker_team = attacker.team;
        let target_team = attacker_team.opponent();

        let (damage_applied, remaining_hp, keep_destroyed) = {
            let citadel = self.citadel_mut(target_team);
            if !citadel.is_keep_vulnerable() {
                return Err(LaneBattleError::KeepProtectedByTowers);
            }
            let before = citadel.ancient_keep_hp;
            citadel.ancient_keep_hp = (before - damage).max(0);
            (
                before - citadel.ancient_keep_hp,
                citadel.ancient_keep_hp,
                citadel.ancient_keep_hp == 0,
            )
        };

        self.player_mut(attacker_id)?.structure_damage_dealt = self
            .player(attacker_id)?
            .structure_damage_dealt
            .saturating_add(damage_applied as u64);
        self.elapsed_seconds = self.elapsed_seconds.saturating_add(seconds_elapsed);

        if keep_destroyed {
            self.status = LaneBattleStatus::Completed {
                winning_team: attacker_team,
                losing_team: target_team,
            };
        }

        Ok(KeepDamageOutcome {
            target_team,
            damage_applied,
            remaining_hp,
            keep_destroyed,
        })
    }

    /// Returns the winning team once the match is completed.
    pub fn winner_team(&self) -> Option<LaneTeam> {
        match self.status {
            LaneBattleStatus::Completed { winning_team, .. } => Some(winning_team),
            LaneBattleStatus::HeroDraft | LaneBattleStatus::InProgress => None,
        }
    }

    /// Updates 5v5 team ELO via `elo.rs` and distributes time-calibrated winner gold via `rewards.rs`.
    pub fn settle_match(
        &mut self,
        registry: &mut TavernEloRegistry,
    ) -> Result<LaneBattleSettlement, LaneBattleError> {
        let (winning_team, losing_team) = match self.status {
            LaneBattleStatus::Completed {
                winning_team,
                losing_team,
            } => (winning_team, losing_team),
            _ => return Err(LaneBattleError::InvalidMatchState(self.status)),
        };

        if self.settled {
            return Err(LaneBattleError::AlreadySettled(self.match_id.clone()));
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
            TavernGameKind::LaneBattle5v5,
            &winner_ids,
            &loser_ids,
            MatchOutcome::Win,
        )?;

        let losing_citadel = match losing_team {
            LaneTeam::Dawn => &self.dawn_citadel,
            LaneTeam::Dusk => &self.dusk_citadel,
        };
        let breached_lanes = losing_citadel.breached_lane_count().max(1);
        let winner_payout = compute_winner_payout(
            TavernGameKind::LaneBattle5v5,
            self.elapsed_seconds,
            elo_result.team_a_avg_elo_before,
            breached_lanes,
        );

        let mut per_player_gold = BTreeMap::new();
        for pid in &winner_ids {
            per_player_gold.insert(pid.clone(), winner_payout.winner_gold);
        }
        for pid in &loser_ids {
            per_player_gold.insert(pid.clone(), winner_payout.loser_gold);
        }

        self.settled = true;

        Ok(LaneBattleSettlement {
            match_id: self.match_id.clone(),
            winning_team,
            losing_team,
            elapsed_seconds: self.elapsed_seconds,
            elo_result,
            winner_payout,
            per_player_gold,
            zero_pay_to_win: true,
        })
    }

    fn ensure_in_progress(&self) -> Result<(), LaneBattleError> {
        if self.status != LaneBattleStatus::InProgress {
            return Err(LaneBattleError::InvalidMatchState(self.status));
        }
        Ok(())
    }

    fn all_players(&self) -> impl Iterator<Item = &LanePlayerState> {
        self.dawn_players.iter().chain(self.dusk_players.iter())
    }

    fn team_players(&self, team: LaneTeam) -> &[LanePlayerState] {
        match team {
            LaneTeam::Dawn => &self.dawn_players,
            LaneTeam::Dusk => &self.dusk_players,
        }
    }

    fn citadel_mut(&mut self, team: LaneTeam) -> &mut TeamCitadelState {
        match team {
            LaneTeam::Dawn => &mut self.dawn_citadel,
            LaneTeam::Dusk => &mut self.dusk_citadel,
        }
    }

    fn player_team(&self, player_id: &str) -> Result<LaneTeam, LaneBattleError> {
        Ok(self.player(player_id)?.team)
    }

    fn player(&self, player_id: &str) -> Result<&LanePlayerState, LaneBattleError> {
        self.all_players()
            .find(|p| p.player_id == player_id)
            .ok_or_else(|| LaneBattleError::UnknownPlayer(player_id.to_string()))
    }

    fn player_mut(&mut self, player_id: &str) -> Result<&mut LanePlayerState, LaneBattleError> {
        self.dawn_players
            .iter_mut()
            .chain(self.dusk_players.iter_mut())
            .find(|p| p.player_id == player_id)
            .ok_or_else(|| LaneBattleError::UnknownPlayer(player_id.to_string()))
    }
}
