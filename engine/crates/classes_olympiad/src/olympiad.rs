//! Monthly Olympiad Tournament & Up-to-50 Race-Class Hero Crowning Engine.
//!
//! Models Veldris's *Lineage 2*-inspired competitive 1v1 Crucible at Redtusk Arena:
//! - Strict Level 60 (`OLYMPIAD_ELIGIBLE_LEVEL`) & finalized specialization gate.
//! - Supports both **Class-Grouped** bouts (same `(Race, ClassId)`) and **Open** bouts.
//! - Crowns **1 Hero per `(Race, ClassId)`** (up to **50 distinct Heroes** per cycle).
//! - Grants non-tradeable, cycle-bound luminous **Hero Weapons** & **Hero Abilities**
//!   with strict **Zero Pay-to-Win** enforcement.

use crate::classes::{ClassId, Race, OLYMPIAD_ELIGIBLE_LEVEL, TOTAL_CLASSES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Default Olympiad starting points granted to each eligible Lv. 60 contender per cycle.
pub const STARTING_OLYMPIAD_POINTS: u32 = 50;

/// Minimum point transfer on a decisive 1v1 Olympiad victory.
pub const MIN_BOUT_POINT_STAKE: u32 = 3;

/// Maximum point transfer on a single 1v1 Olympiad victory.
pub const MAX_BOUT_POINT_STAKE: u32 = 12;

/// Minimum wins required to claim a Hero mantle in a `(Race, ClassId)` bracket.
pub const MIN_WINS_FOR_HERO: u32 = 1;

/// Olympiad bout queue format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OlympiadMatchKind {
    /// 1v1 mirror bout strictly between two contenders of the exact same `(Race, ClassId)`.
    ClassGrouped,
    /// 1v1 cross-class open bout between any two Level 60 contenders.
    Open,
}

/// Resolution of a single Olympiad 1v1 bout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoutOutcome {
    Victory { winner_id: String, duration_secs: u32 },
    Draw { duration_secs: u32 },
}

/// Luminous cycle-bound Hero Weapon granted to a crowned `(Race, ClassId)` Hero.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeroWeaponSpec {
    pub class_id: ClassId,
    pub weapon_name: String,
    pub weapon_archetype: String,
    pub radiance_color: String,
    pub non_tradeable: bool,
    pub expires_with_cycle: bool,
    pub zero_pay_to_win: bool,
}

/// Signature battlefield Hero Ability granted to a crowned Hero for the active cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeroAbilitySpec {
    pub ability_name: String,
    pub cooldown_secs: u32,
    pub summary: String,
}

/// Registered Level 60 contender in a monthly Olympiad cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OlympiadContender {
    pub player_id: String,
    pub player_name: String,
    pub race: Race,
    pub class_id: ClassId,
    pub level: u8,
    pub points: u32,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub bouts_played: u32,
    pub class_grouped_bouts: u32,
    pub open_bouts: u32,
}

/// Immutable record of an evaluated Olympiad 1v1 bout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoutRecord {
    pub bout_id: u64,
    pub kind: OlympiadMatchKind,
    pub fighter_a: String,
    pub fighter_b: String,
    pub winner_id: Option<String>,
    pub points_transferred: u32,
    pub duration_secs: u32,
}

/// Crowned Hero for one specific `(Race, ClassId)` in a monthly Olympiad cycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OlympiadHero {
    pub cycle_id: String,
    pub player_id: String,
    pub player_name: String,
    pub race: Race,
    pub class_id: ClassId,
    pub hero_title: String,
    pub final_points: u32,
    pub wins: u32,
    pub losses: u32,
    pub bouts_played: u32,
    pub weapon: HeroWeaponSpec,
    pub abilities: Vec<HeroAbilitySpec>,
}

