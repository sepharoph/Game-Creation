//! ELO Rating-Unlocked Cosmetic Skins for Veldris Tavern Games (Zero Pay-to-Win).
//!
//! Rewards competitive ladder progression across **5v5 Lane Battle** (Dota/LoL-style
//! hero cosmetics) and **6v6 Medieval Skirmish** (period-correct medieval weapon skins
//! for Longbow, Heavy Crossbow, Throwing Javelin, Buckler & Short Sword, and Twin Daggers,
//! plus ranger/archer/sentinel armor cosmetics — strictly ZERO firearms).
//!
//! Every skin enforces `stat_bonus_zero == true` (purely visual prestige) and unlocks
//! permanently once a player's `peak_elo` reaches the ranked tier milestone (`5000`,
//! `5400`, `5800`, `6200`).

use crate::elo::{PlayerTavernRatings, RankTier, TavernGameKind};
use crate::skirmish::MedievalWeapon;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;

/// Peak ELO milestone for Tier 4 (Silver) cosmetic unlocks.
pub const ELO_MILESTONE_SILVER: i32 = 5000;

/// Peak ELO milestone for Tier 5 (Gilded) cosmetic unlocks.
pub const ELO_MILESTONE_GILDED: i32 = 5400;

/// Peak ELO milestone for Tier 6 (Mythril) cosmetic unlocks.
pub const ELO_MILESTONE_MYTHRIL: i32 = 5800;

/// Peak ELO milestone for Tier 7 (Sovereign) cosmetic unlocks.
pub const ELO_MILESTONE_SOVEREIGN: i32 = 6200;

/// Canonical ranked ELO milestones that award permanent cosmetic skins.
pub const SKIN_ELO_MILESTONES: [i32; 4] = [
    ELO_MILESTONE_SILVER,
    ELO_MILESTONE_GILDED,
    ELO_MILESTONE_MYTHRIL,
    ELO_MILESTONE_SOVEREIGN,
];

/// Hard invariant guaranteeing every rating-unlocked skin grants zero combat stat bonuses.
pub const COSMETICS_ZERO_STAT_BONUS: bool = true;

/// Visual slot category for ELO-unlocked Tavern mini-game cosmetics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SkinCategory {
    /// 5v5 Lane Battle (Dota/LoL-style) hero cosmetic appearance.
    LaneHeroSkin,
    /// 6v6 Medieval Skirmish weapon appearance (Longbow, Crossbow, Javelin, Buckler/ShortSword,
    /// Twin Daggers — zero firearms).
    SkirmishWeaponSkin,
    /// 6v6 Medieval Skirmish player armor/cloak appearance (ranger, archer, sentinel).
    SkirmishPlayerSkin,
}

impl SkinCategory {
    /// Returns the Tavern game mode that owns this cosmetic category.
    pub const fn expected_game(self) -> TavernGameKind {
        match self {
            Self::LaneHeroSkin => TavernGameKind::LaneBattle5v5,
            Self::SkirmishWeaponSkin | Self::SkirmishPlayerSkin => {
                TavernGameKind::MedievalSkirmish6v6
            }
        }
    }
}

/// Immutable definition of a strictly cosmetic, rating-unlocked skin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RatingSkinDef {
    pub skin_id: String,
    pub display_name: String,
    pub game: TavernGameKind,
    pub category: SkinCategory,
    /// Target hero ID when `category == SkinCategory::LaneHeroSkin`.
    pub hero_target: Option<String>,
    /// Target medieval weapon when `category == SkinCategory::SkirmishWeaponSkin` (never a firearm).
    pub weapon_target: Option<MedievalWeapon>,
    /// Peak ELO milestone required to permanently unlock this cosmetic (`5000`, `5400`, `5800`, `6200`).
    pub required_elo: i32,
    /// Strictly `true` — guarantees zero HP, damage, armor, or speed bonuses (zero pay-to-win).
    pub stat_bonus_zero: bool,
    pub lore_caption: String,
}

