//! Universal *Last Kingdom* × *World of Warcraft* Gathering & Crafting Professions.
//!
//! Core Veldris rules enforced by this module:
//! - **Universal & Race-Agnostic:** Every one of the 9 playable races may learn, practice,
//!   and master all professions simultaneously with zero slot caps.
//! - **Uniform + Tool Gate:** Gathering and crafting require equipping the matching civilian
//!   uniform and tool (`MinersOutfit` + `Pickaxe`, `LumberjackGear` + `FellingAxe`, etc.).
//! - **Open-World PvP Risk:** Wearing civilian profession uniforms applies a PvP defense
//!   penalty multiplier (< 1.0), leaving wilderness gatherers vulnerable to PvP raiders
//!   compared to `CombatArmor` (1.0).
//! - **Living Forests (`TimberNode`):** Conifer and oak trees track health, fall when chopped
//!   (`felled_at_sec`), and deterministically regrow after `regrow_duration_sec`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;
use world_schema::ProfessionUniform;

/// Minimum skill level for every profession.
pub const MIN_PROFESSION_LEVEL: u32 = 1;
/// Maximum mastery skill level for every profession.
pub const MAX_PROFESSION_LEVEL: u32 = 100;
/// Default duration (in seconds) that a felled tree spends falling before becoming a stump.
pub const DEFAULT_TREE_FALL_DURATION_SEC: f64 = 3.5;

/// All 9 playable races of Veldris — every race has unrestricted access to all professions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PlayableRace {
    /// Humans (Valen) — Alderwatch.
    Human,
    /// High Elves (Aelari) — Silverglade.
    HighElf,
    /// Stonekin Dwarves (Khazrun) — Deepanvil.
    StonekinDwarf,
    /// Ironhide Orcs (Grimnar) — Kraghold.
    IronhideOrc,
    /// Dragon-Blooded (Draken) — Wyrmcrest.
    Draken,
    /// Brackenfolk (Wildkin Halflings) — Bramblehill.
    Brackenfolk,
    /// Duskborn / Dark Elves (Vael'Dusk) — Nyxspire.
    Duskborn,
    /// Hellbound / Fiend-Blooded (Malakor) — Brimstone Gate.
    Hellbound,
    /// Graveborn / Palebloods (Veyl-Undying) — Mournhaven.
    Graveborn,
}

/// Canonical list of all 9 playable races in Veldris.
pub const ALL_PLAYABLE_RACES: [PlayableRace; 9] = [
    PlayableRace::Human,
    PlayableRace::HighElf,
    PlayableRace::StonekinDwarf,
    PlayableRace::IronhideOrc,
    PlayableRace::Draken,
    PlayableRace::Brackenfolk,
    PlayableRace::Duskborn,
    PlayableRace::Hellbound,
    PlayableRace::Graveborn,
];

impl PlayableRace {
    /// Every race in Veldris can learn and master every profession with zero racial locks.
    pub fn can_learn_profession(self, _profession: ProfessionKind) -> bool {
        true
    }

    /// Unlimited jobs per character (`None` indicates no cap).
    pub fn max_professions(self) -> Option<usize> {
        None
    }
}

/// Universal gathering & crafting professions in Veldris (all 13 race-agnostic unlimited jobs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ProfessionKind {
    Mining,
    Lumberjack,
    Blacksmithing,
    Skinning,
    Leatherworking,
    Weaving,
    /// Universal Chronicles of Veldris card-inscribing profession (`CardsmithApron` + `InscribingQuill`).
    Cardsmith,
    /// Wilderness game hunting yielding meats for Cooking (`HunterLeathers` + `HuntingKnife`).
    Hunting,
    /// River, lake, and coastal fishing yielding fish meats & rare oils (`AnglerVest` + `FishingRod`).
    Fishing,
    /// Wild foraging & plantable House/Guild Hall garden plots (`GardenerTunics` + `PruningTrowel`).
    Gardening,
    /// Bows, crossbows, 1H/2H staves, and House/Castle/Guild Hall furniture (`WoodworkerApron` + `WoodworkingChisel`).
    Woodworking,
    /// Meals and high-tier Guild Banquets granting Meal Buffs (`ChefCoat` + `CookingSkillet`).
    Cooking,
    /// Potions, elixirs, antidotes, and salves granting Elixir Buffs (`ApothecaryRobes` + `MortarPestle`).
    Apothecary,
}