/// Errors produced during Olympiad registration, bout resolution, or Hero crowning.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum OlympiadError {
    #[error("player_id cannot be empty")]
    EmptyPlayerId,
    #[error("olympiad cycle '{0}' has already been finalized")]
    CycleAlreadyFinalized(String),
    #[error("contender '{player_id}' must be level {OLYMPIAD_ELIGIBLE_LEVEL} (current: {level})")]
    LevelNotMax { player_id: String, level: u8 },
    #[error("class {class_id:?} belongs to {class_race:?}, not contender race {contender_race:?}")]
    RaceClassMismatch {
        contender_race: Race,
        class_race: Race,
        class_id: ClassId,
    },
    #[error("contender '{0}' is already registered in this Olympiad cycle")]
    DuplicateContender(String),
    #[error("contender '{0}' is not registered in this Olympiad cycle")]
    ContenderNotRegistered(String),
    #[error("cannot match contender '{0}' against themselves")]
    SelfMatch(String),
    #[error(
        "class-grouped bout requires identical (race, class_id): '{fighter_a}' is ({race_a:?}, {class_a:?}) vs '{fighter_b}' ({race_b:?}, {class_b:?})"
    )]
    ClassMismatchForGroupedBout {
        fighter_a: String,
        race_a: Race,
        class_a: ClassId,
        fighter_b: String,
        race_b: Race,
        class_b: ClassId,
    },
    #[error("winner_id '{winner_id}' is not a participant in bout ({fighter_a} vs {fighter_b})")]
    InvalidBoutWinner {
        winner_id: String,
        fighter_a: String,
        fighter_b: String,
    },
    #[error("zero pay-to-win violation: Olympiad points and Hero crowns cannot be bought or rigged")]
    ZeroPayToWinViolation,
}

/// Authoritative monthly Olympiad Tournament state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OlympiadCycle {
    pub cycle_id: String,
    pub month_index: u32,
    pub min_bouts_for_hero: u32,
    pub finalized: bool,
    pub contenders: BTreeMap<String, OlympiadContender>,
    pub bouts: Vec<BoutRecord>,
    pub heroes: BTreeMap<ClassId, OlympiadHero>,
}

impl OlympiadCycle {
    /// Start a new monthly Olympiad Tournament cycle with default `min_bouts_for_hero = 1`.
    pub fn new(cycle_id: impl Into<String>, month_index: u32) -> Self {
        Self::with_min_bouts(cycle_id, month_index, 1)
    }

    /// Start a new monthly Olympiad Tournament cycle with a custom minimum bout threshold.
    pub fn with_min_bouts(
        cycle_id: impl Into<String>,
        month_index: u32,
        min_bouts_for_hero: u32,
    ) -> Self {
        Self {
            cycle_id: cycle_id.into(),
            month_index,
            min_bouts_for_hero: min_bouts_for_hero.max(1),
            finalized: false,
            contenders: BTreeMap::new(),
            bouts: Vec::new(),
            heroes: BTreeMap::new(),
        }
    }

    /// Register a Level 60 specialized player for this Olympiad cycle.
    pub fn register_contender(
        &mut self,
        player_id: impl Into<String>,
        player_name: impl Into<String>,
        race: Race,
        class_id: ClassId,
        level: u8,
    ) -> Result<&OlympiadContender, OlympiadError> {
        if self.finalized {
            return Err(OlympiadError::CycleAlreadyFinalized(self.cycle_id.clone()));
        }
        let player_id = player_id.into();
        if player_id.trim().is_empty() {
            return Err(OlympiadError::EmptyPlayerId);
        }
        if level != OLYMPIAD_ELIGIBLE_LEVEL {
            return Err(OlympiadError::LevelNotMax { player_id, level });
        }
        let class_race = class_id.race();
        if class_race != race {
            return Err(OlympiadError::RaceClassMismatch {
                contender_race: race,
                class_race,
                class_id,
            });
        }
        if self.contenders.contains_key(&player_id) {
            return Err(OlympiadError::DuplicateContender(player_id));
        }

        let contender = OlympiadContender {
            player_id: player_id.clone(),
            player_name: player_name.into(),
            race,
            class_id,
            level,
            points: STARTING_OLYMPIAD_POINTS,
            wins: 0,
            losses: 0,
            draws: 0,
            bouts_played: 0,
            class_grouped_bouts: 0,
            open_bouts: 0,
        };
        self.contenders.insert(player_id.clone(), contender);
        Ok(self.contenders.get(&player_id).expect("just inserted"))
    }

    /// Reject any attempt to buy or inject paid Olympiad points (Zero Pay-to-Win guarantee).
    pub fn attempt_paid_point_grant(&mut self, _player_id: &str, _points: u32) -> Result<(), OlympiadError> {
        Err(OlympiadError::ZeroPayToWinViolation)
    }