impl RatingSkinDef {
    /// Returns the `RankTier` associated with `required_elo`.
    pub const fn required_tier(&self) -> RankTier {
        RankTier::from_elo(self.required_elo)
    }

    /// Returns `true` when this skin satisfies the zero-stat-bonus cosmetic guarantee.
    pub const fn is_strictly_cosmetic(&self) -> bool {
        self.stat_bonus_zero
    }

    /// Validates skin invariants (non-empty IDs, zero stat bonus, game/category alignment, zero firearms).
    pub fn validate(&self) -> Result<(), SkinError> {
        if self.skin_id.trim().is_empty() {
            return Err(SkinError::InvalidSkinDefinition {
                skin_id: self.skin_id.clone(),
                reason: "skin_id cannot be empty".to_string(),
            });
        }
        if self.display_name.trim().is_empty() {
            return Err(SkinError::InvalidSkinDefinition {
                skin_id: self.skin_id.clone(),
                reason: "display_name cannot be empty".to_string(),
            });
        }
        if !self.stat_bonus_zero {
            return Err(SkinError::InvalidSkinDefinition {
                skin_id: self.skin_id.clone(),
                reason: "rating skins must have stat_bonus_zero == true (zero pay-to-win)"
                    .to_string(),
            });
        }
        if self.game != self.category.expected_game() {
            return Err(SkinError::InvalidSkinDefinition {
                skin_id: self.skin_id.clone(),
                reason: format!(
                    "game {:?} does not match category {:?} (expected {:?})",
                    self.game,
                    self.category,
                    self.category.expected_game()
                ),
            });
        }
        if self.category == SkinCategory::SkirmishWeaponSkin {
            match self.weapon_target {
                Some(weapon) => {
                    if weapon.is_firearm() || !weapon.is_period_medieval() {
                        return Err(SkinError::InvalidSkinDefinition {
                            skin_id: self.skin_id.clone(),
                            reason: "skirmish weapon skins must target strictly medieval weapons"
                                .to_string(),
                        });
                    }
                    if weapon.spec().is_utility_smoke {
                        return Err(SkinError::InvalidSkinDefinition {
                            skin_id: self.skin_id.clone(),
                            reason: "skirmish weapon skins must target combat weapons, not utility flasks"
                                .to_string(),
                        });
                    }
                }
                None => {
                    return Err(SkinError::InvalidSkinDefinition {
                        skin_id: self.skin_id.clone(),
                        reason: "SkirmishWeaponSkin requires a medieval weapon_target".to_string(),
                    });
                }
            }
        }
        Ok(())
    }
}

/// Errors produced when validating, unlocking, or equipping cosmetic rating skins.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SkinError {
    #[error("unknown rating skin '{0}'")]
    UnknownSkin(String),
    #[error("player '{player_id}' does not own rating skin '{skin_id}'")]
    SkinNotOwned { player_id: String, skin_id: String },
    #[error("skin '{skin_id}' belongs to category {actual:?}, expected {expected:?}")]
    WrongSkinCategory {
        skin_id: String,
        expected: SkinCategory,
        actual: SkinCategory,
    },
    #[error("invalid skin definition for '{skin_id}': {reason}")]
    InvalidSkinDefinition { skin_id: String, reason: String },
}

fn lane_hero_skin(
    skin_id: &str,
    display_name: &str,
    hero_target: &str,
    required_elo: i32,
    lore_caption: &str,
) -> RatingSkinDef {
    RatingSkinDef {
        skin_id: skin_id.to_string(),
        display_name: display_name.to_string(),
        game: TavernGameKind::LaneBattle5v5,
        category: SkinCategory::LaneHeroSkin,
        hero_target: Some(hero_target.to_string()),
        weapon_target: None,
        required_elo,
        stat_bonus_zero: COSMETICS_ZERO_STAT_BONUS,
        lore_caption: lore_caption.to_string(),
    }
}

