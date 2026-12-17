//! Dedicated Named Map Mines, Hunting Grounds, Fishing Waters & Gardening (Locked 1A).
//!
//! Connects Veldris's open-world resource locations directly into the 13-profession crafting loop:
//! - **6 Named Map Mine Locations** (`Ironhollow Quarry`, `Silvervein Deep`, `Obsidian Hollow`,
//!   `Sunstone Delve`, `Mithril Abyss`, `Runesteel Caldera`) with world `(x, z)` coordinates,
//!   recommended level ranges, `is_contested_pvp` flags, and tiered ore veins (`copper_ore`,
//!   `iron_ore`, `silver_ore`, `mithril_ore`, `runesteel_ore`, `obsidian_ore`) feeding
//!   **Blacksmithing**.
//! - **Hunting Grounds (`hunt_wild_game`)** yielding meats (`venison_cut`, `wild_boar_loin`,
//!   `highland_elk_haunch`, `drake_flank`) feeding **Cooking** (`HunterLeathers` + `HuntingKnife`).
//! - **Fishing Waters (`cast_fishing_line`)** yielding fish meats (`river_trout`, `silver_salmon`,
//!   `storm_eel`, `abyssal_sturgeon`) feeding **Cooking** plus rare fish oil (`luminous_fish_oil`)
//!   feeding **Apothecary** (`AnglerVest` + `FishingRod`).
//! - **Gardening (Locked 1A):**
//!   - Wild biome foraging (`forage_wild_patch`) for flowers/herbs (`moonbloom_petal`,
//!     `sunleaf_herb`, `duskroot_blossom`) and vegetables/fruits (`valen_root`, `honeyapple`,
//!     `frostberry`).
//!   - Plantable **`EstateGardenPlot`** for Player Houses & Guild Halls (`plant_seed` →
//!     `tend_and_harvest` after growth duration), yielding bonus higher-tier crops feeding BOTH
//!     **Apothecary** and **Cooking** (`GardenerTunics` + `PruningTrowel`).

use crate::professions::{
    CharacterProfessions, EquippedLoadout, GatherOutcome, ProfessionError, ProfessionKind,
    SkillUpReport,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

// =============================================================================
// SHARED WORLD GATHERING ERRORS
// =============================================================================

/// Errors returned by Named Mine, Hunting, Fishing, and Gardening interactions.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum WorldGatherError {
    #[error(transparent)]
    Profession(#[from] ProfessionError),
    #[error(
        "{profession:?} skill {actual} is too low for '{target_id}' (requires skill {required})"
    )]
    InsufficientSkill {
        target_id: String,
        profession: ProfessionKind,
        required: u32,
        actual: u32,
    },
    #[error("unknown resource target '{target_id}' in '{location_name}'")]
    UnknownTarget {
        location_name: String,
        target_id: String,
    },
    #[error("resource '{target_id}' is depleted")]
    Depleted { target_id: String },
    #[error("garden plot '{plot_id}' already has '{seed:?}' growing")]
    PlotOccupied {
        plot_id: String,
        seed: GardenSeedKind,
    },
    #[error("garden plot '{plot_id}' has no planted crop")]
    PlotEmpty { plot_id: String },
    #[error("crop in plot '{plot_id}' is not ready to harvest ({remaining_sec:.1}s remaining)")]
    CropNotReady { plot_id: String, remaining_sec: f64 },
}

// =============================================================================
// 1. SIX DEDICATED NAMED MAP MINE LOCATIONS (MINING -> BLACKSMITHING)
// =============================================================================

/// A tiered ore vein located inside one of Veldris's 6 Named Map Mines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MineOreVein {
    pub vein_id: String,
    pub ore_item_id: String,
    pub required_mining_skill: u32,
    pub yield_per_harvest: u32,
    pub remaining_charges: u32,
    pub xp_reward: u64,
}

/// One of Veldris's 6 dedicated Named Map Mine Locations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NamedMineLocation {
    pub id: String,
    pub name: String,
    pub region: String,
    pub world_x: f32,
    pub world_z: f32,
    pub recommended_level_range: (u32, u32),
    pub is_contested_pvp: bool,
    pub veins: Vec<MineOreVein>,
}

impl NamedMineLocation {
    /// Returns the world `(x, z)` coordinates of this mine entrance on the Veldris overworld map.
    pub fn world_coords(&self) -> (f32, f32) {
        (self.world_x, self.world_z)
    }

