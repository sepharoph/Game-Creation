//! Multi-Day Epic Raid Bosses, Attunement Quests & Iconic Boss Jewels (`gear_raid_sim::raid_bosses`).
//!
//! 100% Original Veldris IP inspired by classic Lineage 2 epic boss hunts:
//! - **3 Encounter Scales:**
//!   1. `LairRaidBoss` (`9–18` players / 1–2 parties, `24–48h` randomized respawn)
//!   2. `GrandSanctumBoss` (`27–45` players / 3–5 parties, `3–5 day` randomized respawn, mandatory Entry Quest)
//!   3. `CalamityWorldBoss` (`45–90+` players / multi-party alliances + contested lair PvP, `7–11 day` respawn, multi-step lore attunement quest)
//! - **Scaled Loot & Ultra-Rare Iconic Boss Jewels:** Rings, Earrings & Necklaces with unique
//!   build-defining passives (*Signet of the Ash-King*, *Earring of the Tempest Wyrm*, *Tear of
//!   Vaelor*, *Band of the Shattered Sun*, *Collar of the Hollow Sovereign* — strictly earn-only!).

use crate::equipment::StatBlock;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;

/// Encounter scale and respawn tier for a Veldris Raid Boss.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RaidBossTier {
    /// 1–2 full parties (9–18 players), 24–48h randomized respawn.
    LairRaidBoss,
    /// 3–5 full parties (27–45 players), 3–5 day randomized respawn, Entry Quest required.
    GrandSanctumBoss,
    /// 5–10+ parties (45–90+ players), 7–11 day randomized respawn, multi-step Lore Attunement + contested PvP.
    CalamityWorldBoss,
}

/// Equipment slot for ultra-rare Iconic Boss Jewels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BossJewelSlot {
    Ring,
    Earring,
    Necklace,
}

/// Ultra-rare, 100% original IP-safe Iconic Boss Jewel definition (strictly zero pay-to-win).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BossJewelDef {
    pub jewel_id: String,
    pub display_name: String,
    pub slot: BossJewelSlot,
    pub required_level: u8,
    pub bonus_stats: StatBlock,
    pub unique_passive: String,
    /// Drop chance per kill in basis points (`100` = `1%`, `1_500` = `15%`, `10_000` = guaranteed on mythic).
    pub drop_chance_bps: u16,
    pub zero_pay_to_win: bool,
}

/// Full Raid Boss encounter definition with multi-day randomized respawn window & attunement quest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaidBossDef {
    pub boss_id: String,
    pub boss_name: String,
    pub title: String,
    pub region: String,
    pub tier: RaidBossTier,
    pub boss_level: u8,
    pub min_recommended_players: u16,
    pub max_recommended_players: u16,
    pub min_respawn_hours: u32,
    pub max_respawn_hours: u32,
    /// Optional mandatory entry/attunement quest ID required to enter this boss's inner lair.
    pub required_entry_quest_id: Option<String>,
    pub required_lair_key_item: Option<String>,
    pub contested_pvp_lair: bool,
    pub base_set_piece_drops: u8,
    pub base_enchant_scroll_drops: u8,
    pub iconic_jewel: BossJewelDef,
}

/// Live server state tracking a Raid Boss's multi-day respawn timer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaidBossState {
    pub boss_id: String,
    pub is_alive: bool,
    pub last_killed_at_sec: Option<u64>,
    pub next_spawn_at_sec: Option<u64>,
    pub total_kills: u64,
}

