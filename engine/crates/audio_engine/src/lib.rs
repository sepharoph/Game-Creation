//! *Skyrim*-caliber adaptive orchestral & tavern-bard music state machine
//! for **Fate of the Future (World of Veldris)**.
//!
//! Provides:
//! - 10 Veldris acoustic region cue sheets ([`MusicRegion`], [`RegionCueSheet`]) and
//!   4 diurnal moods ([`TimeOfDayMood`]).
//! - 6 synchronized vertical audio stems ([`AudioStem`], [`StemWeights`]) with
//!   quarter-sine equal-power crossfading (`advance_towards`) guaranteeing zero hard cuts or clicks.
//! - Tavern bard ballad repertoire & doorway scheduler ([`BardBallad`], [`BardScheduler`],
//!   [`TavernAudioMode`]) celebrating Veldris's 5,000-year lore heroes.
//! - Stateful director ([`AdaptiveAudioDirector`], [`CombatAudioMode`], [`AudioContext`],
//!   [`MixerFrame`]) blending PvP flags, combat intensity, tavern thresholds, and day/night cycles.

pub mod bard;
pub mod biome;
pub mod mixer;
pub mod stems;

pub use bard::{
    veldris_ballad_catalog, BardBallad, BardFrame, BardPlaybackState, BardScheduler,
    TavernAudioMode,
};
pub use biome::{MusicRegion, RegionCueSheet, TimeOfDayMood};
pub use mixer::{
    AdaptiveAudioDirector, AudioConfig, AudioContext, CombatAudioMode, MixerFrame,
    TransitionTelemetry,
};
pub use stems::{AudioStem, StemWeights, MIN_ANTI_CLICK_FADE_SECONDS, STEM_COUNT};

use thiserror::Error;