    /// Mines one charge from `vein_id` after enforcing `MinersOutfit` + `Pickaxe` and Mining skill.
    pub fn mine_vein(
        &mut self,
        vein_id: &str,
        professions: &mut CharacterProfessions,
        loadout: &EquippedLoadout,
    ) -> Result<GatherOutcome, WorldGatherError> {
        loadout.validate_for(ProfessionKind::Mining)?;

        let vein = self
            .veins
            .iter_mut()
            .find(|v| v.vein_id == vein_id)
            .ok_or_else(|| WorldGatherError::UnknownTarget {
                location_name: self.name.clone(),
                target_id: vein_id.to_string(),
            })?;

        let actual_skill = professions.level_of(ProfessionKind::Mining);
        if actual_skill < vein.required_mining_skill {
            return Err(WorldGatherError::InsufficientSkill {
                target_id: vein.vein_id.clone(),
                profession: ProfessionKind::Mining,
                required: vein.required_mining_skill,
                actual: actual_skill,
            });
        }

        if vein.remaining_charges == 0 {
            return Err(WorldGatherError::Depleted {
                target_id: vein.vein_id.clone(),
            });
        }

        vein.remaining_charges -= 1;
        let skill_up = professions.award_xp(ProfessionKind::Mining, vein.xp_reward);
        Ok(GatherOutcome {
            profession: ProfessionKind::Mining,
            item_id: vein.ore_item_id.clone(),
            quantity: vein.yield_per_harvest,
            xp_gained: vein.xp_reward,
            skill_up,
        })
    }
}