/// Scaled loot drop package rolled by the server on a Raid Boss kill.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RaidKillLoot {
    pub boss_id: String,
    pub participating_players: u16,
    pub set_pieces_dropped: u8,
    pub enchant_scrolls_dropped: u8,
    pub boss_reagents_dropped: u16,
    pub gold_bounty_per_player: u64,
    pub iconic_jewel_dropped: Option<BossJewelDef>,
    pub next_respawn_hours: u32,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RaidBossError {
    #[error("boss '{boss_id}' is currently defeated; next respawn window opens in {remaining_sec}s")]
    BossOnRespawnTimer { boss_id: String, remaining_sec: u64 },
    #[error("player '{player_id}' has not completed mandatory entry quest '{quest_id}' for '{boss_id}'")]
    MissingEntryQuest {
        player_id: String,
        boss_id: String,
        quest_id: String,
    },
    #[error("player '{player_id}' lacks lair entry seal '{key_item}' for '{boss_id}'")]
    MissingLairKey {
        player_id: String,
        boss_id: String,
        key_item: String,
    },
    #[error("raid group of {actual} players is below minimum required {required} for '{boss_id}'")]
    InsufficientRaidSize {
        boss_id: String,
        actual: u16,
        required: u16,
    },
}

/// Canonical launch roster of 5 multi-day Veldris Epic Raid Bosses (100% original IP).
pub fn default_veldris_raid_bosses() -> Vec<RaidBossDef> {
    vec![
        RaidBossDef {
            boss_id: "boss_ironmaw_colossus".into(),
            boss_name: "Kragthar the Ironmaw".into(),
            title: "Warden of the Sunken Forge".into(),
            region: "Ironhollow Deep".into(),
            tier: RaidBossTier::LairRaidBoss,
            boss_level: 40,
            min_recommended_players: 9,
            max_recommended_players: 18,
            min_respawn_hours: 24,
            max_respawn_hours: 48,
            required_entry_quest_id: None,
            required_lair_key_item: None,
            contested_pvp_lair: false,
            base_set_piece_drops: 2,
            base_enchant_scroll_drops: 4,
            iconic_jewel: BossJewelDef {
                jewel_id: "jewel_ring_ironmaw_seal".into(),
                display_name: "Seal of the Ironmaw".into(),
                slot: BossJewelSlot::Ring,
                required_level: 38,
                bonus_stats: StatBlock {
                    physical_defense: 24,
                    max_hp: 220,
                    attack_power: 14,
                    ..StatBlock::default()
                },
                unique_passive: "+8% Stun Resistance & +4% Block Rate".into(),
                drop_chance_bps: 1_200, // 12% rare drop
                zero_pay_to_win: true,
            },
        },
        RaidBossDef {
            boss_id: "boss_hollow_sovereign".into(),
            boss_name: "Morveth the Hollow Sovereign".into(),
            title: "Usurper of the Shattered Crypt".into(),
            region: "Duskveil Barrows".into(),
            tier: RaidBossTier::LairRaidBoss,
            boss_level: 50,
            min_recommended_players: 9,
            max_recommended_players: 18,
            min_respawn_hours: 30,
            max_respawn_hours: 48,
            required_entry_quest_id: Some("quest_seal_of_mournhaven".into()),
            required_lair_key_item: Some("item_barrow_ward_key".into()),
            contested_pvp_lair: true,
            base_set_piece_drops: 3,
            base_enchant_scroll_drops: 6,
            iconic_jewel: BossJewelDef {
                jewel_id: "jewel_neck_hollow_sovereign".into(),
                display_name: "Collar of the Hollow Sovereign".into(),
                slot: BossJewelSlot::Necklace,
                required_level: 48,
                bonus_stats: StatBlock {
                    magic_defense: 36,
                    spell_power: 24,
                    max_mp: 280,
                    ..StatBlock::default()
                },
                unique_passive: "+6% Cooldown Recovery & +10% Dark Resistance".into(),
                drop_chance_bps: 1_500, // 15% rare drop
                zero_pay_to_win: true,
            },
        },
        RaidBossDef {
            boss_id: "boss_solmere_sun_tyrant".into(),
            boss_name: "Aurelion the Shattered Sun".into(),
            title: "Fallen Warden of the First Spire".into(),
            region: "Sunvault Sanctum".into(),
            tier: RaidBossTier::GrandSanctumBoss,
            boss_level: 58,
            min_recommended_players: 27,
            max_recommended_players: 45,
            min_respawn_hours: 72,  // 3 days
            max_respawn_hours: 120, // 5 days
            required_entry_quest_id: Some("quest_oath_of_the_shattered_sun".into()),
            required_lair_key_item: Some("item_sunvault_sanctum_sigil".into()),
            contested_pvp_lair: true,
            base_set_piece_drops: 5,
            base_enchant_scroll_drops: 12,
            iconic_jewel: BossJewelDef {
                jewel_id: "jewel_ring_shattered_sun".into(),
                display_name: "Band of the Shattered Sun".into(),
                slot: BossJewelSlot::Ring,
                required_level: 55,
                bonus_stats: StatBlock {
                    attack_power: 32,
                    spell_power: 32,
                    crit_rating_bps: 350,
                    max_hp: 340,
                    ..StatBlock::default()
                },
                unique_passive: "+7% Critical Damage & +12% Poison/Bleed Resistance".into(),
                drop_chance_bps: 2_500, // 25% rare drop per 3-5 day kill
                zero_pay_to_win: true,
            },
        },
        RaidBossDef {
            boss_id: "boss_tempest_wyrm".into(),
            boss_name: "Zypheron the Tempest Wyrm".into(),
            title: "Storm-Drinker of the Obsidian Rift".into(),
            region: "Ashencrown Abyss".into(),
            tier: RaidBossTier::CalamityWorldBoss,
            boss_level: 60,
            min_recommended_players: 45,
            max_recommended_players: 90,
            min_respawn_hours: 168, // 7 days
            max_respawn_hours: 240, // 10 days
            required_entry_quest_id: Some("quest_calamity_storm_attunement".into()),
            required_lair_key_item: Some("item_tempest_portal_stone".into()),
            contested_pvp_lair: true,
            base_set_piece_drops: 8,
            base_enchant_scroll_drops: 22,
            iconic_jewel: BossJewelDef {
                jewel_id: "jewel_earring_tempest_wyrm".into(),
                display_name: "Earring of the Tempest Wyrm".into(),
                slot: BossJewelSlot::Earring,
                required_level: 60,
                bonus_stats: StatBlock {
                    magic_defense: 58,
                    physical_defense: 40,
                    max_hp: 480,
                    max_mp: 360,
                    ..StatBlock::default()
                },
                unique_passive: "+15% Crowd-Control Resistance, +5% Vampiric Leech & +6% Healing Received".into(),
                drop_chance_bps: 4_500, // 45% iconic drop on 7-10 day world calamity
                zero_pay_to_win: true,
            },
        },
        RaidBossDef {
            boss_id: "boss_ash_king_vaelor".into(),
            boss_name: "Maldrak the Ash-King".into(),
            title: "Emperor of the Five-Thousand-Year Sundering".into(),
            region: "Cinderfall Caldera".into(),
            tier: RaidBossTier::CalamityWorldBoss,
            boss_level: 60,
            min_recommended_players: 54,
            max_recommended_players: 108,
            min_respawn_hours: 192, // 8 days
            max_respawn_hours: 264, // 11 days
            required_entry_quest_id: Some("quest_chronicle_of_the_ash_king".into()),
            required_lair_key_item: Some("item_ashen_blood_ward".into()),
            contested_pvp_lair: true,
            base_set_piece_drops: 10,
            base_enchant_scroll_drops: 28,
            iconic_jewel: BossJewelDef {
                jewel_id: "jewel_ring_ash_king".into(),
                display_name: "Signet of the Ash-King".into(),
                slot: BossJewelSlot::Ring,
                required_level: 60,
                bonus_stats: StatBlock {
                    attack_power: 46,
                    spell_power: 46,
                    crit_rating_bps: 450,
                    max_hp: 520,
                    magic_defense: 44,
                    ..StatBlock::default()
                },
                unique_passive: "+10% PvP/Boss Damage Mastery, +15% Root/Silence Resistance".into(),
                drop_chance_bps: 5_000, // 50% mythic relic drop on 8-11 day world calamity
                zero_pay_to_win: true,
            },
        },
    ]
}