/// Configuration and input validation errors emitted by `audio_engine`.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum AudioEngineError {
    #[error("fade duration '{field}' must be finite and strictly positive, got {value}")]
    InvalidFadeSeconds { field: &'static str, value: f32 },
    #[error("bard ballad playlist cannot be empty")]
    EmptyBalladPlaylist,
    #[error("world_hour must be finite, got {0}")]
    InvalidWorldHour(f32),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::f32::consts::FRAC_1_SQRT_2;
    use world_schema::{PvpFlagState, ZoneKind, ZoneVolume};

    #[test]
    fn all_ten_veldris_regions_have_complete_distinct_cue_sheets() {
        assert_eq!(MusicRegion::ALL.len(), 10);

        let mut day_tracks = HashSet::new();
        let mut night_tracks = HashSet::new();

        for region in MusicRegion::ALL {
            let cue = region.cue_sheet();
            assert_eq!(cue.region, region);
            assert!(!cue.display_name.is_empty());
            assert!(!cue.key_signature.is_empty());
            assert!(cue.bpm >= 55 && cue.bpm <= 160);
            assert!(!cue.time_signature.is_empty());
            assert!(cue.primary_instruments.len() >= 3);
            assert!(!cue.day_track_id.is_empty());
            assert!(!cue.night_track_id.is_empty());
            assert_ne!(cue.day_track_id, cue.night_track_id);
            assert!(day_tracks.insert(cue.day_track_id.clone()));
            assert!(night_tracks.insert(cue.night_track_id.clone()));

            // Verify clean JSON serialization round-trip.
            let json = serde_json::to_string(&cue).unwrap();
            let decoded: RegionCueSheet = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, cue);
        }
    }

    #[test]
    fn stem_weights_clamp_and_equal_power_crossfade_preserves_energy() {
        let clamped = StemWeights::new([-0.5, 1.8, f32::NAN, 0.4, f32::INFINITY, 0.99]);
        assert_eq!(clamped.get(AudioStem::AmbientPad), 0.0);
        assert_eq!(clamped.get(AudioStem::StringsMelody), 1.0);
        assert_eq!(clamped.get(AudioStem::WoodwindFolk), 0.0);
        assert_eq!(clamped.get(AudioStem::BrassHeroic), 0.4);
        assert_eq!(clamped.get(AudioStem::WarPercussion), 0.0);
        assert!((clamped.get(AudioStem::TavernBardAcoustic) - 0.99).abs() < 1e-6);

        // Equal-power crossfade from stem 0 = 1.0 to stem 5 = 1.0 over 2.0s.
        let mut weights = StemWeights::new([1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let target = StemWeights::new([0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);

        let steps = 100;
        let dt = 0.02; // 100 * 0.02s = 2.0s total fade
        for step in 0..steps {
            let delta = weights.advance_towards(target, dt, 2.0);
            assert!(
                delta <= 0.02,
                "single-step amplitude delta {delta} exceeded click-safe bound"
            );

            // At every single intermediate point, total acoustic power (w_0^2 + w_5^2) == 1.0!
            let power = weights.total_power();
            assert!(
                (power - 1.0).abs() < 1e-3,
                "equal-power sum dipped/spiked to {power} at step {step}"
            );

            // At exact midpoint (step 49 -> t = 1.0s), both complementary stems equal 1/sqrt(2) (~0.7071).
            if step == 49 {
                assert!((weights[AudioStem::AmbientPad] - FRAC_1_SQRT_2).abs() < 1e-3);
                assert!((weights[AudioStem::TavernBardAcoustic] - FRAC_1_SQRT_2).abs() < 1e-3);
            }
        }

        assert!(weights.max_diff(target) < 1e-4);

        // Direct equal_power_crossfade keeps shared stems constant without a -3 dB dip.
        let from = StemWeights::new([0.6, 1.0, 0.0, 0.0, 0.0, 0.0]);
        let to = StemWeights::new([0.6, 0.0, 1.0, 0.0, 0.0, 0.0]);
        let mid = StemWeights::equal_power_crossfade(from, to, 0.5);
        assert!((mid[AudioStem::AmbientPad] - 0.6).abs() < 1e-5);
        assert!((mid[AudioStem::StringsMelody] - FRAC_1_SQRT_2).abs() < 1e-5);
        assert!((mid[AudioStem::WoodwindFolk] - FRAC_1_SQRT_2).abs() < 1e-5);
    }

    #[test]
    fn zero_hard_cuts_across_abrupt_region_switches_and_zero_fade_guard() {
        let mut director = AdaptiveAudioDirector::new();
        let initial = AudioContext::new(MusicRegion::ValenfordSafeTown, 11.0);
        let settled = director.prime(initial);
        assert_eq!(settled.active_region, MusicRegion::ValenfordSafeTown);
        assert!(!settled.telemetry.is_crossfading);

        let abrupt_route = [
            MusicRegion::DeepMine,
            MusicRegion::SiegeBattleground,
            MusicRegion::OlympiadArena,
            MusicRegion::LumberjackConiferForest,
            MusicRegion::WildernessNight,
        ];

        let dt_60fps = 1.0 / 60.0;
        let mut max_observed_delta = 0.0_f32;
        for region in abrupt_route {
            let ctx = AudioContext::new(region, 14.0);
            for _ in 0..45 {
                let frame = director.update(ctx, dt_60fps);
                max_observed_delta =
                    max_observed_delta.max(frame.telemetry.max_stem_delta_this_frame);
                assert!(
                    frame.telemetry.max_stem_delta_this_frame <= 0.05,
                    "hard cut detected transitioning into {region:?}: delta={}",
                    frame.telemetry.max_stem_delta_this_frame
                );
            }
        }
        assert!(max_observed_delta > 0.0);

        // Even passing fade_seconds = 0.0 directly to StemWeights enforces the anti-click ramp floor.
        let mut s = StemWeights::SILENT;
        let d = s.advance_towards(StemWeights::new([1.0; 6]), 0.005, 0.0);
        assert!(
            d > 0.0 && d < 0.6,
            "expected anti-click ramp floor, got delta {d}"
        );
    }

    #[test]
    fn tavern_entry_and_outdoor_return_fades_bard_cleanly() {
        let mut director = AdaptiveAudioDirector::new();
        let outdoors = AudioContext::new(MusicRegion::ValenfordSafeTown, 15.0);
        let settled_out = director.prime(outdoors);
        assert_eq!(settled_out.active_ballad, None);
        assert_eq!(settled_out.bard_fade_level, 0.0);
        assert_eq!(
            settled_out.current_stems[AudioStem::TavernBardAcoustic],
            0.0
        );
        let outdoor_strings = settled_out.current_stems[AudioStem::StringsMelody];

        // Player opens the heavy oak door into The Gilded Stag Tavern in Valenford.
        let inside_tavern = outdoors.with_tavern(true);
        let first_indoor = director.update(inside_tavern, 0.05);
        assert_eq!(first_indoor.active_region, MusicRegion::TavernInterior);
        assert_eq!(
            first_indoor
                .active_ballad
                .as_ref()
                .map(|b| b.title.as_str()),
            Some("The Ballad of Highspire's First Stone")
        );
        assert!(first_indoor.bard_fade_level > 0.0 && first_indoor.bard_fade_level < 0.2);
        assert!(
            first_indoor.current_stems[AudioStem::TavernBardAcoustic] < 0.15,
            "bard stem must fade in smoothly rather than popping on entry"
        );

        // Let the tavern performance settle over 2.5 seconds.
        let mut settled_in = first_indoor;
        for _ in 0..50 {
            settled_in = director.update(inside_tavern, 0.05);
        }
        assert!((settled_in.bard_fade_level - 1.0).abs() < 1e-4);
        assert!(settled_in.current_stems[AudioStem::TavernBardAcoustic] > 0.85);
        assert!(settled_in.current_stems[AudioStem::StringsMelody] < outdoor_strings);

        // Player steps back outdoors into Valenford Square: bard fades down smoothly!
        let first_exit = director.update(outdoors, 0.05);
        assert_eq!(first_exit.active_region, MusicRegion::ValenfordSafeTown);
        assert!(
            first_exit.active_ballad.is_some(),
            "outgoing ballad metadata must stay present while smoothly fading out"
        );
        assert!(first_exit.bard_fade_level > 0.8);
        assert!(first_exit.current_stems[AudioStem::TavernBardAcoustic] > 0.8);

        // Step 3.0 seconds outdoors -> bard completes clean fade-out and outdoor strings return.
        let mut settled_back_out = first_exit;
        for _ in 0..60 {
            settled_back_out = director.update(outdoors, 0.05);
        }
        assert_eq!(settled_back_out.bard_fade_level, 0.0);
        assert_eq!(settled_back_out.active_ballad, None);
        assert_eq!(
            settled_back_out.current_stems[AudioStem::TavernBardAcoustic],
            0.0
        );
        assert!(
            (settled_back_out.current_stems[AudioStem::StringsMelody] - outdoor_strings).abs()
                < 1e-3
        );
    }

    #[test]
    fn bard_scheduler_rotates_all_canonical_veldris_ballads_with_intermission() {
        let catalog = veldris_ballad_catalog();
        let titles: Vec<&str> = catalog.iter().map(|b| b.title.as_str()).collect();
        assert!(titles.contains(&"The Ballad of Highspire's First Stone"));
        assert!(titles.contains(&"Song of the Ashen Lute"));
        assert!(titles.contains(&"Dirge of Ironhollow"));
        assert!(titles.contains(&"Hymn of the Fifty Crowns"));
        assert!(catalog.iter().all(|b| b.era_years_ago >= 400));

        let mut scheduler = BardScheduler::new(TavernAudioMode::AcousticBard);
        // Entering a Durnwick tavern favors Dirge of Ironhollow first.
        let enter = scheduler.update(true, MusicRegion::DurnwickIronhollow, false, 0.1);
        assert_eq!(
            enter.active_ballad.as_ref().map(|b| b.title.as_str()),
            Some("Dirge of Ironhollow")
        );

        let first_duration = enter.active_ballad.as_ref().unwrap().duration_secs;
        let finish = scheduler.update(true, MusicRegion::DurnwickIronhollow, false, first_duration);
        assert_eq!(finish.state, BardPlaybackState::Intermission);
        assert_eq!(finish.active_ballad, None);
        assert!(finish.queued_ballad.is_some());
        assert!((finish.acoustic_stem_target - 0.25).abs() < 1e-6);

        // After the 2.5s intermission, the next ballad begins seamlessly.
        let next = scheduler.update(
            true,
            MusicRegion::DurnwickIronhollow,
            false,
            BardScheduler::DEFAULT_INTERMISSION_SECONDS + 0.1,
        );
        assert_eq!(next.state, BardPlaybackState::Playing);
        assert_eq!(
            next.active_ballad.as_ref().map(|b| b.title.as_str()),
            Some("Hymn of the Fifty Crowns")
        );
    }

    #[test]
    fn tavern_audio_mode_switches_between_acoustic_bard_and_subtle_orchestral() {
        let mut director = AdaptiveAudioDirector::new();
        let tavern = AudioContext::new(MusicRegion::ValenfordSafeTown, 19.0).with_tavern(true);
        let acoustic = director.prime(tavern);
        assert_eq!(acoustic.tavern_mode, TavernAudioMode::AcousticBard);
        assert!(acoustic.active_ballad.is_some());
        assert!(acoustic.current_stems[AudioStem::TavernBardAcoustic] > 0.85);

        // Toggle to SubtleOrchestral: bard stem fades cleanly down while warm hearth strings lift.
        director.set_tavern_mode(TavernAudioMode::SubtleOrchestral);
        let first_toggle = director.update(tavern, 0.05);
        assert_eq!(first_toggle.tavern_mode, TavernAudioMode::SubtleOrchestral);
        assert!(first_toggle.telemetry.max_stem_delta_this_frame < 0.08);
        assert!(first_toggle.current_stems[AudioStem::TavernBardAcoustic] > 0.5);

        let mut settled = first_toggle;
        for _ in 0..80 {
            settled = director.update(tavern, 0.05);
        }
        assert_eq!(settled.active_ballad, None);
        assert_eq!(settled.current_stems[AudioStem::TavernBardAcoustic], 0.0);
        assert!(settled.current_stems[AudioStem::AmbientPad] >= 0.45);
        assert!(settled.current_stems[AudioStem::StringsMelody] >= 0.38);
    }

    #[test]
    fn seamless_layered_combat_swells_brass_and_percussion_in_region_key() {
        let mut director = AdaptiveAudioDirector::new();
        let durnwick_peace = AudioContext::new(MusicRegion::DurnwickIronhollow, 13.0);
        let peace = director.prime(durnwick_peace);
        assert_eq!(
            director.config().combat_mode,
            CombatAudioMode::SeamlessLayered
        );
        let peace_track = peace.active_track_id.clone();
        let peace_key = peace.harmonic_key.clone();
        assert_eq!(peace_key, "C Minor");

        // Enter moderate combat: track & key remain locked to Durnwick while brass + percussion swell!
        let mid_combat = durnwick_peace.with_combat(true, 0.45);
        let mut frame = peace.clone();
        for _ in 0..30 {
            frame = director.update(mid_combat, 0.05);
            assert!(frame.telemetry.max_stem_delta_this_frame < 0.12);
        }
        assert_eq!(frame.active_track_id, peace_track);
        assert_eq!(frame.harmonic_key, "C Minor");
        assert!(
            frame.current_stems[AudioStem::BrassHeroic]
                > peace.current_stems[AudioStem::BrassHeroic] + 0.15
        );
        assert!(
            frame.current_stems[AudioStem::WarPercussion]
                > peace.current_stems[AudioStem::WarPercussion] + 0.30
        );

        // Escalate to intense boss/siege clash (0.95): brass & percussion climb even higher.
        let high_combat = durnwick_peace.with_combat(true, 0.95);
        let mut intense = frame.clone();
        for _ in 0..30 {
            intense = director.update(high_combat, 0.05);
        }
        assert_eq!(intense.active_track_id, peace_track);
        assert!(intense.current_stems[AudioStem::BrassHeroic] > 0.90);
        assert!(intense.current_stems[AudioStem::WarPercussion] > 0.90);

        // Leave combat: stems gracefully settle back to peacetime Durnwick balance.
        let mut recovered = intense;
        for _ in 0..80 {
            recovered = director.update(durnwick_peace, 0.05);
        }
        assert!(
            (recovered.current_stems[AudioStem::BrassHeroic]
                - peace.current_stems[AudioStem::BrassHeroic])
                .abs()
                < 1e-3
        );
        assert!(
            (recovered.current_stems[AudioStem::WarPercussion]
                - peace.current_stems[AudioStem::WarPercussion])
                .abs()
                < 1e-3
        );
    }

    #[test]
    fn pvp_flagged_triggers_tension_swell_and_amplifies_combat_drums() {
        let mut director = AdaptiveAudioDirector::new();
        let wild_neutral = AudioContext::new(MusicRegion::WildernessDay, 14.0);
        let neutral = director.prime(wild_neutral);

        // Purple PvP flag without full combat raises brass & percussion tension.
        let wild_flagged = wild_neutral.with_pvp_flagged(true);
        let mut flagged = neutral.clone();
        for _ in 0..90 {
            flagged = director.update(wild_flagged, 0.05);
        }
        assert!(
            flagged.current_stems[AudioStem::BrassHeroic]
                > neutral.current_stems[AudioStem::BrassHeroic] + 0.12
        );
        assert!(
            flagged.current_stems[AudioStem::WarPercussion]
                > neutral.current_stems[AudioStem::WarPercussion] + 0.20
        );
        assert!(
            flagged.current_stems[AudioStem::WoodwindFolk]
                < neutral.current_stems[AudioStem::WoodwindFolk]
        );

        // Engaging in PvP combat drives brass & war percussion near peak.
        let pvp_clash = wild_flagged.with_combat(true, 0.85);
        let mut clash = flagged.clone();
        for _ in 0..40 {
            clash = director.update(pvp_clash, 0.05);
        }
        assert!(clash.current_stems[AudioStem::BrassHeroic] > 0.92);
        assert!(clash.current_stems[AudioStem::WarPercussion] > 0.92);
    }

    #[test]
    fn combat_audio_mode_dedicated_track_swaps_with_equal_power_horizontal_crossfade() {
        let config = AudioConfig {
            combat_mode: CombatAudioMode::DedicatedTrack,
            ..AudioConfig::default()
        };
        let mut director = AdaptiveAudioDirector::try_with_config(config).unwrap();
        let wild = AudioContext::new(MusicRegion::WildernessDay, 12.0);
        let peace = director.prime(wild);
        let peace_track = peace.active_track_id.clone();

        // Enter PvP combat -> horizontal deck begins crossfading from peace_track to dedicated PvP track.
        let pvp_combat = wild.with_pvp_flagged(true).with_combat(true, 0.80);
        let mid = director.update(pvp_combat, 0.45);
        assert_eq!(mid.active_track_id, "veldris_combat_dedicated_pvp_skirmish");
        assert_eq!(
            mid.telemetry.outgoing_track_id.as_deref(),
            Some(peace_track.as_str())
        );

        let track_power =
            mid.telemetry.outgoing_track_gain.powi(2) + mid.telemetry.active_track_gain.powi(2);
        assert!(
            (track_power - 1.0).abs() < 1e-4,
            "horizontal track crossfade must preserve equal power, got {track_power}"
        );
        assert_eq!(mid.telemetry.track_switches, 1);

        // Complete the crossfade and verify outgoing track retires cleanly.
        let done = director.update(pvp_combat, 1.0);
        assert_eq!(done.telemetry.outgoing_track_id, None);
        assert_eq!(done.telemetry.active_track_gain, 1.0);
    }

    #[test]
    fn day_night_mood_transitions_across_24_hour_clock() {
        assert_eq!(TimeOfDayMood::from_world_hour(6.5), TimeOfDayMood::Dawn);
        assert_eq!(TimeOfDayMood::from_world_hour(12.0), TimeOfDayMood::Day);
        assert_eq!(TimeOfDayMood::from_world_hour(18.5), TimeOfDayMood::Dusk);
        assert_eq!(TimeOfDayMood::from_world_hour(22.5), TimeOfDayMood::Night);
        assert_eq!(TimeOfDayMood::from_world_hour(2.0), TimeOfDayMood::Night);
        assert_eq!(TimeOfDayMood::from_world_hour(26.0), TimeOfDayMood::Night);

        let mut director = AdaptiveAudioDirector::new();
        let day_ctx = AudioContext::new(MusicRegion::ValenfordSafeTown, 12.0);
        let day_frame = director.prime(day_ctx);
        assert_eq!(day_frame.mood, TimeOfDayMood::Day);
        assert_eq!(
            day_frame.active_track_id,
            "veldris_valenford_golden_valley_day"
        );

        // Transition into Dusk -> mellows strings and deepens pads while keeping day track until nightfall.
        let dusk_ctx = AudioContext::new(MusicRegion::ValenfordSafeTown, 18.5);
        let mut dusk_frame = day_frame.clone();
        for _ in 0..100 {
            dusk_frame = director.update(dusk_ctx, 0.05);
        }
        assert_eq!(dusk_frame.mood, TimeOfDayMood::Dusk);
        assert!(
            dusk_frame.current_stems[AudioStem::AmbientPad]
                > day_frame.current_stems[AudioStem::AmbientPad]
        );
        assert!(
            dusk_frame.current_stems[AudioStem::StringsMelody]
                < day_frame.current_stems[AudioStem::StringsMelody]
        );

        // Transition into Night -> switches to night track with smooth horizontal + vertical fade.
        let night_ctx = AudioContext::new(MusicRegion::ValenfordSafeTown, 22.0);
        let first_night = director.update(night_ctx, 0.05);
        assert_eq!(first_night.mood, TimeOfDayMood::Night);
        assert_eq!(
            first_night.active_track_id,
            "veldris_valenford_lantern_watch_night"
        );
        assert_eq!(
            first_night.telemetry.outgoing_track_id.as_deref(),
            Some("veldris_valenford_golden_valley_day")
        );

        let mut settled_night = first_night;
        for _ in 0..100 {
            settled_night = director.update(night_ctx, 0.05);
        }
        assert_eq!(settled_night.telemetry.outgoing_track_id, None);
        assert!(
            settled_night.current_stems[AudioStem::WoodwindFolk]
                < day_frame.current_stems[AudioStem::WoodwindFolk]
        );
    }

    #[test]
    fn world_schema_zone_and_pvp_state_integration() {
        let durnwick_zone: ZoneVolume = serde_json::from_str(
            r#"{
                "name": "Durnwick Forge Square",
                "kind": "SafeTown",
                "center": [0.0, 0.0, 0.0],
                "radius": 26.0,
                "controlling_castle": "Ironhollow Keep",
                "tax_rate_percent": 6.5
            }"#,
        )
        .unwrap();
        let mine_zone: ZoneVolume = serde_json::from_str(
            r#"{
                "name": "Durgan's Shaft Deep Mines",
                "kind": "ContestedMine",
                "center": [44.0, 0.0, -10.0],
                "radius": 22.0,
                "controlling_castle": "Ironhollow Keep",
                "tax_rate_percent": 0.0
            }"#,
        )
        .unwrap();
        let siege_zone: ZoneVolume = serde_json::from_str(
            r#"{
                "name": "Ironhollow Switchback Approach",
                "kind": "CastleSiegeGround",
                "center": [0.0, 0.0, -52.0],
                "radius": 22.0,
                "controlling_castle": "Ironhollow Keep",
                "tax_rate_percent": 0.0
            }"#,
        )
        .unwrap();

        assert_eq!(durnwick_zone.kind, ZoneKind::SafeTown);

        let ctx_town = AudioContext::from_world_state(
            Some(&durnwick_zone),
            PvpFlagState::Neutral,
            10.0,
            false,
            false,
            0.0,
        );
        assert_eq!(ctx_town.region, MusicRegion::DurnwickIronhollow);
        assert!(!ctx_town.pvp_flagged);

        let ctx_mine = AudioContext::from_world_state(
            Some(&mine_zone),
            PvpFlagState::Flagged {
                remaining_secs: 30.0,
            },
            14.0,
            false,
            false,
            0.0,
        );
        assert_eq!(ctx_mine.region, MusicRegion::DeepMine);
        assert!(ctx_mine.pvp_flagged);

        let ctx_siege = AudioContext::from_world_state(
            Some(&siege_zone),
            PvpFlagState::Chaotic {
                karma: 500,
                pk_count: 2,
            },
            21.0,
            false,
            true,
            0.9,
        );
        assert_eq!(ctx_siege.region, MusicRegion::SiegeBattleground);
        assert!(ctx_siege.pvp_flagged);
        assert!(ctx_siege.in_combat);

        assert_eq!(
            MusicRegion::from_world_zone(None, false, 23.0),
            MusicRegion::WildernessNight
        );
        assert_eq!(
            MusicRegion::from_world_zone(None, true, 23.0),
            MusicRegion::TavernInterior
        );
    }

    #[test]
    fn config_validation_catches_invalid_parameters_and_roundtrips_json() {
        let bad_cfg = AudioConfig {
            region_fade_seconds: 0.0,
            ..AudioConfig::default()
        };
        assert_eq!(
            AdaptiveAudioDirector::try_with_config(bad_cfg).unwrap_err(),
            AudioEngineError::InvalidFadeSeconds {
                field: "region_fade_seconds",
                value: 0.0,
            }
        );

        assert_eq!(
            BardScheduler::try_with_playlist(TavernAudioMode::AcousticBard, vec![], 1.5, 2.0)
                .unwrap_err(),
            AudioEngineError::EmptyBalladPlaylist
        );
        assert!(matches!(
            AdaptiveAudioDirector::validate_world_hour(f32::NAN),
            Err(AudioEngineError::InvalidWorldHour(v)) if v.is_nan()
        ));

        let mut director = AdaptiveAudioDirector::new();
        let frame = director.prime(AudioContext::new(MusicRegion::HighspireCastle, 16.0));
        let json = serde_json::to_string(&frame).unwrap();
        let decoded: MixerFrame = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.active_region, MusicRegion::HighspireCastle);
        assert_eq!(decoded.harmonic_key, "G Dorian");
    }

    #[test]
    fn tavern_doorway_bounce_and_combat_interrupt_transition_without_stutter() {
        let mut director = AdaptiveAudioDirector::new();
        let tavern = AudioContext::new(MusicRegion::ValenfordSafeTown, 20.5).with_tavern(true);
        let settled = director.prime(tavern);
        let entry_ballad = settled.active_ballad.as_ref().unwrap().title.clone();

        // Step outdoors briefly (0.5s), then step right back inside before fade-out completes.
        let outdoors = tavern.with_tavern(false);
        let partial_exit = director.update(outdoors, 0.5);
        assert!(partial_exit.bard_fade_level > 0.5 && partial_exit.bard_fade_level < 1.0);

        let re_enter = director.update(tavern, 0.1);
        assert_eq!(
            re_enter.active_ballad.as_ref().map(|b| b.title.as_str()),
            Some(entry_ballad.as_str())
        );
        assert!(re_enter.bard_fade_level > partial_exit.bard_fade_level);
        assert!(re_enter.telemetry.max_stem_delta_this_frame < 0.10);

        // If combat erupts inside the tavern (e.g. caught thief ambush), bard fades down while brass swells.
        let settled_tavern = director.prime(tavern);
        let brawl = tavern.with_combat(true, 0.80);
        let mut mid_brawl = settled_tavern;
        for _ in 0..55 {
            mid_brawl = director.update(brawl, 0.05);
            assert!(mid_brawl.telemetry.max_stem_delta_this_frame < 0.12);
        }
        assert_eq!(mid_brawl.active_region, MusicRegion::TavernInterior);
        assert_eq!(mid_brawl.current_stems[AudioStem::TavernBardAcoustic], 0.0);
        assert!(mid_brawl.current_stems[AudioStem::BrassHeroic] > 0.80);
        assert!(mid_brawl.current_stems[AudioStem::WarPercussion] > 0.80);
    }
}
