//! 9 Playable Races, 3-Stage Progression Funnel, 50 Race-Named Classes,
//! Magic Exclusivity Rules & Asymmetric Stat-Targeted Party Buffs (`CLASSES.md`).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;
use world_schema::{BaseArchetype, StatKind};

/// Launch level cap (classic World of Warcraft Level 60).
pub const MAX_LEVEL: u8 = 60;

/// Minimum level required for the 1st Class Transfer (Role Narrowing).
pub const FIRST_TRANSFER_MIN_LEVEL: u8 = 15;

/// Upper bound of the recommended 1st Class Transfer window in Valenford.
pub const FIRST_TRANSFER_RECOMMENDED_MAX_LEVEL: u8 = 25;

/// Minimum level required for the 2nd Class Transfer (Race-Specific Specialization).
pub const SECOND_TRANSFER_MIN_LEVEL: u8 = 35;

/// Upper bound of the recommended 2nd Class Transfer window.
pub const SECOND_TRANSFER_RECOMMENDED_MAX_LEVEL: u8 = 40;

/// Minimum level for Class Mastery & Capstone quest unlock.
pub const MASTERY_MIN_LEVEL: u8 = 55;

/// Level required to compete in the monthly Olympiad Tournament.
pub const OLYMPIAD_ELIGIBLE_LEVEL: u8 = MAX_LEVEL;

/// Exact count of playable races in Veldris.
pub const TOTAL_RACES: usize = 9;

/// Exact count of unique race-named final classes across Veldris.
pub const TOTAL_CLASSES: usize = 50;

/// Exact count of racial archer specializations.
pub const TOTAL_RACIAL_ARCHERS: usize = 5;

/// Exact count of late-progression `[STEALTH HEIST]` classes.
pub const TOTAL_STEALTH_HEIST_CLASSES: usize = 5;

/// Cultural alignment tier governing Light vs. Dark magic access (zero faction lock).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Alignment {
    Good,
    Neutral,
    Evil,
}

impl Alignment {
    /// Light magic is usable strictly by Good and Neutral lineages.
    pub const fn can_use_light_magic(self) -> bool {
        matches!(self, Self::Good | Self::Neutral)
    }

    /// Dark magic is usable strictly by Neutral and Evil lineages.
    pub const fn can_use_dark_magic(self) -> bool {
        matches!(self, Self::Neutral | Self::Evil)
    }
}

/// All 9 original playable races of Veldris from `CLASSES.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Race {
    Human,
    HighElf,
    StonekinDwarf,
    IronhideOrc,
    Draken,
    Brackenfolk,
    Duskborn,
    Hellbound,
    Graveborn,
}

/// A racial passive trait (either standard cultural synergy or an unconventional off-meta quirk).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RacialPassive {
    pub name: &'static str,
    /// True for intentionally off-meta passives that reward creative builds.
    pub is_off_meta_quirk: bool,
    pub summary: &'static str,
    pub stat_affinity: Option<StatKind>,
}

/// Authoritative race metadata matching `CLASSES.md` and `DESIGN.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RaceSpec {
    pub race: Race,
    pub display_name: &'static str,
    pub lore_epithet: &'static str,
    pub alignment: Alignment,
    pub racial_city: &'static str,
    pub starting_village: &'static str,
    pub exclusive_element: Option<MagicSchool>,
    pub signature_magic: &'static str,
    pub class_count: usize,
    pub passives: [RacialPassive; 2],
}

/// Level 15-25 1st Class Transfer Role Narrowing branches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RoleNarrowing {
    Dps,
    Heals,
    Tank,
}

/// Detailed specialization role badge from `CLASSES.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ClassRoleBadge {
    Tank,
    Dps,
    Archer,
    StealthHeist,
    MartialSupport,
    Control,
    Summoner,
    SupportDebuff,
    Healer,
}

/// Magic & martial traditions used to enforce elemental and alignment exclusivity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum MagicSchool {
    Martial,
    /// Exclusive to High Elves (`Aelari`) ONLY.
    Water,
    /// Exclusive to Duskborn (`Vael'Dusk`) ONLY.
    Wind,
    /// Exclusive to Humans (`Valen`) ONLY.
    Fire,
    /// Restricted to Good and Neutral races ONLY.
    Light,
    /// Restricted to Neutral and Evil races ONLY.
    Dark,
    /// Available across all 9 races in distinct cultural forms.
    Healing,
    EarthRunes,
    AncestralSpirit,
    Frost,
    Nature,
    Arcane,
    Illusion,
    DeathPlague,
    BloodSoul,
}

/// Stat or combat mechanic targeted by a class's asymmetric party buff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BuffTarget {
    Strength,
    Dexterity,
    Constitution,
    Intelligence,
    Wisdom,
    Focus,
    PhysicalAttackPercent,
    PhysicalDefensePercent,
    MagicResistPercent,
    EvasionPercent,
    BlockRatePercent,
    AccuracyPercent,
    StaggerResistPercent,
    StaggerPowerPercent,
    RangeMeters,
    AttackSpeedPercent,
    CastSpeedPercent,
    MovementSpeedPercent,
    CooldownHastePercent,
    CritRatePercent,
    CritDamagePercent,
    SpellPowerPercent,
    PhysicalPenetrationPercent,
    SpellPenetrationPercent,
    MaxHpPercent,
    MaxMpPercent,
    HpRegenPercent,
    MpRegenPercent,
    ShieldAbsorptionPercent,
    LifeSiphonPercent,
    AllElementalResistPercent,
    DarkResistPercent,
    FireAffinityPercent,
    FireCurseWardPercent,
    WindHastePercent,
    ChillSlowPotencyPercent,
    BleedPotencyPercent,
    DotPotencyPercent,
    ArmorShredPercent,
    AntiHealAuraPercent,
    DeathWardSurvival,
    TrueSightReveal,
    StealthCloakPercent,
    NighttimeStealthAndVision,
    AmbushSpeedPercent,
    CarryWeightBonus,
    SiegeStructuralPowerPercent,
    StunResistPercent,
    KnockbackImmunity,
    FearImmunity,
    PoisonCurseImmunity,
    DiseasePoisonResistPercent,
    DebuffResistPercent,
    StatusLandRatePercent,
    SpellReflectPercent,
    AntiTargetBlurPercent,
    SummonPowerPercent,
    CorpseDrainPercent,
    ManaFlowPercent,
    EarthWardMitigationPercent,
}

impl BuffTarget {
    /// Returns the linked `world_schema::StatKind` if this buff targets one of the 6 core stats.
    pub const fn core_stat(self) -> Option<StatKind> {
        match self {
            Self::Strength => Some(StatKind::Strength),
            Self::Dexterity => Some(StatKind::Dexterity),
            Self::Constitution => Some(StatKind::Constitution),
            Self::Intelligence => Some(StatKind::Intelligence),
            Self::Wisdom => Some(StatKind::Wisdom),
            Self::Focus => Some(StatKind::Focus),
            _ => None,
        }
    }
}

/// Stacking channel ensuring martial songs/dances stack with mystic/healer buffs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum BuffStackChannel {
    /// High Elf `Blade-Cantor` defensive/evasive Sword Hymns.
    SwordHymn,
    /// Duskborn `Shadow-Dancer` aggressive War-Dances.
    WarDance,
    /// Non-tank frontline command buffs (`Banner-Captain`, `War-Drummer`).
    WarBanner,
    /// Ironhide Orc `Ash-Sovereign` guild-wide war-chants.
    GuildWarChant,
    /// Caster, vanguard, and specialist tactical auras.
    MysticAura,
    /// Cultural Healer party blessings across all 9 races.
    HealerBlessing,
}

/// One quantitative modifier within a class's party buff.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PartyBuffEntry {
    pub target: BuffTarget,
    pub magnitude: f32,
}

/// Asymmetric stat-targeted party buff identity for a class.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PartyBuffProfile {
    pub buff_name: &'static str,
    pub stack_channel: BuffStackChannel,
    pub effects: &'static [PartyBuffEntry],
    pub summary: &'static str,
}

/// All 50 unique race-named final specializations in Veldris (`CLASSES.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ClassId {
    // 1. Humans (Valen) — 6
    OathboundPaladin,
    BannerCaptain,
    CrownMarksman,
    SolarPyromancer,
    ArcaneConjurer,
    SanctumBishop,
    // 2. High Elves (Aelari) — 6
    SilverWarder,
    BladeCantor,
    StarbowSentinel,
    Tideweaver,
    StarlightAstromancer,
    SpringKeeper,
    // 3. Stonekin Dwarves (Khazrun) — 5
    Ironbreaker,
    SiegeBreaker,
    VaultSpoiler,
    RunestoneGeomancer,
    AnvilMender,
    // 4. Ironhide Orcs (Grimnar) — 5
    DreadTitan,
    WarDrummer,
    WarbowRavager,
    AshSovereign,
    BloodChanter,
    // 5. Dragon-Blooded (Draken) — 5
    ScaleTemplar,
    TalonDuelist,
    GlacierInvoker,
    ObsidianWarlock,
    WyrmSpeaker,
    // 6. Brackenfolk (Wildkin Halflings) — 5
    BurrowShield,
    NightBurglar,
    BriarHexer,
    TricksterMesmer,
    HearthAlchemist,
    // 7. Duskborn / Dark Elves (Vael'Dusk) — 6
    AbyssalKnight,
    ShadowDancer,
    DuskSniper,
    NightBlade,
    TempestHowler,
    ShroudOracle,
    // 8. Hellbound / Fiend-Blooded (Malakor) — 6
    HellReaver,
    AshInfiltrator,
    BrimstoneWarlock,
    FiendBinder,
    HexInquisitor,
    PactMender,
    // 9. Graveborn / Palebloods (Veyl-Undying) — 6
    BarrowLord,
    BarrowHunter,
    CrimsonStalker,
    NecroSovereign,
    PlagueReaper,
    BoneCantor,
}