/// Returns all 6 canonical Named Map Mine Locations across Veldris.
pub fn veldris_named_mines() -> Vec<NamedMineLocation> {
    vec![
        NamedMineLocation {
            id: "ironhollow_quarry".into(),
            name: "Ironhollow Quarry".into(),
            region: "Valen Borderlands".into(),
            world_x: -420.0,
            world_z: 310.0,
            recommended_level_range: (1, 18),
            is_contested_pvp: false,
            veins: vec![
                MineOreVein {
                    vein_id: "ironhollow_copper_01".into(),
                    ore_item_id: "copper_ore".into(),
                    required_mining_skill: 1,
                    yield_per_harvest: 4,
                    remaining_charges: 6,
                    xp_reward: 40,
                },
                MineOreVein {
                    vein_id: "ironhollow_iron_01".into(),
                    ore_item_id: "iron_ore".into(),
                    required_mining_skill: 5,
                    yield_per_harvest: 3,
                    remaining_charges: 6,
                    xp_reward: 55,
                },
                MineOreVein {
                    vein_id: "ironhollow_coal_01".into(),
                    ore_item_id: "coal".into(),
                    required_mining_skill: 1,
                    yield_per_harvest: 4,
                    remaining_charges: 8,
                    xp_reward: 35,
                },
            ],
        },
        NamedMineLocation {
            id: "silvervein_deep".into(),
            name: "Silvervein Deep".into(),
            region: "Khazrun Foothills".into(),
            world_x: 680.0,
            world_z: -240.0,
            recommended_level_range: (18, 35),
            is_contested_pvp: false,
            veins: vec![
                MineOreVein {
                    vein_id: "silvervein_iron_01".into(),
                    ore_item_id: "iron_ore".into(),
                    required_mining_skill: 10,
                    yield_per_harvest: 4,
                    remaining_charges: 6,
                    xp_reward: 60,
                },
                MineOreVein {
                    vein_id: "silvervein_silver_01".into(),
                    ore_item_id: "silver_ore".into(),
                    required_mining_skill: 20,
                    yield_per_harvest: 3,
                    remaining_charges: 5,
                    xp_reward: 85,
                },
                MineOreVein {
                    vein_id: "silvervein_coal_01".into(),
                    ore_item_id: "coal".into(),
                    required_mining_skill: 10,
                    yield_per_harvest: 5,
                    remaining_charges: 6,
                    xp_reward: 45,
                },
            ],
        },
        NamedMineLocation {
            id: "obsidian_hollow".into(),
            name: "Obsidian Hollow".into(),
            region: "Ashen Rift".into(),
            world_x: -1150.0,
            world_z: -890.0,
            recommended_level_range: (35, 55),
            is_contested_pvp: true,
            veins: vec![
                MineOreVein {
                    vein_id: "obsidian_hollow_obsidian_01".into(),
                    ore_item_id: "obsidian_ore".into(),
                    required_mining_skill: 35,
                    yield_per_harvest: 3,
                    remaining_charges: 5,
                    xp_reward: 115,
                },
                MineOreVein {
                    vein_id: "obsidian_hollow_silver_01".into(),
                    ore_item_id: "silver_ore".into(),
                    required_mining_skill: 25,
                    yield_per_harvest: 4,
                    remaining_charges: 5,
                    xp_reward: 90,
                },
            ],
        },
        NamedMineLocation {
            id: "sunstone_delve".into(),
            name: "Sunstone Delve".into(),
            region: "Amber Crags".into(),
            world_x: 1420.0,
            world_z: 780.0,
            recommended_level_range: (50, 70),
            is_contested_pvp: true,
            veins: vec![
                MineOreVein {
                    vein_id: "sunstone_silver_01".into(),
                    ore_item_id: "silver_ore".into(),
                    required_mining_skill: 30,
                    yield_per_harvest: 4,
                    remaining_charges: 6,
                    xp_reward: 95,
                },
                MineOreVein {
                    vein_id: "sunstone_mithril_01".into(),
                    ore_item_id: "mithril_ore".into(),
                    required_mining_skill: 50,
                    yield_per_harvest: 3,
                    remaining_charges: 5,
                    xp_reward: 150,
                },
            ],
        },
        NamedMineLocation {
            id: "mithril_abyss".into(),
            name: "Mithril Abyss".into(),
            region: "Deepanvil Undervaults".into(),
            world_x: 2150.0,
            world_z: -1640.0,
            recommended_level_range: (65, 85),
            is_contested_pvp: true,
            veins: vec![
                MineOreVein {
                    vein_id: "mithril_abyss_mithril_01".into(),
                    ore_item_id: "mithril_ore".into(),
                    required_mining_skill: 60,
                    yield_per_harvest: 4,
                    remaining_charges: 6,
                    xp_reward: 175,
                },
                MineOreVein {
                    vein_id: "mithril_abyss_obsidian_01".into(),
                    ore_item_id: "obsidian_ore".into(),
                    required_mining_skill: 45,
                    yield_per_harvest: 4,
                    remaining_charges: 5,
                    xp_reward: 130,
                },
            ],
        },
        NamedMineLocation {
            id: "runesteel_caldera".into(),
            name: "Runesteel Caldera".into(),
            region: "Brimstone Crown".into(),
            world_x: -2480.0,
            world_z: 2040.0,
            recommended_level_range: (80, 100),
            is_contested_pvp: true,
            veins: vec![
                MineOreVein {
                    vein_id: "runesteel_caldera_runesteel_01".into(),
                    ore_item_id: "runesteel_ore".into(),
                    required_mining_skill: 75,
                    yield_per_harvest: 3,
                    remaining_charges: 5,
                    xp_reward: 230,
                },
                MineOreVein {
                    vein_id: "runesteel_caldera_obsidian_01".into(),
                    ore_item_id: "obsidian_ore".into(),
                    required_mining_skill: 55,
                    yield_per_harvest: 4,
                    remaining_charges: 5,
                    xp_reward: 145,
                },
            ],
        },
    ]
}

// =============================================================================
// 2. HUNTING GROUNDS (HUNTING -> COOKING)
// =============================================================================

/// Wild game target inside a Veldris hunting ground yielding Cooking meats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WildGameSpawn {
    pub prey_id: String,
    pub display_name: String,
    pub meat_item_id: String,
    pub required_hunting_skill: u32,
    pub meat_yield: u32,
    pub remaining_spawns: u32,
    pub xp_reward: u64,
}

/// Wilderness hunting ground across Veldris.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HuntingGround {
    pub id: String,
    pub name: String,
    pub region: String,
    pub world_x: f32,
    pub world_z: f32,
    pub is_contested_pvp: bool,
    pub game_spawns: Vec<WildGameSpawn>,
}