fn skirmish_weapon_skin(
    skin_id: &str,
    display_name: &str,
    weapon: MedievalWeapon,
    required_elo: i32,
    lore_caption: &str,
) -> RatingSkinDef {
    RatingSkinDef {
        skin_id: skin_id.to_string(),
        display_name: display_name.to_string(),
        game: TavernGameKind::MedievalSkirmish6v6,
        category: SkinCategory::SkirmishWeaponSkin,
        hero_target: None,
        weapon_target: Some(weapon),
        required_elo,
        stat_bonus_zero: COSMETICS_ZERO_STAT_BONUS,
        lore_caption: lore_caption.to_string(),
    }
}

fn skirmish_player_skin(
    skin_id: &str,
    display_name: &str,
    required_elo: i32,
    lore_caption: &str,
) -> RatingSkinDef {
    RatingSkinDef {
        skin_id: skin_id.to_string(),
        display_name: display_name.to_string(),
        game: TavernGameKind::MedievalSkirmish6v6,
        category: SkinCategory::SkirmishPlayerSkin,
        hero_target: None,
        weapon_target: None,
        required_elo,
        stat_bonus_zero: COSMETICS_ZERO_STAT_BONUS,
        lore_caption: lore_caption.to_string(),
    }
}

/// Complete zero-pay-to-win catalog of ELO rating-unlocked cosmetic skins for
/// 5v5 Lane Battle and 6v6 Medieval Skirmish across milestones `5000`, `5400`, `5800`, and `6200`.
pub fn veldris_rating_skin_catalog() -> Vec<RatingSkinDef> {
    vec![
        // =====================================================================
        // 5v5 LANE BATTLE — HERO COSMETIC SKINS (5000 / 5400 / 5800 / 6200)
        // =====================================================================
        lane_hero_skin(
            "lane_hero_silver_dawnblade",
            "Silver Commander Kaelen",
            "kaelen_dawnblade",
            ELO_MILESTONE_SILVER,
            "Burnished Alderwatch parade plate awarded upon reaching Silver Commander (5000 ELO).",
        ),
        lane_hero_skin(
            "lane_hero_gilded_frostweaver",
            "Golden Warlord Seraphina",
            "seraphina_frostweaver",
            ELO_MILESTONE_GILDED,
            "Sun-gilded Aelari weave unlocked by Golden Warlords (5400 ELO); zero spell power bonus.",
        ),
        lane_hero_skin(
            "lane_hero_mythril_galebow",
            "Mythril Strategos Lyra",
            "lyra_galebow",
            ELO_MILESTONE_MYTHRIL,
            "Deepanvil mythril-filigree mantle earned at Mythril Strategos (5800 ELO).",
        ),
        lane_hero_skin(
            "lane_hero_sovereign_shadowveil",
            "Sovereign General Vespera",
            "vespera_shadowveil",
            ELO_MILESTONE_SOVEREIGN,
            "Eclipse-silk regalia reserved exclusively for Sovereign Generals (6200 ELO).",
        ),
        // =====================================================================
        // 6v6 MEDIEVAL SKIRMISH — MEDIEVAL WEAPON SKINS (ZERO FIREARMS!)
        // =====================================================================
        skirmish_weapon_skin(
            "skirmish_wpn_silver_longbow",
            "Silver-Inlaid Yew Longbow",
            MedievalWeapon::Longbow,
            ELO_MILESTONE_SILVER,
            "Silver-nocked Veldris warbow earned at Silver Marksman (5000 ELO); identical draw stats.",
        ),
        skirmish_weapon_skin(
            "skirmish_wpn_silver_buckler_sword",
            "Silverwatch Buckler & Short Sword",
            MedievalWeapon::BucklerAndShortSword,
            ELO_MILESTONE_SILVER,
            "Engraved granite-gate crest on standard iron buckler and short blade (5000 ELO).",
        ),
        skirmish_weapon_skin(
            "skirmish_wpn_gilded_crossbow",
            "Gilded Steel-Prod Crossbow",
            MedievalWeapon::HeavyCrossbow,
            ELO_MILESTONE_GILDED,
            "Gold-chased heavy crossbow stock awarded to Gilded Deadeyes (5400 ELO).",
        ),
        skirmish_weapon_skin(
            "skirmish_wpn_gilded_javelin",
            "Gilded Winged Javelin",
            MedievalWeapon::ThrowingJavelin,
            ELO_MILESTONE_GILDED,
            "Laurel-etched throwing spear shaft unlocked at 5400 ELO; pure visual prestige.",
        ),
        skirmish_weapon_skin(
            "skirmish_wpn_mythril_daggers",
            "Mythril-Edged Twin Daggers",
            MedievalWeapon::TwinDaggers,
            ELO_MILESTONE_MYTHRIL,
            "Mirror-bright ceremonial blades unlocked at Mythril Longbow (5800 ELO).",
        ),
        skirmish_weapon_skin(
            "skirmish_wpn_mythril_longbow",
            "Mythril-Limbed War Longbow",
            MedievalWeapon::Longbow,
            ELO_MILESTONE_MYTHRIL,
            "Starlit mythril-trimmed yew bow reserved for 5800 ELO sharpshooters.",
        ),
        skirmish_weapon_skin(
            "skirmish_wpn_sovereign_crossbow",
            "Phantom Sovereign Arbalest",
            MedievalWeapon::HeavyCrossbow,
            ELO_MILESTONE_SOVEREIGN,
            "Obsidian-and-gold tournament arbalest unlocked at Phantom Sovereign (6200 ELO).",
        ),
        // =====================================================================
        // 6v6 MEDIEVAL SKIRMISH — RANGER / ARCHER / SENTINEL PLAYER ARMOR SKINS
        // =====================================================================
        skirmish_player_skin(
            "skirmish_plr_silver_ranger",
            "Silver Marksman Ranger Cloak",
            ELO_MILESTONE_SILVER,
            "Weathered silver-trimmed forest ranger hood and jerkin unlocked at 5000 ELO.",
        ),
        skirmish_player_skin(
            "skirmish_plr_gilded_archer",
            "Gilded Deadeye Archer Brigandine",
            ELO_MILESTONE_GILDED,
            "Brass-riveted tournament archer brigandine awarded at 5400 ELO.",
        ),
        skirmish_player_skin(
            "skirmish_plr_mythril_sentinel",
            "Mythril Sentinel Scale Armor",
            ELO_MILESTONE_MYTHRIL,
            "Ceremonial sentinel scale coat inlaid with silvered mythril links (5800 ELO).",
        ),
        skirmish_player_skin(
            "skirmish_plr_sovereign_warden",
            "Phantom Sovereign Citadel Regalia",
            ELO_MILESTONE_SOVEREIGN,
            "Crowned shadow-cloak and heraldic pauldrons of a 6200 ELO Phantom Sovereign.",
        ),
    ]
}