/// Complete declarative definition of one of the 50 final classes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ClassSpec {
    pub id: ClassId,
    pub slug: &'static str,
    pub name: &'static str,
    pub race: Race,
    pub base_archetype: BaseArchetype,
    pub narrowed_role: RoleNarrowing,
    pub role_badge: ClassRoleBadge,
    pub magic_schools: &'static [MagicSchool],
    pub is_stealth_heist: bool,
    pub is_racial_archer: bool,
    pub is_martial_support: bool,
    pub playstyle_summary: &'static str,
    pub capstone_skill: &'static str,
    pub party_buff: PartyBuffProfile,
}

/// Errors produced by class progression transfers or exclusivity checks.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ClassError {
    #[error("level {0} is outside valid range 1..={MAX_LEVEL}")]
    InvalidLevel(u8),
    #[error("first class transfer requires level {FIRST_TRANSFER_MIN_LEVEL}+ (current: {0})")]
    FirstTransferLevelTooLow(u8),
    #[error("first class transfer already completed with role {0:?}")]
    FirstTransferAlreadyDone(RoleNarrowing),
    #[error("race {race:?} with archetype {archetype:?} has no specialization under role {role:?}")]
    UnsupportedRoleBranch {
        race: Race,
        archetype: BaseArchetype,
        role: RoleNarrowing,
    },
    #[error("second class transfer requires level {SECOND_TRANSFER_MIN_LEVEL}+ (current: {0})")]
    SecondTransferLevelTooLow(u8),
    #[error("must complete Lv. 15-25 first class transfer before specializing")]
    FirstTransferRequired,
    #[error("second class transfer already completed with class {0:?}")]
    SecondTransferAlreadyDone(ClassId),
    #[error("class {class_id:?} belongs to {class_race:?}, not character race {character_race:?}")]
    RaceMismatch {
        character_race: Race,
        class_race: Race,
        class_id: ClassId,
    },
    #[error("class {class_id:?} requires base archetype {expected:?}, not {actual:?}")]
    BaseArchetypeMismatch {
        expected: BaseArchetype,
        actual: BaseArchetype,
        class_id: ClassId,
    },
    #[error("class {class_id:?} requires narrowed role {expected:?}, not {actual:?}")]
    NarrowedRoleMismatch {
        expected: RoleNarrowing,
        actual: RoleNarrowing,
        class_id: ClassId,
    },
    #[error("mastery capstone requires level {MASTERY_MIN_LEVEL}+ (current: {0})")]
    MasteryLevelTooLow(u8),
    #[error("must complete second class specialization before unlocking mastery capstone")]
    SecondTransferRequired,
    #[error("exclusivity invariant violated for {class_id:?}: {reason}")]
    ExclusivityViolation { class_id: ClassId, reason: String },
}

/// Stage inside the 4-step progression funnel (`CLASSES.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProgressionStage {
    Starter,
    RoleNarrowed,
    Specialized,
    Master,
}

/// Stateful character progression tracker from Lv. 1 through Lv. 60 Olympiad eligibility.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterProgression {
    pub race: Race,
    pub level: u8,
    pub base_archetype: BaseArchetype,
    pub narrowed_role: Option<RoleNarrowing>,
    pub final_class: Option<ClassId>,
    pub capstone_unlocked: bool,
}

impl CharacterProgression {
    /// Create a Lv. 1 character choosing `BasicFighter` (`Fighter`) or `BasicMage` (`Mage`).
    pub fn new(race: Race, base_archetype: BaseArchetype) -> Self {
        Self {
            race,
            level: 1,
            base_archetype,
            narrowed_role: None,
            final_class: None,
            capstone_unlocked: false,
        }
    }

    /// Return the current funnel stage.
    pub fn stage(&self) -> ProgressionStage {
        if self.final_class.is_some() && self.level >= MASTERY_MIN_LEVEL && self.capstone_unlocked
        {
            ProgressionStage::Master
        } else if self.final_class.is_some() {
            ProgressionStage::Specialized
        } else if self.narrowed_role.is_some() {
            ProgressionStage::RoleNarrowed
        } else {
            ProgressionStage::Starter
        }
    }

    /// Advance or set character level (`1..=60`).
    pub fn set_level(&mut self, level: u8) -> Result<(), ClassError> {
        if !(1..=MAX_LEVEL).contains(&level) {
            return Err(ClassError::InvalidLevel(level));
        }
        self.level = level;
        Ok(())
    }

    /// Perform the Lv. 15-25 1st Class Transfer (Role Narrowing).
    /// Returns the race-specific final classes unlocked by this branch.
    pub fn perform_first_transfer(
        &mut self,
        role: RoleNarrowing,
    ) -> Result<Vec<&'static ClassSpec>, ClassError> {
        if self.level < FIRST_TRANSFER_MIN_LEVEL {
            return Err(ClassError::FirstTransferLevelTooLow(self.level));
        }
        if let Some(existing) = self.narrowed_role {
            return Err(ClassError::FirstTransferAlreadyDone(existing));
        }
        let matching: Vec<&'static ClassSpec> = ALL_CLASS_SPECS
            .iter()
            .filter(|c| {
                c.race == self.race
                    && c.base_archetype == self.base_archetype
                    && c.narrowed_role == role
            })
            .collect();
        if matching.is_empty() {
            return Err(ClassError::UnsupportedRoleBranch {
                race: self.race,
                archetype: self.base_archetype,
                role,
            });
        }
        self.narrowed_role = Some(role);
        Ok(matching)
    }

    /// Perform the Lv. 35-40 2nd Class Transfer into one of the 50 race-named specializations.
    pub fn perform_second_transfer(
        &mut self,
        class_id: ClassId,
    ) -> Result<&'static ClassSpec, ClassError> {
        if self.level < SECOND_TRANSFER_MIN_LEVEL {
            return Err(ClassError::SecondTransferLevelTooLow(self.level));
        }
        let narrowed = self.narrowed_role.ok_or(ClassError::FirstTransferRequired)?;
        if let Some(existing) = self.final_class {
            return Err(ClassError::SecondTransferAlreadyDone(existing));
        }
        let spec = class_id.spec();
        if spec.race != self.race {
            return Err(ClassError::RaceMismatch {
                character_race: self.race,
                class_race: spec.race,
                class_id,
            });
        }
        if spec.base_archetype != self.base_archetype {
            return Err(ClassError::BaseArchetypeMismatch {
                expected: spec.base_archetype,
                actual: self.base_archetype,
                class_id,
            });
        }
        if spec.narrowed_role != narrowed {
            return Err(ClassError::NarrowedRoleMismatch {
                expected: spec.narrowed_role,
                actual: narrowed,
                class_id,
            });
        }
        self.final_class = Some(class_id);
        Ok(spec)
    }

    /// Unlock the Lv. 55-60 Class Mastery capstone skill.
    pub fn unlock_mastery_capstone(&mut self) -> Result<&'static str, ClassError> {
        if self.level < MASTERY_MIN_LEVEL {
            return Err(ClassError::MasteryLevelTooLow(self.level));
        }
        let class_id = self
            .final_class
            .ok_or(ClassError::SecondTransferRequired)?;
        self.capstone_unlocked = true;
        Ok(class_id.spec().capstone_skill)
    }

    /// Returns true if this character qualifies for the Level 60 Olympiad Tournament.
    pub fn is_olympiad_eligible(&self) -> bool {
        self.level == OLYMPIAD_ELIGIBLE_LEVEL && self.final_class.is_some()
    }
}

/// Aggregated party buff summary across a group of specialized classes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartyBuffEvaluation {
    pub member_classes: Vec<ClassId>,
    pub active_channels: Vec<BuffStackChannel>,
    pub stacked_totals: BTreeMap<BuffTarget, f32>,
    pub distinct_targets_covered: usize,
}

impl PartyBuffEvaluation {
    /// Evaluate combined party buffs across a party composition.
    ///
    /// Buffs on *distinct* `BuffStackChannel`s (such as `BladeCantor`'s `SwordHymn`,
    /// `ShadowDancer`'s `WarDance`, and `HealerBlessing`) stack additively, while multiple
    /// identical channels take the strongest bonus per `BuffTarget`.
    pub fn evaluate(member_classes: &[ClassId]) -> Self {
        let mut per_channel: BTreeMap<(BuffStackChannel, BuffTarget), f32> = BTreeMap::new();
        let mut channel_set = BTreeSet::new();

        for &class_id in member_classes {
            let buff = class_id.spec().party_buff;
            channel_set.insert(buff.stack_channel);
            for effect in buff.effects {
                let entry = per_channel
                    .entry((buff.stack_channel, effect.target))
                    .or_insert(0.0);
                if effect.magnitude > *entry {
                    *entry = effect.magnitude;
                }
            }
        }

        let mut stacked_totals: BTreeMap<BuffTarget, f32> = BTreeMap::new();
        for ((_, target), mag) in per_channel {
            *stacked_totals.entry(target).or_insert(0.0) += mag;
        }

        let distinct_targets_covered = stacked_totals.len();
        Self {
            member_classes: member_classes.to_vec(),
            active_channels: channel_set.into_iter().collect(),
            stacked_totals,
            distinct_targets_covered,
        }
    }

    /// Return the combined bonus magnitude for a specific `BuffTarget`.
    pub fn bonus_for(&self, target: BuffTarget) -> f32 {
        self.stacked_totals.get(&target).copied().unwrap_or(0.0)
    }
}