/// Canonical list of the 6 core world-schema-backed gathering & crafting professions.
pub const ALL_PROFESSIONS: [ProfessionKind; 6] = [
    ProfessionKind::Mining,
    ProfessionKind::Lumberjack,
    ProfessionKind::Blacksmithing,
    ProfessionKind::Skinning,
    ProfessionKind::Leatherworking,
    ProfessionKind::Weaving,
];

/// Complete list of all 13 universal Veldris professions (zero racial locks, zero slot caps).
pub const ALL_UNIVERSAL_PROFESSIONS: [ProfessionKind; 13] = [
    ProfessionKind::Mining,
    ProfessionKind::Lumberjack,
    ProfessionKind::Blacksmithing,
    ProfessionKind::Skinning,
    ProfessionKind::Leatherworking,
    ProfessionKind::Weaving,
    ProfessionKind::Cardsmith,
    ProfessionKind::Hunting,
    ProfessionKind::Fishing,
    ProfessionKind::Gardening,
    ProfessionKind::Woodworking,
    ProfessionKind::Cooking,
    ProfessionKind::Apothecary,
];

impl ProfessionKind {
    /// Returns the required uniform, tool, and PvP defense penalty multiplier for this profession.
    pub fn uniform_requirement(self) -> UniformRequirement {
        UniformRequirement::for_profession(self)
    }

    /// All professions are universally open to all 9 races.
    pub fn is_open_to_race(self, race: PlayableRace) -> bool {
        race.can_learn_profession(self)
    }

    /// Human-readable display label.
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Mining => "Mining",
            Self::Lumberjack => "Lumberjack",
            Self::Blacksmithing => "Blacksmithing",
            Self::Skinning => "Skinning",
            Self::Leatherworking => "Leatherworking",
            Self::Weaving => "Weaving",
            Self::Cardsmith => "Cardsmith",
            Self::Hunting => "Hunting",
            Self::Fishing => "Fishing",
            Self::Gardening => "Gardening",
            Self::Woodworking => "Woodworking",
            Self::Cooking => "Cooking",
            Self::Apothecary => "Apothecary",
        }
    }
}

/// Equipped outfit slot: full combat armor or a civilian *Last Kingdom*-style job uniform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UniformKind {
    /// Standard battlefield armor — full PvP defense (multiplier `1.0`), cannot gather/craft.
    #[default]
    CombatArmor,
    /// Required for Mining.
    MinersOutfit,
    /// Required for Lumberjack timber harvesting and heavy structural milling.
    LumberjackGear,
    /// Required for Blacksmithing at forge & anvil.
    BlacksmithApron,
    /// Required for Skinning carcasses and Leatherworking hides.
    SkinnerCoat,
    /// Required for Cloth/Fiber harvesting and Weaving at the loom.
    WeaverSmock,
    /// Required for inscribing Chronicles of Veldris cards as a Cardsmith.
    CardsmithApron,
    /// Required for Hunting wilderness game.
    HunterLeathers,
    /// Required for Fishing Veldris rivers, lakes, and coasts.
    AnglerVest,
    /// Required for Wild Gardening foraging and tending Estate Garden Plots.
    GardenerTunics,
    /// Required for Woodworking bows, crossbows, staves, and castle/hall furniture.
    WoodworkerApron,
    /// Required for Cooking meals and Guild Banquets.
    ChefCoat,
    /// Required for brewing Apothecary potions, elixirs, antidotes, and salves.
    ApothecaryRobes,
}

impl UniformKind {
    /// PvP defense multiplier applied while wearing this outfit (`1.0` = full defense).
    ///
    /// Civilian gathering/crafting uniforms sacrifice armor plating, leaving wilderness
    /// gatherers meaningfully vulnerable to PvP raiders.
    pub fn pvp_defense_multiplier(self) -> f32 {
        match self {
            Self::CombatArmor => 1.00,
            Self::BlacksmithApron => 0.62,
            Self::SkinnerCoat => 0.58,
            Self::HunterLeathers => 0.57,
            Self::LumberjackGear => 0.55,
            Self::WoodworkerApron => 0.54,
            Self::AnglerVest => 0.50,
            Self::MinersOutfit => 0.48,
            Self::GardenerTunics => 0.47,
            Self::ChefCoat => 0.46,
            Self::CardsmithApron => 0.45,
            Self::ApothecaryRobes => 0.43,
            Self::WeaverSmock => 0.42,
        }
    }

