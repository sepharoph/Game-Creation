//! Authoritative server-side movement anti-cheat and O(1) per-socket rate limiting.
//!
//! Designed for high-density Veldris Castle Sieges (500+ players in one area):
//! - `MovementValidator` enforces per-player physics envelopes `(pos, timestamp_ms)`
//!   with sprint, jump-arc, and server-granted zone-handoff support plus strike tracking.
//! - `TokenBucketRateLimiter` provides O(1), zero-allocation sliding token buckets
//!   per socket to stop packet-flood DoS attacks before deserialization.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

fn default_max_dt_ms() -> u64 {
    1_000
}

fn default_max_clock_skew_ms() -> u64 {
    250
}

fn default_max_timestamp_leap_ms() -> u64 {
    15_000
}

fn default_max_jump_height_m() -> f32 {
    2.8
}

fn default_max_jump_air_time_ms() -> u64 {
    1_600
}

fn default_jump_budget_refill_mps() -> f32 {
    2.8
}

/// Tunable authoritative movement validation rules.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MovementConfig {
    /// Base ground walking speed in meters per second.
    pub base_walk_mps: f32,
    /// Sprint speed multiplier relative to `base_walk_mps`.
    pub sprint_multiplier: f32,
    /// Multiplicative tolerance on max speed (default `1.18` = +18% grace).
    pub speed_tolerance_factor: f32,
    /// Additive latency-jitter speed grace in meters per second.
    pub latency_grace_mps: f32,
    /// Epsilon displacement allowed on duplicate `0ms` delta timestamps.
    pub zero_dt_epsilon_m: f32,
    /// Hard maximum single-packet 3D displacement in meters without a granted zone handoff.
    pub max_single_step_m: f32,
    /// Maximum single-packet upward step (stairs/slopes) when not jumping.
    pub max_step_up_m: f32,
    /// Maximum upward speed along slopes/stairs when not jumping (m/s).
    pub max_slope_up_mps: f32,
    /// Maximum upward jump velocity (m/s) when `is_jumping == true`.
    pub max_jump_up_mps: f32,
    /// Maximum upward displacement (m) in a single packet while jumping.
    pub max_jump_step_m: f32,
    /// Maximum downward fall speed (m/s).
    pub max_fall_mps: f32,
    /// Strike threshold after which the server should disconnect/kick the player.
    pub kick_strike_threshold: u32,
    /// Maximum effective `dt` (in ms) credited to any single movement step (default `1000 ms`).
    #[serde(default = "default_max_dt_ms")]
    pub max_dt_ms: u64,
    /// Maximum allowed client clock lead over authoritative server time (default `250 ms`).
    #[serde(default = "default_max_clock_skew_ms")]
    pub max_clock_skew_ms: u64,
    /// Hard upper bound on a single client timestamp leap when no server clock is supplied (default `15000 ms`).
    #[serde(default = "default_max_timestamp_leap_ms")]
    pub max_timestamp_leap_ms: u64,
    /// Maximum cumulative vertical climb height (m) for a single jump arc (default `2.8 m`, cleanly permitting `<= 2.6 m` peaks).
    #[serde(default = "default_max_jump_height_m")]
    pub max_jump_height_m: f32,
    /// Maximum ascending/hovering air time (ms) in a single jump before triggering `FlyHack` (default `1600 ms`).
    #[serde(default = "default_max_jump_air_time_ms")]
    pub max_jump_air_time_ms: u64,
    /// Grounded jump-budget refill rate in vertical meters per second (default `2.8 m/s`).
    #[serde(default = "default_jump_budget_refill_mps")]
    pub jump_budget_refill_mps: f32,
}