/// Returns canonical Veldris hunting grounds covering all 4 Cooking game meats.
pub fn veldris_hunting_grounds() -> Vec<HuntingGround> {
    vec![
        HuntingGround {
            id: "alderwatch_deer_glade".into(),
            name: "Alderwatch Deer Glade".into(),
            region: "Valen Heartland".into(),
            world_x: -180.0,
            world_z: 520.0,
            is_contested_pvp: false,
            game_spawns: vec![
                WildGameSpawn {
                    prey_id: "meadow_stag".into(),
                    display_name: "Meadow Stag".into(),
                    meat_item_id: "venison_cut".into(),
                    required_hunting_skill: 1,
                    meat_yield: 3,
                    remaining_spawns: 8,
                    xp_reward: 50,
                },
                WildGameSpawn {
                    prey_id: "bramble_boar".into(),
                    display_name: "Bramble Tusk-Boar".into(),
                    meat_item_id: "wild_boar_loin".into(),
                    required_hunting_skill: 15,
                    meat_yield: 3,
                    remaining_spawns: 6,
                    xp_reward: 80,
                },
            ],
        },
        HuntingGround {
            id: "frostcrag_elk_steppe".into(),
            name: "Frostcrag Elk Steppe".into(),
            region: "Northern Highlands".into(),
            world_x: 940.0,
            world_z: 1480.0,
            is_contested_pvp: true,
            game_spawns: vec![
                WildGameSpawn {
                    prey_id: "highland_elk".into(),
                    display_name: "Highland Bull Elk".into(),
                    meat_item_id: "highland_elk_haunch".into(),
                    required_hunting_skill: 35,
                    meat_yield: 3,
                    remaining_spawns: 6,
                    xp_reward: 125,
                },
                WildGameSpawn {
                    prey_id: "cinder_drake".into(),
                    display_name: "Wyrmcrest Crag Drake".into(),
                    meat_item_id: "drake_flank".into(),
                    required_hunting_skill: 65,
                    meat_yield: 2,
                    remaining_spawns: 4,
                    xp_reward: 210,
                },
            ],
        },
    ]
}

/// Hunts a wild game spawn in `ground`, enforcing `HunterLeathers` + `HuntingKnife` and skill.
pub fn hunt_wild_game(
    ground: &mut HuntingGround,
    prey_id: &str,
    professions: &mut CharacterProfessions,
    loadout: &EquippedLoadout,
) -> Result<GatherOutcome, WorldGatherError> {
    loadout.validate_for(ProfessionKind::Hunting)?;

    let spawn = ground
        .game_spawns
        .iter_mut()
        .find(|s| s.prey_id == prey_id)
        .ok_or_else(|| WorldGatherError::UnknownTarget {
            location_name: ground.name.clone(),
            target_id: prey_id.to_string(),
        })?;

    let actual_skill = professions.level_of(ProfessionKind::Hunting);
    if actual_skill < spawn.required_hunting_skill {
        return Err(WorldGatherError::InsufficientSkill {
            target_id: spawn.prey_id.clone(),
            profession: ProfessionKind::Hunting,
            required: spawn.required_hunting_skill,
            actual: actual_skill,
        });
    }

    if spawn.remaining_spawns == 0 {
        return Err(WorldGatherError::Depleted {
            target_id: spawn.prey_id.clone(),
        });
    }

    spawn.remaining_spawns -= 1;
    let skill_up = professions.award_xp(ProfessionKind::Hunting, spawn.xp_reward);
    Ok(GatherOutcome {
        profession: ProfessionKind::Hunting,
        item_id: spawn.meat_item_id.clone(),
        quantity: spawn.meat_yield,
        xp_gained: spawn.xp_reward,
        skill_up,
    })
}

// =============================================================================
// 3. FISHING WATERS (FISHING -> COOKING MEATS + APOTHECARY LUMINOUS FISH OIL)
// =============================================================================

/// Category of fishable Veldris water body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WaterBodyKind {
    River,
    Lake,
    Coast,
}

/// Fishable water location across Veldris rivers, lakes, and coastlines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FishingWater {
    pub id: String,
    pub name: String,
    pub water_kind: WaterBodyKind,
    pub world_x: f32,
    pub world_z: f32,
    pub required_fishing_skill: u32,
    pub primary_fish_item_id: String,
    pub fish_yield_per_cast: u32,
    /// Yields `luminous_fish_oil` for Apothecary every `oil_every_n_casts` (0 = never).
    pub oil_every_n_casts: u32,
    pub remaining_casts: u32,
    pub xp_reward: u64,
    pub is_contested_pvp: bool,
}