/// Returns all rating-unlocked cosmetic skins belonging to `game`.
pub fn skins_for_game(game: TavernGameKind) -> Vec<RatingSkinDef> {
    veldris_rating_skin_catalog()
        .into_iter()
        .filter(|skin| skin.game == game)
        .collect()
}

/// Looks up a cosmetic skin definition by `skin_id`.
pub fn find_rating_skin(skin_id: &str) -> Option<RatingSkinDef> {
    veldris_rating_skin_catalog()
        .into_iter()
        .find(|skin| skin.skin_id == skin_id)
}

/// Per-player cosmetic locker storing permanently unlocked ELO skins and active loadouts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerSkinLocker {
    pub player_id: String,
    /// Permanently unlocked skin IDs (never revoked if current ELO later drops below peak).
    pub unlocked_skins: BTreeSet<String>,
    /// Active equipped 5v5 Lane Battle hero cosmetic skin.
    pub active_lane_hero_skin: Option<String>,
    /// Active equipped 6v6 Medieval Skirmish weapon cosmetic skin.
    pub active_skirmish_weapon_skin: Option<String>,
    /// Active equipped 6v6 Medieval Skirmish player armor cosmetic skin.
    pub active_skirmish_player_skin: Option<String>,
}

impl PlayerSkinLocker {
    /// Creates an empty cosmetic locker for `player_id`.
    pub fn new(player_id: impl Into<String>) -> Self {
        Self {
            player_id: player_id.into(),
            unlocked_skins: BTreeSet::new(),
            active_lane_hero_skin: None,
            active_skirmish_weapon_skin: None,
            active_skirmish_player_skin: None,
        }
    }