/// Validates whether a player is attuned (completed mandatory entry quest + holds lair seal) to enter.
pub fn validate_lair_entry(
    boss: &RaidBossDef,
    player_id: &str,
    completed_quests: &BTreeSet<String>,
    held_items: &BTreeSet<String>,
) -> Result<(), RaidBossError> {
    if let Some(req_quest) = &boss.required_entry_quest_id {
        if !completed_quests.contains(req_quest) {
            return Err(RaidBossError::MissingEntryQuest {
                player_id: player_id.to_string(),
                boss_id: boss.boss_id.clone(),
                quest_id: req_quest.clone(),
            });
        }
    }
    if let Some(req_key) = &boss.required_lair_key_item {
        if !held_items.contains(req_key) {
            return Err(RaidBossError::MissingLairKey {
                player_id: player_id.to_string(),
                boss_id: boss.boss_id.clone(),
                key_item: req_key.clone(),
            });
        }
    }
    Ok(())
}

/// Resolves a Raid Boss kill, updates its randomized multi-day respawn timer, and computes
/// group-size-scaled loot + iconic Boss Jewel roll.
pub fn resolve_raid_boss_kill(
    boss: &RaidBossDef,
    state: &mut RaidBossState,
    now_sec: u64,
    participating_players: u16,
    jewel_roll_bps: u16,
    respawn_seed: u64,
) -> Result<RaidKillLoot, RaidBossError> {
    if !state.is_alive {
        if let Some(next_spawn) = state.next_spawn_at_sec {
            if now_sec < next_spawn {
                return Err(RaidBossError::BossOnRespawnTimer {
                    boss_id: boss.boss_id.clone(),
                    remaining_sec: next_spawn - now_sec,
                });
            }
            // Window elapsed -> boss respawned!
            state.is_alive = true;
        }
    }

    if participating_players < boss.min_recommended_players {
        return Err(RaidBossError::InsufficientRaidSize {
            boss_id: boss.boss_id.clone(),
            actual: participating_players,
            required: boss.min_recommended_players,
        });
    }

    // Randomized multi-day respawn window inside `[min_respawn_hours..=max_respawn_hours]`
    let span = boss.max_respawn_hours.saturating_sub(boss.min_respawn_hours);
    let offset_hours = if span == 0 {
        0
    } else {
        (respawn_seed % u64::from(span + 1)) as u32
    };
    let respawn_hours = boss.min_respawn_hours + offset_hours;

    state.is_alive = false;
    state.last_killed_at_sec = Some(now_sec);
    state.next_spawn_at_sec = Some(now_sec.saturating_add(u64::from(respawn_hours) * 3600));
    state.total_kills = state.total_kills.saturating_add(1);

    // Loot scales cleanly with participating raid size (capped at max_recommended_players so zerging doesn't inflate infinitely)
    let clamped_players = participating_players.min(boss.max_recommended_players);
    let scale_num = u32::from(clamped_players);
    let scale_den = u32::from(boss.min_recommended_players.max(1));

    let set_pieces_dropped =
        ((u32::from(boss.base_set_piece_drops) * scale_num + scale_den - 1) / scale_den)
            .min(24) as u8;
    let enchant_scrolls_dropped =
        ((u32::from(boss.base_enchant_scroll_drops) * scale_num + scale_den - 1) / scale_den)
            .min(60) as u8;
    let boss_reagents_dropped = (clamped_players * 2).max(18);
    let gold_bounty_per_player = match boss.tier {
        RaidBossTier::LairRaidBoss => 450,
        RaidBossTier::GrandSanctumBoss => 1_100,
        RaidBossTier::CalamityWorldBoss => 2_200,
    };

    let iconic_jewel_dropped = if (jewel_roll_bps % 10_000) < boss.iconic_jewel.drop_chance_bps {
        Some(boss.iconic_jewel.clone())
    } else {
        None
    };

    Ok(RaidKillLoot {
        boss_id: boss.boss_id.clone(),
        participating_players,
        set_pieces_dropped,
        enchant_scrolls_dropped,
        boss_reagents_dropped,
        gold_bounty_per_player,
        iconic_jewel_dropped,
        next_respawn_hours: respawn_hours,
    })
}