/// Result returned when `cast_fishing_line` succeeds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FishingCatchOutcome {
    pub fish_item_id: String,
    pub fish_quantity: u32,
    /// Rare `luminous_fish_oil` drop feeding **Apothecary** recipes.
    pub bonus_oil_item_id: Option<String>,
    pub bonus_oil_quantity: u32,
    pub xp_gained: u64,
    pub skill_up: SkillUpReport,
}

/// Canonical Veldris rivers, lakes, and coastal waters covering all 4 fish meats + rare oil.
pub fn veldris_fishing_waters() -> Vec<FishingWater> {
    vec![
        FishingWater {
            id: "valen_river_bend".into(),
            name: "Valen River Bend".into(),
            water_kind: WaterBodyKind::River,
            world_x: 120.0,
            world_z: 290.0,
            required_fishing_skill: 1,
            primary_fish_item_id: "river_trout".into(),
            fish_yield_per_cast: 2,
            oil_every_n_casts: 3,
            remaining_casts: 12,
            xp_reward: 45,
            is_contested_pvp: false,
        },
        FishingWater {
            id: "silverglade_mirror_lake".into(),
            name: "Silverglade Mirror Lake".into(),
            water_kind: WaterBodyKind::Lake,
            world_x: -640.0,
            world_z: 890.0,
            required_fishing_skill: 15,
            primary_fish_item_id: "silver_salmon".into(),
            fish_yield_per_cast: 2,
            oil_every_n_casts: 2,
            remaining_casts: 10,
            xp_reward: 80,
            is_contested_pvp: false,
        },
        FishingWater {
            id: "tempest_reach_coast".into(),
            name: "Tempest Reach Coast".into(),
            water_kind: WaterBodyKind::Coast,
            world_x: 1780.0,
            world_z: -520.0,
            required_fishing_skill: 35,
            primary_fish_item_id: "storm_eel".into(),
            fish_yield_per_cast: 2,
            oil_every_n_casts: 2,
            remaining_casts: 10,
            xp_reward: 130,
            is_contested_pvp: true,
        },
        FishingWater {
            id: "abyssal_shelf_trench".into(),
            name: "Abyssal Shelf Coastline".into(),
            water_kind: WaterBodyKind::Coast,
            world_x: -2100.0,
            world_z: -1750.0,
            required_fishing_skill: 65,
            primary_fish_item_id: "abyssal_sturgeon".into(),
            fish_yield_per_cast: 2,
            oil_every_n_casts: 1,
            remaining_casts: 8,
            xp_reward: 200,
            is_contested_pvp: true,
        },
    ]
}

/// Casts a fishing line in `water`, enforcing `AnglerVest` + `FishingRod` and Fishing skill.
///
/// Deterministically yields fish meat for **Cooking** plus rare `luminous_fish_oil` for
/// **Apothecary** whenever `oil_every_n_casts > 0 && cast_index % oil_every_n_casts == 0`.
pub fn cast_fishing_line(
    water: &mut FishingWater,
    cast_index: u32,
    professions: &mut CharacterProfessions,
    loadout: &EquippedLoadout,
) -> Result<FishingCatchOutcome, WorldGatherError> {
    loadout.validate_for(ProfessionKind::Fishing)?;

    let actual_skill = professions.level_of(ProfessionKind::Fishing);
    if actual_skill < water.required_fishing_skill {
        return Err(WorldGatherError::InsufficientSkill {
            target_id: water.id.clone(),
            profession: ProfessionKind::Fishing,
            required: water.required_fishing_skill,
            actual: actual_skill,
        });
    }

    if water.remaining_casts == 0 {
        return Err(WorldGatherError::Depleted {
            target_id: water.id.clone(),
        });
    }

    water.remaining_casts -= 1;
    let yields_oil =
        water.oil_every_n_casts > 0 && cast_index.is_multiple_of(water.oil_every_n_casts);
    let (bonus_oil_item_id, bonus_oil_quantity) = if yields_oil {
        (Some("luminous_fish_oil".to_string()), 1)
    } else {
        (None, 0)
    };

    let skill_up = professions.award_xp(ProfessionKind::Fishing, water.xp_reward);
    Ok(FishingCatchOutcome {
        fish_item_id: water.primary_fish_item_id.clone(),
        fish_quantity: water.fish_yield_per_cast,
        bonus_oil_item_id,
        bonus_oil_quantity,
        xp_gained: water.xp_reward,
        skill_up,
    })
}