impl Race {
    /// All 9 races in canonical `CLASSES.md` order.
    pub const fn all() -> [Race; TOTAL_RACES] {
        [
            Self::Human,
            Self::HighElf,
            Self::StonekinDwarf,
            Self::IronhideOrc,
            Self::Draken,
            Self::Brackenfolk,
            Self::Duskborn,
            Self::Hellbound,
            Self::Graveborn,
        ]
    }

    /// Static specification for this race.
    pub fn spec(self) -> &'static RaceSpec {
        RACE_SPECS
            .iter()
            .find(|r| r.race == self)
            .expect("all 9 races present in RACE_SPECS")
    }

    pub fn alignment(self) -> Alignment {
        self.spec().alignment
    }

    pub fn display_name(self) -> &'static str {
        self.spec().display_name
    }

    pub fn lore_epithet(self) -> &'static str {
        self.spec().lore_epithet
    }

    pub fn racial_city(self) -> &'static str {
        self.spec().racial_city
    }

    pub fn exclusive_element(self) -> Option<MagicSchool> {
        self.spec().exclusive_element
    }

    pub fn passives(self) -> &'static [RacialPassive; 2] {
        &self.spec().passives
    }

    /// All final classes playable by this race.
    pub fn classes(self) -> Vec<&'static ClassSpec> {
        ALL_CLASS_SPECS
            .iter()
            .filter(|c| c.race == self)
            .collect()
    }

    /// Valid Lv. 15-25 `RoleNarrowing` choices for `(self, base_archetype)`.
    pub fn available_first_transfers(self, base_archetype: BaseArchetype) -> Vec<RoleNarrowing> {
        [RoleNarrowing::Dps, RoleNarrowing::Heals, RoleNarrowing::Tank]
            .into_iter()
            .filter(|&role| {
                ALL_CLASS_SPECS.iter().any(|c| {
                    c.race == self && c.base_archetype == base_archetype && c.narrowed_role == role
                })
            })
            .collect()
    }

    /// Parse a race from canonical name, lore epithet, or common spelling.
    pub fn from_name(raw: &str) -> Option<Self> {
        let norm: String = raw
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        match norm.as_str() {
            "human" | "humans" | "valen" => Some(Self::Human),
            "highelf" | "highelves" | "aelari" => Some(Self::HighElf),
            "stonekindwarf" | "stonekindwarves" | "khazrun" | "dwarf" => Some(Self::StonekinDwarf),
            "ironhideorc" | "ironhideorcs" | "grimnar" | "orc" => Some(Self::IronhideOrc),
            "draken" | "dragonblooded" => Some(Self::Draken),
            "brackenfolk" | "wildkinhalflings" | "halfling" => Some(Self::Brackenfolk),
            "duskborn" | "darkelf" | "darkelves" | "vaeldusk" => Some(Self::Duskborn),
            "hellbound" | "fiendblooded" | "malakor" => Some(Self::Hellbound),
            "graveborn" | "palebloods" | "veylundying" => Some(Self::Graveborn),
            _ => None,
        }
    }
}

impl ClassId {
    /// Return all 50 `ClassId`s in canonical `CLASSES.md` order.
    pub fn all() -> Vec<ClassId> {
        ALL_CLASS_SPECS.iter().map(|c| c.id).collect()
    }

    /// Static specification for this final specialization.
    pub fn spec(self) -> &'static ClassSpec {
        ALL_CLASS_SPECS
            .iter()
            .find(|c| c.id == self)
            .expect("all 50 classes present in ALL_CLASS_SPECS")
    }

    pub fn race(self) -> Race {
        self.spec().race
    }

    pub fn name(self) -> &'static str {
        self.spec().name
    }

    pub fn uses_school(self, school: MagicSchool) -> bool {
        self.spec().magic_schools.contains(&school)
    }

    /// Parse a `ClassId` from display name, slug, or enum identifier.
    pub fn from_name(raw: &str) -> Option<Self> {
        let norm: String = raw
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        ALL_CLASS_SPECS.iter().find_map(|spec| {
            let spec_norm: String = spec
                .name
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .map(|c| c.to_ascii_lowercase())
                .collect();
            if spec_norm == norm {
                Some(spec.id)
            } else {
                None
            }
        })
    }
}

impl ClassSpec {
    pub fn uses_school(&self, school: MagicSchool) -> bool {
        self.magic_schools.contains(&school)
    }
}

/// Authoritative catalog of all 9 playable races.
pub const RACE_SPECS: [RaceSpec; TOTAL_RACES] = [
    RaceSpec {
        race: Race::Human,
        display_name: "Humans",
        lore_epithet: "Valen",
        alignment: Alignment::Good,
        racial_city: "Alderwatch",
        starting_village: "Alderwatch Crossing",
        exclusive_element: Some(MagicSchool::Fire),
        signature_magic: "Fire Elemental (Exclusive), Light, Arcane",
        class_count: 6,
        passives: [
            RacialPassive {
                name: "Valen Civic Grace",
                is_off_meta_quirk: false,
                summary: "Faster town reputation gain and accelerated Karma burn-off",
                stat_affinity: Some(StatKind::Wisdom),
            },
            RacialPassive {
                name: "Stubborn Hearthblood",
                is_off_meta_quirk: true,
                summary: "Bonus carry weight and reduced stamina drain while mining or hauling heavy loot",
                stat_affinity: Some(StatKind::Strength),
            },
        ],
    },
    RaceSpec {
        race: Race::HighElf,
        display_name: "High Elves",
        lore_epithet: "Aelari",
        alignment: Alignment::Good,
        racial_city: "Silverglade",
        starting_village: "First Spring Hamlet",
        exclusive_element: Some(MagicSchool::Water),
        signature_magic: "Water Elemental (Exclusive), Light, Astral",
        class_count: 6,
        passives: [
            RacialPassive {
                name: "Aelari Grace",
                is_off_meta_quirk: false,
                summary: "Higher forest/river speed, evasion, and casting fluidity",
                stat_affinity: Some(StatKind::Dexterity),
            },
            RacialPassive {
                name: "Hollow-Bone Recklessness",
                is_off_meta_quirk: true,
                summary: "Bonus critical strike damage when wielding heavy two-handed weapons",
                stat_affinity: Some(StatKind::Focus),
            },
        ],
    },
    RaceSpec {
        race: Race::StonekinDwarf,
        display_name: "Stonekin Dwarves",
        lore_epithet: "Khazrun",
        alignment: Alignment::Good,
        racial_city: "Deepanvil",
        starting_village: "Coppervein Hollow",
        exclusive_element: None,
        signature_magic: "Earth & Runes, Light",
        class_count: 5,
        passives: [
            RacialPassive {
                name: "Vein-Sense",
                is_off_meta_quirk: false,
                summary: "Bonus rare ore yield, faster mining speed, and stun/poison resistance",
                stat_affinity: Some(StatKind::Constitution),
            },
            RacialPassive {
                name: "Vault-Greed Instinct",
                is_off_meta_quirk: true,
                summary: "Enhanced hidden safe/trap detection and extra lockpick durability",
                stat_affinity: Some(StatKind::Dexterity),
            },
        ],
    },
    RaceSpec {
        race: Race::IronhideOrc,
        display_name: "Ironhide Orcs",
        lore_epithet: "Grimnar",
        alignment: Alignment::Neutral,
        racial_city: "Kraghold",
        starting_village: "Redtusk Outpost",
        exclusive_element: None,
        signature_magic: "Ancestral Spirit & Ash (Light & Dark Traditions)",
        class_count: 5,
        passives: [
            RacialPassive {
                name: "Blood-Fury Surge",
                is_off_meta_quirk: false,
                summary: "Rising attack power and melee haste below 40% HP plus frost resistance",
                stat_affinity: Some(StatKind::Strength),
            },
            RacialPassive {
                name: "Ancestral Whisper",
                is_off_meta_quirk: true,
                summary: "Bonus mana regeneration while stationary and WIS war-chant scaling",
                stat_affinity: Some(StatKind::Wisdom),
            },
        ],
    },
    RaceSpec {
        race: Race::Draken,
        display_name: "Dragon-Blooded",
        lore_epithet: "Draken",
        alignment: Alignment::Neutral,
        racial_city: "Wyrmcrest",
        starting_village: "Scalewatch Crag",
        exclusive_element: None,
        signature_magic: "Frost / Cryomancy, Light, Dark",
        class_count: 5,
        passives: [
            RacialPassive {
                name: "Draconic Scales",
                is_off_meta_quirk: false,
                summary: "Natural scale armor plating and broad elemental affinity",
                stat_affinity: Some(StatKind::Constitution),
            },
            RacialPassive {
                name: "Hoard-Keeper's Eye",
                is_off_meta_quirk: true,
                summary: "Improved vendor appraisal and fear resistance while carrying heavy gold",
                stat_affinity: Some(StatKind::Wisdom),
            },
        ],
    },
    RaceSpec {
        race: Race::Brackenfolk,
        display_name: "Brackenfolk",
        lore_epithet: "Wildkin Halflings",
        alignment: Alignment::Neutral,
        racial_city: "Bramblehill",
        starting_village: "Mossburrow Green",
        exclusive_element: None,
        signature_magic: "Nature / Briar & Spore, Illusion, Light, Dark",
        class_count: 5,
        passives: [
            RacialPassive {
                name: "Hearth-Shadow Nimbleness",
                is_off_meta_quirk: false,
                summary: "Tighter indoor/town stealth and higher dodge against larger foes",
                stat_affinity: Some(StatKind::Dexterity),
            },
            RacialPassive {
                name: "Little Giant's Resolve",
                is_off_meta_quirk: true,
                summary: "Bonus threat generation and knockback resistance when wielding heavy shields",
                stat_affinity: Some(StatKind::Constitution),
            },
        ],
    },
    RaceSpec {
        race: Race::Duskborn,
        display_name: "Duskborn",
        lore_epithet: "Vael'Dusk",
        alignment: Alignment::Evil,
        racial_city: "Nyxspire",
        starting_village: "Galehollow Cavern",
        exclusive_element: Some(MagicSchool::Wind),
        signature_magic: "Wind Elemental (Exclusive), Dark",
        class_count: 6,
        passives: [
            RacialPassive {
                name: "Cavern-Born Predator",
                is_off_meta_quirk: false,
                summary: "True night vision plus stronger nocturnal/indoor stealth and crit chance",
                stat_affinity: Some(StatKind::Dexterity),
            },
            RacialPassive {
                name: "Sun-Scorned Alacrity",
                is_off_meta_quirk: true,
                summary: "Triggers a sudden movement & attack speed burst when struck by Light magic",
                stat_affinity: Some(StatKind::Focus),
            },
        ],
    },
    RaceSpec {
        race: Race::Hellbound,
        display_name: "Hellbound",
        lore_epithet: "Malakor",
        alignment: Alignment::Evil,
        racial_city: "Brimstone Gate",
        starting_village: "Cinderward Camp",
        exclusive_element: None,
        signature_magic: "Soul-Hex & Abyssal Pact, Dark, Blood",
        class_count: 6,
        passives: [
            RacialPassive {
                name: "Ember-Bound Resilience",
                is_off_meta_quirk: false,
                summary: "Fire/curse resistance and life-siphon proc on critical spell hits",
                stat_affinity: Some(StatKind::Intelligence),
            },
            RacialPassive {
                name: "Forbidden Charity",
                is_off_meta_quirk: true,
                summary: "Healing allies grants bonus Focus and Critical Chance to the caster",
                stat_affinity: Some(StatKind::Focus),
            },
        ],
    },
    RaceSpec {
        race: Race::Graveborn,
        display_name: "Graveborn",
        lore_epithet: "Veyl-Undying",
        alignment: Alignment::Evil,
        racial_city: "Mournhaven",
        starting_village: "Ashfen Crypts",
        exclusive_element: None,
        signature_magic: "Death & Plague, Blood, Dark",
        class_count: 6,
        passives: [
            RacialPassive {
                name: "Undying Resilience",
                is_off_meta_quirk: false,
                summary: "Reduced bleed/fatigue, fear resistance, and innate life-drain",
                stat_affinity: Some(StatKind::Constitution),
            },
            RacialPassive {
                name: "Rotting Botanist",
                is_off_meta_quirk: true,
                summary: "Bonus harvest yield on rare alchemical herbs and nocturnal flora",
                stat_affinity: Some(StatKind::Wisdom),
            },
        ],
    },
];