    /// Evaluates `peak_elo` for `game`, permanently unlocks every newly reached milestone
    /// skin, and returns only the newly unlocked `RatingSkinDef` entries.
    pub fn evaluate_elo_unlocks(
        &mut self,
        game: TavernGameKind,
        peak_elo: i32,
    ) -> Vec<RatingSkinDef> {
        let mut newly_unlocked = Vec::new();
        for skin in skins_for_game(game) {
            if skin.stat_bonus_zero
                && peak_elo >= skin.required_elo
                && self.unlocked_skins.insert(skin.skin_id.clone())
            {
                newly_unlocked.push(skin);
            }
        }
        newly_unlocked
    }

    /// Evaluates `peak_elo` for `game` requiring at least `games_played >= 1` so brand-new
    /// 0-game profiles at the default `5000` starting ELO cannot claim free skins without playing.
    pub fn evaluate_elo_unlocks_with_games(
        &mut self,
        game: TavernGameKind,
        peak_elo: i32,
        games_played: u32,
    ) -> Vec<RatingSkinDef> {
        if games_played == 0 {
            return Vec::new();
        }
        self.evaluate_elo_unlocks(game, peak_elo)
    }

    /// Evaluates peak ELO across both 5v5 Lane Battle and 6v6 Medieval Skirmish from `ratings`
    /// (requires at least 1 completed match in a mode before unlocking that mode's ELO skins).
    pub fn evaluate_from_ratings(&mut self, ratings: &PlayerTavernRatings) -> Vec<RatingSkinDef> {
        let lane = ratings.rating(TavernGameKind::LaneBattle5v5);
        let skirmish = ratings.rating(TavernGameKind::MedievalSkirmish6v6);
        let mut unlocked = self.evaluate_elo_unlocks_with_games(
            TavernGameKind::LaneBattle5v5,
            lane.peak_elo,
            lane.games_played,
        );
        unlocked.extend(self.evaluate_elo_unlocks_with_games(
            TavernGameKind::MedievalSkirmish6v6,
            skirmish.peak_elo,
            skirmish.games_played,
        ));
        unlocked
    }

    /// Returns `true` if the player permanently owns `skin_id`.
    pub fn owns_skin(&self, skin_id: &str) -> bool {
        self.unlocked_skins.contains(skin_id)
    }

    /// Total number of permanently unlocked cosmetic skins in this locker.
    pub fn unlocked_count(&self) -> usize {
        self.unlocked_skins.len()
    }

    /// Equips an owned 5v5 Lane Battle hero cosmetic skin.
    pub fn equip_lane_hero_skin(&mut self, skin_id: &str) -> Result<RatingSkinDef, SkinError> {
        let skin = self.validate_owned_for_category(skin_id, SkinCategory::LaneHeroSkin)?;
        self.active_lane_hero_skin = Some(skin.skin_id.clone());
        Ok(skin)
    }

