//! 4-Path Level 1–60 Progression System for **Fate of the Future (World of Veldris)**.
//!
//! Guarantees that players can level all the way from **Level 1 to Level 60** purely through
//! any single pillar—or by freely blending all four across Veldris's 40 villages, 9 racial
//! homelands, 7 launch castle-cities, conifer forests, deep mines, taverns, and borderlands:
//!
//! 1. [`LevelingPathKind::LivingTownCampaign`] — GTA × SWTOR living-town storylines.
//! 2. [`LevelingPathKind::WildernessGrindAndDungeons`] — Classic *Lineage 2* open-world monster
//!    hunting camps, party-buff grinding, and contested elite strongholds.
//! 3. [`LevelingPathKind::ArtisanTradeFrontier`] — Universal Mining, Lumberjacking, Blacksmithing,
//!    Skinning/Leatherworking, Weaving, Cardsmithing, and risk-reward caravan escorts.
//! 4. [`LevelingPathKind::ContestedPvpAndTavern`] — Open-world border skirmishes, Castle Sieges,
//!    Conquerable Guild Hall campaigns, and ranked Tavern Mini-Games (16-player Cards, 5v5 Lane
//!    Battle, 6v6 Medieval Skirmish).

use crate::branching::{ROLE_BRANCH_MAX_LEVEL, ROLE_BRANCH_MIN_LEVEL};
use serde::{Deserialize, Serialize};

/// Starting level for all newly created characters.
pub const MIN_PLAYER_LEVEL: u8 = 1;
/// Launch maximum character level in **Fate of the Future (World of Veldris)** per `DESIGN.md`.
pub const MAX_PLAYER_LEVEL: u8 = 60;

/// The 4 distinct, mutually compatible ways to level from Level 1 to Level 60.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum LevelingPathKind {
    /// GTA × SWTOR living-town storylines across 40 villages & 7 launch castle-cities.
    LivingTownCampaign,
    /// Classic *Lineage 2* open-world monster hunting camps, party buff grinding & contested elite strongholds.
    WildernessGrindAndDungeons,
    /// Universal Mining, Lumberjacking in vast conifer forests, Blacksmithing, Skinning/Leatherworking,
    /// Weaving, Cardsmithing & risk-reward caravan escorts.
    ArtisanTradeFrontier,
    /// Open-world border skirmishes, Castle Siege participation, Conquerable Guild Hall campaigns
    /// & ranked Tavern Mini-Games (16-player Cards, 5v5 Lane Battle, 6v6 Medieval Skirmish).
    ContestedPvpAndTavern,
}

impl LevelingPathKind {
    /// All 4 launch leveling paths in canonical index order.
    pub const fn all() -> [LevelingPathKind; 4] {
        [
            Self::LivingTownCampaign,
            Self::WildernessGrindAndDungeons,
            Self::ArtisanTradeFrontier,
            Self::ContestedPvpAndTavern,
        ]
    }

    /// Canonical array index (`0..4`) used in [`LevelingProgress::xp_by_path`].
    pub const fn index(self) -> usize {
        match self {
            Self::LivingTownCampaign => 0,
            Self::WildernessGrindAndDungeons => 1,
            Self::ArtisanTradeFrontier => 2,
            Self::ContestedPvpAndTavern => 3,
        }
    }

    /// Converts a canonical index (`0..4`) back into a [`LevelingPathKind`].
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::LivingTownCampaign),
            1 => Some(Self::WildernessGrindAndDungeons),
            2 => Some(Self::ArtisanTradeFrontier),
            3 => Some(Self::ContestedPvpAndTavern),
            _ => None,
        }
    }

    /// Human-readable title shown in journals, NPC menus, and character sheets.
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::LivingTownCampaign => "Living Town Campaign",
            Self::WildernessGrindAndDungeons => "Wilderness Grind & Dungeons",
            Self::ArtisanTradeFrontier => "Artisan Trade Frontier",
            Self::ContestedPvpAndTavern => "Contested PvP & Tavern Leagues",
        }
    }

    /// Short flavor summary of the path's core Lv. 1–60 identity.
    pub const fn summary(self) -> &'static str {
        match self {
            Self::LivingTownCampaign => {
                "GTA x SWTOR living-town stories across 40 villages and 7 launch castle-cities."
            }
            Self::WildernessGrindAndDungeons => {
                "Classic Lineage 2 open-world monster camps, party-buff grinding, and contested elite strongholds."
            }
            Self::ArtisanTradeFrontier => {
                "Universal Mining, conifer Lumberjacking, Blacksmithing, Leatherworking, Weaving, Cardsmithing, and caravan escorts."
            }
            Self::ContestedPvpAndTavern => {
                "Border skirmishes, Castle Sieges, Conquerable Guild Halls, and ranked Tavern Mini-Games (16p Cards, 5v5 Lane, 6v6 Skirmish)."
            }
        }
    }
}

