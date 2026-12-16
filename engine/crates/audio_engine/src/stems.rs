//! Six-stem vertical layering and equal-power crossfade primitives.
//!
//! All orchestral and tavern audio channels run in synchronized vertical stems so
//! transitions across regions, time-of-day moods, tavern thresholds, and combat
//! swells use smooth quarter-sine equal-power curves rather than linear fades or
//! hard cuts.

use serde::{Deserialize, Serialize};
use std::f32::consts::FRAC_PI_2;
use std::ops::{Index, IndexMut};

/// Total number of synchronized vertical audio stems in the Veldris score engine.
pub const STEM_COUNT: usize = 6;

/// Minimum de-click ramp floor (seconds) enforced even if a caller specifies `0.0`.
pub const MIN_ANTI_CLICK_FADE_SECONDS: f32 = 0.015;

/// The 6 synchronized vertical stems driving adaptive Veldris scoring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(usize)]
pub enum AudioStem {
    /// Ethereal drones, cathedral/cavern pads, and nocturnal wind beds.
    AmbientPad = 0,
    /// Orchestral string ensemble carrying regional themes and soaring melodies.
    StringsMelody = 1,
    /// Pastoral flutes, harps, recorders, and folk textures.
    WoodwindFolk = 2,
    /// Heroic horns, trombones, and siege/PvP brass swells.
    BrassHeroic = 3,
    /// Taiko, timpani, frame drums, and tactical combat/siege percussion.
    WarPercussion = 4,
    /// Acoustic tavern lute, fiddle, and bard ballad performance channel.
    TavernBardAcoustic = 5,
}

impl AudioStem {
    /// Ordered array of all 6 vertical stems matching `StemWeights` slot indices.
    pub const ALL: [Self; STEM_COUNT] = [
        Self::AmbientPad,
        Self::StringsMelody,
        Self::WoodwindFolk,
        Self::BrassHeroic,
        Self::WarPercussion,
        Self::TavernBardAcoustic,
    ];

    /// Numeric array index (`0..6`) for this stem.
    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Human-readable stem identifier for telemetry and debugging.
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::AmbientPad => "AmbientPad",
            Self::StringsMelody => "StringsMelody",
            Self::WoodwindFolk => "WoodwindFolk",
            Self::BrassHeroic => "BrassHeroic",
            Self::WarPercussion => "WarPercussion",
            Self::TavernBardAcoustic => "TavernBardAcoustic",
        }
    }
}

/// Sanitize an arbitrary `f32` into a valid clamped stem weight `0.0..=1.0`.
#[inline]
pub(crate) fn clamp_unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Normalized linear amplitudes `[0.0..=1.0]` across the 6 synchronized vertical stems.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StemWeights {
    pub weights: [f32; STEM_COUNT],
}

impl Default for StemWeights {
    fn default() -> Self {
        Self::SILENT
    }
}

impl StemWeights {
    /// All stems muted (`0.0`).
    pub const SILENT: Self = Self {
        weights: [0.0; STEM_COUNT],
    };

    /// Construct `StemWeights` from a 6-element array, clamping every value to `0.0..=1.0`.
    pub fn new(weights: [f32; STEM_COUNT]) -> Self {
        let mut out = [0.0; STEM_COUNT];
        for (dst, &src) in out.iter_mut().zip(weights.iter()) {
            *dst = clamp_unit(src);
        }
        Self { weights: out }
    }

    /// Clamp every stem weight in place to `0.0..=1.0` (converting non-finite values to `0.0`).
    pub fn clamp_in_place(&mut self) {
        for w in &mut self.weights {
            *w = clamp_unit(*w);
        }
    }

    /// Return a clamped copy of these stem weights.
    pub fn clamped(mut self) -> Self {
        self.clamp_in_place();
        self
    }

    /// Read the clamped weight for a given `AudioStem`.
    #[inline]
    pub fn get(&self, stem: AudioStem) -> f32 {
        clamp_unit(self.weights[stem.index()])
    }

    /// Set a stem's weight, clamped to `0.0..=1.0`.
    #[inline]
    pub fn set(&mut self, stem: AudioStem, value: f32) {
        self.weights[stem.index()] = clamp_unit(value);
    }

    /// Borrow the underlying `[f32; 6]` slice.
    #[inline]
    pub fn as_array(&self) -> &[f32; STEM_COUNT] {
        &self.weights
    }

    /// Sum of squared stem amplitudes (`sum(w_i^2)`), representing total acoustic power.
    pub fn total_power(&self) -> f32 {
        self.weights.iter().map(|&w| w * w).sum()
    }

    /// Root-mean-square combined output level (`sqrt(sum(w_i^2))`).
    pub fn rms_level(&self) -> f32 {
        self.total_power().sqrt()
    }

