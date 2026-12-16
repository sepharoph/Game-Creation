//! Veldris acoustic environments, 24-hour time-of-day moods, and region cue sheets.
//!
//! Covers all 10 iconic acoustic biomes of *Fate of the Future (World of Veldris)*,
//! mapping both explicit `MusicRegion` selections and `world_schema::ZoneVolume`
//! regions to rich harmonic cue sheets and per-stem orchestral profiles.

use crate::stems::{AudioStem, StemWeights};
use serde::{Deserialize, Serialize};
use world_schema::{ZoneKind, ZoneVolume};

/// The 10 primary acoustic environments across the continent of Veldris.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MusicRegion {
    /// Sunlit river-port, Auction Square, and safe streets of Valenford.
    ValenfordSafeTown,
    /// Terraced pale-limestone battlements and Concord halls of Highspire Citadel.
    HighspireCastle,
    /// Misty alpine granite crags, waterfalls, and smelteries of Durnwick & Ironhollow Keep.
    DurnwickIronhollow,
    /// Vast northern pine timberlands around Thornwatch & Elowen Reach.
    LumberjackConiferForest,
    /// Sweeping open-world highland roads and pastures under daylight skies.
    WildernessDay,
    /// Starlit nocturnal expanses, aurora ridges, and perilous night trails.
    WildernessNight,
    /// Torchlit subterranean galleries of Durgan's Shaft and contested ore caverns.
    DeepMine,
    /// Warm timber-and-hearth tavern interiors (*The Gilded Stag*, *The Anvil & Flagon*).
    TavernInterior,
    /// Contested castle approaches during bi-weekly guild siege war-horns.
    SiegeBattleground,
    /// Carved basalt amphitheater of Redtusk Arena for 1v1 Olympiad Hero trials.
    OlympiadArena,
}

impl MusicRegion {
    /// Ordered slice of all 10 Veldris acoustic environments.
    pub const ALL: [Self; 10] = [
        Self::ValenfordSafeTown,
        Self::HighspireCastle,
        Self::DurnwickIronhollow,
        Self::LumberjackConiferForest,
        Self::WildernessDay,
        Self::WildernessNight,
        Self::DeepMine,
        Self::TavernInterior,
        Self::SiegeBattleground,
        Self::OlympiadArena,
    ];

    /// Retrieve the full harmonic & instrumentation cue sheet for this region.
    pub fn cue_sheet(self) -> RegionCueSheet {
        RegionCueSheet::for_region(self)
    }

    /// Map a declarative `world_schema::ZoneVolume` and world state to a `MusicRegion`.
    pub fn from_world_zone(zone: Option<&ZoneVolume>, in_tavern: bool, world_hour: f32) -> Self {
        if in_tavern {
            return Self::TavernInterior;
        }

        let mood = TimeOfDayMood::from_world_hour(world_hour);
        let Some(z) = zone else {
            return if mood == TimeOfDayMood::Night {
                Self::WildernessNight
            } else {
                Self::WildernessDay
            };
        };

        let name_lower = z.name.to_ascii_lowercase();
        let castle_lower = z
            .controlling_castle
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();

        match z.kind {
            ZoneKind::SafeTown => {
                if name_lower.contains("durnwick")
                    || name_lower.contains("ironhollow")
                    || castle_lower.contains("ironhollow")
                {
                    Self::DurnwickIronhollow
                } else if name_lower.contains("highspire") {
                    Self::HighspireCastle
                } else if name_lower.contains("elowen")
                    || name_lower.contains("thornwatch")
                    || name_lower.contains("conifer")
                {
                    Self::LumberjackConiferForest
                } else {
                    Self::ValenfordSafeTown
                }
            }
            ZoneKind::ContestedMine => Self::DeepMine,
            ZoneKind::CastleSiegeGround => Self::SiegeBattleground,
            ZoneKind::Wilderness => {
                if name_lower.contains("conifer")
                    || name_lower.contains("forest")
                    || name_lower.contains("lumber")
                    || name_lower.contains("elowen")
                {
                    Self::LumberjackConiferForest
                } else if name_lower.contains("olympiad")
                    || name_lower.contains("arena")
                    || name_lower.contains("redtusk")
                {
                    Self::OlympiadArena
                } else if name_lower.contains("highspire") {
                    Self::HighspireCastle
                } else if mood == TimeOfDayMood::Night {
                    Self::WildernessNight
                } else {
                    Self::WildernessDay
                }
            }
        }
    }

