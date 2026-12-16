//! Adaptive orchestral & tavern-bard director (`AdaptiveAudioDirector`).
//!
//! Synthesizes regional cue sheets, 24-hour `TimeOfDayMood`, tavern bard schedules,
//! Lineage 2 PvP flag tension, and combat intensity into smooth, click-free 6-stem
//! `MixerFrame` snapshots and equal-power horizontal track crossfades.

use crate::bard::{BardBallad, BardPlaybackState, BardScheduler, TavernAudioMode};
use crate::biome::{MusicRegion, RegionCueSheet, TimeOfDayMood};
use crate::stems::{clamp_unit, AudioStem, StemWeights, MIN_ANTI_CLICK_FADE_SECONDS};
use crate::AudioEngineError;
use serde::{Deserialize, Serialize};
use std::f32::consts::FRAC_PI_2;
use world_schema::{PvpFlagState, ZoneVolume};

/// Player-configurable combat music layering behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CombatAudioMode {
    /// Default *Skyrim*-caliber layering: keeps the active region's track, BPM, and
    /// harmonic key intact while swelling `BrassHeroic` + `WarPercussion` dynamically.
    #[default]
    SeamlessLayered,
    /// Traditional RPG combat swap: crossfades horizontally to a dedicated combat cue
    /// while driving high combat brass, strings, and war drums.
    DedicatedTrack,
}

/// Real-time gameplay state snapshot consumed by `AdaptiveAudioDirector::update`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AudioContext {
    /// Underlying world biome / zone acoustic environment.
    pub region: MusicRegion,
    /// 24-hour world clock (`0.0..24.0`), matching `sim_kernel::SimWorld::world_hour`.
    pub world_hour: f32,
    /// True when the player is indoors inside a Tavern or Inn.
    pub in_tavern: bool,
    /// True when the player holds a Purple PvP flag or Chaotic Red PK status.
    pub pvp_flagged: bool,
    /// True when the player is actively engaged in combat or estate ambush.
    pub in_combat: bool,
    /// Normalized combat threat / intensity (`0.0..=1.0`).
    pub combat_intensity: f32,
}

impl Default for AudioContext {
    fn default() -> Self {
        Self {
            region: MusicRegion::ValenfordSafeTown,
            world_hour: 10.0,
            in_tavern: false,
            pvp_flagged: false,
            in_combat: false,
            combat_intensity: 0.0,
        }
    }
}

impl AudioContext {
    /// Create a peaceful outdoor context for `region` at `world_hour`.
    pub fn new(region: MusicRegion, world_hour: f32) -> Self {
        Self {
            region,
            world_hour,
            ..Self::default()
        }
    }

    /// Builder method setting `in_tavern`.
    pub fn with_tavern(mut self, in_tavern: bool) -> Self {
        self.in_tavern = in_tavern;
        self
    }

    /// Builder method setting `pvp_flagged`.
    pub fn with_pvp_flagged(mut self, pvp_flagged: bool) -> Self {
        self.pvp_flagged = pvp_flagged;
        self
    }

    /// Builder method setting `in_combat` and clamped `combat_intensity`.
    pub fn with_combat(mut self, in_combat: bool, combat_intensity: f32) -> Self {
        self.in_combat = in_combat;
        self.combat_intensity = clamp_unit(combat_intensity);
        self
    }

    /// Construct an `AudioContext` directly from `world_schema` zone & PvP state.
    pub fn from_world_state(
        zone: Option<&ZoneVolume>,
        pvp_state: PvpFlagState,
        world_hour: f32,
        in_tavern: bool,
        in_combat: bool,
        combat_intensity: f32,
    ) -> Self {
        let region = MusicRegion::from_world_zone(zone, false, world_hour);
        let pvp_flagged = !matches!(pvp_state, PvpFlagState::Neutral);
        Self {
            region,
            world_hour,
            in_tavern,
            pvp_flagged,
            in_combat,
            combat_intensity: clamp_unit(combat_intensity),
        }
    }
}