    /// Evaluate and record a 1v1 Olympiad bout (`ClassGrouped` or `Open`).
    pub fn evaluate_bout(
        &mut self,
        kind: OlympiadMatchKind,
        fighter_a: &str,
        fighter_b: &str,
        outcome: BoutOutcome,
    ) -> Result<BoutRecord, OlympiadError> {
        if self.finalized {
            return Err(OlympiadError::CycleAlreadyFinalized(self.cycle_id.clone()));
        }
        if fighter_a == fighter_b {
            return Err(OlympiadError::SelfMatch(fighter_a.to_string()));
        }

        let (race_a, class_a, pts_a) = {
            let a = self
                .contenders
                .get(fighter_a)
                .ok_or_else(|| OlympiadError::ContenderNotRegistered(fighter_a.to_string()))?;
            (a.race, a.class_id, a.points)
        };
        let (race_b, class_b, pts_b) = {
            let b = self
                .contenders
                .get(fighter_b)
                .ok_or_else(|| OlympiadError::ContenderNotRegistered(fighter_b.to_string()))?;
            (b.race, b.class_id, b.points)
        };

        if kind == OlympiadMatchKind::ClassGrouped && (race_a != race_b || class_a != class_b) {
            return Err(OlympiadError::ClassMismatchForGroupedBout {
                fighter_a: fighter_a.to_string(),
                race_a,
                class_a,
                fighter_b: fighter_b.to_string(),
                race_b,
                class_b,
            });
        }

        let (winner_id, points_transferred, duration_secs) = match outcome {
            BoutOutcome::Victory {
                winner_id,
                duration_secs,
            } => {
                if winner_id != fighter_a && winner_id != fighter_b {
                    return Err(OlympiadError::InvalidBoutWinner {
                        winner_id,
                        fighter_a: fighter_a.to_string(),
                        fighter_b: fighter_b.to_string(),
                    });
                }
                let loser_id = if winner_id == fighter_a {
                    fighter_b
                } else {
                    fighter_a
                };
                let loser_pts = if loser_id == fighter_a { pts_a } else { pts_b };
                let stake = (loser_pts / 5).clamp(MIN_BOUT_POINT_STAKE, MAX_BOUT_POINT_STAKE);
                let deducted = stake.min(loser_pts);
                let awarded = deducted.max(2);

                {
                    let w = self.contenders.get_mut(&winner_id).expect("verified");
                    w.points = w.points.saturating_add(awarded);
                    w.wins += 1;
                    w.bouts_played += 1;
                    match kind {
                        OlympiadMatchKind::ClassGrouped => w.class_grouped_bouts += 1,
                        OlympiadMatchKind::Open => w.open_bouts += 1,
                    }
                }
                {
                    let l = self.contenders.get_mut(loser_id).expect("verified");
                    l.points = l.points.saturating_sub(deducted);
                    l.losses += 1;
                    l.bouts_played += 1;
                    match kind {
                        OlympiadMatchKind::ClassGrouped => l.class_grouped_bouts += 1,
                        OlympiadMatchKind::Open => l.open_bouts += 1,
                    }
                }

                (Some(winner_id), awarded, duration_secs)
            }
            BoutOutcome::Draw { duration_secs } => {
                for pid in [fighter_a, fighter_b] {
                    let c = self.contenders.get_mut(pid).expect("verified");
                    c.draws += 1;
                    c.bouts_played += 1;
                    match kind {
                        OlympiadMatchKind::ClassGrouped => c.class_grouped_bouts += 1,
                        OlympiadMatchKind::Open => c.open_bouts += 1,
                    }
                }
                (None, 0, duration_secs)
            }
        };

        let record = BoutRecord {
            bout_id: (self.bouts.len() as u64) + 1,
            kind,
            fighter_a: fighter_a.to_string(),
            fighter_b: fighter_b.to_string(),
            winner_id,
            points_transferred,
            duration_secs,
        };
        self.bouts.push(record.clone());
        Ok(record)
    }

