//! Tavern-bard acoustic scheduler & 5,000-year Veldris lore ballad repertoire.
//!
//! When the player steps inside an inn or tavern (such as *The Gilded Stag* in
//! Valenford or *The Anvil & Flagon* in Durnwick), `BardScheduler` queues a
//! regionally resonant ballad celebrating the 5,000-year heroes of Veldris and
//! fades it smoothly in; when the player steps back outdoors, it fades cleanly
//! down to silence without hard cuts before retiring the active ballad.

use crate::biome::MusicRegion;
use crate::stems::clamp_unit;
use crate::AudioEngineError;
use serde::{Deserialize, Serialize};

/// Player-configurable tavern musical style preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TavernAudioMode {
    /// Default *Skyrim*-style foreground lute, fiddle, and vocal bard performance.
    #[default]
    AcousticBard,
    /// Restrains acoustic bard vocals/lute in favor of subtle hearth orchestration.
    SubtleOrchestral,
}

/// Lifecycle state of the tavern bard performance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BardPlaybackState {
    Inactive,
    FadingIn,
    Playing,
    Intermission,
    FadingOut,
}

/// Metadata for a single Veldris tavern ballad celebrating historical heroes & legends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BardBallad {
    pub id: String,
    pub title: String,
    pub hero_referenced: String,
    pub era_years_ago: u32,
    pub region_affinity: Option<MusicRegion>,
    pub track_id: String,
    pub key_signature: String,
    pub bpm: u16,
    pub duration_secs: f32,
    pub instruments: Vec<String>,
    pub refrain_excerpt: String,
}

/// Canonical repertoire of Veldris tavern ballads anchored in the 5,000-Year Chronicle.
pub fn veldris_ballad_catalog() -> Vec<BardBallad> {
    vec![
        BardBallad {
            id: "ballad_highspire_first_stone".into(),
            title: "The Ballad of Highspire's First Stone".into(),
            hero_referenced: "Lord Vaelor the First Smith".into(),
            era_years_ago: 4120,
            region_affinity: Some(MusicRegion::ValenfordSafeTown),
            track_id: "veldris_bard_highspire_first_stone".into(),
            key_signature: "D Major".into(),
            bpm: 98,
            duration_secs: 165.0,
            instruments: vec![
                "Twelve-String Lute".into(),
                "Hearth Baritone".into(),
                "Wooden Flute".into(),
            ],
            refrain_excerpt: "No crown shall rule Veldris without the consent of steel.".into(),
        },
        BardBallad {
            id: "song_ashen_lute".into(),
            title: "Song of the Ashen Lute".into(),
            hero_referenced: "Prince Kaelen Malakor".into(),
            era_years_ago: 2980,
            region_affinity: None,
            track_id: "veldris_bard_ashen_lute".into(),
            key_signature: "E Minor".into(),
            bpm: 92,
            duration_secs: 148.0,
            instruments: vec![
                "Charred-Oak Lute".into(),
                "Low Viola".into(),
                "Bodhran".into(),
            ],
            refrain_excerpt: "When winter broke the gate, he signed his vow in glowing ash.".into(),
        },
        BardBallad {
            id: "dirge_ironhollow".into(),
            title: "Dirge of Ironhollow".into(),
            hero_referenced: "Thane Durgan Ironbrow".into(),
            era_years_ago: 1620,
            region_affinity: Some(MusicRegion::DurnwickIronhollow),
            track_id: "veldris_bard_dirge_of_ironhollow".into(),
            key_signature: "C Minor".into(),
            bpm: 80,
            duration_secs: 172.0,
            instruments: vec![
                "Tagelharpa".into(),
                "Dwarven Frame Drum".into(),
                "Bass Vocal".into(),
            ],
            refrain_excerpt:
                "Does the iron vein care whose palm swings the wedge, so the timber holds?".into(),
        },
        BardBallad {
            id: "hymn_fifty_crowns".into(),
            title: "Hymn of the Fifty Crowns".into(),
            hero_referenced: "High-General Cassian & War-Chief Grommash Redtusk".into(),
            era_years_ago: 940,
            region_affinity: Some(MusicRegion::OlympiadArena),
            track_id: "veldris_bard_hymn_of_fifty_crowns".into(),
            key_signature: "G Mixolydian".into(),
            bpm: 114,
            duration_secs: 154.0,
            instruments: vec!["Tavern Cittern".into(), "Fiddle".into(), "Hand Drum".into()],
            refrain_excerpt: "Fifty carved stone plinths, where coin can never buy a Hero's name."
                .into(),
        },
        BardBallad {
            id: "lament_aerindels_arch".into(),
            title: "Lament of Aerindel's Arch".into(),
            hero_referenced: "Queen Aerindel & Arch-Tempest Malveth".into(),
            era_years_ago: 3410,
            region_affinity: Some(MusicRegion::LumberjackConiferForest),
            track_id: "veldris_bard_aerindels_arch".into(),
            key_signature: "A Dorian".into(),
            bpm: 88,
            duration_secs: 156.0,
            instruments: vec![
                "Silver-Strung Harp".into(),
                "Alto Flute".into(),
                "Soft Alto".into(),
            ],
            refrain_excerpt: "Living waters answer patience, though the Pale Comet split the sky."
                .into(),
        },
        BardBallad {
            id: "ballad_pippins_hollow".into(),
            title: "The Ballad of Pippin's Hollow".into(),
            hero_referenced: "Burglar Pippin Bramble".into(),
            era_years_ago: 420,
            region_affinity: Some(MusicRegion::TavernInterior),
            track_id: "veldris_bard_pippins_hollow".into(),
            key_signature: "G Major".into(),
            bpm: 124,
            duration_secs: 132.0,
            instruments: vec!["Tavern Fiddle".into(), "Tin Whistle".into(), "Lute".into()],
            refrain_excerpt: "Never trust a sleepy watchman draped in plain Militia wool!".into(),
        },
    ]
}