impl Default for MovementConfig {
    fn default() -> Self {
        Self {
            base_walk_mps: 6.0,
            sprint_multiplier: 1.45,
            speed_tolerance_factor: 1.18,
            latency_grace_mps: 1.25,
            zero_dt_epsilon_m: 0.01,
            max_single_step_m: 24.0,
            max_step_up_m: 2.5,
            max_slope_up_mps: 7.5,
            max_jump_up_mps: 11.0,
            max_jump_step_m: 4.5,
            max_fall_mps: 55.0,
            kick_strike_threshold: 5,
            max_dt_ms: default_max_dt_ms(),
            max_clock_skew_ms: default_max_clock_skew_ms(),
            max_timestamp_leap_ms: default_max_timestamp_leap_ms(),
            max_jump_height_m: default_max_jump_height_m(),
            max_jump_air_time_ms: default_max_jump_air_time_ms(),
            jump_budget_refill_mps: default_jump_budget_refill_mps(),
        }
    }
}

/// Incoming client movement sample submitted for authoritative validation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MoveSample {
    pub position: [f32; 3],
    pub timestamp_ms: u64,
    pub is_sprinting: bool,
    pub is_jumping: bool,
}

/// Specific anti-cheat violation causing a movement sample to be rejected.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum MovementRejection {
    #[error("non-finite coordinate (NaN or Infinity) in movement update")]
    NonFinitePosition,

    #[error("movement timestamp regressed: got {timestamp_ms}ms < last accepted {last_timestamp_ms}ms")]
    TimestampRegression {
        timestamp_ms: u64,
        last_timestamp_ms: u64,
    },

    #[error("client timestamp inflated: dt {client_dt_ms}ms exceeds allowed window {max_allowed_dt_ms}ms")]
    TimestampInflation {
        client_dt_ms: u64,
        max_allowed_dt_ms: u64,
    },

    #[error("illegal teleport: moved {distance_m:.2}m in one step (max {max_step_m:.2}m)")]
    IllegalTeleport { distance_m: f32, max_step_m: f32 },

    #[error("speedhack detected: {observed_mps:.2} m/s exceeds allowed {allowed_mps:.2} m/s")]
    SpeedHack {
        observed_mps: f32,
        allowed_mps: f32,
    },

    #[error("vertical movement exploit: delta_y {delta_y_m:.2}m ({vertical_mps:.2} m/s) exceeds envelope")]
    VerticalExploit { delta_y_m: f32, vertical_mps: f32 },

    #[error("flyhack / jump budget exceeded: cumulative climb {cumulative_climb_m:.2}m, air time {air_time_ms}ms")]
    FlyHack {
        cumulative_climb_m: f32,
        air_time_ms: u64,
    },
}

#[derive(Debug, Clone, Copy)]
struct GrantedHandoff {
    target_pos: [f32; 3],
    tolerance_m: f32,
    expires_at_ms: u64,
}

#[derive(Debug, Clone, Default)]
struct PlayerMoveState {
    last_accepted: Option<([f32; 3], u64)>,
    last_server_ms: Option<u64>,
    server_time_budget_ms: u64,
    jump_start_y: Option<f32>,
    jump_peak_y: f32,
    jump_air_time_ms: u64,
    jump_descending: bool,
    jump_budget_m: f32,
    budgets_initialized: bool,
    strikes: u32,
    last_rejection: Option<MovementRejection>,
    pending_handoff: Option<GrantedHandoff>,
}

impl PlayerMoveState {
    #[inline]
    fn ensure_budgets_initialized(&mut self, cfg: &MovementConfig) {
        if !self.budgets_initialized {
            self.server_time_budget_ms = cfg.max_clock_skew_ms;
            self.jump_budget_m = cfg.max_jump_height_m;
            self.budgets_initialized = true;
        }
    }

    #[inline]
    fn reset_jump_state(&mut self, cfg: &MovementConfig, ground_y: f32) {
        self.jump_start_y = None;
        self.jump_peak_y = ground_y;
        self.jump_air_time_ms = 0;
        self.jump_descending = false;
        self.jump_budget_m = cfg.max_jump_height_m;
    }

    #[inline]
    fn record_rejection(&mut self, err: MovementRejection) -> MovementRejection {
        self.strikes = self.strikes.saturating_add(1);
        self.last_rejection = Some(err.clone());
        err
    }
}