/// Configurable crossfade durations and audio mode preferences for `AdaptiveAudioDirector`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioConfig {
    pub tavern_mode: TavernAudioMode,
    pub combat_mode: CombatAudioMode,
    pub region_fade_seconds: f32,
    pub mood_fade_seconds: f32,
    pub tavern_fade_in_seconds: f32,
    pub tavern_fade_out_seconds: f32,
    pub combat_attack_seconds: f32,
    pub combat_release_seconds: f32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            tavern_mode: TavernAudioMode::AcousticBard,
            combat_mode: CombatAudioMode::SeamlessLayered,
            region_fade_seconds: 3.0,
            mood_fade_seconds: 4.0,
            tavern_fade_in_seconds: BardScheduler::DEFAULT_FADE_IN_SECONDS,
            tavern_fade_out_seconds: BardScheduler::DEFAULT_FADE_OUT_SECONDS,
            combat_attack_seconds: 0.9,
            combat_release_seconds: 2.8,
        }
    }
}

impl AudioConfig {
    /// Validate that every configured fade duration is finite and strictly positive.
    pub fn validate(&self) -> Result<(), AudioEngineError> {
        let checks = [
            ("region_fade_seconds", self.region_fade_seconds),
            ("mood_fade_seconds", self.mood_fade_seconds),
            ("tavern_fade_in_seconds", self.tavern_fade_in_seconds),
            ("tavern_fade_out_seconds", self.tavern_fade_out_seconds),
            ("combat_attack_seconds", self.combat_attack_seconds),
            ("combat_release_seconds", self.combat_release_seconds),
        ];
        for (field, value) in checks {
            if !value.is_finite() || value <= 0.0 {
                return Err(AudioEngineError::InvalidFadeSeconds { field, value });
            }
        }
        Ok(())
    }
}

/// Diagnostic and DSP backend telemetry emitted on every mixer update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionTelemetry {
    /// True while vertical stems or horizontal track crossfades are still converging.
    pub is_crossfading: bool,
    /// Largest single-frame linear gain change across all 6 stems (`<=` click-safe bound).
    pub max_stem_delta_this_frame: f32,
    /// Maximum remaining distance between `current_stems` and `target_stems`.
    pub remaining_stem_distance: f32,
    /// Total squared stem energy (`sum(w_i^2)`).
    pub total_power: f32,
    /// Combined RMS stem output level (`sqrt(total_power)`).
    pub rms_level: f32,
    /// Crossfade duration governing the active transition on this tick.
    pub active_fade_seconds: f32,
    /// Outgoing horizontal track ID during an equal-power track crossfade, if any.
    pub outgoing_track_id: Option<String>,
    /// Equal-power gain (`cos(p * pi/2)`) for `outgoing_track_id`.
    pub outgoing_track_gain: f32,
    /// Equal-power gain (`sin(p * pi/2)`) for `active_track_id` (`1.0` when settled).
    pub active_track_gain: f32,
    /// Cumulative count of horizontal track switches.
    pub track_switches: u64,
    /// Cumulative count of active region changes.
    pub region_transitions: u64,
    /// Cumulative count of bard state/ballad transitions.
    pub bard_transitions: u64,
    /// Total simulated audio director time in seconds.
    pub elapsed_seconds: f64,
    /// Total mixer frames processed.
    pub frame_count: u64,
}

/// Complete per-frame mixer output consumed by the audio rendering backend or telemetry bus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MixerFrame {
    pub active_region: MusicRegion,
    pub mood: TimeOfDayMood,
    pub cue_sheet: RegionCueSheet,
    pub active_track_id: String,
    /// Harmonic key active in the score (preserved across `SeamlessLayered` combat).
    pub harmonic_key: String,
    pub current_stems: StemWeights,
    pub target_stems: StemWeights,
    pub active_ballad: Option<BardBallad>,
    pub queued_ballad: Option<BardBallad>,
    pub bard_fade_level: f32,
    pub combat_mode: CombatAudioMode,
    pub tavern_mode: TavernAudioMode,
    /// Normalized combat/PvP intensity blend (`0.0..=1.0`).
    pub combat_layer_blend: f32,
    pub telemetry: TransitionTelemetry,
}