/// A regional progression bracket route (one of 5 brackets spanning Lv. 1–60) for a given path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelBracketRoute {
    pub id: String,
    pub path: LevelingPathKind,
    pub min_level: u8,
    pub max_level: u8,
    pub bracket_title: String,
    pub region_name: String,
    pub hub_settlement: String,
    pub primary_activity: String,
    pub activity_loop: String,
    pub suggested_xp_per_clear: u64,
}

impl LevelBracketRoute {
    /// Returns `true` if `level` falls inside this bracket's inclusive range.
    pub const fn contains_level(&self, level: u8) -> bool {
        level >= self.min_level && level <= self.max_level
    }
}

/// Returns all 5 regional progression brackets (`1..=14`, `15..=24`, `25..=39`, `40..=50`, `51..=60`)
/// tailored specifically to `kind` (20 distinct zones/loops across all 4 paths).
pub fn routes_for_path(kind: LevelingPathKind) -> Vec<LevelBracketRoute> {
    match kind {
        LevelingPathKind::LivingTownCampaign => vec![
            LevelBracketRoute {
                id: "campaign_b1_homelands".into(),
                path: kind,
                min_level: 1,
                max_level: 14,
                bracket_title: "Racial Villages & 50% Cities".into(),
                region_name: "Nine Racial Homelands (Alderwatch to Mournhaven)".into(),
                hub_settlement: "Racial Starting Villages & 50%-Scale Racial Cities".into(),
                primary_activity: "Civic Crisis & Village Defense Arcs".into(),
                activity_loop: "Resolve handcrafted multi-stage village crises, escort local artisans, and uncover 5,000-year regional lore without fetch-chore busywork.".into(),
                suggested_xp_per_clear: 1_500,
            },
            LevelBracketRoute {
                id: "campaign_b2_valenford".into(),
                path: kind,
                min_level: 15,
                max_level: 24,
                bracket_title: "Valenford/Highspire 100% Hub + Role Narrowing".into(),
                region_name: "Golden River Valley & Valenford Crossroads".into(),
                hub_settlement: "Valenford (Highspire Citadel)".into(),
                primary_activity: "Living-Town Reconstruction & Role Narrowing Trials".into(),
                activity_loop: "Rebuild river bridges, drill River-Gate militia, break the Velvet-Pin burglary ring, and lock in Tank/DPS/Heals role narrowing organically.".into(),
                suggested_xp_per_clear: 4_200,
            },
            LevelBracketRoute {
                id: "campaign_b3_mid_realms".into(),
                path: kind,
                min_level: 25,
                max_level: 39,
                bracket_title: "Durnwick/Solmere/Elowen Reach".into(),
                region_name: "Redridge Crags, Sunvault Canyons & Elowen Mist-Forest".into(),
                hub_settlement: "Durnwick, Solmere & Elowen Reach".into(),
                primary_activity: "Regional Charter Campaigns & 2nd Class Storylines".into(),
                activity_loop: "Secure mountain ore roads, mediate oasis bazaar conspiracies, restore ancient lantern-bridges, and complete race-specific class specialization arcs.".into(),
                suggested_xp_per_clear: 12_500,
            },
            LevelBracketRoute {
                id: "campaign_b4_outer_cities".into(),
                path: kind,
                min_level: 40,
                max_level: 50,
                bracket_title: "Blackwater/Lyrhaven/Oakhaven".into(),
                region_name: "Ashencrown Basalt Coast, Mirrorwater Isles & Amber Plains".into(),
                hub_settlement: "Blackwater Crossing, Lyrhaven & Oakhaven".into(),
                primary_activity: "Seven-City Political & Maritime Storylines".into(),
                activity_loop: "Expose coastal corsair syndicates, arbitrate Lyrhaven arcane-guild feuds, and defend Oakhaven horse-lord estates to raise regional prosperity.".into(),
                suggested_xp_per_clear: 28_000,
            },
            LevelBracketRoute {
                id: "campaign_b5_borderlands".into(),
                path: kind,
                min_level: 51,
                max_level: 60,
                bracket_title: "Contested Borderlands & Olympiad Prep".into(),
                region_name: "Ten-Castle Diplomatic Frontier & Olympiad Halls".into(),
                hub_settlement: "Highspire Grand Chancery & Frontier Outposts".into(),
                primary_activity: "Class Mastery Capstones & Ancient Lore Chains".into(),
                activity_loop: "Follow multi-volume Lore Book clues across all 7 launch castle territories and complete Lv. 55-60 Class Mastery sagas for Olympiad eligibility.".into(),
                suggested_xp_per_clear: 55_000,
            },
        ],
        LevelingPathKind::WildernessGrindAndDungeons => vec![
            LevelBracketRoute {
                id: "grind_b1_outskirts".into(),
                path: kind,
                min_level: 1,
                max_level: 14,
                bracket_title: "Racial Villages & 50% Cities".into(),
                region_name: "Homeland Wilds & Shattered Quarry Camps".into(),
                hub_settlement: "Alderwatch, Silverglade & Deepanvil Outskirts".into(),
                primary_activity: "Open-World Monster Hunting Camps".into(),
                activity_loop: "Chain-pull classic Lineage 2 open-world beast, goblin, and crypt-stalker camps solo or in small buff parties for steady XP and starter drops.".into(),
                suggested_xp_per_clear: 1_400,
            },
            LevelBracketRoute {
                id: "grind_b2_valen_basin".into(),
                path: kind,
                min_level: 15,
                max_level: 24,
                bracket_title: "Valenford/Highspire 100% Hub + Role Narrowing".into(),
                region_name: "Valenford Aqueduct Depths & Timberwatch Hollows".into(),
                hub_settlement: "Valenford Hunter's Gate".into(),
                primary_activity: "Party-Buff Grinding & Starter Aqueduct Delves".into(),
                activity_loop: "Form multi-racial buff parties (Blade-Cantor hymns, Shadow-Dancer dances, mystic wards) to clear dense bandit redoubts and subterranean sluice dungeons.".into(),
                suggested_xp_per_clear: 4_500,
            },
            LevelBracketRoute {
                id: "grind_b3_deep_shafts".into(),
                path: kind,
                min_level: 25,
                max_level: 39,
                bracket_title: "Durnwick/Solmere/Elowen Reach".into(),
                region_name: "Ironhollow Deep Shafts, Sun-Glass Ravines & Sunken Ruins".into(),
                hub_settlement: "Durnwick Crag Watch & Elowen Canopy Camp".into(),
                primary_activity: "Contested Multi-Wing Dungeons & Elite Packs".into(),
                activity_loop: "Hold high-yield dungeon rooms and open-world elite hunting fields against both dungeon bosses and rival grinding parties.".into(),
                suggested_xp_per_clear: 13_500,
            },
            LevelBracketRoute {
                id: "grind_b4_strongholds".into(),
                path: kind,
                min_level: 40,
                max_level: 50,
                bracket_title: "Blackwater/Lyrhaven/Oakhaven".into(),
                region_name: "Ashencrown Sea-Caves, Mirrorwater Catacombs & Redstone Barrows".into(),
                hub_settlement: "Blackwater Lighthouse Wharf & Lyrhaven Causeway".into(),
                primary_activity: "AoE Party Pull Strongholds & Nocturnal Elites".into(),
                activity_loop: "Run disciplined Tank-pull, Healer-sustain, and elemental AoE camp rotations through contested coastal caverns and undead barrow complexes.".into(),
                suggested_xp_per_clear: 30_000,
            },
            LevelBracketRoute {
                id: "grind_b5_rift_citadels".into(),
                path: kind,
                min_level: 51,
                max_level: 60,
                bracket_title: "Contested Borderlands & Olympiad Prep".into(),
                region_name: "Obsidian Rift Sanctums & Borderland World-Boss Grounds".into(),
                hub_settlement: "Contested Borderland War-Camps".into(),
                primary_activity: "Endgame Contested Elite Strongholds & Raid Camps".into(),
                activity_loop: "Farm apex open-world elite strongholds and contested world bosses with full guild parties to cap Lv. 60 and gear for Olympiad and Castle Sieges.".into(),
                suggested_xp_per_clear: 60_000,
            },
        ],
        LevelingPathKind::ArtisanTradeFrontier => vec![
            LevelBracketRoute {
                id: "artisan_b1_homeland_seams".into(),
                path: kind,
                min_level: 1,
                max_level: 14,
                bracket_title: "Racial Villages & 50% Cities".into(),
                region_name: "Copper Seam Outcrops & Young Pine Groves".into(),
                hub_settlement: "Racial Forge-Yards & Village Sawmills".into(),
                primary_activity: "Starter Universal Gathering & Common Crafting".into(),
                activity_loop: "Equip Miner's Outfit, Lumberjack Gear, Skinner's Knife, Weaver's Robes, or Cardsmith Apron to mine copper, fell young pine, tan starter hides, and inscribe Common cards.".into(),
                suggested_xp_per_clear: 1_350,
            },
            LevelBracketRoute {
                id: "artisan_b2_timberwatch".into(),
                path: kind,
                min_level: 15,
                max_level: 24,
                bracket_title: "Valenford/Highspire 100% Hub + Role Narrowing".into(),
                region_name: "Timberwatch Conifer Forests & Valenford River-Port".into(),
                hub_settlement: "Valenford Auction Square & Timberwatch Camp".into(),
                primary_activity: "Highland Fir Logging, Blacksmithing & River Convoys".into(),
                activity_loop: "Fell towering Highland Fir and Oak with replanting bonuses, forge Valenford civic steel, weave canvas, inscribe Uncommon cards, and escort taxed market carts.".into(),
                suggested_xp_per_clear: 4_000,
            },
            LevelBracketRoute {
                id: "artisan_b3_redridge_trade".into(),
                path: kind,
                min_level: 25,
                max_level: 39,
                bracket_title: "Durnwick/Solmere/Elowen Reach".into(),
                region_name: "Durgan's Shaft Mines, Solmere Silk Terraces & Elowen Yew Woods".into(),
                hub_settlement: "Durnwick Forges & Solmere Bazaar".into(),
                primary_activity: "High-Risk Ore Runs (+35% Uniform Vulnerability) & Silk Trade".into(),
                activity_loop: "Mine Durnwick high-carbon iron and harvest Mountain Yew under +35% PvP uniform vulnerability, spin Sun-Silk, and run escorted inter-city caravans.".into(),
                suggested_xp_per_clear: 13_000,
            },
            LevelBracketRoute {
                id: "artisan_b4_master_guilds".into(),
                path: kind,
                min_level: 40,
                max_level: 50,
                bracket_title: "Blackwater/Lyrhaven/Oakhaven".into(),
                region_name: "Blackwater Basalt Quarries, Lyrhaven Loom-Isles & Oakhaven Tanneries".into(),
                hub_settlement: "Lyrhaven Canal Quays & Oakhaven Grand Stables".into(),
                primary_activity: "Darksteel Smithing, Estate Carpentry & Tax-Arbitrage Caravans".into(),
                activity_loop: "Smelt Darksteel, weave Sight-Thread, craft Rare Chronicles cards and 150-volume Lore-Bookshelves, and profit from castle tax differentials across routes.".into(),
                suggested_xp_per_clear: 29_000,
            },
            LevelBracketRoute {
                id: "artisan_b5_ironwood_mithril".into(),
                path: kind,
                min_level: 51,
                max_level: 60,
                bracket_title: "Contested Borderlands & Olympiad Prep".into(),
                region_name: "Deep-Vein Mithril Crags & 30-Pace Ancient Ironwood Frontier".into(),
                hub_settlement: "Borderland Guild Supply Depots".into(),
                primary_activity: "4-Lumberjack Ironwood Crews, Mithril Forging & Siege Convoys".into(),
                activity_loop: "Coordinate 4-lumberjack Ancient Ironwood teams (+40% chop speed), forge Mithril siege rams and Epic/Mythic cards, and escort high-value war caravans to Lv. 60.".into(),
                suggested_xp_per_clear: 58_000,
            },
        ],
        LevelingPathKind::ContestedPvpAndTavern => vec![
            LevelBracketRoute {
                id: "pvp_tavern_b1_inn_tables".into(),
                path: kind,
                min_level: 1,
                max_level: 14,
                bracket_title: "Racial Villages & 50% Cities".into(),
                region_name: "Racial Taverns, Inns & Village Sparring Rings".into(),
                hub_settlement: "Homeland Inns & Proving Courtyards".into(),
                primary_activity: "Tavern Mini-Game Onboarding & Safe Sparring".into(),
                activity_loop: "Discover Chronicles of Veldris (16p Cards), War-Table (5v5 Lane), and Redtusk Proving Grounds (6v6 Medieval Skirmish) from innkeepers and climb early ELO.".into(),
                suggested_xp_per_clear: 1_450,
            },
            LevelBracketRoute {
                id: "pvp_tavern_b2_gilded_stag".into(),
                path: kind,
                min_level: 15,
                max_level: 24,
                bracket_title: "Valenford/Highspire 100% Hub + Role Narrowing".into(),
                region_name: "The Gilded Stag Tavern & Valenford River-Borders".into(),
                hub_settlement: "The Gilded Stag Tavern (Valenford)".into(),
                primary_activity: "Ranked 5000-ELO Tavern Brackets & Road Skirmishes".into(),
                activity_loop: "Compete in ranked 16-player Card brackets, 5v5 Lane Battles, and 6v6 Bow/Spear Skirmishes while contesting Purple-flag river-border patrols.".into(),
                suggested_xp_per_clear: 4_300,
            },
            LevelBracketRoute {
                id: "pvp_tavern_b3_guild_halls".into(),
                path: kind,
                min_level: 25,
                max_level: 39,
                bracket_title: "Durnwick/Solmere/Elowen Reach".into(),
                region_name: "Anvil & Flagon, Sun-Arch Caravanserai & Contested Mine Passes".into(),
                hub_settlement: "Durnwick, Solmere & Elowen Taverns".into(),
                primary_activity: "Conquerable Guild Hall Clashes & Gilded-Tier Tavern Matches".into(),
                activity_loop: "Ambush or defend Redridge ore convoys, fight monthly Conquerable Guild Hall campaigns, and push toward Gilded Tavern ELO ranks.".into(),
                suggested_xp_per_clear: 13_200,
            },
            LevelBracketRoute {
                id: "pvp_tavern_b4_guild_wars".into(),
                path: kind,
                min_level: 40,
                max_level: 50,
                bracket_title: "Blackwater/Lyrhaven/Oakhaven".into(),
                region_name: "Blackwater Corsair Cliffs, Lyrhaven Bridges & Oakhaven Steppes".into(),
                hub_settlement: "Ashencrown, Mirrorwater & Redstone Frontlines".into(),
                primary_activity: "Declared Guild Wars, Estate Heist Defense & Mythril Leagues".into(),
                activity_loop: "Engage in Karma-free declared Guild Wars, hunt chaotic Red PK bounties, guard player estates from stealth burglars, and compete in Mythril Tavern queues.".into(),
                suggested_xp_per_clear: 29_500,
            },
            LevelBracketRoute {
                id: "pvp_tavern_b5_sieges_olympiad".into(),
                path: kind,
                min_level: 51,
                max_level: 60,
                bracket_title: "Contested Borderlands & Olympiad Prep".into(),
                region_name: "Seven-Castle Siege Fields & Grand Olympiad Arena".into(),
                hub_settlement: "Highspire Siege Staging & Olympiad Colosseum".into(),
                primary_activity: "Bi-Weekly Castle Sieges, Sovereign Tavern Finals & Olympiad Bouts".into(),
                activity_loop: "Storm or defend the 7 launch castles during weekend siege windows, claim Sovereign Tavern crowns, and battle class rivals for Olympiad Hero status.".into(),
                suggested_xp_per_clear: 62_000,
            },
        ],
    }
}