/// Authoritative server-side movement validator tracking `(pos, timestamp_ms)` per player.
#[derive(Debug, Clone)]
pub struct MovementValidator {
    config: MovementConfig,
    players: HashMap<u64, PlayerMoveState>,
}

impl Default for MovementValidator {
    fn default() -> Self {
        Self::new(MovementConfig::default())
    }
}

impl MovementValidator {
    /// Create a validator with the supplied physics & anti-cheat configuration.
    pub fn new(config: MovementConfig) -> Self {
        Self {
            config,
            players: HashMap::new(),
        }
    }

    /// Inspect the active validation configuration.
    #[inline]
    pub fn config(&self) -> &MovementConfig {
        &self.config
    }

    /// Initialize or reset a player's authoritative baseline `(pos, timestamp_ms)` upon spawn.
    pub fn register_player(&mut self, player_id: u64, spawn_pos: [f32; 3], timestamp_ms: u64) {
        let cfg = self.config;
        let state = self.players.entry(player_id).or_default();
        state.ensure_budgets_initialized(&cfg);
        if is_finite_vec3(spawn_pos) {
            state.last_accepted = Some((spawn_pos, timestamp_ms));
            state.reset_jump_state(&cfg, spawn_pos[1]);
        }
        state.last_server_ms = None;
        state.server_time_budget_ms = cfg.max_clock_skew_ms;
        state.pending_handoff = None;
    }

    /// Initialize or reset a player's authoritative baseline with an authoritative server clock.
    pub fn register_player_with_server_time(
        &mut self,
        player_id: u64,
        spawn_pos: [f32; 3],
        client_timestamp_ms: u64,
        server_now_ms: u64,
    ) {
        self.register_player(player_id, spawn_pos, client_timestamp_ms);
        if let Some(state) = self.players.get_mut(&player_id) {
            state.last_server_ms = Some(server_now_ms);
        }
    }

    /// Remove a disconnected player's tracking entry.
    pub fn remove_player(&mut self, player_id: u64) {
        self.players.remove(&player_id);
    }

    /// Authorize an upcoming server-initiated teleport or seamless zone handoff.
    ///
    /// When the player next reports a position within `tolerance_m` of `target_pos`
    /// at or before `expires_at_ms`, the jump is accepted and consumes the handoff token.
    pub fn grant_zone_handoff(
        &mut self,
        player_id: u64,
        target_pos: [f32; 3],
        tolerance_m: f32,
        expires_at_ms: u64,
    ) {
        if !is_finite_vec3(target_pos) {
            return;
        }
        let state = self.players.entry(player_id).or_default();
        state.pending_handoff = Some(GrantedHandoff {
            target_pos,
            tolerance_m: tolerance_m.max(0.5),
            expires_at_ms,
        });
    }

    /// Return the last accepted `(position, timestamp_ms)` for `player_id`.
    #[inline]
    pub fn last_accepted(&self, player_id: u64) -> Option<([f32; 3], u64)> {
        self.players.get(&player_id).and_then(|s| s.last_accepted)
    }

    /// Return total anti-cheat violation strikes accumulated by `player_id`.
    #[inline]
    pub fn strikes(&self, player_id: u64) -> u32 {
        self.players.get(&player_id).map_or(0, |s| s.strikes)
    }

    /// Return the most recent rejection reason for `player_id`, if any.
    #[inline]
    pub fn last_rejection(&self, player_id: u64) -> Option<&MovementRejection> {
        self.players
            .get(&player_id)
            .and_then(|s| s.last_rejection.as_ref())
    }

    /// Whether `player_id` has reached or exceeded `kick_strike_threshold`.
    #[inline]
    pub fn should_kick(&self, player_id: u64) -> bool {
        self.strikes(player_id) >= self.config.kick_strike_threshold
    }

