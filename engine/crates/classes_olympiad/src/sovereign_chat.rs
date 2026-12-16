//! *Last Kingdom*-Style Top 10% Global Sovereign Chat (`Sovereign Voice`).
//!
//! Models Veldris's global broadcast relay (`book_45_sovereign_voice_ten_percent.json`):
//! - Computes the exact Top 10% threshold across the realm's active leaderboard
//!   (`ceil(0.10 * population)` using exact integer arithmetic).
//! - Gates global broadcast access strictly to **Top 10% players + Olympiad Heroes**.
//! - Enforces anti-spam cooldowns & **Zero Pay-to-Win** (coins cannot buy chat access).

use crate::classes::{ClassId, Race};
use crate::olympiad::OlympiadCycle;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use thiserror::Error;

/// Default cooldown (seconds) between global Sovereign Chat broadcasts for Top 10% speakers.
pub const DEFAULT_TOP_TEN_COOLDOWN_SECS: u64 = 60;

/// Default cooldown (seconds) between global Sovereign Chat broadcasts for reigning Olympiad Heroes.
pub const DEFAULT_HERO_COOLDOWN_SECS: u64 = 30;

/// Default maximum message length in Unicode scalar characters.
pub const MAX_SOVEREIGN_MESSAGE_CHARS: usize = 240;

/// Default retained broadcast log size.
pub const DEFAULT_HISTORY_CAPACITY: usize = 200;

/// Exact `ceil(0.10 * population)` calculation without floating-point rounding drift.
pub const fn top_ten_percent_slot_count(population: usize) -> usize {
    population.div_ceil(10)
}

/// Configuration for the realm's Top 10% Global Sovereign Chat channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SovereignChatConfig {
    pub top_ten_cooldown_secs: u64,
    pub hero_cooldown_secs: u64,
    pub max_message_chars: usize,
    pub history_capacity: usize,
    pub min_standing_score: u64,
}

impl Default for SovereignChatConfig {
    fn default() -> Self {
        Self {
            top_ten_cooldown_secs: DEFAULT_TOP_TEN_COOLDOWN_SECS,
            hero_cooldown_secs: DEFAULT_HERO_COOLDOWN_SECS,
            max_message_chars: MAX_SOVEREIGN_MESSAGE_CHARS,
            history_capacity: DEFAULT_HISTORY_CAPACITY,
            min_standing_score: 0,
        }
    }
}

/// Active player entry on the realm standing leaderboard (earned strictly in-game).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RealmStandingEntry {
    pub player_id: String,
    pub player_name: String,
    pub race: Race,
    pub class_id: Option<ClassId>,
    pub level: u8,
    /// Pure earned mastery/renown score across combat, Olympiad, crafting, lore, and quests.
    pub earned_standing_score: u64,
    pub olympiad_points: u32,
}

/// Reason a player holds global Sovereign Voice broadcast permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SovereignAccessBadge {
    TopTenPercent { rank: usize, top_slots: usize },
    OlympiadHero { race: Race, class_id: ClassId },
    TopTenAndHero { rank: usize, top_slots: usize, race: Race, class_id: ClassId },
}

/// Computed Top 10% leaderboard threshold snapshot for the active realm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopTenThresholdSnapshot {
    pub active_population: usize,
    pub top_ten_slots: usize,
    pub threshold_score: u64,
    pub qualifying_top_ten_ids: Vec<String>,
    pub hero_override_ids: Vec<String>,
}

/// A published message delivered across the global Sovereign Chat relay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SovereignBroadcast {
    pub sequence: u64,
    pub sender_id: String,
    pub sender_name: String,
    pub badge: SovereignAccessBadge,
    pub message: String,
    pub timestamp_secs: u64,
}

/// Errors produced by Top 10% Sovereign Chat gating and cooldown checks.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SovereignChatError {
    #[error("player_id cannot be empty")]
    EmptyPlayerId,
    #[error("global broadcast message cannot be empty")]
    EmptyMessage,
    #[error("message length {len} chars exceeds max {max} chars")]
    MessageTooLong { len: usize, max: usize },
    #[error("player '{0}' is not on the active realm roster")]
    PlayerNotRegistered(String),
    #[error(
        "player '{player_id}' lacks Sovereign Voice access (rank {rank}/{population}, top {top_slots} allowed, score {score} vs threshold {threshold_score})"
    )]
    AccessDenied {
        player_id: String,
        rank: usize,
        population: usize,
        top_slots: usize,
        score: u64,
        threshold_score: u64,
    },
    #[error("Sovereign Voice cooldown active for '{player_id}': wait {remaining_secs}s")]
    CooldownActive {
        player_id: String,
        remaining_secs: u64,
    },
    #[error("zero pay-to-win violation: global chat megaphones cannot be bought with coin")]
    ZeroPayToWinViolation,
}