/// Returns all 20 distinct Lv. 1–60 regional routes across all 4 leveling paths.
pub fn all_leveling_routes() -> Vec<LevelBracketRoute> {
    let mut routes = Vec::with_capacity(20);
    for path in LevelingPathKind::all() {
        routes.extend(routes_for_path(path));
    }
    routes
}

/// Returns the regional route for `kind` matching `level` (clamped cleanly to `1..=60`).
pub fn route_for_level(kind: LevelingPathKind, level: u8) -> LevelBracketRoute {
    let clamped = level.clamp(MIN_PLAYER_LEVEL, MAX_PLAYER_LEVEL);
    routes_for_path(kind)
        .into_iter()
        .find(|route| route.contains_level(clamped))
        .expect("every leveling path covers levels 1..=60 without gaps")
}

/// Incremental XP required to step from `from_level` to `from_level + 1`.
///
/// Uses a smooth quadratic escalation calibrated directly to Veldris's Lv. 5–19 living-town
/// quest rewards (`1,200`–`4,100` XP) and scaling cleanly up to Level 60 (`~3.49M` total XP).
pub const fn xp_step_for_level(from_level: u8) -> u64 {
    if from_level < MIN_PLAYER_LEVEL || from_level >= MAX_PLAYER_LEVEL {
        return 0;
    }
    let k = (from_level - 1) as u64;
    1_000 + 250 * k + 45 * k * k
}