    /// Validate a client movement update against the player's last accepted state.
    ///
    /// Clamps effective `dt` to `config.max_dt_ms`, rejects extreme client timestamp leaps,
    /// and enforces vertical jump / air-time budgets. For strict server-clock bounding against
    /// client time-dilation exploits, prefer [`Self::validate_move_with_server_time`].
    ///
    /// Rejected updates increment the player's violation strike count and leave
    /// `last_accepted` unchanged so cheaters cannot inch forward via failed packets.
    pub fn validate_move(
        &mut self,
        player_id: u64,
        sample: MoveSample,
    ) -> Result<(), MovementRejection> {
        self.validate_move_inner(player_id, sample, None)
    }

    /// Validate a client movement update bounded by the authoritative `server_now_ms` clock.
    ///
    /// Prevents clients from inflating `sample.timestamp_ms` (e.g., `timestamp_ms += 60_000`
    /// or sustained 2x time dilation) to disguise teleports or speedhacks, while tolerating
    /// legitimate network jitter up to `config.max_clock_skew_ms`.
    pub fn validate_move_with_server_time(
        &mut self,
        player_id: u64,
        sample: MoveSample,
        server_now_ms: u64,
    ) -> Result<(), MovementRejection> {
        self.validate_move_inner(player_id, sample, Some(server_now_ms))
    }