    /// Compute peacetime vertical `StemWeights` for this region adjusted by `TimeOfDayMood`.
    pub fn base_stems(self, mood: TimeOfDayMood) -> StemWeights {
        let base = match self {
            Self::ValenfordSafeTown => [0.38, 0.76, 0.62, 0.12, 0.04, 0.0],
            Self::HighspireCastle => [0.58, 0.72, 0.22, 0.44, 0.10, 0.0],
            Self::DurnwickIronhollow => [0.64, 0.50, 0.18, 0.42, 0.22, 0.0],
            Self::LumberjackConiferForest => [0.62, 0.54, 0.82, 0.08, 0.02, 0.0],
            Self::WildernessDay => [0.56, 0.74, 0.48, 0.16, 0.05, 0.0],
            Self::WildernessNight => [0.86, 0.42, 0.22, 0.06, 0.04, 0.0],
            Self::DeepMine => [0.88, 0.30, 0.10, 0.14, 0.18, 0.0],
            // Tavern acoustic bard weights are refined by BardScheduler & TavernAudioMode.
            Self::TavernInterior => [0.28, 0.16, 0.24, 0.0, 0.04, 0.90],
            Self::SiegeBattleground => [0.44, 0.72, 0.08, 0.86, 0.90, 0.0],
            Self::OlympiadArena => [0.36, 0.78, 0.12, 0.80, 0.74, 0.0],
        };

        let mut stems = StemWeights::new(base);
        if self == Self::TavernInterior {
            // Sheltered hearth acoustics remain warm indoors, with slightly deeper pad at night.
            if mood == TimeOfDayMood::Night {
                stems.set(
                    AudioStem::AmbientPad,
                    stems.get(AudioStem::AmbientPad) + 0.06,
                );
            }
            return stems;
        }

        let is_high_intensity = matches!(self, Self::SiegeBattleground | Self::OlympiadArena);
        match mood {
            TimeOfDayMood::Dawn => {
                stems.set(
                    AudioStem::AmbientPad,
                    stems.get(AudioStem::AmbientPad) + 0.10,
                );
                stems.set(
                    AudioStem::WoodwindFolk,
                    stems.get(AudioStem::WoodwindFolk) + 0.12,
                );
                stems.set(
                    AudioStem::StringsMelody,
                    stems.get(AudioStem::StringsMelody) * 0.90,
                );
            }
            TimeOfDayMood::Day => {
                // Nominal daylight orchestral balance.
            }
            TimeOfDayMood::Dusk => {
                stems.set(
                    AudioStem::AmbientPad,
                    stems.get(AudioStem::AmbientPad) + 0.12,
                );
                stems.set(
                    AudioStem::StringsMelody,
                    stems.get(AudioStem::StringsMelody) * 0.85,
                );
                stems.set(
                    AudioStem::WoodwindFolk,
                    stems.get(AudioStem::WoodwindFolk) * 0.88,
                );
                if !is_high_intensity {
                    stems.set(
                        AudioStem::BrassHeroic,
                        stems.get(AudioStem::BrassHeroic) * 0.85,
                    );
                }
            }
            TimeOfDayMood::Night => {
                stems.set(
                    AudioStem::AmbientPad,
                    stems.get(AudioStem::AmbientPad) + 0.18,
                );
                stems.set(
                    AudioStem::StringsMelody,
                    stems.get(AudioStem::StringsMelody) * 0.74,
                );
                stems.set(
                    AudioStem::WoodwindFolk,
                    stems.get(AudioStem::WoodwindFolk) * 0.65,
                );
                if !is_high_intensity {
                    stems.set(
                        AudioStem::BrassHeroic,
                        stems.get(AudioStem::BrassHeroic) * 0.65,
                    );
                }
            }
        }

        stems
    }
}

/// Four-phase 24-hour diurnal musical mood aligned with `sim_kernel::SimWorld` clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TimeOfDayMood {
    /// Early sunrise (`05:30..08:00`) — soft mist, woodwinds, and waking strings.
    Dawn,
    /// Full daylight (`08:00..17:30`) — bright melodic articulation and clarity.
    Day,
    /// Golden twilight (`17:30..20:00`) — mellowing strings and deepening warm pads.
    Dusk,
    /// Nocturnal hours (`20:00..05:30`) — night arrangement tracks and ethereal stillness.
    Night,
}

impl TimeOfDayMood {
    /// All four diurnal phases in chronological order.
    pub const ALL: [Self; 4] = [Self::Dawn, Self::Day, Self::Dusk, Self::Night];

    /// Classify a 24-hour `world_hour` (`0.0..24.0`, wrapped via `rem_euclid`) into `TimeOfDayMood`.
    pub fn from_world_hour(world_hour: f32) -> Self {
        if !world_hour.is_finite() {
            return Self::Day;
        }
        let h = world_hour.rem_euclid(24.0);
        if (5.5..8.0).contains(&h) {
            Self::Dawn
        } else if (8.0..17.5).contains(&h) {
            Self::Day
        } else if (17.5..20.0).contains(&h) {
            Self::Dusk
        } else {
            Self::Night
        }
    }