    /// Maximum per-stem absolute amplitude delta between `self` and `other`.
    pub fn max_diff(&self, other: Self) -> f32 {
        let mut max_d = 0.0_f32;
        for (&a, &b) in self.weights.iter().zip(other.weights.iter()) {
            let d = (clamp_unit(a) - clamp_unit(b)).abs();
            if d > max_d {
                max_d = d;
            }
        }
        max_d
    }

    /// Compute a quarter-sine equal-power crossfade between `from` and `to` at `progress` (`0..=1`).
    ///
    /// For two complementary stems (`[1, 0, ...]` -> `[0, 1, ...]`), this produces exact
    /// `(cos(t * pi/2), sin(t * pi/2))` gains whose squared energy sums to `1.0` everywhere.
    /// Shared stems holding identical weights across `from` and `to` remain constant without dipping.
    pub fn equal_power_crossfade(from: Self, to: Self, progress: f32) -> Self {
        let t = clamp_unit(progress);
        let theta = t * FRAC_PI_2;
        let fade_out = theta.cos();
        let fade_in = theta.sin();

        let mut out = [0.0; STEM_COUNT];
        for (i, dst) in out.iter_mut().enumerate() {
            let a = clamp_unit(from.weights[i]) * fade_out;
            let b = clamp_unit(to.weights[i]) * fade_in;
            *dst = clamp_unit((a * a + b * b).sqrt());
        }
        Self { weights: out }
    }

    /// Smoothly advance all 6 stem weights toward `target` over `dt_sec` using an equal-power
    /// quarter-sine phase slew parameterized by `fade_seconds`.
    ///
    /// Transitions operate in equal-power phase space (`theta = asin(w)`), guaranteeing:
    /// - Constant acoustic power (`cos^2 + sin^2 == 1.0`) when crossfading complementary stems,
    /// - Zero-slope entry/exit smoothness at `0.0` and `1.0` (no clicks or hard cuts),
    /// - Continuous frame-by-frame responsiveness if `target` changes mid-transition,
    /// - Bounded step size (`<= (PI / 2) * (dt_sec / effective_fade)`) on every tick.
    ///
    /// Returns the maximum absolute per-stem amplitude change applied during this step.
    pub fn advance_towards(&mut self, target: Self, dt_sec: f32, fade_seconds: f32) -> f32 {
        self.clamp_in_place();
        let target = target.clamped();

        if !dt_sec.is_finite() || dt_sec <= 0.0 {
            return 0.0;
        }

        let effective_fade = if fade_seconds.is_finite() {
            fade_seconds.max(MIN_ANTI_CLICK_FADE_SECONDS)
        } else {
            MIN_ANTI_CLICK_FADE_SECONDS
        };
        let norm_step = (dt_sec / effective_fade).clamp(0.0, 1.0);

        let mut max_delta = 0.0_f32;
        for (slot, &tgt) in self.weights.iter_mut().zip(target.weights.iter()) {
            let curr = *slot;
            if (curr - tgt).abs() <= f32::EPSILON {
                *slot = tgt;
                continue;
            }

            // Map linear amplitude [0, 1] <-> normalized quarter-sine phase [0, 1].
            let phase_curr = curr.asin() / FRAC_PI_2;
            let phase_tgt = tgt.asin() / FRAC_PI_2;
            let phase_diff = phase_tgt - phase_curr;

            let next = if phase_diff.abs() <= norm_step {
                tgt
            } else {
                let phase_next = (phase_curr + phase_diff.signum() * norm_step).clamp(0.0, 1.0);
                clamp_unit((phase_next * FRAC_PI_2).sin())
            };

            let delta = (next - curr).abs();
            if delta > max_delta {
                max_delta = delta;
            }
            *slot = next;
        }

        max_delta
    }

    /// Functional helper returning a new `StemWeights` stepped smoothly toward `target`.
    pub fn stepped_towards(mut self, target: Self, dt_sec: f32, fade_seconds: f32) -> Self {
        self.advance_towards(target, dt_sec, fade_seconds);
        self
    }
}

impl From<[f32; STEM_COUNT]> for StemWeights {
    fn from(weights: [f32; STEM_COUNT]) -> Self {
        Self::new(weights)
    }
}

impl From<StemWeights> for [f32; STEM_COUNT] {
    fn from(stem_weights: StemWeights) -> Self {
        stem_weights.clamped().weights
    }
}

impl Index<AudioStem> for StemWeights {
    type Output = f32;

    #[inline]
    fn index(&self, stem: AudioStem) -> &Self::Output {
        &self.weights[stem.index()]
    }
}

impl IndexMut<AudioStem> for StemWeights {
    #[inline]
    fn index_mut(&mut self, stem: AudioStem) -> &mut Self::Output {
        &mut self.weights[stem.index()]
    }
}
