//! Plain-text declarative world & MMO schemas for AI-Agent-Native authoring.
//!
//! Zero opaque binary blobs: towns, castles, 6-stat profiles, L2 Flag/Karma state,
//! Last Kingdom profession uniforms, NPC routines, and ~1,000 Lore Books all serialize
//! cleanly to and from validated JSON.

use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Player-selectable 3D camera mode (toggleable in real time).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum CameraViewMode {
    FirstPerson,
    ThirdPerson { distance: f32 },
}

impl Default for CameraViewMode {
    fn default() -> Self {
        Self::ThirdPerson { distance: 7.5 }
    }
}

/// Level 1 starting base path (Fighter or Mage), narrowing at Lv. 15-25 and specializing later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BaseArchetype {
    Fighter,
    Mage,
}

/// Starter Level 1 combat skills (Basic Fighter vs. Basic Mage).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StarterSkill {
    /// Short-range melee cleave scaling with STR.
    FighterStrike,
    /// Ranged arcane bolt scaling with INT (costs MP).
    MageBolt,
}

/// The 6 permanent manual attributes (Last Kingdom inspired).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreStats {
    pub strength: u32,
    pub dexterity: u32,
    pub constitution: u32,
    pub intelligence: u32,
    pub wisdom: u32,
    pub focus: u32,
    pub unspent_points: u32,
}

impl Default for CoreStats {
    fn default() -> Self {
        Self {
            strength: 10,
            dexterity: 10,
            constitution: 10,
            intelligence: 10,
            wisdom: 10,
            focus: 10,
            unspent_points: 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatKind {
    Strength,
    Dexterity,
    Constitution,
    Intelligence,
    Wisdom,
    Focus,
}

/// Derived combat & utility numbers calculated from CoreStats.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DerivedStats {
    pub max_hp: f32,
    pub max_mp: f32,
    pub physical_attack: f32,
    pub spell_power: f32,
    pub attack_speed: f32,
    pub cast_speed: f32,
    pub crit_chance: f32,
    pub carry_weight: f32,
}

impl CoreStats {
    pub fn derive(&self, level: u32) -> DerivedStats {
        let lvl = level.max(1) as f32;
        DerivedStats {
            max_hp: 100.0 + lvl * 18.0 + self.constitution as f32 * 14.0,
            max_mp: 60.0 + lvl * 12.0 + self.wisdom as f32 * 11.0,
            physical_attack: 10.0 + self.strength as f32 * 2.4 + self.dexterity as f32 * 0.6,
            spell_power: 10.0 + self.intelligence as f32 * 2.6 + self.focus as f32 * 0.5,
            attack_speed: 1.0 + self.dexterity as f32 * 0.015,
            cast_speed: 1.0 + self.focus as f32 * 0.02,
            crit_chance: (0.04 + self.dexterity as f32 * 0.004 + self.focus as f32 * 0.003)
                .min(0.65),
            carry_weight: 50.0 + self.strength as f32 * 6.0,
        }
    }
}

/// Classic Lineage 2 PvP Flag & Karma state machine.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum PvpFlagState {
    /// White name: neutral, unflagged.
    Neutral,
    /// Purple name: temporarily flagged after attacking/assisting in PvP.
    Flagged { remaining_secs: f32 },
    /// Red name: PK criminal with Karma and item-drop chance on death.
    Chaotic { karma: u32, pk_count: u32 },
}

impl Default for PvpFlagState {
    fn default() -> Self {
        Self::Neutral
    }
}

/// Last Kingdom–inspired Uniform & Tools system (universal across all races, unlimited jobs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProfessionUniform {
    CombatArmor,
    MinersOutfit,
    LumberjackGear,
    SkinnersGear,
    BlacksmithApron,
    WeaversRobes,
}

impl Default for ProfessionUniform {
    fn default() -> Self {
        Self::CombatArmor
    }
}

/// World zone classification (all towns/villages are strict safe zones).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoneKind {
    SafeTown,
    Wilderness,
    ContestedMine,
    CastleSiegeGround,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZoneVolume {
    pub name: String,
    pub kind: ZoneKind,
    pub center: Vec3,
    pub radius: f32,
    pub controlling_castle: Option<String>,
    pub tax_rate_percent: f32,
}

/// Visual building/prop archetype for procedural & OBJ 3D rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntityVisualKind {
    PlayerCharacter,
    TownNpc,
    TownGuard,
    BuildingStoneHouse,
    BuildingTavern,
    CastleSpire,
    OreVein,
    AncientStatue,
    PhysicalSafe,
    TreePine,
}

/// GTA-style time-of-day waypoint schedule for living townspeople.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutineStop {
    pub start_hour: f32,
    pub label: String,
    pub target_pos: Vec3,
}

/// Collectible Skyrim-style Multi-Page Lore Book (minimum 10 pages per book across ~1,000 books).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoreBook {
    pub id: String,
    pub title: String,
    pub author: String,
    pub era_years_ago: u32,
    pub region_tag: String,
    pub quest_clue_tag: Option<String>,
    pub pages: Vec<String>,
}

/// Declarative spawn entry in a plain-text region manifest JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntityBlueprint {
    pub name: String,
    pub visual: EntityVisualKind,
    pub position: Vec3,
    pub scale: Vec3,
    pub color_rgb: [f32; 3],
    pub routine: Vec<RoutineStop>,
}

/// Complete declarative scene file readable/editable by humans and AI Agents.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldManifest {
    pub world_name: String,
    pub region_name: String,
    pub start_hour: f32,
    pub zones: Vec<ZoneVolume>,
    pub entities: Vec<EntityBlueprint>,
    pub books: Vec<LoreBook>,
}