    /// Unequips the active 5v5 Lane Battle hero cosmetic skin, returning the previous ID if any.
    pub fn unequip_lane_hero_skin(&mut self) -> Option<String> {
        self.active_lane_hero_skin.take()
    }

    /// Equips an owned 6v6 Medieval Skirmish weapon cosmetic skin.
    pub fn equip_skirmish_weapon_skin(&mut self, skin_id: &str) -> Result<RatingSkinDef, SkinError> {
        let skin = self.validate_owned_for_category(skin_id, SkinCategory::SkirmishWeaponSkin)?;
        self.active_skirmish_weapon_skin = Some(skin.skin_id.clone());
        Ok(skin)
    }

    /// Unequips the active 6v6 Medieval Skirmish weapon cosmetic skin.
    pub fn unequip_skirmish_weapon_skin(&mut self) -> Option<String> {
        self.active_skirmish_weapon_skin.take()
    }

    /// Equips an owned 6v6 Medieval Skirmish player armor cosmetic skin.
    pub fn equip_skirmish_player_skin(&mut self, skin_id: &str) -> Result<RatingSkinDef, SkinError> {
        let skin = self.validate_owned_for_category(skin_id, SkinCategory::SkirmishPlayerSkin)?;
        self.active_skirmish_player_skin = Some(skin.skin_id.clone());
        Ok(skin)
    }

    /// Unequips the active 6v6 Medieval Skirmish player armor cosmetic skin.
    pub fn unequip_skirmish_player_skin(&mut self) -> Option<String> {
        self.active_skirmish_player_skin.take()
    }

    /// Equips any owned cosmetic skin into its matching slot automatically.
    pub fn equip_skin(&mut self, skin_id: &str) -> Result<RatingSkinDef, SkinError> {
        let skin = find_rating_skin(skin_id)
            .ok_or_else(|| SkinError::UnknownSkin(skin_id.to_string()))?;
        match skin.category {
            SkinCategory::LaneHeroSkin => self.equip_lane_hero_skin(skin_id),
            SkinCategory::SkirmishWeaponSkin => self.equip_skirmish_weapon_skin(skin_id),
            SkinCategory::SkirmishPlayerSkin => self.equip_skirmish_player_skin(skin_id),
        }
    }

    /// Unequips the active cosmetic skin for `category`.
    pub fn unequip_category(&mut self, category: SkinCategory) -> Option<String> {
        match category {
            SkinCategory::LaneHeroSkin => self.unequip_lane_hero_skin(),
            SkinCategory::SkirmishWeaponSkin => self.unequip_skirmish_weapon_skin(),
            SkinCategory::SkirmishPlayerSkin => self.unequip_skirmish_player_skin(),
        }
    }

    /// Returns the currently equipped skin ID for `category`, if any.
    pub fn active_skin(&self, category: SkinCategory) -> Option<&str> {
        match category {
            SkinCategory::LaneHeroSkin => self.active_lane_hero_skin.as_deref(),
            SkinCategory::SkirmishWeaponSkin => self.active_skirmish_weapon_skin.as_deref(),
            SkinCategory::SkirmishPlayerSkin => self.active_skirmish_player_skin.as_deref(),
        }
    }

    fn validate_owned_for_category(
        &self,
        skin_id: &str,
        expected: SkinCategory,
    ) -> Result<RatingSkinDef, SkinError> {
        let skin = find_rating_skin(skin_id)
            .ok_or_else(|| SkinError::UnknownSkin(skin_id.to_string()))?;
        skin.validate()?;
        if skin.category != expected {
            return Err(SkinError::WrongSkinCategory {
                skin_id: skin_id.to_string(),
                expected,
                actual: skin.category,
            });
        }
        if !self.owns_skin(skin_id) {
            return Err(SkinError::SkinNotOwned {
                player_id: self.player_id.clone(),
                skin_id: skin_id.to_string(),
            });
        }
        Ok(skin)
    }
}