/// Stateful *Skyrim*-caliber adaptive orchestral and tavern-bard score director.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdaptiveAudioDirector {
    config: AudioConfig,
    bard: BardScheduler,
    current_stems: StemWeights,
    active_track_id: Option<String>,
    outgoing_track_id: Option<String>,
    track_crossfade_progress: f32,
    prev_region: Option<MusicRegion>,
    prev_in_tavern: bool,
    prev_in_combat: bool,
    prev_combat_blend: f32,
    region_fade_remaining: f32,
    combat_release_remaining: f32,
    track_switches: u64,
    region_transitions: u64,
    bard_transitions: u64,
    elapsed_seconds: f64,
    frame_count: u64,
}

impl Default for AdaptiveAudioDirector {
    fn default() -> Self {
        Self::new()
    }
}

impl AdaptiveAudioDirector {
    /// Construct a director with default Veldris configuration (`AcousticBard` + `SeamlessLayered`).
    pub fn new() -> Self {
        Self::with_config(AudioConfig::default())
    }

    /// Construct a director using `config`, clamping invalid fade durations safely.
    pub fn with_config(mut config: AudioConfig) -> Self {
        if config.validate().is_err() {
            let defaults = AudioConfig::default();
            if !config.region_fade_seconds.is_finite() || config.region_fade_seconds <= 0.0 {
                config.region_fade_seconds = defaults.region_fade_seconds;
            }
            if !config.mood_fade_seconds.is_finite() || config.mood_fade_seconds <= 0.0 {
                config.mood_fade_seconds = defaults.mood_fade_seconds;
            }
            if !config.tavern_fade_in_seconds.is_finite() || config.tavern_fade_in_seconds <= 0.0 {
                config.tavern_fade_in_seconds = defaults.tavern_fade_in_seconds;
            }
            if !config.tavern_fade_out_seconds.is_finite() || config.tavern_fade_out_seconds <= 0.0
            {
                config.tavern_fade_out_seconds = defaults.tavern_fade_out_seconds;
            }
            if !config.combat_attack_seconds.is_finite() || config.combat_attack_seconds <= 0.0 {
                config.combat_attack_seconds = defaults.combat_attack_seconds;
            }
            if !config.combat_release_seconds.is_finite() || config.combat_release_seconds <= 0.0 {
                config.combat_release_seconds = defaults.combat_release_seconds;
            }
        }

        let mut bard = BardScheduler::new(config.tavern_mode);
        let _ = bard.set_fade_durations(
            config.tavern_fade_in_seconds,
            config.tavern_fade_out_seconds,
        );

        Self {
            config,
            bard,
            current_stems: StemWeights::SILENT,
            active_track_id: None,
            outgoing_track_id: None,
            track_crossfade_progress: 1.0,
            prev_region: None,
            prev_in_tavern: false,
            prev_in_combat: false,
            prev_combat_blend: 0.0,
            region_fade_remaining: 0.0,
            combat_release_remaining: 0.0,
            track_switches: 0,
            region_transitions: 0,
            bard_transitions: 0,
            elapsed_seconds: 0.0,
            frame_count: 0,
        }
    }

    /// Validated constructor returning `AudioEngineError` if any fade duration is invalid.
    pub fn try_with_config(config: AudioConfig) -> Result<Self, AudioEngineError> {
        config.validate()?;
        Ok(Self::with_config(config))
    }

    /// Borrow current audio director configuration.
    #[inline]
    pub fn config(&self) -> &AudioConfig {
        &self.config
    }

    /// Change `TavernAudioMode` dynamically without clicking or hard-cutting.
    pub fn set_tavern_mode(&mut self, mode: TavernAudioMode) {
        self.config.tavern_mode = mode;
        self.bard.set_mode(mode);
    }

    /// Change `CombatAudioMode` dynamically (`SeamlessLayered` vs `DedicatedTrack`).
    pub fn set_combat_mode(&mut self, mode: CombatAudioMode) {
        self.config.combat_mode = mode;
    }

    /// Current live stem weights.
    #[inline]
    pub fn current_stems(&self) -> StemWeights {
        self.current_stems
    }

    /// Inspect the internal `BardScheduler`.
    #[inline]
    pub fn bard_scheduler(&self) -> &BardScheduler {
        &self.bard
    }