/// Authoritative catalog of all 50 unique race-named final classes (`CLASSES.md`).
pub const ALL_CLASS_SPECS: [ClassSpec; TOTAL_CLASSES] = [
    // ========================================================================
    // 1. HUMANS (Valen) — 6 Classes
    // ========================================================================
    ClassSpec {
        id: ClassId::OathboundPaladin,
        slug: "oathbound_paladin",
        name: "Oathbound Paladin",
        race: Race::Human,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Tank,
        role_badge: ClassRoleBadge::Tank,
        magic_schools: &[MagicSchool::Light],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Shield bastion wielding Light Magic wards and an anti-dark aura",
        capstone_skill: "Sanctified Aegis of Alderwatch",
        party_buff: PartyBuffProfile {
            buff_name: "Vow of the Iron Bulwark",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Constitution, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::PhysicalDefensePercent, magnitude: 16.0 },
            ],
            summary: "Party CON + Physical Defense",
        },
    },
    ClassSpec {
        id: ClassId::BannerCaptain,
        slug: "banner_captain",
        name: "Banner-Captain",
        race: Race::Human,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::MartialSupport,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: true,
        playstyle_summary: "Non-tank war-standard fighter inspiring frontlines with tactical commands",
        capstone_skill: "Rallying Standard of Valenford",
        party_buff: PartyBuffProfile {
            buff_name: "Tactical War-Standard",
            stack_channel: BuffStackChannel::WarBanner,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Strength, magnitude: 12.0 },
                PartyBuffEntry { target: BuffTarget::AccuracyPercent, magnitude: 10.0 },
                PartyBuffEntry { target: BuffTarget::StaggerResistPercent, magnitude: 18.0 },
            ],
            summary: "Party STR + Accuracy & Stagger Resist",
        },
    },
    ClassSpec {
        id: ClassId::CrownMarksman,
        slug: "crown_marksman",
        name: "Crown Marksman",
        race: Race::Human,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Archer,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: true,
        is_martial_support: false,
        playstyle_summary: "Disciplined longbow ranger with siege volleys and high-ground range",
        capstone_skill: "Highspire Siege Volley",
        party_buff: PartyBuffProfile {
            buff_name: "High-Ground Sighting",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::RangeMeters, magnitude: 6.0 },
                PartyBuffEntry { target: BuffTarget::Dexterity, magnitude: 10.0 },
                PartyBuffEntry { target: BuffTarget::AccuracyPercent, magnitude: 12.0 },
            ],
            summary: "Party Range + DEX Accuracy",
        },
    },
    ClassSpec {
        id: ClassId::SolarPyromancer,
        slug: "solar_pyromancer",
        name: "Solar Pyromancer",
        race: Race::Human,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Dps,
        magic_schools: &[MagicSchool::Fire],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "High-burst exclusive Fire Elemental caster unleashing siege firestorms",
        capstone_skill: "Cinderfall Meteor Tempest",
        party_buff: PartyBuffProfile {
            buff_name: "Sunfire Consecration",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Intelligence, magnitude: 15.0 },
                PartyBuffEntry { target: BuffTarget::FireAffinityPercent, magnitude: 18.0 },
            ],
            summary: "Party INT + Fire Affinity",
        },
    },
    ClassSpec {
        id: ClassId::ArcaneConjurer,
        slug: "arcane_conjurer",
        name: "Arcane Conjurer",
        race: Race::Human,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Control,
        magic_schools: &[MagicSchool::Arcane],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Summons armored arcane constructs and battlefield force-barriers",
        capstone_skill: "Bastion of Living Aegis",
        party_buff: PartyBuffProfile {
            buff_name: "Chrono-Weave Cadence",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Focus, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::CooldownHastePercent, magnitude: 15.0 },
            ],
            summary: "Party Cooldown Haste (FOC)",
        },
    },
    ClassSpec {
        id: ClassId::SanctumBishop,
        slug: "sanctum_bishop",
        name: "Sanctum Bishop",
        race: Race::Human,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Heals,
        role_badge: ClassRoleBadge::Healer,
        magic_schools: &[MagicSchool::Healing, MagicSchool::Light],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Premier direct Light Magic healer with strong dispel cleanses",
        capstone_skill: "Benediction of the Dawn Spire",
        party_buff: PartyBuffProfile {
            buff_name: "Sanctum Vitality Blessing",
            stack_channel: BuffStackChannel::HealerBlessing,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Constitution, magnitude: 12.0 },
                PartyBuffEntry { target: BuffTarget::MaxHpPercent, magnitude: 18.0 },
                PartyBuffEntry { target: BuffTarget::Wisdom, magnitude: 10.0 },
                PartyBuffEntry { target: BuffTarget::MagicResistPercent, magnitude: 14.0 },
            ],
            summary: "Party Max HP (CON) + WIS Magic Resist",
        },
    },

    // ========================================================================
    // 2. HIGH ELVES (Aelari) — 6 Classes
    // ========================================================================
    ClassSpec {
        id: ClassId::SilverWarder,
        slug: "silver_warder",
        name: "Silver Warder",
        race: Race::HighElf,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Tank,
        role_badge: ClassRoleBadge::Tank,
        magic_schools: &[MagicSchool::Light],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Agile blade-and-buckler evasion tank channeling Light mirrors",
        capstone_skill: "Aegis of Starlit Mirrors",
        party_buff: PartyBuffProfile {
            buff_name: "Mirror-Buckler Guard",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Dexterity, magnitude: 12.0 },
                PartyBuffEntry { target: BuffTarget::EvasionPercent, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::BlockRatePercent, magnitude: 12.0 },
            ],
            summary: "Party Evasion (DEX) + Block Rate",
        },
    },
    ClassSpec {
        id: ClassId::BladeCantor,
        slug: "blade_cantor",
        name: "Blade-Cantor",
        race: Race::HighElf,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::MartialSupport,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: true,
        playstyle_summary: "Swordsinger-spirit non-tank weaving defensive/evasive Sword Hymns mid-combat",
        capstone_skill: "Tide-Hymn of Silvermere",
        party_buff: PartyBuffProfile {
            buff_name: "Hymn of Mirror-Steel",
            stack_channel: BuffStackChannel::SwordHymn,
            effects: &[
                PartyBuffEntry { target: BuffTarget::PhysicalDefensePercent, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::MagicResistPercent, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::EvasionPercent, magnitude: 12.0 },
                PartyBuffEntry { target: BuffTarget::CritRatePercent, magnitude: 8.0 },
            ],
            summary: "Party Armor, Magic Resist, Evasion & Crit Rate",
        },
    },
    ClassSpec {
        id: ClassId::StarbowSentinel,
        slug: "starbow_sentinel",
        name: "Starbow Sentinel",
        race: Race::HighElf,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Archer,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: true,
        is_martial_support: false,
        playstyle_summary: "Fastest kiting bowman in Veldris with rapid-fire volleys",
        capstone_skill: "Gale-Feather Starburst",
        party_buff: PartyBuffProfile {
            buff_name: "Silverglade Tailwind",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::MovementSpeedPercent, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::AttackSpeedPercent, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::Dexterity, magnitude: 11.0 },
            ],
            summary: "Party Movement Speed + Attack Speed (DEX)",
        },
    },
    ClassSpec {
        id: ClassId::Tideweaver,
        slug: "tideweaver",
        name: "Tideweaver",
        race: Race::HighElf,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Dps,
        magic_schools: &[MagicSchool::Water],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Fastest-casting exclusive Water Elemental mage with chilling surges",
        capstone_skill: "Maelstrom of Aerindel",
        party_buff: PartyBuffProfile {
            buff_name: "Living Aqueduct Current",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Focus, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::CastSpeedPercent, magnitude: 18.0 },
                PartyBuffEntry { target: BuffTarget::ManaFlowPercent, magnitude: 15.0 },
            ],
            summary: "Party Cast Speed (FOC) + Mana Flow",
        },
    },
    ClassSpec {
        id: ClassId::StarlightAstromancer,
        slug: "starlight_astromancer",
        name: "Starlight Astromancer",
        race: Race::HighElf,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Control,
        magic_schools: &[MagicSchool::Light, MagicSchool::Arcane],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Celestial gravity push/pull on castle walls and stealth reveal",
        capstone_skill: "Comet-Well Singularity",
        party_buff: PartyBuffProfile {
            buff_name: "Starlight True-Sight Pulse",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Wisdom, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::TrueSightReveal, magnitude: 1.0 },
            ],
            summary: "Party WIS + True-Sight Reveal Pulse",
        },
    },
    ClassSpec {
        id: ClassId::SpringKeeper,
        slug: "spring_keeper",
        name: "Spring-Keeper",
        race: Race::HighElf,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Heals,
        role_badge: ClassRoleBadge::Healer,
        magic_schools: &[MagicSchool::Healing, MagicSchool::Water, MagicSchool::Light],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Rapid-cast Water/Light HoTs, mana recharge, and quick-cleanse medic",
        capstone_skill: "First Spring Renewal",
        party_buff: PartyBuffProfile {
            buff_name: "Clarity of the First Spring",
            stack_channel: BuffStackChannel::HealerBlessing,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Wisdom, magnitude: 12.0 },
                PartyBuffEntry { target: BuffTarget::MpRegenPercent, magnitude: 22.0 },
                PartyBuffEntry { target: BuffTarget::Focus, magnitude: 10.0 },
                PartyBuffEntry { target: BuffTarget::CastSpeedPercent, magnitude: 12.0 },
            ],
            summary: "Party MP Regen (WIS) + Cast Speed (FOC)",
        },
    },

    // ========================================================================
    // 3. STONEKIN DWARVES (Khazrun) — 5 Classes
    // ========================================================================
    ClassSpec {
        id: ClassId::Ironbreaker,
        slug: "ironbreaker",
        name: "Ironbreaker",
        race: Race::StonekinDwarf,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Tank,
        role_badge: ClassRoleBadge::Tank,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Immovable heavy-plate mountain wall with seismic taunts",
        capstone_skill: "Granite Bastion of Deepanvil",
        party_buff: PartyBuffProfile {
            buff_name: "Khazrun Shield-Wall",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::PhysicalDefensePercent, magnitude: 20.0 },
                PartyBuffEntry { target: BuffTarget::StunResistPercent, magnitude: 25.0 },
                PartyBuffEntry { target: BuffTarget::Constitution, magnitude: 14.0 },
            ],
            summary: "Party Heavy Armor + Stun Resistance (CON)",
        },
    },
    ClassSpec {
        id: ClassId::SiegeBreaker,
        slug: "siege_breaker",
        name: "Siege-Breaker",
        race: Race::StonekinDwarf,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Dps,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Polearm/greathammer specialist crushing castle gates and walls",
        capstone_skill: "Shattering Anvil Strike",
        party_buff: PartyBuffProfile {
            buff_name: "Gate-Cracker's Leverage",
            stack_channel: BuffStackChannel::WarBanner,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Strength, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::SiegeStructuralPowerPercent, magnitude: 25.0 },
            ],
            summary: "Party STR + Siege Structural Power",
        },
    },
    ClassSpec {
        id: ClassId::VaultSpoiler,
        slug: "vault_spoiler",
        name: "Vault-Spoiler",
        race: Race::StonekinDwarf,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::StealthHeist,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: true,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Cunning treasure-hunter with bonus loot extraction and safe-cracking",
        capstone_skill: "Masterwork Tumbler-Break",
        party_buff: PartyBuffProfile {
            buff_name: "Pack-Mule & Precision Edge",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Strength, magnitude: 8.0 },
                PartyBuffEntry { target: BuffTarget::CarryWeightBonus, magnitude: 80.0 },
                PartyBuffEntry { target: BuffTarget::CritDamagePercent, magnitude: 16.0 },
            ],
            summary: "Party Carry Weight (STR) + Crit Multiplier",
        },
    },
    ClassSpec {
        id: ClassId::RunestoneGeomancer,
        slug: "runestone_geomancer",
        name: "Runestone Geomancer",
        race: Race::StonekinDwarf,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Control,
        magic_schools: &[MagicSchool::EarthRunes],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Raises temporary stone fissure walls across siege chokes",
        capstone_skill: "Fissure Wall of Ironhollow",
        party_buff: PartyBuffProfile {
            buff_name: "Bedrock Rune-Wards",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::PhysicalDefensePercent, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::EarthWardMitigationPercent, magnitude: 18.0 },
            ],
            summary: "Party Physical Mitigation + Earth Wards",
        },
    },
    ClassSpec {
        id: ClassId::AnvilMender,
        slug: "anvil_mender",
        name: "Anvil-Mender",
        race: Race::StonekinDwarf,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Heals,
        role_badge: ClassRoleBadge::Healer,
        magic_schools: &[MagicSchool::Healing, MagicSchool::Light, MagicSchool::EarthRunes],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Inscribes protective rune-shields absorbing damage and mending armor/HP",
        capstone_skill: "Tempering Rune of Durgan",
        party_buff: PartyBuffProfile {
            buff_name: "Runic Aegis Inscription",
            stack_channel: BuffStackChannel::HealerBlessing,
            effects: &[
                PartyBuffEntry { target: BuffTarget::ShieldAbsorptionPercent, magnitude: 20.0 },
                PartyBuffEntry { target: BuffTarget::Constitution, magnitude: 10.0 },
                PartyBuffEntry { target: BuffTarget::Wisdom, magnitude: 10.0 },
            ],
            summary: "Party Shield Absorption (CON + WIS)",
        },
    },

    // ========================================================================
    // 4. IRONHIDE ORCS (Grimnar) — 5 Classes
    // ========================================================================
    ClassSpec {
        id: ClassId::DreadTitan,
        slug: "dread_titan",
        name: "Dread-Titan",
        race: Race::IronhideOrc,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Dps,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Massive greatsword/greataxe juggernaut peaking at low HP in brawls",
        capstone_skill: "Redtusk Earthsplitter",
        party_buff: PartyBuffProfile {
            buff_name: "Titanic Blood-Roar",
            stack_channel: BuffStackChannel::WarBanner,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Strength, magnitude: 16.0 },
                PartyBuffEntry { target: BuffTarget::PhysicalAttackPercent, magnitude: 15.0 },
            ],
            summary: "Self/Party Melee Burst (STR)",
        },
    },
    ClassSpec {
        id: ClassId::WarDrummer,
        slug: "war_drummer",
        name: "War-Drummer",
        race: Race::IronhideOrc,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::MartialSupport,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: true,
        playstyle_summary: "Non-tank twin-maul/fist brawler beating relentless ancestral war-cadences",
        capstone_skill: "Thunder-Skin War-Beat",
        party_buff: PartyBuffProfile {
            buff_name: "Ancestral Drum Cadence",
            stack_channel: BuffStackChannel::WarBanner,
            effects: &[
                PartyBuffEntry { target: BuffTarget::AttackSpeedPercent, magnitude: 16.0 },
                PartyBuffEntry { target: BuffTarget::LifeSiphonPercent, magnitude: 9.0 },
            ],
            summary: "Party Attack Speed + Vampiric Melee Sustain",
        },
    },
    ClassSpec {
        id: ClassId::WarbowRavager,
        slug: "warbow_ravager",
        name: "Warbow Ravager",
        race: Race::IronhideOrc,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Archer,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: true,
        is_martial_support: false,
        playstyle_summary: "Heavy bone-and-iron Greatbow archer scaling off STR + DEX",
        capstone_skill: "Redstone Parapet Piercer",
        party_buff: PartyBuffProfile {
            buff_name: "Heavy Bodkin Impact",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::PhysicalPenetrationPercent, magnitude: 18.0 },
                PartyBuffEntry { target: BuffTarget::StaggerPowerPercent, magnitude: 20.0 },
            ],
            summary: "Party Physical Penetration + Stagger Power",
        },
    },
    ClassSpec {
        id: ClassId::AshSovereign,
        slug: "ash_sovereign",
        name: "Ash-Sovereign",
        race: Race::IronhideOrc,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::SupportDebuff,
        magic_schools: &[MagicSchool::Dark, MagicSchool::AncestralSpirit],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "L2 Overlord spirit casting guild-wide war-chants and armor-melting ash hexes",
        capstone_skill: "Grand Cinder-Chant of Kraghold",
        party_buff: PartyBuffProfile {
            buff_name: "Sovereign Guild War-Chant",
            stack_channel: BuffStackChannel::GuildWarChant,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Strength, magnitude: 11.0 },
                PartyBuffEntry { target: BuffTarget::Constitution, magnitude: 11.0 },
                PartyBuffEntry { target: BuffTarget::Intelligence, magnitude: 11.0 },
            ],
            summary: "Guild-Wide STR / CON / INT War-Chants",
        },
    },
    ClassSpec {
        id: ClassId::BloodChanter,
        slug: "blood_chanter",
        name: "Blood-Chanter",
        race: Race::IronhideOrc,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Heals,
        role_badge: ClassRoleBadge::Healer,
        magic_schools: &[
            MagicSchool::Healing,
            MagicSchool::AncestralSpirit,
            MagicSchool::Light,
            MagicSchool::Dark,
        ],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Rhythm-based HoT healer channeling fierce ancestral spirits and stamina surges",
        capstone_skill: "Chorus of the Unbroken Tusk",
        party_buff: PartyBuffProfile {
            buff_name: "Ancestral Pulse Restoration",
            stack_channel: BuffStackChannel::HealerBlessing,
            effects: &[
                PartyBuffEntry { target: BuffTarget::HpRegenPercent, magnitude: 24.0 },
                PartyBuffEntry { target: BuffTarget::Wisdom, magnitude: 11.0 },
                PartyBuffEntry { target: BuffTarget::DebuffResistPercent, magnitude: 18.0 },
            ],
            summary: "Party HP Regen + WIS Debuff Resistance",
        },
    },

    // ========================================================================
    // 5. DRAGON-BLOODED (Draken) — 5 Classes
    // ========================================================================
    ClassSpec {
        id: ClassId::ScaleTemplar,
        slug: "scale_templar",
        name: "Scale-Templar",
        race: Race::Draken,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Tank,
        role_badge: ClassRoleBadge::Tank,
        magic_schools: &[MagicSchool::Light],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Armored halberd-and-shield draconic vanguard with radiant breath taunts",
        capstone_skill: "Wyrmcrest Radiant Bulwark",
        party_buff: PartyBuffProfile {
            buff_name: "Chromatic Scale Bastion",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::AllElementalResistPercent, magnitude: 18.0 },
                PartyBuffEntry { target: BuffTarget::Wisdom, magnitude: 12.0 },
            ],
            summary: "Party All-Elemental Resistance (WIS)",
        },
    },
    ClassSpec {
        id: ClassId::TalonDuelist,
        slug: "talon_duelist",
        name: "Talon-Duelist",
        race: Race::Draken,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Dps,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Swift twin-glaive martial fighter applying bleed and armor-rend stacks",
        capstone_skill: "Twin-Glaive Rend Tempest",
        party_buff: PartyBuffProfile {
            buff_name: "Rending Talon Tempo",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Dexterity, magnitude: 11.0 },
                PartyBuffEntry { target: BuffTarget::CritRatePercent, magnitude: 10.0 },
                PartyBuffEntry { target: BuffTarget::BleedPotencyPercent, magnitude: 20.0 },
            ],
            summary: "Party DEX Crit Rate + Bleed Potency",
        },
    },
    ClassSpec {
        id: ClassId::GlacierInvoker,
        slug: "glacier_invoker",
        name: "Glacier Invoker",
        race: Race::Draken,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Dps,
        magic_schools: &[MagicSchool::Frost],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Piercing ice lances, brittle-freeze shatter combos, and frozen hazards",
        capstone_skill: "Frostspire Shatter Lance",
        party_buff: PartyBuffProfile {
            buff_name: "Cryo-Scale Resonance",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Intelligence, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::ChillSlowPotencyPercent, magnitude: 22.0 },
            ],
            summary: "Party INT + Chill/Slow Potency",
        },
    },
    ClassSpec {
        id: ClassId::ObsidianWarlock,
        slug: "obsidian_warlock",
        name: "Obsidian Warlock",
        race: Race::Draken,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Control,
        magic_schools: &[MagicSchool::Dark],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Shadow-scale sorcerer weaving fear roars and mana-draining curses",
        capstone_skill: "Abyssal Wyrm-Roar",
        party_buff: PartyBuffProfile {
            buff_name: "Obsidian Spell-Pierce",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Intelligence, magnitude: 11.0 },
                PartyBuffEntry { target: BuffTarget::Focus, magnitude: 11.0 },
                PartyBuffEntry { target: BuffTarget::SpellPenetrationPercent, magnitude: 18.0 },
            ],
            summary: "Party Spell Penetration (INT + FOC)",
        },
    },
    ClassSpec {
        id: ClassId::WyrmSpeaker,
        slug: "wyrm_speaker",
        name: "Wyrm-Speaker",
        race: Race::Draken,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Heals,
        role_badge: ClassRoleBadge::Healer,
        magic_schools: &[MagicSchool::Healing, MagicSchool::Light],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Channels ancient dragon-breath vitality and crystalline barrier heals",
        capstone_skill: "Elder Scale Rebirth",
        party_buff: PartyBuffProfile {
            buff_name: "Vitality of the Elder Clutch",
            stack_channel: BuffStackChannel::HealerBlessing,
            effects: &[
                PartyBuffEntry { target: BuffTarget::MaxHpPercent, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::MaxMpPercent, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::PhysicalDefensePercent, magnitude: 12.0 },
            ],
            summary: "Party Max HP/MP + Armor Hardening",
        },
    },

    // ========================================================================
    // 6. BRACKENFOLK (Wildkin Halflings) — 5 Classes
    // ========================================================================
    ClassSpec {
        id: ClassId::BurrowShield,
        slug: "burrow_shield",
        name: "Burrow-Shield",
        race: Race::Brackenfolk,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Tank,
        role_badge: ClassRoleBadge::Tank,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Unkillable pint-sized shield-wall leveraging dodge + knockback immunity",
        capstone_skill: "Unbudging Hillside Stand",
        party_buff: PartyBuffProfile {
            buff_name: "Rooted Burrow Brace",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::EvasionPercent, magnitude: 15.0 },
                PartyBuffEntry { target: BuffTarget::KnockbackImmunity, magnitude: 1.0 },
            ],
            summary: "Party Dodge/Evasion + Knockback Immunity",
        },
    },
    ClassSpec {
        id: ClassId::NightBurglar,
        slug: "night_burglar",
        name: "Night-Burglar",
        race: Race::Brackenfolk,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::StealthHeist,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: true,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Master open-world infiltrator, smoke bombs, pickpocket, and safe lockpicker",
        capstone_skill: "Ghost of Pippin Bramble",
        party_buff: PartyBuffProfile {
            buff_name: "Bramble-Smoke Veil",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::StealthCloakPercent, magnitude: 22.0 },
                PartyBuffEntry { target: BuffTarget::Dexterity, magnitude: 14.0 },
            ],
            summary: "Party Stealth Cloak + DEX Agility",
        },
    },
    ClassSpec {
        id: ClassId::BriarHexer,
        slug: "briar_hexer",
        name: "Briar-Hexer",
        race: Race::Brackenfolk,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Control,
        magic_schools: &[MagicSchool::Dark, MagicSchool::Nature],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Entangling thorn-fields, toxic spore clouds, and ambush root traps",
        capstone_skill: "Blackthorn Mire Snare",
        party_buff: PartyBuffProfile {
            buff_name: "Thorn-Spore Precision",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Focus, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::StatusLandRatePercent, magnitude: 20.0 },
            ],
            summary: "Party Debuff/CC Land Rate (FOC)",
        },
    },
    ClassSpec {
        id: ClassId::TricksterMesmer,
        slug: "trickster_mesmer",
        name: "Trickster Mesmer",
        race: Race::Brackenfolk,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Control,
        magic_schools: &[MagicSchool::Illusion],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Phantom decoys, spell-mimicry, and anti-caster confusion",
        capstone_skill: "Grand Stolen Arcana",
        party_buff: PartyBuffProfile {
            buff_name: "Mirage Tempo Distortion",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::CooldownHastePercent, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::AntiTargetBlurPercent, magnitude: 16.0 },
            ],
            summary: "Party Cooldown Reduction + Anti-Target Blur",
        },
    },
    ClassSpec {
        id: ClassId::HearthAlchemist,
        slug: "hearth_alchemist",
        name: "Hearth-Alchemist",
        race: Race::Brackenfolk,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Heals,
        role_badge: ClassRoleBadge::Healer,
        magic_schools: &[MagicSchool::Healing, MagicSchool::Light, MagicSchool::Nature],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Tosses healing draughts, antidote mists, and invigorating herbal tonics",
        capstone_skill: "Elixir of the Golden Hearth",
        party_buff: PartyBuffProfile {
            buff_name: "Panacea Vapor Flask",
            stack_channel: BuffStackChannel::HealerBlessing,
            effects: &[
                PartyBuffEntry { target: BuffTarget::PoisonCurseImmunity, magnitude: 1.0 },
                PartyBuffEntry { target: BuffTarget::Constitution, magnitude: 9.0 },
                PartyBuffEntry { target: BuffTarget::Wisdom, magnitude: 9.0 },
                PartyBuffEntry { target: BuffTarget::HpRegenPercent, magnitude: 16.0 },
            ],
            summary: "Party Poison/Curse Immunity + CON/WIS Regen",
        },
    },

    // ========================================================================
    // 7. DUSKBORN / DARK ELVES (Vael'Dusk) — 6 Classes
    // ========================================================================
    ClassSpec {
        id: ClassId::AbyssalKnight,
        slug: "abyssal_knight",
        name: "Abyssal Knight",
        race: Race::Duskborn,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Tank,
        role_badge: ClassRoleBadge::Tank,
        magic_schools: &[MagicSchool::Dark],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Lifedrain shield-knight summoning dark cubics that hex and weaken foes",
        capstone_skill: "Abyssal Cubic Sovereign",
        party_buff: PartyBuffProfile {
            buff_name: "Shadow-Cubic Leech Ward",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::LifeSiphonPercent, magnitude: 8.0 },
                PartyBuffEntry { target: BuffTarget::DarkResistPercent, magnitude: 20.0 },
            ],
            summary: "Party Life-Siphon + Dark Resistance",
        },
    },
    ClassSpec {
        id: ClassId::ShadowDancer,
        slug: "shadow_dancer",
        name: "Shadow-Dancer",
        race: Race::Duskborn,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::MartialSupport,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: true,
        playstyle_summary: "Bladedancer-spirit dual-blade fighter weaving aggressive War-Dances mid-combat",
        capstone_skill: "Tempest War-Dance of Nyxspire",
        party_buff: PartyBuffProfile {
            buff_name: "War-Dance of the Abyss",
            stack_channel: BuffStackChannel::WarDance,
            effects: &[
                PartyBuffEntry { target: BuffTarget::PhysicalAttackPercent, magnitude: 16.0 },
                PartyBuffEntry { target: BuffTarget::CritDamagePercent, magnitude: 22.0 },
                PartyBuffEntry { target: BuffTarget::AttackSpeedPercent, magnitude: 15.0 },
                PartyBuffEntry { target: BuffTarget::Focus, magnitude: 12.0 },
            ],
            summary: "Party Physical Attack, Crit Damage, Attack Speed & FOC",
        },
    },
    ClassSpec {
        id: ClassId::DuskSniper,
        slug: "dusk_sniper",
        name: "Dusk-Sniper",
        race: Race::Duskborn,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Archer,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: false,
        is_racial_archer: true,
        is_martial_support: false,
        playstyle_summary: "High-crit venom/shadow archer built for devastating single-shot ambushes",
        capstone_skill: "Heartseeker Venom Bolt",
        party_buff: PartyBuffProfile {
            buff_name: "Gloom-Sight Ambush Mark",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::CritDamagePercent, magnitude: 24.0 },
                PartyBuffEntry { target: BuffTarget::Dexterity, magnitude: 10.0 },
                PartyBuffEntry { target: BuffTarget::Focus, magnitude: 10.0 },
            ],
            summary: "Party Critical Damage Multiplier (DEX/FOC)",
        },
    },
    ClassSpec {
        id: ClassId::NightBlade,
        slug: "night_blade",
        name: "Night-Blade",
        race: Race::Duskborn,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::StealthHeist,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: true,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Lethal dagger assassin with Break (disables racial passives) and heist stealth",
        capstone_skill: "Passive-Severing Backstab",
        party_buff: PartyBuffProfile {
            buff_name: "Backstab Execution Aura",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::CritRatePercent, magnitude: 15.0 },
                PartyBuffEntry { target: BuffTarget::AmbushSpeedPercent, magnitude: 14.0 },
            ],
            summary: "Party Backstab/Flank Crit Chance",
        },
    },
    ClassSpec {
        id: ClassId::TempestHowler,
        slug: "tempest_howler",
        name: "Tempest Howler",
        race: Race::Duskborn,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Dps,
        magic_schools: &[MagicSchool::Wind, MagicSchool::Dark],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Highest raw spell-burst exclusive Wind & Lightning mage; silences & storm-crits",
        capstone_skill: "Vortex of Malveth Unbound",
        party_buff: PartyBuffProfile {
            buff_name: "Gale-Tempest Empower",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::SpellPowerPercent, magnitude: 18.0 },
                PartyBuffEntry { target: BuffTarget::Intelligence, magnitude: 14.0 },
                PartyBuffEntry { target: BuffTarget::WindHastePercent, magnitude: 16.0 },
            ],
            summary: "Party Raw Spell Power (INT) + Wind Haste",
        },
    },
    ClassSpec {
        id: ClassId::ShroudOracle,
        slug: "shroud_oracle",
        name: "Shroud Oracle",
        race: Race::Duskborn,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Heals,
        role_badge: ClassRoleBadge::Healer,
        magic_schools: &[MagicSchool::Healing, MagicSchool::Dark],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Dark battle-healer empowering allies with vampiric leech and clutch heals",
        capstone_skill: "Vael'Dusk Bloodtide Mend",
        party_buff: PartyBuffProfile {
            buff_name: "Vampiric Shroud Empower",
            stack_channel: BuffStackChannel::HealerBlessing,
            effects: &[
                PartyBuffEntry { target: BuffTarget::LifeSiphonPercent, magnitude: 12.0 },
                PartyBuffEntry { target: BuffTarget::Intelligence, magnitude: 10.0 },
                PartyBuffEntry { target: BuffTarget::Focus, magnitude: 10.0 },
            ],
            summary: "Party Vampiric Rage + INT/FOC Empower",
        },
    },

    // ========================================================================
    // 8. HELLBOUND / FIEND-BLOODED (Malakor) — 6 Classes
    // ========================================================================
    ClassSpec {
        id: ClassId::HellReaver,
        slug: "hell_reaver",
        name: "Hell-Reaver",
        race: Race::Hellbound,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Dps,
        magic_schools: &[MagicSchool::Dark, MagicSchool::BloodSoul],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Cursed greatsword/polearm bruiser igniting armor with abyssal brands",
        capstone_skill: "Abyssal Brand Cleaver",
        party_buff: PartyBuffProfile {
            buff_name: "Brimstone Armor-Rend",
            stack_channel: BuffStackChannel::WarBanner,
            effects: &[
                PartyBuffEntry { target: BuffTarget::ArmorShredPercent, magnitude: 18.0 },
                PartyBuffEntry { target: BuffTarget::Strength, magnitude: 14.0 },
            ],
            summary: "Party Armor-Shred + STR Fury",
        },
    },
    ClassSpec {
        id: ClassId::AshInfiltrator,
        slug: "ash_infiltrator",
        name: "Ash-Infiltrator",
        race: Race::Hellbound,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::StealthHeist,
        magic_schools: &[MagicSchool::Dark],
        is_stealth_heist: true,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Shadow-stepping dagger & smoke-hex specialist built for estate raids",
        capstone_skill: "Cinder-Step Vault Breach",
        party_buff: PartyBuffProfile {
            buff_name: "Ash-Veil Ambush",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::AmbushSpeedPercent, magnitude: 18.0 },
                PartyBuffEntry { target: BuffTarget::FireCurseWardPercent, magnitude: 18.0 },
            ],
            summary: "Party Ambush Speed + Fire/Curse Ward",
        },
    },
    ClassSpec {
        id: ClassId::BrimstoneWarlock,
        slug: "brimstone_warlock",
        name: "Brimstone Warlock",
        race: Race::Hellbound,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Dps,
        magic_schools: &[MagicSchool::Dark, MagicSchool::BloodSoul],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Stacking soul-burn DoTs, fear hexes, and brutal mana-drain pressure",
        capstone_skill: "Soul-Scorch Judgment",
        party_buff: PartyBuffProfile {
            buff_name: "Cinder-Hex Resonance",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::DotPotencyPercent, magnitude: 22.0 },
                PartyBuffEntry { target: BuffTarget::Focus, magnitude: 12.0 },
                PartyBuffEntry { target: BuffTarget::StatusLandRatePercent, magnitude: 18.0 },
            ],
            summary: "Party DoT Potency + FOC Status Land Rate",
        },
    },
    ClassSpec {
        id: ClassId::FiendBinder,
        slug: "fiend_binder",
        name: "Fiend-Binder",
        race: Race::Hellbound,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Summoner,
        magic_schools: &[MagicSchool::Dark, MagicSchool::BloodSoul],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Binds armored abyssal servitors transferring damage between master and fiend",
        capstone_skill: "Dread Pact of Malakor",
        party_buff: PartyBuffProfile {
            buff_name: "Abyssal Servitor Conduit",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::SummonPowerPercent, magnitude: 25.0 },
                PartyBuffEntry { target: BuffTarget::PhysicalAttackPercent, magnitude: 10.0 },
                PartyBuffEntry { target: BuffTarget::SpellPowerPercent, magnitude: 10.0 },
            ],
            summary: "Party Summon Power + Physical/Magic Hybrid Buff",
        },
    },
    ClassSpec {
        id: ClassId::HexInquisitor,
        slug: "hex_inquisitor",
        name: "Hex-Inquisitor",
        race: Race::Hellbound,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Control,
        magic_schools: &[MagicSchool::Dark],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Anti-mage silence chains, Break anti-passive hexes, and spell-reflect wards",
        capstone_skill: "Null-Seal of Brimstone Gate",
        party_buff: PartyBuffProfile {
            buff_name: "Hex-Reflective Mantle",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::SpellReflectPercent, magnitude: 16.0 },
                PartyBuffEntry { target: BuffTarget::Wisdom, magnitude: 14.0 },
            ],
            summary: "Party Spell-Reflect Ward + WIS Disruption",
        },
    },
    ClassSpec {
        id: ClassId::PactMender,
        slug: "pact_mender",
        name: "Pact-Mender",
        race: Race::Hellbound,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Heals,
        role_badge: ClassRoleBadge::Healer,
        magic_schools: &[MagicSchool::Healing, MagicSchool::Dark, MagicSchool::BloodSoul],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Channels soul-pacts to surge ally health while triggering Forbidden Charity crits",
        capstone_skill: "Charity of the Cinder Pact",
        party_buff: PartyBuffProfile {
            buff_name: "Forbidden Charity Pact",
            stack_channel: BuffStackChannel::HealerBlessing,
            effects: &[
                PartyBuffEntry { target: BuffTarget::CritRatePercent, magnitude: 12.0 },
                PartyBuffEntry { target: BuffTarget::Focus, magnitude: 12.0 },
                PartyBuffEntry { target: BuffTarget::CastSpeedPercent, magnitude: 14.0 },
            ],
            summary: "Party Critical Chance + FOC Cast Haste",
        },
    },

    // ========================================================================
    // 9. GRAVEBORN / PALEBLOODS (Veyl-Undying) — 6 Classes
    // ========================================================================
    ClassSpec {
        id: ClassId::BarrowLord,
        slug: "barrow_lord",
        name: "Barrow-Lord",
        race: Race::Graveborn,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Tank,
        role_badge: ClassRoleBadge::Tank,
        magic_schools: &[MagicSchool::Dark, MagicSchool::DeathPlague],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Dread-plate ringwraith-style juggernaut projecting terror and chill auras",
        capstone_skill: "Sunken Throne Dread-Aegis",
        party_buff: PartyBuffProfile {
            buff_name: "Barrow-King's Unyielding Dread",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::FearImmunity, magnitude: 1.0 },
                PartyBuffEntry { target: BuffTarget::Constitution, magnitude: 15.0 },
            ],
            summary: "Party Fear Immunity + CON Unyielding Ward",
        },
    },
    ClassSpec {
        id: ClassId::BarrowHunter,
        slug: "barrow_hunter",
        name: "Barrow-Hunter",
        race: Race::Graveborn,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Archer,
        magic_schools: &[MagicSchool::Martial, MagicSchool::Dark],
        is_stealth_heist: false,
        is_racial_archer: true,
        is_martial_support: false,
        playstyle_summary: "5th racial archer firing chilling, cursed, life-siphoning bone arrows",
        capstone_skill: "Marrow-Frost Execution Volley",
        party_buff: PartyBuffProfile {
            buff_name: "Cursed Quiver Siphon",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::LifeSiphonPercent, magnitude: 11.0 },
            ],
            summary: "Party Life-Steal on Ranged/Melee Hits",
        },
    },
    ClassSpec {
        id: ClassId::CrimsonStalker,
        slug: "crimson_stalker",
        name: "Crimson Stalker",
        race: Race::Graveborn,
        base_archetype: BaseArchetype::Fighter,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::StealthHeist,
        magic_schools: &[MagicSchool::Martial],
        is_stealth_heist: true,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Mist-form vampiric assassin slipping through night shadows and estates",
        capstone_skill: "Crimson Mist Ambush",
        party_buff: PartyBuffProfile {
            buff_name: "Paleblood Nocturne",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::NighttimeStealthAndVision, magnitude: 22.0 },
                PartyBuffEntry { target: BuffTarget::BleedPotencyPercent, magnitude: 18.0 },
                PartyBuffEntry { target: BuffTarget::CritRatePercent, magnitude: 9.0 },
            ],
            summary: "Party Nighttime Vision/Stealth + Bleed Crit",
        },
    },
    ClassSpec {
        id: ClassId::NecroSovereign,
        slug: "necro_sovereign",
        name: "Necro-Sovereign",
        race: Race::Graveborn,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Dps,
        magic_schools: &[MagicSchool::Dark, MagicSchool::DeathPlague],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Bone spears, corpse detonation, and raised skeletal thralls",
        capstone_skill: "Legion of King Veyl",
        party_buff: PartyBuffProfile {
            buff_name: "Ossuary Necro-Dominion",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::Intelligence, magnitude: 15.0 },
                PartyBuffEntry { target: BuffTarget::SpellPowerPercent, magnitude: 15.0 },
                PartyBuffEntry { target: BuffTarget::CorpseDrainPercent, magnitude: 20.0 },
            ],
            summary: "Party Dark Magic Power (INT) + Corpse Drain",
        },
    },
    ClassSpec {
        id: ClassId::PlagueReaper,
        slug: "plague_reaper",
        name: "Plague-Reaper",
        race: Race::Graveborn,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Dps,
        role_badge: ClassRoleBadge::Control,
        magic_schools: &[MagicSchool::Dark, MagicSchool::DeathPlague],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Creeping blight clouds reducing enemy healing during Castle Sieges",
        capstone_skill: "Mournhaven Blight Cloud",
        party_buff: PartyBuffProfile {
            buff_name: "Blight-Shroud Contagion",
            stack_channel: BuffStackChannel::MysticAura,
            effects: &[
                PartyBuffEntry { target: BuffTarget::DiseasePoisonResistPercent, magnitude: 25.0 },
                PartyBuffEntry { target: BuffTarget::AntiHealAuraPercent, magnitude: 30.0 },
            ],
            summary: "Party Disease/Poison Resist + Anti-Heal Aura",
        },
    },
    ClassSpec {
        id: ClassId::BoneCantor,
        slug: "bone_cantor",
        name: "Bone-Cantor",
        race: Race::Graveborn,
        base_archetype: BaseArchetype::Mage,
        narrowed_role: RoleNarrowing::Heals,
        role_badge: ClassRoleBadge::Healer,
        magic_schools: &[
            MagicSchool::Healing,
            MagicSchool::Dark,
            MagicSchool::DeathPlague,
            MagicSchool::BloodSoul,
        ],
        is_stealth_heist: false,
        is_racial_archer: false,
        is_martial_support: false,
        playstyle_summary: "Knits flesh and bone with grim vitality transfers and death-defiance wards",
        capstone_skill: "Marrow-Liturgy of Death-Defiance",
        party_buff: PartyBuffProfile {
            buff_name: "Grim Death-Ward Liturgy",
            stack_channel: BuffStackChannel::HealerBlessing,
            effects: &[
                PartyBuffEntry { target: BuffTarget::DeathWardSurvival, magnitude: 1.0 },
                PartyBuffEntry { target: BuffTarget::Constitution, magnitude: 10.0 },
                PartyBuffEntry { target: BuffTarget::Wisdom, magnitude: 10.0 },
                PartyBuffEntry { target: BuffTarget::LifeSiphonPercent, magnitude: 8.0 },
            ],
            summary: "Party Death-Ward Survival + CON/WIS Drain",
        },
    },
];