// =============================================================================
// 4. GARDENING (LOCKED 1A — WILD FORAGING + PLANTABLE HOUSE / GUILD PLOTS)
// =============================================================================

/// Distinguishes Apothecary herbs/flowers from Cooking vegetables/fruits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GardenProduceKind {
    /// Flowers & medicinal herbs feeding **Apothecary**.
    FlowerOrHerb,
    /// Vegetables & fruits feeding **Cooking**.
    VegetableOrFruit,
}

/// Wild biome foraging patch for flowers, herbs, vegetables, and fruits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WildGardenPatch {
    pub id: String,
    pub name: String,
    pub biome: String,
    pub world_x: f32,
    pub world_z: f32,
    pub produce_kind: GardenProduceKind,
    pub yield_item_id: String,
    pub required_gardening_skill: u32,
    pub yield_per_harvest: u32,
    pub remaining_charges: u32,
    pub xp_reward: u64,
}

/// Canonical wild foraging patches covering all 3 Apothecary herbs/flowers and 3 Cooking crops.
pub fn veldris_wild_garden_patches() -> Vec<WildGardenPatch> {
    vec![
        // Flowers / Herbs -> Apothecary
        WildGardenPatch {
            id: "silverglade_moonbloom_01".into(),
            name: "Silverglade Moonbloom Glade".into(),
            biome: "Elven Woods".into(),
            world_x: -510.0,
            world_z: 640.0,
            produce_kind: GardenProduceKind::FlowerOrHerb,
            yield_item_id: "moonbloom_petal".into(),
            required_gardening_skill: 1,
            yield_per_harvest: 3,
            remaining_charges: 8,
            xp_reward: 45,
        },
        WildGardenPatch {
            id: "alderwatch_sunleaf_01".into(),
            name: "Alderwatch Sunleaf Meadow".into(),
            biome: "Temperate Plains".into(),
            world_x: 240.0,
            world_z: 190.0,
            produce_kind: GardenProduceKind::FlowerOrHerb,
            yield_item_id: "sunleaf_herb".into(),
            required_gardening_skill: 1,
            yield_per_harvest: 3,
            remaining_charges: 8,
            xp_reward: 45,
        },
        WildGardenPatch {
            id: "nyxspire_duskroot_01".into(),
            name: "Nyxspire Duskroot Thicket".into(),
            biome: "Twilight Fen".into(),
            world_x: -1320.0,
            world_z: -410.0,
            produce_kind: GardenProduceKind::FlowerOrHerb,
            yield_item_id: "duskroot_blossom".into(),
            required_gardening_skill: 15,
            yield_per_harvest: 2,
            remaining_charges: 6,
            xp_reward: 75,
        },
        // Vegetables / Fruits -> Cooking
        WildGardenPatch {
            id: "bramblehill_valen_root_01".into(),
            name: "Bramblehill Valen Root Patch".into(),
            biome: "Rolling Hills".into(),
            world_x: 360.0,
            world_z: 610.0,
            produce_kind: GardenProduceKind::VegetableOrFruit,
            yield_item_id: "valen_root".into(),
            required_gardening_skill: 1,
            yield_per_harvest: 3,
            remaining_charges: 8,
            xp_reward: 45,
        },
        WildGardenPatch {
            id: "valenford_honeyapple_01".into(),
            name: "Valenford Wild Honeyapple Grove".into(),
            biome: "Orchard Valley".into(),
            world_x: 90.0,
            world_z: -150.0,
            produce_kind: GardenProduceKind::VegetableOrFruit,
            yield_item_id: "honeyapple".into(),
            required_gardening_skill: 5,
            yield_per_harvest: 3,
            remaining_charges: 8,
            xp_reward: 50,
        },
        WildGardenPatch {
            id: "frostcrag_frostberry_01".into(),
            name: "Frostcrag Frostberry Ridge".into(),
            biome: "Alpine Tundra".into(),
            world_x: 1120.0,
            world_z: 1620.0,
            produce_kind: GardenProduceKind::VegetableOrFruit,
            yield_item_id: "frostberry".into(),
            required_gardening_skill: 20,
            yield_per_harvest: 2,
            remaining_charges: 6,
            xp_reward: 85,
        },
    ]
}