/// Snapshot produced by `BardScheduler::update` on each audio frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BardFrame {
    pub mode: TavernAudioMode,
    pub state: BardPlaybackState,
    /// Active ballad while playing or while still fading cleanly down after exit.
    pub active_ballad: Option<BardBallad>,
    /// Next ballad queued for playback (populated during intermission or active play).
    pub queued_ballad: Option<BardBallad>,
    /// Normalized bard mix presence (`0.0..=1.0`).
    pub fade_level: f32,
    /// Target weight for `AudioStem::TavernBardAcoustic` (`0.0..=1.0`).
    pub acoustic_stem_target: f32,
    pub elapsed_in_ballad_secs: f32,
    pub transition_occurred: bool,
}

/// Manages tavern ballad selection, seamless doorway crossfades, and intermissions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BardScheduler {
    mode: TavernAudioMode,
    playlist: Vec<BardBallad>,
    current_index: usize,
    state: BardPlaybackState,
    elapsed_in_ballad_secs: f32,
    intermission_remaining_secs: f32,
    intermission_duration_secs: f32,
    fade_level: f32,
    fade_in_seconds: f32,
    fade_out_seconds: f32,
    has_played_initial_entry: bool,
}

impl Default for BardScheduler {
    fn default() -> Self {
        Self::new(TavernAudioMode::default())
    }
}

impl BardScheduler {
    /// Default breath/tuning pause between tavern ballads (seconds).
    pub const DEFAULT_INTERMISSION_SECONDS: f32 = 2.5;
    /// Default doorway fade-in duration when stepping inside a tavern (seconds).
    pub const DEFAULT_FADE_IN_SECONDS: f32 = 1.8;
    /// Default doorway fade-out duration when stepping back outdoors (seconds).
    pub const DEFAULT_FADE_OUT_SECONDS: f32 = 2.4;