    /// True during nocturnal hours (`Night`) when regions switch to their `night_track_id`.
    #[inline]
    pub const fn prefers_night_track(self) -> bool {
        matches!(self, Self::Night)
    }

    /// True during low-light phases (`Dusk` or `Night`).
    #[inline]
    pub const fn is_twilight_or_night(self) -> bool {
        matches!(self, Self::Dusk | Self::Night)
    }
}

/// Complete musical & orchestration cue sheet for a Veldris `MusicRegion`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionCueSheet {
    pub region: MusicRegion,
    pub display_name: String,
    /// Musical key & mode (used by `SeamlessLayered` combat to lock brass/percussion stems).
    pub key_signature: String,
    /// Base tempo in beats per minute.
    pub bpm: u16,
    /// Meter signature (e.g., `"4/4"`, `"3/4"`, `"6/8"`).
    pub time_signature: String,
    /// Acoustic palette defining the region's distinctive *Skyrim*-caliber identity.
    pub primary_instruments: Vec<String>,
    /// Horizontal base cue ID used during `Dawn`, `Day`, and `Dusk`.
    pub day_track_id: String,
    /// Horizontal base cue ID used during `Night`.
    pub night_track_id: String,
    /// Key-locked stem group identifier for `CombatAudioMode::SeamlessLayered`.
    pub combat_layer_key: String,
    /// Convolution / acoustic reverb space descriptor for UE5 / audio DSP backends.
    pub acoustic_profile: String,
}