/// Forages a wild biome patch, enforcing `GardenerTunics` + `PruningTrowel` and Gardening skill.
pub fn forage_wild_patch(
    patch: &mut WildGardenPatch,
    professions: &mut CharacterProfessions,
    loadout: &EquippedLoadout,
) -> Result<GatherOutcome, WorldGatherError> {
    loadout.validate_for(ProfessionKind::Gardening)?;

    let actual_skill = professions.level_of(ProfessionKind::Gardening);
    if actual_skill < patch.required_gardening_skill {
        return Err(WorldGatherError::InsufficientSkill {
            target_id: patch.id.clone(),
            profession: ProfessionKind::Gardening,
            required: patch.required_gardening_skill,
            actual: actual_skill,
        });
    }

    if patch.remaining_charges == 0 {
        return Err(WorldGatherError::Depleted {
            target_id: patch.id.clone(),
        });
    }

    patch.remaining_charges -= 1;
    let skill_up = professions.award_xp(ProfessionKind::Gardening, patch.xp_reward);
    Ok(GatherOutcome {
        profession: ProfessionKind::Gardening,
        item_id: patch.yield_item_id.clone(),
        quantity: patch.yield_per_harvest,
        xp_gained: patch.xp_reward,
        skill_up,
    })
}

/// Ownership context of a plantable `EstateGardenPlot` (Player House vs. Clan/Guild Hall).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EstatePlotOwnerKind {
    PlayerHouse,
    GuildHall,
}

/// Plantable seed species for Player House and Guild Hall `EstateGardenPlot` beds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GardenSeedKind {
    MoonbloomSeed,
    SunleafSeed,
    DuskrootSeed,
    ValenRootSeed,
    HoneyappleSeed,
    FrostberrySeed,
}

impl GardenSeedKind {
    /// Whether this seed feeds **Apothecary** (`FlowerOrHerb`) or **Cooking** (`VegetableOrFruit`).
    pub const fn produce_kind(self) -> GardenProduceKind {
        match self {
            Self::MoonbloomSeed | Self::SunleafSeed | Self::DuskrootSeed => {
                GardenProduceKind::FlowerOrHerb
            }
            Self::ValenRootSeed | Self::HoneyappleSeed | Self::FrostberrySeed => {
                GardenProduceKind::VegetableOrFruit
            }
        }
    }

    /// Standard crop item ID yielded when harvested from an estate plot.
    pub const fn base_crop_item_id(self) -> &'static str {
        match self {
            Self::MoonbloomSeed => "moonbloom_petal",
            Self::SunleafSeed => "sunleaf_herb",
            Self::DuskrootSeed => "duskroot_blossom",
            Self::ValenRootSeed => "valen_root",
            Self::HoneyappleSeed => "honeyapple",
            Self::FrostberrySeed => "frostberry",
        }
    }

    /// Bonus higher-tier cultivated crop yielded by tended Player House / Guild Hall garden plots.
    pub const fn bonus_tier_crop_item_id(self) -> &'static str {
        match self {
            Self::MoonbloomSeed => "astral_moonbloom_extract",
            Self::SunleafSeed => "golden_sunleaf_cluster",
            Self::DuskrootSeed => "shadow_duskroot_bulb",
            Self::ValenRootSeed => "royal_valen_truffle",
            Self::HoneyappleSeed => "suncrest_honeyapple",
            Self::FrostberrySeed => "glacier_frostberry",
        }
    }

    /// Deterministic growth duration in seconds before the plot is ready for `tend_and_harvest`.
    pub const fn growth_duration_sec(self) -> f64 {
        match self {
            Self::SunleafSeed | Self::ValenRootSeed => 600.0,
            Self::MoonbloomSeed | Self::HoneyappleSeed => 900.0,
            Self::DuskrootSeed | Self::FrostberrySeed => 1200.0,
        }
    }

    /// Gardening XP awarded upon harvesting a matured crop.
    pub const fn harvest_xp(self) -> u64 {
        match self {
            Self::SunleafSeed | Self::ValenRootSeed => 90,
            Self::MoonbloomSeed | Self::HoneyappleSeed => 120,
            Self::DuskrootSeed | Self::FrostberrySeed => 155,
        }
    }
}

/// Active planted crop state inside an `EstateGardenPlot`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlantedCropState {
    pub seed: GardenSeedKind,
    pub planted_at_sec: f64,
    pub growth_duration_sec: f64,
}