    /// Create a scheduler loaded with the full Veldris lore ballad repertoire.
    pub fn new(mode: TavernAudioMode) -> Self {
        Self {
            mode,
            playlist: veldris_ballad_catalog(),
            current_index: 0,
            state: BardPlaybackState::Inactive,
            elapsed_in_ballad_secs: 0.0,
            intermission_remaining_secs: 0.0,
            intermission_duration_secs: Self::DEFAULT_INTERMISSION_SECONDS,
            fade_level: 0.0,
            fade_in_seconds: Self::DEFAULT_FADE_IN_SECONDS,
            fade_out_seconds: Self::DEFAULT_FADE_OUT_SECONDS,
            has_played_initial_entry: false,
        }
    }

    /// Construct a scheduler with a validated custom playlist and fade timings.
    pub fn try_with_playlist(
        mode: TavernAudioMode,
        playlist: Vec<BardBallad>,
        fade_in_seconds: f32,
        fade_out_seconds: f32,
    ) -> Result<Self, AudioEngineError> {
        if playlist.is_empty() {
            return Err(AudioEngineError::EmptyBalladPlaylist);
        }
        let mut sched = Self::new(mode);
        sched.set_fade_durations(fade_in_seconds, fade_out_seconds)?;
        sched.playlist = playlist;
        Ok(sched)
    }

    /// Update the player's `TavernAudioMode` preference without hard-cutting.
    pub fn set_mode(&mut self, mode: TavernAudioMode) {
        self.mode = mode;
    }

    /// Current `TavernAudioMode`.
    #[inline]
    pub fn mode(&self) -> TavernAudioMode {
        self.mode
    }

    /// Configure doorway fade-in and fade-out durations (must be finite and positive).
    pub fn set_fade_durations(
        &mut self,
        fade_in_seconds: f32,
        fade_out_seconds: f32,
    ) -> Result<(), AudioEngineError> {
        if !fade_in_seconds.is_finite() || fade_in_seconds <= 0.0 {
            return Err(AudioEngineError::InvalidFadeSeconds {
                field: "tavern_fade_in_seconds",
                value: fade_in_seconds,
            });
        }
        if !fade_out_seconds.is_finite() || fade_out_seconds <= 0.0 {
            return Err(AudioEngineError::InvalidFadeSeconds {
                field: "tavern_fade_out_seconds",
                value: fade_out_seconds,
            });
        }
        self.fade_in_seconds = fade_in_seconds;
        self.fade_out_seconds = fade_out_seconds;
        Ok(())
    }

    /// Currently active ballad (present during playback and while fading out outdoors).
    pub fn current_ballad(&self) -> Option<&BardBallad> {
        if matches!(
            self.state,
            BardPlaybackState::Inactive | BardPlaybackState::Intermission
        ) {
            return None;
        }
        self.playlist.get(self.current_index)
    }

    /// Next ballad scheduled in the tavern rotation.
    pub fn queued_ballad(&self) -> Option<&BardBallad> {
        if self.playlist.is_empty() {
            return None;
        }
        let idx = if self.state == BardPlaybackState::Intermission {
            self.current_index
        } else {
            (self.current_index + 1) % self.playlist.len()
        };
        self.playlist.get(idx)
    }

    /// Current normalized doorway fade level (`0.0..=1.0`).
    #[inline]
    pub fn fade_level(&self) -> f32 {
        self.fade_level
    }

    /// Current playback lifecycle state.
    #[inline]
    pub fn state(&self) -> BardPlaybackState {
        self.state
    }

    /// All ballads in the current repertoire.
    #[inline]
    pub fn playlist(&self) -> &[BardBallad] {
        &self.playlist
    }

    /// Advance to the next ballad in the repertoire and reset its playhead.
    pub fn skip_to_next(&mut self) {
        if !self.playlist.is_empty() {
            self.current_index = (self.current_index + 1) % self.playlist.len();
            self.elapsed_in_ballad_secs = 0.0;
        }
    }

    fn select_entry_ballad(&mut self, outdoor_region: MusicRegion) {
        if self.playlist.is_empty() {
            return;
        }
        if !self.has_played_initial_entry {
            if let Some(pos) = self
                .playlist
                .iter()
                .position(|b| b.region_affinity == Some(outdoor_region))
            {
                self.current_index = pos;
            }
            self.has_played_initial_entry = true;
        } else {
            self.current_index = (self.current_index + 1) % self.playlist.len();
        }
        self.elapsed_in_ballad_secs = 0.0;
        self.intermission_remaining_secs = 0.0;
    }