    /// Close the monthly cycle and crown 1 Olympiad Hero per `(Race, ClassId)` (up to 50 Heroes).
    pub fn finalize_cycle(&mut self) -> Result<Vec<OlympiadHero>, OlympiadError> {
        if self.finalized {
            return Err(OlympiadError::CycleAlreadyFinalized(self.cycle_id.clone()));
        }

        let mut buckets: BTreeMap<(Race, ClassId), Vec<&OlympiadContender>> = BTreeMap::new();
        for contender in self.contenders.values() {
            if contender.bouts_played >= self.min_bouts_for_hero
                && contender.wins >= MIN_WINS_FOR_HERO
            {
                buckets
                    .entry((contender.race, contender.class_id))
                    .or_default()
                    .push(contender);
            }
        }

        self.heroes.clear();
        for ((race, class_id), mut group) in buckets {
            group.sort_by(|a, b| {
                b.points
                    .cmp(&a.points)
                    .then_with(|| b.wins.cmp(&a.wins))
                    .then_with(|| a.losses.cmp(&b.losses))
                    .then_with(|| b.class_grouped_bouts.cmp(&a.class_grouped_bouts))
                    .then_with(|| a.player_id.cmp(&b.player_id))
            });

            if let Some(champ) = group.first() {
                let hero = OlympiadHero {
                    cycle_id: self.cycle_id.clone(),
                    player_id: champ.player_id.clone(),
                    player_name: champ.player_name.clone(),
                    race,
                    class_id,
                    hero_title: format!("Olympiad Hero: {}", class_id.name()),
                    final_points: champ.points,
                    wins: champ.wins,
                    losses: champ.losses,
                    bouts_played: champ.bouts_played,
                    weapon: hero_weapon_for_class(class_id),
                    abilities: hero_abilities_for_class(class_id),
                };
                self.heroes.insert(class_id, hero);
            }
        }

        self.finalized = true;
        Ok(self.crowned_heroes())
    }

    /// Return the Hero crowned for `(race, class_id)`, if any.
    pub fn hero_for_race_class(&self, race: Race, class_id: ClassId) -> Option<&OlympiadHero> {
        let hero = self.heroes.get(&class_id)?;
        (hero.race == race).then_some(hero)
    }

    /// Return all crowned Heroes in deterministic `ClassId` order (at most 50).
    pub fn crowned_heroes(&self) -> Vec<OlympiadHero> {
        self.heroes.values().cloned().collect()
    }

    /// Check whether `player_id` holds a Hero crown in this cycle.
    pub fn is_hero(&self, player_id: &str) -> bool {
        self.heroes.values().any(|h| h.player_id == player_id)
    }

    /// Return the Hero record held by `player_id`, if any.
    pub fn hero_by_player(&self, player_id: &str) -> Option<&OlympiadHero> {
        self.heroes.values().find(|h| h.player_id == player_id)
    }

    /// Ranked standings inside a single `(Race, ClassId)` bracket.
    pub fn leaderboard_for_class(&self, class_id: ClassId) -> Vec<&OlympiadContender> {
        let mut list: Vec<&OlympiadContender> = self
            .contenders
            .values()
            .filter(|c| c.class_id == class_id)
            .collect();
        list.sort_by(|a, b| {
            b.points
                .cmp(&a.points)
                .then_with(|| b.wins.cmp(&a.wins))
                .then_with(|| a.losses.cmp(&b.losses))
                .then_with(|| a.player_id.cmp(&b.player_id))
        });
        list
    }
}