    /// Percentage of base PvP defense lost by wearing this uniform (`0.0` for `CombatArmor`).
    pub fn pvp_defense_penalty_percent(self) -> f32 {
        (1.0 - self.pvp_defense_multiplier()) * 100.0
    }

    /// Computes effective PvP defense given a character's base defense value.
    pub fn effective_pvp_defense(self, base_defense: f32) -> f32 {
        base_defense.max(0.0) * self.pvp_defense_multiplier()
    }

    /// Returns `true` if wearing this uniform exposes the player to a PvP defense penalty.
    pub fn is_vulnerable_in_pvp(self) -> bool {
        self.pvp_defense_multiplier() < 1.0
    }
}

impl From<UniformKind> for ProfessionUniform {
    fn from(value: UniformKind) -> Self {
        match value {
            UniformKind::CombatArmor => Self::CombatArmor,
            UniformKind::MinersOutfit => Self::MinersOutfit,
            UniformKind::LumberjackGear | UniformKind::WoodworkerApron => Self::LumberjackGear,
            UniformKind::BlacksmithApron => Self::BlacksmithApron,
            UniformKind::SkinnerCoat | UniformKind::HunterLeathers | UniformKind::AnglerVest => {
                Self::SkinnersGear
            }
            UniformKind::WeaverSmock
            | UniformKind::CardsmithApron
            | UniformKind::GardenerTunics
            | UniformKind::ChefCoat
            | UniformKind::ApothecaryRobes => Self::WeaversRobes,
        }
    }
}

impl From<ProfessionUniform> for UniformKind {
    fn from(value: ProfessionUniform) -> Self {
        match value {
            ProfessionUniform::CombatArmor => Self::CombatArmor,
            ProfessionUniform::MinersOutfit => Self::MinersOutfit,
            ProfessionUniform::LumberjackGear => Self::LumberjackGear,
            ProfessionUniform::BlacksmithApron => Self::BlacksmithApron,
            ProfessionUniform::SkinnersGear => Self::SkinnerCoat,
            ProfessionUniform::WeaversRobes => Self::WeaverSmock,
        }
    }
}

/// Handheld profession tool required alongside the matching uniform.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolKind {
    Pickaxe,
    FellingAxe,
    SmithingHammer,
    SkinningKnife,
    WeavingShuttle,
    InscribingQuill,
    HuntingKnife,
    FishingRod,
    PruningTrowel,
    WoodworkingChisel,
    CookingSkillet,
    MortarPestle,
}

/// Currently equipped uniform and tool on a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EquippedLoadout {
    pub uniform: UniformKind,
    pub tool: Option<ToolKind>,
}

impl EquippedLoadout {
    /// Creates an arbitrary uniform + optional tool loadout.
    pub fn new(uniform: UniformKind, tool: Option<ToolKind>) -> Self {
        Self { uniform, tool }
    }

    /// Standard PvP/PvE combat loadout with full defense and no gathering tool equipped.
    pub fn combat_ready() -> Self {
        Self {
            uniform: UniformKind::CombatArmor,
            tool: None,
        }
    }

    /// Convenience constructor that equips the exact uniform and tool needed for `profession`.
    pub fn for_profession(profession: ProfessionKind) -> Self {
        let req = UniformRequirement::for_profession(profession);
        Self {
            uniform: req.uniform,
            tool: Some(req.tool),
        }
    }

    /// PvP defense multiplier for the currently worn uniform.
    pub fn pvp_defense_multiplier(&self) -> f32 {
        self.uniform.pvp_defense_multiplier()
    }

    /// Effective PvP defense after applying the uniform's vulnerability penalty.
    pub fn effective_pvp_defense(&self, base_defense: f32) -> f32 {
        self.uniform.effective_pvp_defense(base_defense)
    }

    /// Validates that both uniform and tool satisfy `profession`'s requirements.
    pub fn validate_for(&self, profession: ProfessionKind) -> Result<(), ProfessionError> {
        UniformRequirement::for_profession(profession).validate_loadout(self)
    }
}

/// Maps a profession to its required uniform, tool, and PvP defense penalty multiplier.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UniformRequirement {
    pub profession: ProfessionKind,
    pub uniform: UniformKind,
    pub tool: ToolKind,
    /// Defense multiplier applied in PvP while wearing `uniform` (strictly `< 1.0`).
    pub pvp_defense_penalty_multiplier: f32,
}