/// Validate every exclusivity, archer, healer, stealth, and uniqueness rule in `CLASSES.md`.
pub fn validate_class_catalog() -> Result<(), ClassError> {
    if ALL_CLASS_SPECS.len() != TOTAL_CLASSES {
        return Err(ClassError::ExclusivityViolation {
            class_id: ALL_CLASS_SPECS[0].id,
            reason: format!("expected {TOTAL_CLASSES} classes, found {}", ALL_CLASS_SPECS.len()),
        });
    }

    let mut seen_ids = BTreeSet::new();
    let mut seen_names = BTreeSet::new();
    let mut seen_slugs = BTreeSet::new();
    let mut healer_races = BTreeSet::new();
    let mut archer_races = BTreeSet::new();
    let mut stealth_count = 0usize;

    for spec in &ALL_CLASS_SPECS {
        if !seen_ids.insert(spec.id) {
            return Err(ClassError::ExclusivityViolation {
                class_id: spec.id,
                reason: "duplicate ClassId".into(),
            });
        }
        if !seen_names.insert(spec.name) {
            return Err(ClassError::ExclusivityViolation {
                class_id: spec.id,
                reason: format!("duplicate class name '{}'", spec.name),
            });
        }
        if !seen_slugs.insert(spec.slug) {
            return Err(ClassError::ExclusivityViolation {
                class_id: spec.id,
                reason: format!("duplicate class slug '{}'", spec.slug),
            });
        }

        let alignment = spec.race.alignment();
        if spec.uses_school(MagicSchool::Water) && spec.race != Race::HighElf {
            return Err(ClassError::ExclusivityViolation {
                class_id: spec.id,
                reason: "Water Elemental Magic is exclusive to HighElf".into(),
            });
        }
        if spec.uses_school(MagicSchool::Wind) && spec.race != Race::Duskborn {
            return Err(ClassError::ExclusivityViolation {
                class_id: spec.id,
                reason: "Wind Elemental Magic is exclusive to Duskborn".into(),
            });
        }
        if spec.uses_school(MagicSchool::Fire) && spec.race != Race::Human {
            return Err(ClassError::ExclusivityViolation {
                class_id: spec.id,
                reason: "Fire Elemental Magic is exclusive to Human".into(),
            });
        }
        if spec.uses_school(MagicSchool::Light) && !alignment.can_use_light_magic() {
            return Err(ClassError::ExclusivityViolation {
                class_id: spec.id,
                reason: format!("Light Magic forbidden for {:?} race {:?}", alignment, spec.race),
            });
        }
        if spec.uses_school(MagicSchool::Dark) && !alignment.can_use_dark_magic() {
            return Err(ClassError::ExclusivityViolation {
                class_id: spec.id,
                reason: format!("Dark Magic forbidden for {:?} race {:?}", alignment, spec.race),
            });
        }

        if spec.uses_school(MagicSchool::Healing) {
            healer_races.insert(spec.race);
        }
        if spec.is_racial_archer {
            archer_races.insert(spec.race);
        }
        if spec.is_stealth_heist {
            stealth_count += 1;
        }
        if spec.is_martial_support && spec.narrowed_role == RoleNarrowing::Tank {
            return Err(ClassError::ExclusivityViolation {
                class_id: spec.id,
                reason: "Martial-Support Fighter buffers must not be Tanks".into(),
            });
        }
    }

    if healer_races.len() != TOTAL_RACES {
        return Err(ClassError::ExclusivityViolation {
            class_id: ALL_CLASS_SPECS[0].id,
            reason: format!(
                "expected all {TOTAL_RACES} races to have a Healer, found {}",
                healer_races.len()
            ),
        });
    }
    if archer_races.len() != TOTAL_RACIAL_ARCHERS {
        return Err(ClassError::ExclusivityViolation {
            class_id: ALL_CLASS_SPECS[0].id,
            reason: format!(
                "expected {TOTAL_RACIAL_ARCHERS} racial archers, found {}",
                archer_races.len()
            ),
        });
    }
    if stealth_count != TOTAL_STEALTH_HEIST_CLASSES {
        return Err(ClassError::ExclusivityViolation {
            class_id: ALL_CLASS_SPECS[0].id,
            reason: format!(
                "expected {TOTAL_STEALTH_HEIST_CLASSES} stealth heist classes, found {stealth_count}"
            ),
        });
    }

    Ok(())
}