/// Exclusive luminous cycle-bound Hero Weapon definition for each of the 50 classes.
pub fn hero_weapon_for_class(class_id: ClassId) -> HeroWeaponSpec {
    let (weapon_name, weapon_archetype, radiance_color) = match class_id {
        // 1. Humans
        ClassId::OathboundPaladin => ("Dawnbreaker, Sunlit Broadsword", "Sword & Kite Shield", "Solar Gold"),
        ClassId::BannerCaptain => ("Vaelor's Rallying Halberd", "War-Standard Polearm", "Royal Amber"),
        ClassId::CrownMarksman => ("Highspire Sovereign Longbow", "Siege Longbow", "Bright Ivory"),
        ClassId::SolarPyromancer => ("Cinderheart Solar Scepter", "Flame Staff", "Incandescent Orange"),
        ClassId::ArcaneConjurer => ("Aegis Spire-Rod", "Arcane Focus Staff", "Astral Sapphire"),
        ClassId::SanctumBishop => ("Sanctum Light-Crosier", "Healing Mace & Tome", "Warm Halo White"),
        // 2. High Elves
        ClassId::SilverWarder => ("Aerindel's Mirror-Buckler & Sabre", "Elven Sabre & Buckler", "Silver Moonlight"),
        ClassId::BladeCantor => ("Silvermere Singing Estoc", "Resonant Longsword", "Crystalline Azure"),
        ClassId::StarbowSentinel => ("Starwind Gale-Recurve", "Swift Elven Bow", "Starlight Cyan"),
        ClassId::Tideweaver => ("Aqueduct Pearl-Trident", "Hydro-Casting Staff", "Deep Sea Opal"),
        ClassId::StarlightAstromancer => ("Comet-Crown Astrolabe Rod", "Celestial Orb-Staff", "Iridescent Violet"),
        ClassId::SpringKeeper => ("First-Spring Chalice Staff", "Restoration Staff", "Spring Dew Aqua"),
        // 3. Stonekin Dwarves
        ClassId::Ironbreaker => ("Deepanvil Mountain-Bulwark", "Warhammer & Tower Shield", "Forge Gold"),
        ClassId::SiegeBreaker => ("Gate-Shatterer Greatmaul", "Two-Handed Greathammer", "Molten Bronze"),
        ClassId::VaultSpoiler => ("Khazrun Vault-Cracker Pickaxe", "Twin Runic Picks", "Emerald Lantern"),
        ClassId::RunestoneGeomancer => ("Bedrock Monolith Pillar", "Runestone Staff", "Ochre Amber"),
        ClassId::AnvilMender => ("Durgan's Tempering Hammer-Rod", "Runic Mending Mace", "Warm Hearth Glow"),
        // 4. Ironhide Orcs
        ClassId::DreadTitan => ("Redtusk Cleaving Greataxe", "Colossal Greataxe", "Blood Crimson"),
        ClassId::WarDrummer => ("Kraghold Thunder-Mauls", "Twin War-Mauls", "Fiery Scarlet"),
        ClassId::WarbowRavager => ("Redtusk Mammoth-Rib Greatbow", "Horn-Laminated Greatbow", "Ember Ochre"),
        ClassId::AshSovereign => ("Overlord's Cinder-Totem", "Ancestral War-Staff", "Ashen Gold"),
        ClassId::BloodChanter => ("Ancestral Tusk-Chime", "Spirit Drum-Staff", "Smoldering Rose"),
        // 5. Draken
        ClassId::ScaleTemplar => ("Wyrmcrest Radiant Halberd", "Draconic Halberd & Shield", "Prismatic Gold"),
        ClassId::TalonDuelist => ("Rending Wyrm-Glaives", "Twin Curved Glaives", "Glacier Platinum"),
        ClassId::GlacierInvoker => ("Frostspire Cryo-Lance", "Ice Crystal Staff", "Glacial Frost Blue"),
        ClassId::ObsidianWarlock => ("Obsidian Wyrm-Fang Rod", "Shadow-Scale Scepter", "Obsidian Magenta"),
        ClassId::WyrmSpeaker => ("Elder Breath Crystalline Staff", "Vitality Greatstaff", "Luminous Jade"),
        // 6. Brackenfolk
        ClassId::BurrowShield => ("Hillside Oak-Wall Mace & Shield", "Flanged Mace & Greatshield", "Mossy Gold"),
        ClassId::NightBurglar => ("Pippin's Whispering Stiletto", "Dual Burglar Daggers", "Moon-Shadow Teal"),
        ClassId::BriarHexer => ("Blackthorn Mire-Crook", "Briar Hex-Staff", "Venomous Viridian"),
        ClassId::TricksterMesmer => ("Mirage-Glass Pendulum", "Illusionist Wand", "Prism Lavender"),
        ClassId::HearthAlchemist => ("Golden-Hearth Glowing Censer", "Alchemical Censer-Staff", "Honeyed Amber"),
        // 7. Duskborn
        ClassId::AbyssalKnight => ("Nyxspire Cubic-Forged Greatsword", "Dark Blade & Shield", "Void Violet"),
        ClassId::ShadowDancer => ("Malveth's Twin Storm-Sabers", "Matched Dual Sabers", "Storm Indigo"),
        ClassId::DuskSniper => ("Venom-Gale Recurve", "Shadow Precision Bow", "Venom Amethyst"),
        ClassId::NightBlade => ("Passive-Severing Dirk", "Twin Shadow Daggers", "Midnight Crimson"),
        ClassId::TempestHowler => ("Unbound Gale-Scepter", "Storm-Lightning Staff", "Electric Cyan"),
        ClassId::ShroudOracle => ("Vael'Dusk Leech-Chalice", "Dark Battle-Staff", "Dusk Magenta"),
        // 8. Hellbound
        ClassId::HellReaver => ("Cinder-Pact Hellglaive", "Abyssal Polearm", "Hellfire Ruby"),
        ClassId::AshInfiltrator => ("Brimstone Smoke-Kris", "Twin Ash Kris-Daggers", "Ember Ash"),
        ClassId::BrimstoneWarlock => ("Malakor's Soul-Burn Grimoire", "Infernal Rod & Tome", "Searing Crimson"),
        ClassId::FiendBinder => ("Abyssal Servitor Chain-Staff", "Summoner Pact-Staff", "Smoldering Violet"),
        ClassId::HexInquisitor => ("Null-Seal Silence Flail", "Inquisitor Ward-Rod", "Cold Brimstone"),
        ClassId::PactMender => ("Forbidden Charity Blood-Bell", "Soul-Pact Bell-Staff", "Crimson Gold"),
        // 9. Graveborn
        ClassId::BarrowLord => ("Veyl's Dread-Crown Claymore", "Dread Greatsword & Shield", "Spectral Pale Blue"),
        ClassId::BarrowHunter => ("Mournhaven Pale Bone-Bow", "Cursed Bone Longbow", "Rime Cyan"),
        ClassId::CrimsonStalker => ("Mist-Fang Rapier & Dirk", "Vampiric Twin Blades", "Blood Garnet"),
        ClassId::NecroSovereign => ("Ossuary Scepter of King Veyl", "Necromantic Skull-Staff", "Necrotic Emerald"),
        ClassId::PlagueReaper => ("Blight-Harvester War-Scythe", "Plague Great-Scythe", "Sickly Jade"),
        ClassId::BoneCantor => ("Mournhaven Pale Marrow-Staff", "Bone-Liturgy Staff", "Ivory Spectral Mist"),
    };

    HeroWeaponSpec {
        class_id,
        weapon_name: weapon_name.to_string(),
        weapon_archetype: weapon_archetype.to_string(),
        radiance_color: radiance_color.to_string(),
        non_tradeable: true,
        expires_with_cycle: true,
        zero_pay_to_win: true,
    }
}