/// Realm-wide Top 10% Global Sovereign Chat controller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SovereignChatChannel {
    pub config: SovereignChatConfig,
    pub roster: BTreeMap<String, RealmStandingEntry>,
    pub olympiad_heroes: BTreeMap<String, (Race, ClassId)>,
    pub last_broadcast_secs: BTreeMap<String, u64>,
    pub history: VecDeque<SovereignBroadcast>,
    pub next_sequence: u64,
}

impl Default for SovereignChatChannel {
    fn default() -> Self {
        Self::new(SovereignChatConfig::default())
    }
}

impl SovereignChatChannel {
    pub fn new(config: SovereignChatConfig) -> Self {
        Self {
            config,
            roster: BTreeMap::new(),
            olympiad_heroes: BTreeMap::new(),
            last_broadcast_secs: BTreeMap::new(),
            history: VecDeque::new(),
            next_sequence: 1,
        }
    }

    /// Insert or update an active player's earned standing on the realm leaderboard.
    pub fn upsert_player(&mut self, entry: RealmStandingEntry) -> Result<(), SovereignChatError> {
        if entry.player_id.trim().is_empty() {
            return Err(SovereignChatError::EmptyPlayerId);
        }
        self.roster.insert(entry.player_id.clone(), entry);
        Ok(())
    }

    /// Remove an inactive/logged-out player from the active realm leaderboard.
    pub fn remove_player(&mut self, player_id: &str) -> bool {
        self.roster.remove(player_id).is_some()
    }

    /// Grant or revoke reigning Olympiad Hero chat access for a player.
    pub fn set_olympiad_hero(
        &mut self,
        player_id: impl Into<String>,
        race: Race,
        class_id: ClassId,
    ) {
        self.olympiad_heroes
            .insert(player_id.into(), (race, class_id));
    }

    /// Synchronize reigning Olympiad Heroes directly from a finalized `OlympiadCycle`.
    pub fn sync_olympiad_heroes(&mut self, cycle: &OlympiadCycle) {
        self.olympiad_heroes.clear();
        for hero in cycle.heroes.values() {
            self.olympiad_heroes
                .insert(hero.player_id.clone(), (hero.race, hero.class_id));
        }
    }

    /// Sort the active realm leaderboard deterministically from highest standing to lowest.
    pub fn ranked_roster(&self) -> Vec<&RealmStandingEntry> {
        let mut ranked: Vec<&RealmStandingEntry> = self.roster.values().collect();
        ranked.sort_by(|a, b| {
            b.earned_standing_score
                .cmp(&a.earned_standing_score)
                .then_with(|| b.olympiad_points.cmp(&a.olympiad_points))
                .then_with(|| b.level.cmp(&a.level))
                .then_with(|| a.player_id.cmp(&b.player_id))
        });
        ranked
    }

    /// Compute the exact Top 10% (`ceil(0.10 * population)`) cutoff snapshot across the realm.
    pub fn threshold_snapshot(&self) -> TopTenThresholdSnapshot {
        let ranked = self.ranked_roster();
        let active_population = ranked.len();
        let top_ten_slots = top_ten_percent_slot_count(active_population);

        let threshold_score = if top_ten_slots == 0 {
            0
        } else {
            ranked[top_ten_slots - 1]
                .earned_standing_score
                .max(self.config.min_standing_score)
        };

        let qualifying_top_ten_ids: Vec<String> = ranked
            .iter()
            .take(top_ten_slots)
            .filter(|e| e.earned_standing_score >= self.config.min_standing_score)
            .map(|e| e.player_id.clone())
            .collect();

        let top_set: BTreeSet<&str> = qualifying_top_ten_ids.iter().map(|s| s.as_str()).collect();
        let hero_override_ids: Vec<String> = self
            .olympiad_heroes
            .keys()
            .filter(|id| self.roster.contains_key(*id) && !top_set.contains(id.as_str()))
            .cloned()
            .collect();

        TopTenThresholdSnapshot {
            active_population,
            top_ten_slots,
            threshold_score,
            qualifying_top_ten_ids,
            hero_override_ids,
        }
    }