    /// Mutable access to the internal `BardScheduler`.
    #[inline]
    pub fn bard_scheduler_mut(&mut self) -> &mut BardScheduler {
        &mut self.bard
    }

    /// Validate that `world_hour` is finite before passing into simulation.
    pub fn validate_world_hour(world_hour: f32) -> Result<f32, AudioEngineError> {
        if !world_hour.is_finite() {
            return Err(AudioEngineError::InvalidWorldHour(world_hour));
        }
        Ok(world_hour.rem_euclid(24.0))
    }

    /// Immediately settle stems and active track to `ctx` (useful at initial scene load).
    pub fn prime(&mut self, ctx: AudioContext) -> MixerFrame {
        let settle_dt = self
            .config
            .region_fade_seconds
            .max(self.config.mood_fade_seconds)
            .max(self.config.tavern_fade_in_seconds)
            .max(self.config.tavern_fade_out_seconds)
            .max(self.config.combat_attack_seconds)
            .max(self.config.combat_release_seconds)
            .max(1.0);
        let _ = self.update(ctx, settle_dt);
        // Settle once more so both bard fade_level and track crossfades are 100% converged.
        let mut frame = self.update(ctx, settle_dt);
        frame.telemetry.max_stem_delta_this_frame = 0.0;
        frame.telemetry.is_crossfading = false;
        frame
    }

    /// Advance the adaptive music state machine by `dt_sec` seconds and emit a `MixerFrame`.
    pub fn update(&mut self, ctx: AudioContext, dt_sec: f32) -> MixerFrame {
        let dt = if dt_sec.is_finite() && dt_sec > 0.0 {
            dt_sec
        } else {
            0.0
        };
        let mood = TimeOfDayMood::from_world_hour(ctx.world_hour);
        let intensity = clamp_unit(ctx.combat_intensity);
        let combat_layer_blend = if ctx.in_combat {
            intensity.max(0.25)
        } else if ctx.pvp_flagged {
            (intensity * 0.5).max(0.18)
        } else {
            0.0
        };

        let active_region = if ctx.in_tavern {
            MusicRegion::TavernInterior
        } else {
            ctx.region
        };
        let cue_sheet = RegionCueSheet::for_region(active_region);

        let bard_frame = self
            .bard
            .update(ctx.in_tavern, ctx.region, ctx.in_combat, dt);
        if bard_frame.transition_occurred {
            self.bard_transitions += 1;
        }

        let target_stems = self.compute_target_stems(
            active_region,
            mood,
            ctx,
            intensity,
            bard_frame.acoustic_stem_target,
        );

        let (desired_track_id, harmonic_key) =
            self.resolve_track_and_key(active_region, &cue_sheet, mood, ctx);

        if let Some(prev_r) = self.prev_region {
            if prev_r != active_region {
                self.region_transitions += 1;
                self.region_fade_remaining = self.config.region_fade_seconds;
            }
        }
        if self.prev_in_combat && !ctx.in_combat {
            self.combat_release_remaining = self.config.combat_release_seconds;
        }

        self.region_fade_remaining = (self.region_fade_remaining - dt).max(0.0);
        self.combat_release_remaining = (self.combat_release_remaining - dt).max(0.0);

        let active_fade_seconds =
            self.select_fade_seconds(ctx, active_region, combat_layer_blend, bard_frame.state);

        // Horizontal equal-power track crossfade state machine.
        match &self.active_track_id {
            None => {
                self.active_track_id = Some(desired_track_id.clone());
                self.outgoing_track_id = None;
                self.track_crossfade_progress = 1.0;
            }
            Some(curr_track) if curr_track != &desired_track_id => {
                self.outgoing_track_id = Some(curr_track.clone());
                self.active_track_id = Some(desired_track_id.clone());
                self.track_crossfade_progress = 0.0;
                self.track_switches += 1;
            }
            Some(_) => {}
        }

        if self.outgoing_track_id.is_some() && dt > 0.0 {
            let track_fade = active_fade_seconds.max(MIN_ANTI_CLICK_FADE_SECONDS);
            self.track_crossfade_progress =
                (self.track_crossfade_progress + dt / track_fade).min(1.0);
            if self.track_crossfade_progress >= 1.0 - 1e-4 {
                self.track_crossfade_progress = 1.0;
                self.outgoing_track_id = None;
            }
        }

        let (outgoing_track_gain, active_track_gain) = if self.outgoing_track_id.is_some() {
            let theta = clamp_unit(self.track_crossfade_progress) * FRAC_PI_2;
            (theta.cos(), theta.sin())
        } else {
            (0.0, 1.0)
        };

        // Vertical 6-stem equal-power crossfade step.
        let max_stem_delta_this_frame =
            self.current_stems
                .advance_towards(target_stems, dt, active_fade_seconds);

        let remaining_stem_distance = self.current_stems.max_diff(target_stems);
        let is_crossfading = remaining_stem_distance > 1e-4
            || self.outgoing_track_id.is_some()
            || matches!(
                bard_frame.state,
                BardPlaybackState::FadingIn | BardPlaybackState::FadingOut
            );

        self.prev_region = Some(active_region);
        self.prev_in_tavern = ctx.in_tavern;
        self.prev_in_combat = ctx.in_combat;
        self.prev_combat_blend = combat_layer_blend;
        self.elapsed_seconds += dt as f64;
        self.frame_count += 1;

        MixerFrame {
            active_region,
            mood,
            cue_sheet,
            active_track_id: desired_track_id,
            harmonic_key,
            current_stems: self.current_stems,
            target_stems,
            active_ballad: bard_frame.active_ballad,
            queued_ballad: bard_frame.queued_ballad,
            bard_fade_level: bard_frame.fade_level,
            combat_mode: self.config.combat_mode,
            tavern_mode: self.config.tavern_mode,
            combat_layer_blend,
            telemetry: TransitionTelemetry {
                is_crossfading,
                max_stem_delta_this_frame,
                remaining_stem_distance,
                total_power: self.current_stems.total_power(),
                rms_level: self.current_stems.rms_level(),
                active_fade_seconds,
                outgoing_track_id: self.outgoing_track_id.clone(),
                outgoing_track_gain,
                active_track_gain,
                track_switches: self.track_switches,
                region_transitions: self.region_transitions,
                bard_transitions: self.bard_transitions,
                elapsed_seconds: self.elapsed_seconds,
                frame_count: self.frame_count,
            },
        }
    }