    fn validate_move_inner(
        &mut self,
        player_id: u64,
        sample: MoveSample,
        server_now_ms: Option<u64>,
    ) -> Result<(), MovementRejection> {
        let cfg = self.config;
        let state = self.players.entry(player_id).or_default();
        state.ensure_budgets_initialized(&cfg);

        if !is_finite_vec3(sample.position) {
            return Err(state.record_rejection(MovementRejection::NonFinitePosition));
        }

        let Some((last_pos, last_ts)) = state.last_accepted else {
            state.last_accepted = Some((sample.position, sample.timestamp_ms));
            state.last_server_ms = server_now_ms;
            state.reset_jump_state(&cfg, sample.position[1]);
            return Ok(());
        };

        if sample.timestamp_ms < last_ts {
            return Err(state.record_rejection(MovementRejection::TimestampRegression {
                timestamp_ms: sample.timestamp_ms,
                last_timestamp_ms: last_ts,
            }));
        }

        // Check server-granted zone handoff before applying normal displacement limits.
        let handoff_clock_ms = server_now_ms.unwrap_or(sample.timestamp_ms);
        if let Some(handoff) = state.pending_handoff {
            if handoff_clock_ms <= handoff.expires_at_ms {
                if distance_3d(sample.position, handoff.target_pos) <= handoff.tolerance_m {
                    state.pending_handoff = None;
                    state.last_accepted = Some((sample.position, sample.timestamp_ms));
                    if let Some(srv) = server_now_ms {
                        state.last_server_ms = Some(srv);
                    }
                    state.reset_jump_state(&cfg, sample.position[1]);
                    return Ok(());
                }
            } else {
                state.pending_handoff = None;
            }
        }

        let dx = sample.position[0] - last_pos[0];
        let dy = sample.position[1] - last_pos[1];
        let dz = sample.position[2] - last_pos[2];
        let horiz_dist = dx.hypot(dz);
        let total_dist = (dx * dx + dy * dy + dz * dz).sqrt();

        if total_dist > cfg.max_single_step_m {
            return Err(state.record_rejection(MovementRejection::IllegalTeleport {
                distance_m: total_dist,
                max_step_m: cfg.max_single_step_m,
            }));
        }

        let client_dt_ms = sample.timestamp_ms - last_ts;
        let max_allowed_mps = if sample.is_sprinting {
            cfg.base_walk_mps * cfg.sprint_multiplier
        } else {
            cfg.base_walk_mps
        };
        let allowed_mps = max_allowed_mps * cfg.speed_tolerance_factor + cfg.latency_grace_mps;

        if client_dt_ms == 0 {
            if total_dist <= cfg.zero_dt_epsilon_m {
                return Ok(());
            }
            return Err(state.record_rejection(MovementRejection::SpeedHack {
                observed_mps: f32::INFINITY,
                allowed_mps,
            }));
        }

        // Bound effective `dt` against server clock (when provided) and tight per-step caps
        // so client-supplied timestamps can never be inflated to mask speedhacks or teleports.
        let mut next_server_budget_ms: Option<u64> = None;
        let effective_dt_ms = if let Some(srv_now) = server_now_ms {
            if let Some(last_srv) = state.last_server_ms {
                let server_dt_ms = srv_now.saturating_sub(last_srv);
                let max_allowed_client_dt = server_dt_ms.saturating_add(cfg.max_clock_skew_ms);
                if client_dt_ms > max_allowed_client_dt {
                    return Err(state.record_rejection(MovementRejection::TimestampInflation {
                        client_dt_ms,
                        max_allowed_dt_ms: max_allowed_client_dt,
                    }));
                }
                let max_bucket = cfg.max_dt_ms.saturating_add(cfg.max_clock_skew_ms);
                let avail_budget = state
                    .server_time_budget_ms
                    .saturating_add(server_dt_ms)
                    .min(max_bucket);
                let clamped_dt = client_dt_ms.min(cfg.max_dt_ms);
                if clamped_dt > avail_budget {
                    return Err(state.record_rejection(MovementRejection::TimestampInflation {
                        client_dt_ms: clamped_dt,
                        max_allowed_dt_ms: avail_budget,
                    }));
                }
                next_server_budget_ms = Some(avail_budget - clamped_dt);
                clamped_dt
            } else {
                if client_dt_ms > cfg.max_timestamp_leap_ms {
                    return Err(state.record_rejection(MovementRejection::TimestampInflation {
                        client_dt_ms,
                        max_allowed_dt_ms: cfg.max_timestamp_leap_ms,
                    }));
                }
                client_dt_ms.min(cfg.max_dt_ms)
            }
        } else {
            if client_dt_ms > cfg.max_timestamp_leap_ms {
                return Err(state.record_rejection(MovementRejection::TimestampInflation {
                    client_dt_ms,
                    max_allowed_dt_ms: cfg.max_timestamp_leap_ms,
                }));
            }
            client_dt_ms.min(cfg.max_dt_ms)
        };

        let dt_secs = effective_dt_ms as f32 / 1000.0;
        let horiz_speed = horiz_dist / dt_secs;
        if horiz_speed > allowed_mps {
            return Err(state.record_rejection(MovementRejection::SpeedHack {
                observed_mps: horiz_speed,
                allowed_mps,
            }));
        }

        if dy > 0.0 {
            let up_mps = dy / dt_secs;
            if sample.is_jumping {
                let max_up_mps =
                    cfg.max_jump_up_mps * cfg.speed_tolerance_factor + cfg.latency_grace_mps;
                if dy > cfg.max_jump_step_m || up_mps > max_up_mps {
                    return Err(state.record_rejection(MovementRejection::VerticalExploit {
                        delta_y_m: dy,
                        vertical_mps: up_mps,
                    }));
                }
            } else {
                let max_slope_mps =
                    cfg.max_slope_up_mps * cfg.speed_tolerance_factor + cfg.latency_grace_mps;
                if dy > cfg.max_step_up_m || up_mps > max_slope_mps {
                    return Err(state.record_rejection(MovementRejection::VerticalExploit {
                        delta_y_m: dy,
                        vertical_mps: up_mps,
                    }));
                }
            }
        } else if dy < 0.0 {
            let fall_mps = (-dy) / dt_secs;
            if fall_mps > cfg.max_fall_mps {
                return Err(state.record_rejection(MovementRejection::VerticalExploit {
                    delta_y_m: dy,
                    vertical_mps: -fall_mps,
                }));
            }
        }

        // Vertical jump / air-time budget validation (computed on local copies so rejected
        // frames never mutate state).
        let mut next_jump_start_y = state.jump_start_y;
        let mut next_jump_peak_y = state.jump_peak_y;
        let mut next_jump_air_time_ms = state.jump_air_time_ms;
        let mut next_jump_descending = state.jump_descending;
        let mut next_jump_budget_m = state.jump_budget_m;

        if sample.is_jumping {
            if next_jump_start_y.is_none() {
                next_jump_start_y = Some(last_pos[1]);
                next_jump_peak_y = last_pos[1];
                next_jump_air_time_ms = 0;
                next_jump_descending = false;
            }
            let start_y = next_jump_start_y.unwrap_or(last_pos[1]);

            // Accumulate airborne hover/ascent time whenever not actively falling.
            if dy >= -0.05 {
                next_jump_air_time_ms = next_jump_air_time_ms.saturating_add(effective_dt_ms);
            }

            if dy > 0.0 {
                // Reject mid-air double-jump / re-ascent after passing jump apex.
                if next_jump_descending && dy > 0.05 {
                    return Err(state.record_rejection(MovementRejection::FlyHack {
                        cumulative_climb_m: (sample.position[1] - start_y).max(dy),
                        air_time_ms: next_jump_air_time_ms,
                    }));
                }

                next_jump_budget_m -= dy;
                next_jump_peak_y = next_jump_peak_y.max(sample.position[1]);
                let total_rise = sample.position[1] - start_y;
                if total_rise > cfg.max_jump_height_m || next_jump_budget_m < -0.001 {
                    let climbed = total_rise.max(cfg.max_jump_height_m - next_jump_budget_m);
                    return Err(state.record_rejection(MovementRejection::FlyHack {
                        cumulative_climb_m: climbed,
                        air_time_ms: next_jump_air_time_ms,
                    }));
                }
            } else {
                if sample.position[1] < next_jump_peak_y - 0.15 {
                    next_jump_descending = true;
                }
                if dy < 0.0 {
                    // Genuine downward descent returns elevation budget for subsequent legitimate jumps.
                    next_jump_budget_m = (next_jump_budget_m + (-dy)).min(cfg.max_jump_height_m);
                }
            }

            if next_jump_air_time_ms > cfg.max_jump_air_time_ms {
                let total_rise = (sample.position[1] - start_y).max(0.0);
                return Err(state.record_rejection(MovementRejection::FlyHack {
                    cumulative_climb_m: total_rise,
                    air_time_ms: next_jump_air_time_ms,
                }));
            }
        } else if dy <= 0.05 {
            // Grounded or landing transition: clear airborne arc and refill vertical budget.
            next_jump_start_y = None;
            next_jump_peak_y = sample.position[1];
            next_jump_air_time_ms = 0;
            next_jump_descending = false;
            let refund = (-dy).max(0.0) + dt_secs * cfg.jump_budget_refill_mps;
            next_jump_budget_m = (next_jump_budget_m + refund).min(cfg.max_jump_height_m);
        } else if let Some(start_y) = next_jump_start_y {
            // Continuing to climb upward right after a jump with `is_jumping == false` cannot
            // reset the active jump arc (blocks alternating jump-flag stair-step flyhacks).
            next_jump_budget_m -= dy;
            next_jump_air_time_ms = next_jump_air_time_ms.saturating_add(effective_dt_ms);
            let total_rise = sample.position[1] - start_y;
            if total_rise > cfg.max_jump_height_m || next_jump_budget_m < -0.001 {
                let climbed = total_rise.max(cfg.max_jump_height_m - next_jump_budget_m);
                return Err(state.record_rejection(MovementRejection::FlyHack {
                    cumulative_climb_m: climbed,
                    air_time_ms: next_jump_air_time_ms,
                }));
            }
        }

        // Commit accepted state atomically.
        state.last_accepted = Some((sample.position, sample.timestamp_ms));
        if let Some(srv_now) = server_now_ms {
            state.last_server_ms = Some(srv_now);
        }
        if let Some(budget_ms) = next_server_budget_ms {
            state.server_time_budget_ms = budget_ms;
        }
        state.jump_start_y = next_jump_start_y;
        state.jump_peak_y = next_jump_peak_y;
        state.jump_air_time_ms = next_jump_air_time_ms;
        state.jump_descending = next_jump_descending;
        state.jump_budget_m = next_jump_budget_m;
        Ok(())
    }
}