/// Exclusive cycle-bound Hero Abilities granted alongside the luminous Hero Weapon.
pub fn hero_abilities_for_class(class_id: ClassId) -> Vec<HeroAbilitySpec> {
    let spec = class_id.spec();
    let signature = HeroAbilitySpec {
        ability_name: match class_id {
            ClassId::BladeCantor => "Heroic Tide-Hymn of Silvermere",
            ClassId::ShadowDancer => "Heroic Tempest War-Dance",
            ClassId::SolarPyromancer => "Heroic Crown Meteor Storm",
            ClassId::Tideweaver => "Heroic Living Maelstrom",
            ClassId::TempestHowler => "Heroic Unbound Gale-Judgement",
            ClassId::WarbowRavager => "Heroic Parapet-Shattering Draw",
            _ => spec.capstone_skill,
        }
        .to_string(),
        cooldown_secs: 300,
        summary: spec.party_buff.summary.to_string(),
    };

    vec![
        HeroAbilitySpec {
            ability_name: "Heroic Valor".to_string(),
            cooldown_secs: 600,
            summary: "Massive raid-wide offensive surge & fear/debuff resistance for siege pushes"
                .to_string(),
        },
        HeroAbilitySpec {
            ability_name: "Heroic Sanctuary".to_string(),
            cooldown_secs: 600,
            summary: "Temporary radiant invulnerability ward & cleanse around the Hero".to_string(),
        },
        signature,
    ]
}

/// Verify that all 50 classes have distinct Hero Weapon names (`CLASSES.md`).
pub fn all_fifty_hero_weapons() -> Vec<HeroWeaponSpec> {
    let all = ClassId::all();
    debug_assert_eq!(all.len(), TOTAL_CLASSES);
    all.into_iter().map(hero_weapon_for_class).collect()
}