impl UniformRequirement {
    /// Canonical uniform + tool + PvP penalty mapping for each profession.
    pub fn for_profession(profession: ProfessionKind) -> Self {
        let (uniform, tool) = match profession {
            ProfessionKind::Mining => (UniformKind::MinersOutfit, ToolKind::Pickaxe),
            ProfessionKind::Lumberjack => (UniformKind::LumberjackGear, ToolKind::FellingAxe),
            ProfessionKind::Blacksmithing => (UniformKind::BlacksmithApron, ToolKind::SmithingHammer),
            ProfessionKind::Skinning => (UniformKind::SkinnerCoat, ToolKind::SkinningKnife),
            ProfessionKind::Leatherworking => (UniformKind::SkinnerCoat, ToolKind::SkinningKnife),
            ProfessionKind::Weaving => (UniformKind::WeaverSmock, ToolKind::WeavingShuttle),
            ProfessionKind::Cardsmith => (UniformKind::CardsmithApron, ToolKind::InscribingQuill),
            ProfessionKind::Hunting => (UniformKind::HunterLeathers, ToolKind::HuntingKnife),
            ProfessionKind::Fishing => (UniformKind::AnglerVest, ToolKind::FishingRod),
            ProfessionKind::Gardening => (UniformKind::GardenerTunics, ToolKind::PruningTrowel),
            ProfessionKind::Woodworking => (UniformKind::WoodworkerApron, ToolKind::WoodworkingChisel),
            ProfessionKind::Cooking => (UniformKind::ChefCoat, ToolKind::CookingSkillet),
            ProfessionKind::Apothecary => (UniformKind::ApothecaryRobes, ToolKind::MortarPestle),
        };
        Self {
            profession,
            uniform,
            tool,
            pvp_defense_penalty_multiplier: uniform.pvp_defense_multiplier(),
        }
    }

    /// Returns the PvP defense multiplier (e.g., `0.48` means 52% PvP defense reduction).
    pub fn pvp_defense_multiplier(&self) -> f32 {
        self.pvp_defense_penalty_multiplier
    }

    /// Returns effective PvP defense when wearing this profession's required uniform.
    pub fn effective_pvp_defense(&self, base_defense: f32) -> f32 {
        self.uniform.effective_pvp_defense(base_defense)
    }

    /// Ensures the player has equipped BOTH the required uniform AND the required tool.
    pub fn validate_loadout(&self, loadout: &EquippedLoadout) -> Result<(), ProfessionError> {
        if loadout.uniform != self.uniform {
            return Err(ProfessionError::WrongUniform {
                profession: self.profession,
                required: self.uniform,
                equipped: loadout.uniform,
            });
        }
        if loadout.tool != Some(self.tool) {
            return Err(ProfessionError::MissingOrWrongTool {
                profession: self.profession,
                required: self.tool,
                equipped: loadout.tool,
            });
        }
        Ok(())
    }
}

/// Errors produced by profession uniform/tool checks and world resource harvesting.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum ProfessionError {
    #[error("{profession:?} requires wearing {required:?}, but {equipped:?} is equipped")]
    WrongUniform {
        profession: ProfessionKind,
        required: UniformKind,
        equipped: UniformKind,
    },
    #[error("{profession:?} requires equipping {required:?}, but {equipped:?} is equipped")]
    MissingOrWrongTool {
        profession: ProfessionKind,
        required: ToolKind,
        equipped: Option<ToolKind>,
    },
    #[error(
        "timber node '{node_id}' is not standing (state: {state:?}, regrows in {remaining_regrow_sec:.1}s)"
    )]
    TimberNodeNotStanding {
        node_id: String,
        state: TimberState,
        remaining_regrow_sec: f64,
    },
    #[error("resource node '{node_id}' is depleted")]
    NodeDepleted { node_id: String },
}

/// Per-profession skill level (`1..=100`) and XP progression state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfessionProgress {
    pub level: u32,
    pub xp: u64,
    pub total_xp: u64,
}

impl Default for ProfessionProgress {
    fn default() -> Self {
        Self::new()
    }
}

impl ProfessionProgress {
    /// Starts a profession at level 1 with 0 XP.
    pub fn new() -> Self {
        Self {
            level: MIN_PROFESSION_LEVEL,
            xp: 0,
            total_xp: 0,
        }
    }