impl RegionCueSheet {
    /// Construct the canonical cue sheet for a `MusicRegion`.
    pub fn for_region(region: MusicRegion) -> Self {
        match region {
            MusicRegion::ValenfordSafeTown => Self {
                region,
                display_name: "Valenford Safe Town".into(),
                key_signature: "D Major".into(),
                bpm: 84,
                time_signature: "4/4".into(),
                primary_instruments: vec![
                    "Hammered Dulcimer".into(),
                    "Nylon Lute".into(),
                    "Warm String Ensemble".into(),
                    "Pastoral Wood Flute".into(),
                ],
                day_track_id: "veldris_valenford_golden_valley_day".into(),
                night_track_id: "veldris_valenford_lantern_watch_night".into(),
                combat_layer_key: "D_major_b_minor_brass_stems".into(),
                acoustic_profile: "OpenValleyCobble".into(),
            },
            MusicRegion::HighspireCastle => Self {
                region,
                display_name: "Highspire Citadel".into(),
                key_signature: "G Dorian".into(),
                bpm: 92,
                time_signature: "4/4".into(),
                primary_instruments: vec![
                    "French Horn".into(),
                    "Cello Consort".into(),
                    "Cathedral Choir Pad".into(),
                    "Bronze Citadel Chimes".into(),
                ],
                day_track_id: "veldris_highspire_limestone_spires_day".into(),
                night_track_id: "veldris_highspire_concord_vigil_night".into(),
                combat_layer_key: "G_dorian_citadel_brass_stems".into(),
                acoustic_profile: "CathedralLimestone".into(),
            },
            MusicRegion::DurnwickIronhollow => Self {
                region,
                display_name: "Durnwick & Ironhollow Keep".into(),
                key_signature: "C Minor".into(),
                bpm: 78,
                time_signature: "3/4".into(),
                primary_instruments: vec![
                    "Low Trombone".into(),
                    "Stonekin Anvil & Hammer".into(),
                    "Double Bass Section".into(),
                    "Nordic Tagelharpa".into(),
                ],
                day_track_id: "veldris_durnwick_granite_forges_day".into(),
                night_track_id: "veldris_durnwick_waterfall_echo_night".into(),
                combat_layer_key: "C_minor_ironhollow_brass_stems".into(),
                acoustic_profile: "AlpineGraniteGorge".into(),
            },
            MusicRegion::LumberjackConiferForest => Self {
                region,
                display_name: "Lumberjack Conifer Timberlands".into(),
                key_signature: "E Aeolian".into(),
                bpm: 74,
                time_signature: "6/8".into(),
                primary_instruments: vec![
                    "Celtic Harp".into(),
                    "Alto Recorder".into(),
                    "Solo Viola".into(),
                    "Pinewind Harmonic Drone".into(),
                ],
                day_track_id: "veldris_conifer_canopy_breeze_day".into(),
                night_track_id: "veldris_conifer_mist_hollow_night".into(),
                combat_layer_key: "E_minor_woodland_brass_stems".into(),
                acoustic_profile: "ConiferCanopyDamp".into(),
            },
            MusicRegion::WildernessDay => Self {
                region,
                display_name: "Veldris Highlands (Day)".into(),
                key_signature: "A Mixolydian".into(),
                bpm: 76,
                time_signature: "4/4".into(),
                primary_instruments: vec![
                    "Solo Cello".into(),
                    "Sweeping String Pad".into(),
                    "Open-Fifth French Horns".into(),
                    "Tin Whistle".into(),
                ],
                day_track_id: "veldris_wilderness_highland_horizon_day".into(),
                night_track_id: "veldris_wilderness_starlit_ridge_night".into(),
                combat_layer_key: "A_minor_highland_brass_stems".into(),
                acoustic_profile: "OpenHighlandHorizon".into(),
            },
            MusicRegion::WildernessNight => Self {
                region,
                display_name: "Veldris Wilds (Night)".into(),
                key_signature: "F# Minor".into(),
                bpm: 62,
                time_signature: "4/4".into(),
                primary_instruments: vec![
                    "Ethereal Choir Pad".into(),
                    "Sul Tasto Strings".into(),
                    "Bass Flute".into(),
                    "Glass Harmonica".into(),
                ],
                day_track_id: "veldris_wilderness_dawn_frost_day".into(),
                night_track_id: "veldris_wilderness_aurora_nocturne_night".into(),
                combat_layer_key: "F_sharp_minor_ambush_brass_stems".into(),
                acoustic_profile: "NocturnalOpenSky".into(),
            },
            MusicRegion::DeepMine => Self {
                region,
                display_name: "Durgan's Shaft & Deep Mines".into(),
                key_signature: "D Phrygian".into(),
                bpm: 66,
                time_signature: "5/4".into(),
                primary_instruments: vec![
                    "Sub-Bass Cavern Drone".into(),
                    "Resonant Pickaxe Ostinato".into(),
                    "Muted Bassoon".into(),
                    "Distant Cavern Choir".into(),
                ],
                day_track_id: "veldris_deepmine_torchlit_vein_day".into(),
                night_track_id: "veldris_deepmine_abyssal_shaft_night".into(),
                combat_layer_key: "D_phrygian_subterranean_brass_stems".into(),
                acoustic_profile: "SubterraneanMineShaft".into(),
            },
            MusicRegion::TavernInterior => Self {
                region,
                display_name: "Tavern & Inn Hearth".into(),
                key_signature: "G Major".into(),
                bpm: 108,
                time_signature: "6/8".into(),
                primary_instruments: vec![
                    "Twelve-String Lute".into(),
                    "Bodhran Frame Drum".into(),
                    "Tavern Fiddle".into(),
                    "Wooden Fife".into(),
                ],
                day_track_id: "veldris_tavern_hearth_afternoon_day".into(),
                night_track_id: "veldris_tavern_alehouse_revelry_night".into(),
                combat_layer_key: "G_minor_tavern_brawl_brass_stems".into(),
                acoustic_profile: "WarmTimberHearth".into(),
            },
            MusicRegion::SiegeBattleground => Self {
                region,
                display_name: "Castle Siege Battleground".into(),
                key_signature: "D Minor".into(),
                bpm: 134,
                time_signature: "4/4".into(),
                primary_instruments: vec![
                    "Bronze Siege Horns".into(),
                    "Taiko & Battering Drums".into(),
                    "Marcato Low Brass".into(),
                    "Spiccato War Strings".into(),
                ],
                day_track_id: "veldris_siege_gates_of_iron_day".into(),
                night_track_id: "veldris_siege_torchlit_breach_night".into(),
                combat_layer_key: "D_minor_siege_brass_stems".into(),
                acoustic_profile: "FortressBattlementEcho".into(),
            },
            MusicRegion::OlympiadArena => Self {
                region,
                display_name: "Redtusk Olympiad Arena".into(),
                key_signature: "E Phrygian Dominant".into(),
                bpm: 126,
                time_signature: "4/4".into(),
                primary_instruments: vec![
                    "Heroic Trumpets".into(),
                    "Arena Timpani".into(),
                    "Virtuoso Solo Violin".into(),
                    "Resonant Bronze Gong".into(),
                ],
                day_track_id: "veldris_olympiad_champions_sand_day".into(),
                night_track_id: "veldris_olympiad_torch_finals_night".into(),
                combat_layer_key: "E_phrygian_olympiad_brass_stems".into(),
                acoustic_profile: "AmphitheaterSand".into(),
            },
        }
    }

    /// Choose `night_track_id` for `TimeOfDayMood::Night` or `day_track_id` otherwise.
    #[inline]
    pub fn track_id_for_mood(&self, mood: TimeOfDayMood) -> &str {
        if mood.prefers_night_track() {
            &self.night_track_id
        } else {
            &self.day_track_id
        }
    }
}