/// Cumulative total XP required to reach `level` (`1..=60`).
///
/// - Level 1 requires `0` XP.
/// - Strictly increasing for every level `1..=60`.
/// - Values above [`MAX_PLAYER_LEVEL`] clamp to the Level 60 total threshold.
pub const fn xp_required_to_reach_level(level: u8) -> u64 {
    if level <= MIN_PLAYER_LEVEL {
        return 0;
    }
    let target = if level > MAX_PLAYER_LEVEL {
        MAX_PLAYER_LEVEL
    } else {
        level
    };
    let mut total = 0u64;
    let mut cur = MIN_PLAYER_LEVEL;
    while cur < target {
        total += xp_step_for_level(cur);
        cur += 1;
    }
    total
}

/// Summary returned whenever XP is awarded via [`LevelingProgress::award_xp`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelUpSummary {
    pub path: LevelingPathKind,
    pub xp_awarded: u64,
    pub level_before: u8,
    pub level_after: u8,
    pub levels_gained: u8,
    pub total_xp: u64,
    pub reached_max_level: bool,
    pub entered_role_branch_window: bool,
}

/// Authoritative Lv. 1–60 progression ledger tracking total XP and per-path XP contributions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelingProgress {
    pub level: u8,
    pub total_xp: u64,
    pub xp_by_path: [u64; 4],
}