    /// Deterministic XP threshold required to advance from `level` to `level + 1`.
    pub fn xp_to_next_level(level: u32) -> u64 {
        if level >= MAX_PROFESSION_LEVEL {
            return 0;
        }
        let clamped = level.max(MIN_PROFESSION_LEVEL) as u64;
        100 + (clamped - 1) * 25
    }

    /// Adds XP and processes any resulting skill-ups up to `MAX_PROFESSION_LEVEL` (100).
    pub fn add_xp(&mut self, amount: u64) -> SkillUpReport {
        let previous_level = self.level;
        self.total_xp = self.total_xp.saturating_add(amount);

        if self.level < MAX_PROFESSION_LEVEL {
            self.xp = self.xp.saturating_add(amount);
            while self.level < MAX_PROFESSION_LEVEL {
                let threshold = Self::xp_to_next_level(self.level);
                if self.xp >= threshold {
                    self.xp -= threshold;
                    self.level += 1;
                } else {
                    break;
                }
            }
            if self.level >= MAX_PROFESSION_LEVEL {
                self.level = MAX_PROFESSION_LEVEL;
                self.xp = 0;
            }
        }

        SkillUpReport {
            previous_level,
            new_level: self.level,
            levels_gained: self.level.saturating_sub(previous_level),
            current_xp: self.xp,
            xp_to_next_level: Self::xp_to_next_level(self.level),
        }
    }
}

/// Summary returned whenever XP is awarded to a profession.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillUpReport {
    pub previous_level: u32,
    pub new_level: u32,
    pub levels_gained: u32,
    pub current_xp: u64,
    pub xp_to_next_level: u64,
}

impl SkillUpReport {
    /// Returns `true` if at least one full skill level was gained.
    pub fn leveled_up(&self) -> bool {
        self.levels_gained > 0
    }
}

/// Tracks a character's independent skill levels (`1..=100`) and XP across unlimited professions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterProfessions {
    pub character_id: String,
    pub race: PlayableRace,
    pub skills: BTreeMap<ProfessionKind, ProfessionProgress>,
}

impl CharacterProfessions {
    /// Creates a new profession sheet for a character of any of the 9 Veldris races.
    pub fn new(character_id: impl Into<String>, race: PlayableRace) -> Self {
        Self {
            character_id: character_id.into(),
            race,
            skills: BTreeMap::new(),
        }
    }

    /// Learns a profession at level 1 if not already learned. Never fails and never caps job count.
    pub fn learn_profession(&mut self, profession: ProfessionKind) -> &ProfessionProgress {
        debug_assert!(self.race.can_learn_profession(profession));
        self.skills.entry(profession).or_default()
    }

    /// Learns all 13 universal Veldris professions simultaneously,
    /// proving unlimited jobs for every playable race.
    pub fn learn_all_professions(&mut self) {
        for profession in ALL_UNIVERSAL_PROFESSIONS {
            self.learn_profession(profession);
        }
    }

    /// Number of professions this character has trained.
    pub fn learned_count(&self) -> usize {
        self.skills.len()
    }

    /// Returns `true` if the character has trained `profession`.
    pub fn has_learned(&self, profession: ProfessionKind) -> bool {
        self.skills.contains_key(&profession)
    }

    /// Returns the character's current skill level (`1..=100`) in `profession`.
    pub fn level_of(&self, profession: ProfessionKind) -> u32 {
        self.skills
            .get(&profession)
            .map(|p| p.level)
            .unwrap_or(MIN_PROFESSION_LEVEL)
    }

    /// Returns the full progress struct for `profession` if learned.
    pub fn progress_of(&self, profession: ProfessionKind) -> Option<&ProfessionProgress> {
        self.skills.get(&profession)
    }

    /// Sets a profession's skill level directly, clamped to `1..=100`.
    pub fn set_level(&mut self, profession: ProfessionKind, level: u32) {
        let entry = self.skills.entry(profession).or_default();
        entry.level = level.clamp(MIN_PROFESSION_LEVEL, MAX_PROFESSION_LEVEL);
        entry.xp = 0;
    }

    /// Awards XP to `profession` (auto-enrolling at level 1 if needed) and grants any skill-ups.
    pub fn award_xp(&mut self, profession: ProfessionKind, xp: u64) -> SkillUpReport {
        self.skills.entry(profession).or_default().add_xp(xp)
    }
}