#[inline]
fn is_finite_vec3(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

#[inline]
fn distance_3d(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Per-socket O(1) sliding token bucket rate limiter preventing packet-flood DoS
/// during high-density 500-player Castle Sieges.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TokenBucketRateLimiter {
    max_burst: u32,
    refill_per_sec: f64,
    tokens: f64,
    last_refill_ms: Option<u64>,
    accepted_packets: u64,
    dropped_packets: u64,
}

impl TokenBucketRateLimiter {
    /// Construct a new token bucket starting full at `max_burst` tokens.
    pub fn new(max_burst: u32, refill_per_sec: f64) -> Self {
        let safe_refill = if refill_per_sec.is_finite() && refill_per_sec > 0.0 {
            refill_per_sec
        } else {
            0.0
        };
        Self {
            max_burst,
            refill_per_sec: safe_refill,
            tokens: max_burst as f64,
            last_refill_ms: None,
            accepted_packets: 0,
            dropped_packets: 0,
        }
    }

    /// Maximum token burst capacity.
    #[inline]
    pub const fn max_burst(&self) -> u32 {
        self.max_burst
    }

    /// Configured steady-state refill rate in tokens per second.
    #[inline]
    pub const fn refill_per_sec(&self) -> f64 {
        self.refill_per_sec
    }

    /// Total packets accepted by this socket limiter.
    #[inline]
    pub const fn accepted_count(&self) -> u64 {
        self.accepted_packets
    }

    /// Total packets dropped due to rate exhaustion.
    #[inline]
    pub const fn dropped_count(&self) -> u64 {
        self.dropped_packets
    }

    /// O(1) check whether a single incoming packet at `now_ms` should be allowed.
    #[inline]
    pub fn allow(&mut self, now_ms: u64) -> bool {
        self.allow_cost(now_ms, 1)
    }

    /// O(1) check consuming `cost` tokens at `now_ms` (useful for expensive packets).
    pub fn allow_cost(&mut self, now_ms: u64, cost: u32) -> bool {
        self.refill_to(now_ms);
        let needed = cost as f64;
        if self.tokens >= needed {
            self.tokens -= needed;
            self.accepted_packets = self.accepted_packets.saturating_add(1);
            true
        } else {
            self.dropped_packets = self.dropped_packets.saturating_add(1);
            false
        }
    }

    /// Compute current available tokens at `now_ms` without mutating state.
    pub fn peek_tokens(&self, now_ms: u64) -> f64 {
        let Some(last) = self.last_refill_ms else {
            return self.max_burst as f64;
        };
        if now_ms <= last {
            return self.tokens;
        }
        let elapsed_secs = (now_ms - last) as f64 / 1000.0;
        (self.tokens + elapsed_secs * self.refill_per_sec).min(self.max_burst as f64)
    }

    /// Reset bucket back to full burst capacity and clear counters.
    pub fn reset(&mut self) {
        self.tokens = self.max_burst as f64;
        self.last_refill_ms = None;
        self.accepted_packets = 0;
        self.dropped_packets = 0;
    }

    #[inline]
    fn refill_to(&mut self, now_ms: u64) {
        let Some(last) = self.last_refill_ms else {
            self.last_refill_ms = Some(now_ms);
            return;
        };
        if now_ms > last {
            let elapsed_secs = (now_ms - last) as f64 / 1000.0;
            self.tokens =
                (self.tokens + elapsed_secs * self.refill_per_sec).min(self.max_burst as f64);
            self.last_refill_ms = Some(now_ms);
        }
    }
}