impl Default for LevelingProgress {
    fn default() -> Self {
        Self::new()
    }
}

impl LevelingProgress {
    /// Creates a fresh Level 1 character with zero XP across all 4 leveling paths.
    pub const fn new() -> Self {
        Self {
            level: MIN_PLAYER_LEVEL,
            total_xp: 0,
            xp_by_path: [0; 4],
        }
    }

    /// Initializes a character directly at `level` (`1..=60`) with matching baseline cumulative XP.
    pub const fn at_level(level: u8) -> Self {
        let clamped = if level < MIN_PLAYER_LEVEL {
            MIN_PLAYER_LEVEL
        } else if level > MAX_PLAYER_LEVEL {
            MAX_PLAYER_LEVEL
        } else {
            level
        };
        Self {
            level: clamped,
            total_xp: xp_required_to_reach_level(clamped),
            xp_by_path: [0; 4],
        }
    }

    /// Awards `amount` XP credited to `path`, advancing `level` smoothly up to [`MAX_PLAYER_LEVEL`].
    pub fn award_xp(&mut self, path: LevelingPathKind, amount: u64) -> LevelUpSummary {
        let level_before = self.level;
        self.total_xp = self.total_xp.saturating_add(amount);
        self.xp_by_path[path.index()] = self.xp_by_path[path.index()].saturating_add(amount);

        while self.level < MAX_PLAYER_LEVEL
            && self.total_xp >= xp_required_to_reach_level(self.level + 1)
        {
            self.level += 1;
        }

        let level_after = self.level;
        let branch_min = ROLE_BRANCH_MIN_LEVEL as u8;
        let branch_max = ROLE_BRANCH_MAX_LEVEL as u8;
        let entered_role_branch_window =
            level_before < branch_min && level_after >= branch_min && level_after <= branch_max;

        LevelUpSummary {
            path,
            xp_awarded: amount,
            level_before,
            level_after,
            levels_gained: level_after - level_before,
            total_xp: self.total_xp,
            reached_max_level: level_before < MAX_PLAYER_LEVEL && level_after == MAX_PLAYER_LEVEL,
            entered_role_branch_window,
        }
    }

