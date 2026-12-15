//! Server-authoritative Skyrim-style lockpicking simulation.
//!
//! The lock's `sweet_spot_deg` is strictly server-private and marked
//! `#[serde(skip_serializing)]` so it can never be leaked to clients over the wire.
//! Breaking a lockpick or forcing/failing a lock on another player's estate immediately
//! triggers a criminal flag and Karma penalty (Q1a = A).

use serde::{Deserialize, Serialize};

/// Starting durability for a fresh lockpick.
pub const PICK_MAX_DURABILITY: f32 = 100.0;

/// Minimum cylinder tension required inside the sweet spot to pop the lock open.
pub const UNLOCK_TENSION_THRESHOLD: f32 = 0.85;

/// Karma penalty applied when a robber breaks a pick or trips a lock alarm (Q1a = A).
pub const LOCKPICK_FAIL_KARMA_PENALTY: u32 = 200;

/// Lock difficulty tier for doors, chests, and physical estate safes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LockDifficulty {
    Simple,
    Sturdy,
    Reinforced,
    Masterwork,
    GrandVault,
}

impl LockDifficulty {
    /// Base half-width tolerance arc (in degrees) around the sweet spot at skill 0.
    pub fn base_tolerance_deg(self) -> f32 {
        match self {
            Self::Simple => 22.0,
            Self::Sturdy => 15.0,
            Self::Reinforced => 10.0,
            Self::Masterwork => 6.0,
            Self::GrandVault => 3.5,
        }
    }

    /// Multiplier applied to lockpick stress damage when pushing against resistance.
    pub fn stress_multiplier(self) -> f32 {
        match self {
            Self::Simple => 0.85,
            Self::Sturdy => 1.15,
            Self::Reinforced => 1.50,
            Self::Masterwork => 2.00,
            Self::GrandVault => 2.65,
        }
    }
}

/// Wire-safe feedback returned to the client after each lockpick turn attempt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LockpickFeedback {
    /// Cylinder rotation progress in `0.0..=1.0` (`1.0` when unlocked).
    pub rotation_progress: f32,
    /// Remaining durability of the active lockpick (`0.0..=100.0`).
    pub pick_durability: f32,
    /// True if the pick snapped during this attempt (or was already broken).
    pub pick_broke: bool,
    /// True when the lock cylinder turned all the way and opened.
    pub unlocked: bool,
    /// True if the estate lock alarm has been tripped.
    pub alarm_triggered: bool,
    /// True if an instant criminal flag was triggered (Q1a = A).
    pub criminal_flag_triggered: bool,
    /// Karma penalty issued on criminal alarm / broken pick (`200` on failure).
    pub karma_penalty: u32,
    /// True when the cylinder jammed against resistance during this turn.
    pub resistance_hit: bool,
    /// Total turn attempts recorded in this session.
    pub attempts: u32,
}

/// Authoritative server-side Skyrim-style lockpicking session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LockpickSession {
    /// Secret sweet-spot angle in `0.0..=180.0`. Strictly private and never serialized!
    #[serde(skip_serializing, default)]
    sweet_spot_deg: f32,
    pub difficulty: LockDifficulty,
    pub pick_durability: f32,
    pub attempts: u32,
    pub unlocked: bool,
    pub alarm_triggered: bool,
    pub criminal_flag_triggered: bool,
    pub karma_penalty: u32,
}

impl LockpickSession {
    /// Create a session with an explicit server-side sweet-spot angle (clamped to `0.0..=180.0`).
    pub fn new(difficulty: LockDifficulty, sweet_spot_deg: f32) -> Self {
        Self {
            sweet_spot_deg: sweet_spot_deg.clamp(0.0, 180.0),
            difficulty,
            pick_durability: PICK_MAX_DURABILITY,
            attempts: 0,
            unlocked: false,
            alarm_triggered: false,
            criminal_flag_triggered: false,
            karma_penalty: 0,
        }
    }

    /// Deterministically generate a server-side sweet spot in `[10.0, 170.0]` from a seed.
    pub fn from_seed(difficulty: LockDifficulty, seed: u64) -> Self {
        // SplitMix64 mixing step for deterministic, dependency-free angle derivation.
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        let normalized = (z % 16_001) as f32 / 100.0; // 0.00 ..= 160.00
        Self::new(difficulty, 10.0 + normalized)
    }

    /// Effective sweet-spot half-width tolerance (degrees) for a given lockpicking skill.
    pub fn tolerance_deg(&self, lockpicking_skill: u32) -> f32 {
        let skill_bonus = (lockpicking_skill.min(100) as f32) * 0.12;
        (self.difficulty.base_tolerance_deg() + skill_bonus).min(45.0)
    }