    /// Advance the bard scheduler by `dt_sec` seconds and compute the frame snapshot.
    pub fn update(
        &mut self,
        in_tavern: bool,
        outdoor_region: MusicRegion,
        combat_interrupt: bool,
        dt_sec: f32,
    ) -> BardFrame {
        let dt = if dt_sec.is_finite() && dt_sec > 0.0 {
            dt_sec
        } else {
            0.0
        };
        let prev_state = self.state;
        let prev_index = self.current_index;

        let wants_bard = in_tavern
            && !combat_interrupt
            && self.mode == TavernAudioMode::AcousticBard
            && !self.playlist.is_empty();

        if wants_bard {
            match self.state {
                BardPlaybackState::Inactive => {
                    self.select_entry_ballad(outdoor_region);
                    self.state = BardPlaybackState::FadingIn;
                }
                BardPlaybackState::FadingOut => {
                    // Player stepped right back inside before fade-out completed: reverse smoothly!
                    self.state = BardPlaybackState::FadingIn;
                }
                BardPlaybackState::FadingIn
                | BardPlaybackState::Playing
                | BardPlaybackState::Intermission => {}
            }

            let step_in = if self.fade_in_seconds > 0.0 {
                dt / self.fade_in_seconds
            } else {
                1.0
            };
            self.fade_level = clamp_unit(self.fade_level + step_in);

            if self.state == BardPlaybackState::Intermission {
                self.intermission_remaining_secs -= dt;
                if self.intermission_remaining_secs <= 0.0 {
                    self.intermission_remaining_secs = 0.0;
                    self.elapsed_in_ballad_secs = 0.0;
                    self.state = if self.fade_level >= 1.0 - 1e-4 {
                        BardPlaybackState::Playing
                    } else {
                        BardPlaybackState::FadingIn
                    };
                }
            } else {
                self.elapsed_in_ballad_secs += dt;
                let duration = self
                    .playlist
                    .get(self.current_index)
                    .map(|b| b.duration_secs.max(1.0))
                    .unwrap_or(120.0);

                if self.elapsed_in_ballad_secs >= duration {
                    self.current_index = (self.current_index + 1) % self.playlist.len();
                    self.elapsed_in_ballad_secs = 0.0;
                    self.intermission_remaining_secs = self.intermission_duration_secs;
                    self.state = BardPlaybackState::Intermission;
                } else if self.fade_level >= 1.0 - 1e-4 {
                    self.fade_level = 1.0;
                    self.state = BardPlaybackState::Playing;
                } else {
                    self.state = BardPlaybackState::FadingIn;
                }
            }
        } else if self.fade_level > 0.0 || self.state != BardPlaybackState::Inactive {
            let step_out = if self.fade_out_seconds > 0.0 {
                dt / self.fade_out_seconds
            } else {
                1.0
            };
            self.fade_level = clamp_unit(self.fade_level - step_out);
            if self.fade_level <= 1e-4 {
                self.fade_level = 0.0;
                self.state = BardPlaybackState::Inactive;
                self.elapsed_in_ballad_secs = 0.0;
                self.intermission_remaining_secs = 0.0;
            } else {
                self.state = BardPlaybackState::FadingOut;
            }
        }

        let acoustic_stem_target = match self.state {
            BardPlaybackState::Inactive | BardPlaybackState::FadingOut => 0.0,
            BardPlaybackState::Intermission => 0.25,
            BardPlaybackState::FadingIn | BardPlaybackState::Playing => 0.95,
        };

        let transition_occurred = self.state != prev_state || self.current_index != prev_index;

        BardFrame {
            mode: self.mode,
            state: self.state,
            active_ballad: self.current_ballad().cloned(),
            queued_ballad: self.queued_ballad().cloned(),
            fade_level: self.fade_level,
            acoustic_stem_target,
            elapsed_in_ballad_secs: self.elapsed_in_ballad_secs,
            transition_occurred,
        }
    }
}