    /// Returns total XP earned through a specific [`LevelingPathKind`].
    pub const fn xp_for_path(&self, path: LevelingPathKind) -> u64 {
        self.xp_by_path[path.index()]
    }

    /// Returns the fraction (`0.0..=1.0`) of attributed path XP earned via `path`.
    pub fn path_share(&self, path: LevelingPathKind) -> f32 {
        let attributed: u64 = self.xp_by_path.iter().sum();
        if attributed == 0 {
            return 0.0;
        }
        self.xp_by_path[path.index()] as f32 / attributed as f32
    }

    /// Returns the path that contributed the most XP so far, or `None` if no path XP was awarded.
    pub fn dominant_path(&self) -> Option<LevelingPathKind> {
        let attributed: u64 = self.xp_by_path.iter().sum();
        if attributed == 0 {
            return None;
        }
        LevelingPathKind::all()
            .into_iter()
            .max_by_key(|&path| self.xp_by_path[path.index()])
    }

    /// Returns `true` once the character reaches [`MAX_PLAYER_LEVEL`] (Level 60).
    pub const fn is_max_level(&self) -> bool {
        self.level >= MAX_PLAYER_LEVEL
    }

    /// Remaining XP required to reach the next level (`0` when already at Level 60).
    pub const fn xp_to_next_level(&self) -> u64 {
        if self.level >= MAX_PLAYER_LEVEL {
            return 0;
        }
        let next_threshold = xp_required_to_reach_level(self.level + 1);
        next_threshold.saturating_sub(self.total_xp)
    }

    /// Fractional progress (`0.0..=1.0`) within the current level (`1.0` at Level 60).
    pub fn current_level_progress_ratio(&self) -> f32 {
        if self.level >= MAX_PLAYER_LEVEL {
            return 1.0;
        }
        let floor = xp_required_to_reach_level(self.level);
        let span = xp_step_for_level(self.level);
        if span == 0 {
            return 1.0;
        }
        let into_level = self.total_xp.saturating_sub(floor).min(span);
        into_level as f32 / span as f32
    }

    /// Returns the recommended regional bracket route for `path` at the player's current level.
    pub fn active_route(&self, path: LevelingPathKind) -> LevelBracketRoute {
        route_for_level(path, self.level)
    }

    /// Returns all 4 regional bracket routes (one per path) matching the player's current level.
    pub fn active_routes_all_paths(&self) -> [LevelBracketRoute; 4] {
        [
            route_for_level(LevelingPathKind::LivingTownCampaign, self.level),
            route_for_level(LevelingPathKind::WildernessGrindAndDungeons, self.level),
            route_for_level(LevelingPathKind::ArtisanTradeFrontier, self.level),
            route_for_level(LevelingPathKind::ContestedPvpAndTavern, self.level),
        ]
    }
}