    /// Attempt to turn the lock cylinder at `angle_deg` (`0..=180`) with `tension` (`0..=1`).
    pub fn attempt_turn(
        &mut self,
        angle_deg: f32,
        tension: f32,
        lockpicking_skill: u32,
    ) -> LockpickFeedback {
        if self.unlocked {
            return LockpickFeedback {
                rotation_progress: 1.0,
                pick_durability: self.pick_durability,
                pick_broke: false,
                unlocked: true,
                alarm_triggered: self.alarm_triggered,
                criminal_flag_triggered: self.criminal_flag_triggered,
                karma_penalty: self.karma_penalty,
                resistance_hit: false,
                attempts: self.attempts,
            };
        }

        if self.pick_durability <= 0.0 {
            return LockpickFeedback {
                rotation_progress: 0.0,
                pick_durability: 0.0,
                pick_broke: true,
                unlocked: false,
                alarm_triggered: self.alarm_triggered,
                criminal_flag_triggered: self.criminal_flag_triggered,
                karma_penalty: self.karma_penalty,
                resistance_hit: true,
                attempts: self.attempts,
            };
        }

        let angle = angle_deg.clamp(0.0, 180.0);
        let applied_tension = tension.clamp(0.0, 1.0);
        self.attempts = self.attempts.saturating_add(1);

        let angular_distance = (angle - self.sweet_spot_deg).abs();
        let tolerance = self.tolerance_deg(lockpicking_skill);

        if angular_distance <= tolerance {
            if applied_tension >= UNLOCK_TENSION_THRESHOLD {
                self.unlocked = true;
                return LockpickFeedback {
                    rotation_progress: 1.0,
                    pick_durability: self.pick_durability,
                    pick_broke: false,
                    unlocked: true,
                    alarm_triggered: self.alarm_triggered,
                    criminal_flag_triggered: self.criminal_flag_triggered,
                    karma_penalty: self.karma_penalty,
                    resistance_hit: false,
                    attempts: self.attempts,
                };
            }

            // Inside the sweet spot, cylinder turns cleanly up to the applied tension.
            return LockpickFeedback {
                rotation_progress: applied_tension,
                pick_durability: self.pick_durability,
                pick_broke: false,
                unlocked: false,
                alarm_triggered: self.alarm_triggered,
                criminal_flag_triggered: self.criminal_flag_triggered,
                karma_penalty: self.karma_penalty,
                resistance_hit: false,
                attempts: self.attempts,
            };
        }

        // Outside the sweet spot: cylinder rotates proportionally up to its resistance stop.
        let excess_deg = angular_distance - tolerance;
        let max_arc_deg = 90.0_f32;
        let resistance_point = (1.0 - (excess_deg / max_arc_deg)).clamp(0.0, 0.90);
        let rotation_progress = applied_tension.min(resistance_point);
        let over_tension = (applied_tension - resistance_point).max(0.0);
        let resistance_hit = over_tension > 0.0 || applied_tension >= 0.25;

        // Higher lockpicking skill reduces pick wear slightly (up to 35% at skill 100).
        let skill_mitigation = 1.0 - (lockpicking_skill.min(100) as f32 * 0.0035);
        let raw_stress = (14.0
            + over_tension * 58.0
            + (excess_deg / max_arc_deg).min(1.0) * 18.0)
            * self.difficulty.stress_multiplier()
            * skill_mitigation
            * applied_tension.max(0.20);

        self.pick_durability = (self.pick_durability - raw_stress).max(0.0);
        let pick_broke = self.pick_durability <= 0.0;

        if pick_broke {
            self.alarm_triggered = true;
            self.criminal_flag_triggered = true;
            self.karma_penalty = LOCKPICK_FAIL_KARMA_PENALTY;
        }

        LockpickFeedback {
            rotation_progress,
            pick_durability: self.pick_durability,
            pick_broke,
            unlocked: false,
            alarm_triggered: self.alarm_triggered,
            criminal_flag_triggered: self.criminal_flag_triggered,
            karma_penalty: self.karma_penalty,
            resistance_hit,
            attempts: self.attempts,
        }
    }

    /// Explicitly fail or force a lock inside another player's estate, immediately
    /// sounding the alarm and issuing a criminal flag + 200 Karma penalty (Q1a = A).
    pub fn fail_attempt_alarm(&mut self) -> LockpickFeedback {
        self.attempts = self.attempts.saturating_add(1);
        self.pick_durability = 0.0;
        self.unlocked = false;
        self.alarm_triggered = true;
        self.criminal_flag_triggered = true;
        self.karma_penalty = LOCKPICK_FAIL_KARMA_PENALTY;

        LockpickFeedback {
            rotation_progress: 0.0,
            pick_durability: 0.0,
            pick_broke: true,
            unlocked: false,
            alarm_triggered: true,
            criminal_flag_triggered: true,
            karma_penalty: LOCKPICK_FAIL_KARMA_PENALTY,
            resistance_hit: true,
            attempts: self.attempts,
        }
    }

    /// Load a fresh lockpick to continue an active session without resetting alarm/attempt history.
    pub fn insert_fresh_pick(&mut self) {
        if !self.unlocked {
            self.pick_durability = PICK_MAX_DURABILITY;
        }
    }
}