    fn compute_target_stems(
        &self,
        active_region: MusicRegion,
        mood: TimeOfDayMood,
        ctx: AudioContext,
        intensity: f32,
        bard_stem_target: f32,
    ) -> StemWeights {
        let mut target = active_region.base_stems(mood);

        if active_region == MusicRegion::TavernInterior {
            match self.config.tavern_mode {
                TavernAudioMode::AcousticBard => {
                    target.set(AudioStem::TavernBardAcoustic, bard_stem_target);
                }
                TavernAudioMode::SubtleOrchestral => {
                    target.set(
                        AudioStem::AmbientPad,
                        if mood == TimeOfDayMood::Night {
                            0.54
                        } else {
                            0.50
                        },
                    );
                    target.set(AudioStem::StringsMelody, 0.42);
                    target.set(AudioStem::WoodwindFolk, 0.34);
                    target.set(AudioStem::TavernBardAcoustic, 0.0);
                }
            }
        } else {
            target.set(AudioStem::TavernBardAcoustic, 0.0);
        }

        // Purple PvP flag / Chaotic PK tension raises brass & war drums even before combat starts.
        if ctx.pvp_flagged {
            let pvp_brass = (target.get(AudioStem::BrassHeroic) + 0.16).max(0.28);
            let pvp_perc = (target.get(AudioStem::WarPercussion) + 0.20).max(0.32);
            target.set(AudioStem::BrassHeroic, pvp_brass);
            target.set(AudioStem::WarPercussion, pvp_perc);
            target.set(
                AudioStem::WoodwindFolk,
                target.get(AudioStem::WoodwindFolk) * 0.78,
            );
        }

        if ctx.in_combat {
            let eff = intensity.max(0.20);
            let pvp_bonus = if ctx.pvp_flagged { 0.08 } else { 0.0 };

            match self.config.combat_mode {
                CombatAudioMode::SeamlessLayered => {
                    let brass = (target.get(AudioStem::BrassHeroic).max(0.36 + 0.64 * eff)
                        + pvp_bonus)
                        .min(1.0);
                    let perc = (target.get(AudioStem::WarPercussion).max(0.38 + 0.62 * eff)
                        + pvp_bonus)
                        .min(1.0);
                    let strings = target.get(AudioStem::StringsMelody).max(0.45 + 0.38 * eff);
                    let woodwind = target.get(AudioStem::WoodwindFolk) * (1.0 - 0.65 * eff);

                    target.set(AudioStem::BrassHeroic, brass);
                    target.set(AudioStem::WarPercussion, perc);
                    target.set(AudioStem::StringsMelody, strings);
                    target.set(AudioStem::WoodwindFolk, woodwind);
                    target.set(AudioStem::TavernBardAcoustic, 0.0);
                }
                CombatAudioMode::DedicatedTrack => {
                    let brass = (0.55 + 0.45 * eff + pvp_bonus).min(1.0);
                    let perc = (0.60 + 0.40 * eff + pvp_bonus).min(1.0);
                    let strings = (0.68 + 0.25 * eff).min(1.0);
                    target.set(AudioStem::AmbientPad, 0.32);
                    target.set(AudioStem::StringsMelody, strings);
                    target.set(AudioStem::WoodwindFolk, 0.08 * (1.0 - eff));
                    target.set(AudioStem::BrassHeroic, brass);
                    target.set(AudioStem::WarPercussion, perc);
                    target.set(AudioStem::TavernBardAcoustic, 0.0);
                }
            }
        }

        target.clamped()
    }