/// Result of calling `EstateGardenPlot::tend_and_harvest` on a matured crop.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GardenHarvestOutcome {
    pub plot_id: String,
    pub owner_kind: EstatePlotOwnerKind,
    pub produce_kind: GardenProduceKind,
    pub base_item_id: String,
    pub base_quantity: u32,
    pub bonus_tier_item_id: String,
    pub bonus_tier_quantity: u32,
    pub xp_gained: u64,
    pub skill_up: SkillUpReport,
}

/// Plantable garden bed placed on a Player House estate or Clan/Guild Hall grounds (Locked 1A).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EstateGardenPlot {
    pub plot_id: String,
    pub owner_id: String,
    pub owner_kind: EstatePlotOwnerKind,
    pub planted: Option<PlantedCropState>,
}

impl EstateGardenPlot {
    /// Creates an empty plantable garden plot for a Player House or Guild Hall.
    pub fn new(
        plot_id: impl Into<String>,
        owner_id: impl Into<String>,
        owner_kind: EstatePlotOwnerKind,
    ) -> Self {
        Self {
            plot_id: plot_id.into(),
            owner_id: owner_id.into(),
            owner_kind,
            planted: None,
        }
    }

    /// Plants `seed` at `now_sec` after enforcing `GardenerTunics` + `PruningTrowel`.
    pub fn plant_seed(
        &mut self,
        seed: GardenSeedKind,
        now_sec: f64,
        professions: &mut CharacterProfessions,
        loadout: &EquippedLoadout,
    ) -> Result<(), WorldGatherError> {
        loadout.validate_for(ProfessionKind::Gardening)?;
        if let Some(existing) = &self.planted {
            return Err(WorldGatherError::PlotOccupied {
                plot_id: self.plot_id.clone(),
                seed: existing.seed,
            });
        }
        professions.learn_profession(ProfessionKind::Gardening);
        self.planted = Some(PlantedCropState {
            seed,
            planted_at_sec: now_sec,
            growth_duration_sec: seed.growth_duration_sec(),
        });
        Ok(())
    }

    /// Remaining growth time in seconds (`0.0` if empty or ready to harvest).
    pub fn remaining_growth_sec(&self, now_sec: f64) -> f64 {
        let Some(crop) = &self.planted else {
            return 0.0;
        };
        (crop.planted_at_sec + crop.growth_duration_sec - now_sec).max(0.0)
    }

    /// Returns `true` if a planted crop has finished growing at `now_sec`.
    pub fn is_ready_at(&self, now_sec: f64) -> bool {
        self.planted.is_some() && self.remaining_growth_sec(now_sec) <= 0.0
    }

    /// Tends and harvests a matured estate crop, yielding abundant base produce AND bonus
    /// higher-tier cultivated crops feeding BOTH **Apothecary** and **Cooking**.
    pub fn tend_and_harvest(
        &mut self,
        now_sec: f64,
        professions: &mut CharacterProfessions,
        loadout: &EquippedLoadout,
    ) -> Result<GardenHarvestOutcome, WorldGatherError> {
        loadout.validate_for(ProfessionKind::Gardening)?;

        let Some(crop) = &self.planted else {
            return Err(WorldGatherError::PlotEmpty {
                plot_id: self.plot_id.clone(),
            });
        };

        let remaining = self.remaining_growth_sec(now_sec);
        if remaining > 0.0 {
            return Err(WorldGatherError::CropNotReady {
                plot_id: self.plot_id.clone(),
                remaining_sec: remaining,
            });
        }

        let seed = crop.seed;
        self.planted = None;

        // Guild Hall communal beds yield larger harvests than personal Player House beds.
        let (base_quantity, bonus_tier_quantity) = match self.owner_kind {
            EstatePlotOwnerKind::PlayerHouse => (4, 2),
            EstatePlotOwnerKind::GuildHall => (6, 3),
        };

        let xp_gained = seed.harvest_xp();
        let skill_up = professions.award_xp(ProfessionKind::Gardening, xp_gained);

        Ok(GardenHarvestOutcome {
            plot_id: self.plot_id.clone(),
            owner_kind: self.owner_kind,
            produce_kind: seed.produce_kind(),
            base_item_id: seed.base_crop_item_id().to_string(),
            base_quantity,
            bonus_tier_item_id: seed.bonus_tier_crop_item_id().to_string(),
            bonus_tier_quantity,
            xp_gained,
            skill_up,
        })
    }
}