    /// Evaluate whether `player_id` currently holds Sovereign Voice broadcast permission.
    pub fn evaluate_access(&self, player_id: &str) -> Result<SovereignAccessBadge, SovereignChatError> {
        let entry = self
            .roster
            .get(player_id)
            .ok_or_else(|| SovereignChatError::PlayerNotRegistered(player_id.to_string()))?;

        let ranked = self.ranked_roster();
        let population = ranked.len();
        let top_slots = top_ten_percent_slot_count(population);
        let rank_zero_based = ranked
            .iter()
            .position(|e| e.player_id == player_id)
            .expect("present in roster");
        let rank = rank_zero_based + 1;
        let threshold_score = if top_slots == 0 {
            0
        } else {
            ranked[top_slots - 1]
                .earned_standing_score
                .max(self.config.min_standing_score)
        };

        let in_top_ten =
            rank <= top_slots && entry.earned_standing_score >= self.config.min_standing_score;
        let hero = self.olympiad_heroes.get(player_id).copied();

        match (in_top_ten, hero) {
            (true, Some((race, class_id))) => Ok(SovereignAccessBadge::TopTenAndHero {
                rank,
                top_slots,
                race,
                class_id,
            }),
            (true, None) => Ok(SovereignAccessBadge::TopTenPercent { rank, top_slots }),
            (false, Some((race, class_id))) => {
                Ok(SovereignAccessBadge::OlympiadHero { race, class_id })
            }
            (false, None) => Err(SovereignChatError::AccessDenied {
                player_id: player_id.to_string(),
                rank,
                population,
                top_slots,
                score: entry.earned_standing_score,
                threshold_score,
            }),
        }
    }

    /// Return remaining cooldown seconds for `player_id` at `now_secs` (`0` if ready).
    pub fn cooldown_remaining_secs(&self, player_id: &str, now_secs: u64) -> u64 {
        let Some(&last_sent) = self.last_broadcast_secs.get(player_id) else {
            return 0;
        };
        let cooldown = if self.olympiad_heroes.contains_key(player_id) {
            self.config.hero_cooldown_secs
        } else {
            self.config.top_ten_cooldown_secs
        };
        last_sent.saturating_add(cooldown).saturating_sub(now_secs)
    }

    /// Attempt to broadcast a message on the global Sovereign Voice channel.
    pub fn send_global_message(
        &mut self,
        player_id: &str,
        message: &str,
        now_secs: u64,
    ) -> Result<SovereignBroadcast, SovereignChatError> {
        let trimmed = message.trim();
        if trimmed.is_empty() {
            return Err(SovereignChatError::EmptyMessage);
        }
        let char_len = trimmed.chars().count();
        if char_len > self.config.max_message_chars {
            return Err(SovereignChatError::MessageTooLong {
                len: char_len,
                max: self.config.max_message_chars,
            });
        }

        let badge = self.evaluate_access(player_id)?;
        let remaining = self.cooldown_remaining_secs(player_id, now_secs);
        if remaining > 0 {
            return Err(SovereignChatError::CooldownActive {
                player_id: player_id.to_string(),
                remaining_secs: remaining,
            });
        }

        let sender_name = self
            .roster
            .get(player_id)
            .expect("verified by evaluate_access")
            .player_name
            .clone();

        self.last_broadcast_secs
            .insert(player_id.to_string(), now_secs);

        let broadcast = SovereignBroadcast {
            sequence: self.next_sequence,
            sender_id: player_id.to_string(),
            sender_name,
            badge,
            message: trimmed.to_string(),
            timestamp_secs: now_secs,
        };
        self.next_sequence += 1;

        if self.config.history_capacity > 0 {
            if self.history.len() >= self.config.history_capacity {
                self.history.pop_front();
            }
            self.history.push_back(broadcast.clone());
        }

        Ok(broadcast)
    }

    /// Explicitly reject any paid megaphone or coin-based bypass attempt.
    pub fn attempt_paid_broadcast_bypass(&mut self, _player_id: &str) -> Result<(), SovereignChatError> {
        Err(SovereignChatError::ZeroPayToWinViolation)
    }
}