    fn resolve_track_and_key(
        &self,
        active_region: MusicRegion,
        cue_sheet: &RegionCueSheet,
        mood: TimeOfDayMood,
        ctx: AudioContext,
    ) -> (String, String) {
        if self.config.combat_mode == CombatAudioMode::DedicatedTrack && ctx.in_combat {
            let (track, key) = match active_region {
                MusicRegion::SiegeBattleground => (
                    "veldris_combat_dedicated_siege_clash".to_string(),
                    "D Minor".to_string(),
                ),
                MusicRegion::OlympiadArena => (
                    "veldris_combat_dedicated_olympiad_duel".to_string(),
                    "E Phrygian Dominant".to_string(),
                ),
                _ if ctx.pvp_flagged => (
                    "veldris_combat_dedicated_pvp_skirmish".to_string(),
                    "D Minor".to_string(),
                ),
                _ => (
                    "veldris_combat_dedicated_wild_ambush".to_string(),
                    "C Minor".to_string(),
                ),
            };
            (track, key)
        } else {
            (
                cue_sheet.track_id_for_mood(mood).to_string(),
                cue_sheet.key_signature.clone(),
            )
        }
    }

    fn select_fade_seconds(
        &self,
        ctx: AudioContext,
        active_region: MusicRegion,
        combat_layer_blend: f32,
        bard_state: BardPlaybackState,
    ) -> f32 {
        if ctx.in_combat
            && (!self.prev_in_combat || combat_layer_blend > self.prev_combat_blend + 0.05)
        {
            return self.config.combat_attack_seconds;
        }
        if !ctx.in_combat && (self.prev_in_combat || self.combat_release_remaining > 0.0) {
            return self.config.combat_release_seconds;
        }
        if ctx.in_tavern && (!self.prev_in_tavern || bard_state == BardPlaybackState::FadingIn) {
            return self.config.tavern_fade_in_seconds;
        }
        if !ctx.in_tavern && (self.prev_in_tavern || bard_state == BardPlaybackState::FadingOut) {
            return self.config.tavern_fade_out_seconds;
        }
        if self.prev_region != Some(active_region) || self.region_fade_remaining > 0.0 {
            return self.config.region_fade_seconds;
        }
        if ctx.in_combat {
            self.config.combat_attack_seconds
        } else {
            self.config.mood_fade_seconds
        }
    }
}