/// Tree species found across Veldris's vast conifer and oak forests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TreeSpecies {
    Pine,
    Oak,
    AncientCedar,
    Ironbark,
}

impl TreeSpecies {
    /// Raw timber log item ID produced when felling this tree species.
    pub fn yield_item_id(self) -> &'static str {
        match self {
            Self::Pine => "pine_log",
            Self::Oak => "oak_log",
            Self::AncientCedar => "cedar_log",
            Self::Ironbark => "ironbark_log",
        }
    }
}

/// Lifecycle state of a harvestable forest `TimberNode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimberState {
    /// Tree is upright and ready to be chopped.
    Standing,
    /// Tree was just chopped down and is actively falling.
    Falling,
    /// Stump remains while the deterministic regrowth timer counts down.
    StumpRegrowing,
}

/// Outcome of a single Lumberjack axe swing against a `TimberNode`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ChopOutcome {
    /// Tree took axe damage and remains standing.
    Damaged {
        damage: u32,
        remaining_health: u32,
        max_health: u32,
    },
    /// Tree reached 0 HP, began falling, yielded logs, and awarded Lumberjack XP.
    Felled {
        item_id: String,
        quantity: u32,
        xp_gained: u64,
        skill_up: SkillUpReport,
        felled_at_sec: f64,
        regrow_at_sec: f64,
    },
}

/// A choppable forest tree that tracks health, falling state, and deterministic regrowth.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimberNode {
    pub id: String,
    pub species: TreeSpecies,
    pub max_health: u32,
    pub health: u32,
    pub yield_item_id: String,
    pub yield_quantity: u32,
    pub xp_reward: u64,
    /// World timestamp (seconds) when the tree was felled, or `None` if standing.
    pub felled_at_sec: Option<f64>,
    /// Seconds spent in `TimberState::Falling` before settling into `StumpRegrowing`.
    pub fall_duration_sec: f64,
    /// Deterministic seconds after `felled_at_sec` until the tree fully regrows.
    pub regrow_duration_sec: f64,
}

impl TimberNode {
    /// Creates a healthy standing tree node in a Veldris conifer/oak forest.
    pub fn new(
        id: impl Into<String>,
        species: TreeSpecies,
        max_health: u32,
        yield_quantity: u32,
        xp_reward: u64,
        regrow_duration_sec: f64,
    ) -> Self {
        let clamped_hp = max_health.max(1);
        Self {
            id: id.into(),
            species,
            max_health: clamped_hp,
            health: clamped_hp,
            yield_item_id: species.yield_item_id().to_string(),
            yield_quantity: yield_quantity.max(1),
            xp_reward,
            felled_at_sec: None,
            fall_duration_sec: DEFAULT_TREE_FALL_DURATION_SEC,
            regrow_duration_sec: regrow_duration_sec.max(DEFAULT_TREE_FALL_DURATION_SEC),
        }
    }

    /// Evaluates the deterministic lifecycle state of this tree at `now_sec`.
    pub fn state_at(&self, now_sec: f64) -> TimberState {
        let Some(felled_at) = self.felled_at_sec else {
            return TimberState::Standing;
        };
        let elapsed = (now_sec - felled_at).max(0.0);
        if elapsed >= self.regrow_duration_sec {
            TimberState::Standing
        } else if elapsed < self.fall_duration_sec {
            TimberState::Falling
        } else {
            TimberState::StumpRegrowing
        }
    }

    /// Remaining seconds until this tree regrows (`0.0` if standing or already ready).
    pub fn remaining_regrow_sec(&self, now_sec: f64) -> f64 {
        let Some(felled_at) = self.felled_at_sec else {
            return 0.0;
        };
        (felled_at + self.regrow_duration_sec - now_sec).max(0.0)
    }

    /// Advances deterministic regrowth; restores full health and returns `true` when regrown.
    pub fn sync_regrowth(&mut self, now_sec: f64) -> bool {
        if let Some(felled_at) = self.felled_at_sec {
            if now_sec >= felled_at + self.regrow_duration_sec {
                self.health = self.max_health;
                self.felled_at_sec = None;
                return true;
            }
        }
        false
    }

    /// Swings a `FellingAxe` while wearing `LumberjackGear` at `now_sec`.
    ///
    /// Automatically restores the tree first if its deterministic regrowth timer has elapsed.
    pub fn chop(
        &mut self,
        professions: &mut CharacterProfessions,
        loadout: &EquippedLoadout,
        now_sec: f64,
    ) -> Result<ChopOutcome, ProfessionError> {
        self.sync_regrowth(now_sec);
        loadout.validate_for(ProfessionKind::Lumberjack)?;

        if self.felled_at_sec.is_some() {
            return Err(ProfessionError::TimberNodeNotStanding {
                node_id: self.id.clone(),
                state: self.state_at(now_sec),
                remaining_regrow_sec: self.remaining_regrow_sec(now_sec),
            });
        }

        let skill_level = professions.level_of(ProfessionKind::Lumberjack);
        let damage = 25 + (skill_level / 4);
        self.health = self.health.saturating_sub(damage);

        if self.health == 0 {
            self.felled_at_sec = Some(now_sec);
            let skill_up = professions.award_xp(ProfessionKind::Lumberjack, self.xp_reward);
            Ok(ChopOutcome::Felled {
                item_id: self.yield_item_id.clone(),
                quantity: self.yield_quantity,
                xp_gained: self.xp_reward,
                skill_up,
                felled_at_sec: now_sec,
                regrow_at_sec: now_sec + self.regrow_duration_sec,
            })
        } else {
            Ok(ChopOutcome::Damaged {
                damage,
                remaining_health: self.health,
                max_health: self.max_health,
            })
        }
    }
}

/// Outcome of a single gathering harvest from a mine vein, beast carcass, or fiber patch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatherOutcome {
    pub profession: ProfessionKind,
    pub item_id: String,
    pub quantity: u32,
    pub xp_gained: u64,
    pub skill_up: SkillUpReport,
}

/// Harvestable open-world resource node for Mining, Skinning, or Cloth/Fiber gathering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceNode {
    pub id: String,
    pub profession: ProfessionKind,
    pub yield_item_id: String,
    pub yield_per_harvest: u32,
    pub remaining_charges: u32,
    pub xp_reward: u64,
}

impl ResourceNode {
    /// Creates an ore vein for `Mining` (`MinersOutfit` + `Pickaxe`).
    pub fn ore_vein(
        id: impl Into<String>,
        ore_item_id: impl Into<String>,
        yield_per_harvest: u32,
        charges: u32,
        xp_reward: u64,
    ) -> Self {
        Self {
            id: id.into(),
            profession: ProfessionKind::Mining,
            yield_item_id: ore_item_id.into(),
            yield_per_harvest: yield_per_harvest.max(1),
            remaining_charges: charges,
            xp_reward,
        }
    }

    /// Creates a felled beast carcass for `Skinning` (`SkinnerCoat` + `SkinningKnife`).
    pub fn beast_carcass(
        id: impl Into<String>,
        hide_item_id: impl Into<String>,
        yield_quantity: u32,
        xp_reward: u64,
    ) -> Self {
        Self {
            id: id.into(),
            profession: ProfessionKind::Skinning,
            yield_item_id: hide_item_id.into(),
            yield_per_harvest: yield_quantity.max(1),
            remaining_charges: 1,
            xp_reward,
        }
    }

    /// Creates a wild flax/cloth fiber patch for `Weaving` (`WeaverSmock` + `WeavingShuttle`).
    pub fn fiber_patch(
        id: impl Into<String>,
        fiber_item_id: impl Into<String>,
        yield_per_harvest: u32,
        charges: u32,
        xp_reward: u64,
    ) -> Self {
        Self {
            id: id.into(),
            profession: ProfessionKind::Weaving,
            yield_item_id: fiber_item_id.into(),
            yield_per_harvest: yield_per_harvest.max(1),
            remaining_charges: charges,
            xp_reward,
        }
    }

    /// Harvests one charge after validating the required profession uniform & tool.
    pub fn harvest(
        &mut self,
        professions: &mut CharacterProfessions,
        loadout: &EquippedLoadout,
    ) -> Result<GatherOutcome, ProfessionError> {
        loadout.validate_for(self.profession)?;
        if self.remaining_charges == 0 {
            return Err(ProfessionError::NodeDepleted {
                node_id: self.id.clone(),
            });
        }
        self.remaining_charges -= 1;
        let skill_up = professions.award_xp(self.profession, self.xp_reward);
        Ok(GatherOutcome {
            profession: self.profession,
            item_id: self.yield_item_id.clone(),
            quantity: self.yield_per_harvest,
            xp_gained: self.xp_reward,
            skill_up,
        })
    }
}
