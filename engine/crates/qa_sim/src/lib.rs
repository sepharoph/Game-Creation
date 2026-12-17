//! Autonomous 6-AI Playtest & Bug-Reporting Simulation Suite (`qa_sim`)
//! for **Fate of the Future (World of Veldris)**.
//!
//! Launches 6 distinct autonomous playtester agents that execute real end-to-end
//! gameplay, anti-cheat red-teaming, economy & crafting pipelines, competitive
//! tavern tournaments, castle sieges, 50-class Olympiad cycles, adaptive audio
//! crossfades, and live loopback TCP wire verification (`CompactBinary 0xA1` +
//! `JsonNdjson` on the same port). Any invariant violation emits a structured
//! [`BugReport`] rather than silently skipping or panicking.

use audio_engine::{AdaptiveAudioDirector, AudioContext, AudioStem, MusicRegion, StemWeights};
use classes_olympiad::{
    top_ten_percent_slot_count, validate_class_catalog, Alignment, BoutOutcome, BuffStackChannel,
    BuffTarget, ClassId, MagicSchool, OlympiadCycle, OlympiadError, OlympiadMatchKind,
    PartyBuffEvaluation, Race, RealmStandingEntry, SovereignAccessBadge, SovereignChatChannel,
    SovereignChatError,
};
use crafting_sim::{
    craft_card, craft_recipe, CardCraftTier, CardsmithError, CharacterProfessions, ChopOutcome,
    CraftError, CraftingInventory, EquippedLoadout, ItemCategory, PlayableRace, ProfessionError,
    ProfessionKind, ResourceNode, TimberNode, TimberState, ToolKind, TreeSpecies, UniformKind,
    UniformRequirement, ALL_PLAYABLE_RACES, ALL_UNIVERSAL_PROFESSIONS, MAT_ARCANE_ESSENCE,
    MAT_MYTHRIL_DUST, MAT_OAK_INK, MAT_PINE_PARCHMENT, MAT_SILVER_FOIL,
};
use glam::Vec3;
use housing_sim::{
    apply_criminal_karma, LockDifficulty, LockpickSession, LOCKPICK_FAIL_KARMA_PENALTY,
};
use net_mmo::unified::{UnifiedError, UnifiedRealmServer, UnifiedServerConfig};
use net_mmo::{
    serve_mmo_gateway_on_listener, ClientMessage, MultiZoneCluster, ServerMessage,
    ZONE_REDRIDGE_MINE, ZONE_VALENFORD_TOWN,
};
use net_proto::codec::{
    BinaryClientPacket, BinaryServerPacket, ProfessionUniform as ProtoProfessionUniform,
    PvpFlagState as ProtoPvpFlagState, StarterSkill as ProtoStarterSkill, FRAME_HEADER_LEN,
    PROTOCOL_MAGIC_VERSION,
};
use net_proto::{
    decode_server_event, encode_client_cmd, CanonicalClientCommand, CanonicalServerEvent,
    MovementRejection, SessionError, WireCodec, PROTOCOL_VERSION, REDACTED_GUARD_LABEL,
};
use quest_sim::{
    find_veldris_npc, validate_living_quest_catalog, veldris_living_town_quests,
    veldris_npc_quest_givers, xp_required_to_reach_level, DialogueAction, DialogueError,
    DialogueTone, LevelingPathKind, LevelingProgress, NpcQuestMarker, PlaystyleRole, QuestLog,
    QuestResolutionStyle, RoleBranchingState, StarterPath, TownId, TownLivingState, WorldFeature,
    BASELINE_TOWN_PROSPERITY, MAX_MERCHANT_DISCOUNT_PERCENT, MAX_PLAYER_LEVEL, MAX_TOWN_PROSPERITY,
};
use serde::{Deserialize, Serialize};
use siege_sim::{
    all_castle_lore_references, collect_guild_hall_protection_tax, default_ten_castles,
    settle_city_trade_tax, transfer_castle_ownership, CastleReleasePhase, CastleSiegeSchedule,
    Guild, GuildAllianceRegistry, GuildHallKind, InTownGuildHall, ServerTime, SiegeError,
    SiegeStatus, TradeVenue, DEFAULT_CASTLE_GATE_HP, THRONE_SEAL_DURATION_SEC,
};
use sim_kernel::SimWorld;
use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tavern_games::{
    adaptive_k_factor, compute_winner_payout, expected_score, named_rank, rank_tier,
    starter_veldris_deck, update_1v1, veldris_card_catalog, veldris_lane_hero_roster,
    veldris_rating_skin_catalog, AttackTarget, CardCollection, CardKind, CardTournament,
    CollectionError, DeckError, LaneBattleError, LaneBattleMatch, LaneBattleStatus, LaneId,
    LaneTeam, MatchOutcome, MedievalWeapon, PlayerSkinLocker, PlayerTavernRatings, RankTier,
    SkinCategory, SkinError, SkirmishError, SkirmishMatch, SkirmishTeam, SpellTarget,
    TavernEloRegistry, TavernGameKind, TavernGameLearner, TournamentError, TournamentStatus,
    ANCIENT_KEEP_MAX_HP, COSMETICS_ZERO_STAT_BONUS, DEFAULT_TOURNAMENT_GOLD_POOL,
    INNER_TOWER_MAX_HP, LANE_BATTLE_MAX_SECONDS, MAX_BOARD_UNITS, MAX_COPIES_PER_CARD,
    MIN_DECK_SIZE, OUTER_TOWER_MAX_HP, ROUND_OBJECTIVE_CAPTURE_GOAL, SKIN_ELO_MILESTONES,
    SKIRMISH_ROUNDS_TO_WIN, SKIRMISH_TEAM_SIZE, STARTING_ELO, TAVERN_CHAMPION_TITLE, ZERO_FIREARMS,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::Duration;
use world_schema::{BaseArchetype, ProfessionUniform, PvpFlagState, ZoneKind, ZoneVolume};
use world_store::{
    DomainError, GuardTier, ItemCustodyOwner, TOWN_BANKER_GOLD_CAP, TOWN_BANKER_SLOT_CAP,
};

/// Severity level assigned to an autonomous QA bug discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum BugSeverity {
    Critical,
    High,
    Medium,
    Low,
}

impl fmt::Display for BugSeverity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Critical => write!(f, "CRITICAL"),
            Self::High => write!(f, "HIGH"),
            Self::Medium => write!(f, "MEDIUM"),
            Self::Low => write!(f, "LOW"),
        }
    }
}

/// Structured defect record emitted by an autonomous AI playtester when an invariant fails.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BugReport {
    pub id: String,
    pub severity: BugSeverity,
    pub agent: String,
    pub subsystem: String,
    pub summary: String,
    pub expected: String,
    pub actual: String,
}

/// Per-agent execution scoreboard and bug tally returned by each of the 6 AI playtesters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentPlaytestResult {
    pub agent_name: String,
    pub scenarios_run: usize,
    pub scenarios_passed: usize,
    pub bugs_found: Vec<BugReport>,
    pub duration_ms: u64,
}

/// Consolidated 6-AI autonomous QA simulation report across the entire Veldris engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FullQaSimulationReport {
    pub total_agents: usize,
    pub total_scenarios: usize,
    pub total_passed: usize,
    pub total_bugs: usize,
    pub agent_results: Vec<AgentPlaytestResult>,
    pub overall_pass: bool,
}

/// Internal assertion harness converting real gameplay checks into pass counts or [`BugReport`]s.
struct AgentHarness {
    agent_name: String,
    id_prefix: String,
    started_at: Instant,
    scenarios_run: usize,
    scenarios_passed: usize,
    bugs_found: Vec<BugReport>,
    next_bug_seq: usize,
}

impl AgentHarness {
    fn new(agent_name: &str, id_prefix: &str) -> Self {
        Self {
            agent_name: agent_name.to_string(),
            id_prefix: id_prefix.to_string(),
            started_at: Instant::now(),
            scenarios_run: 0,
            scenarios_passed: 0,
            bugs_found: Vec::new(),
            next_bug_seq: 0,
        }
    }

    fn check(
        &mut self,
        severity: BugSeverity,
        subsystem: &str,
        condition: bool,
        summary: impl Into<String>,
        expected: impl Into<String>,
        actual: impl Into<String>,
    ) {
        self.scenarios_run += 1;
        if condition {
            self.scenarios_passed += 1;
        } else {
            self.next_bug_seq += 1;
            self.bugs_found.push(BugReport {
                id: format!("BUG-{}-{:03}", self.id_prefix, self.next_bug_seq),
                severity,
                agent: self.agent_name.clone(),
                subsystem: subsystem.to_string(),
                summary: summary.into(),
                expected: expected.into(),
                actual: actual.into(),
            });
        }
    }

    fn finish(self) -> AgentPlaytestResult {
        AgentPlaytestResult {
            agent_name: self.agent_name,
            scenarios_run: self.scenarios_run,
            scenarios_passed: self.scenarios_passed,
            bugs_found: self.bugs_found,
            duration_ms: self.started_at.elapsed().as_millis() as u64,
        }
    }
}

static QA_TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

/// RAII temp directory guard for live WAL restart testing in `ExploitAndDupeRedTeamBot`.
struct QaTempDir {
    path: PathBuf,
}

impl QaTempDir {
    fn new(label: &str) -> std::io::Result<Self> {
        let seq = QA_TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "veldris_qa_sim_{label}_{}_{}",
            std::process::id(),
            seq
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for QaTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Runs all 7 autonomous AI playtester agents asynchronously and returns the consolidated report.
pub async fn run_full_qa_simulation() -> FullQaSimulationReport {
    let (r1, r2, r3, r4, r5, r6, r7) = tokio::join!(
        run_questing_and_leveling_bot(),
        run_exploit_and_dupe_red_team_bot(),
        run_economy_and_crafting_bot(),
        run_tavern_competitor_bot(),
        run_siege_and_olympiad_bot(),
        run_live_wire_tcp_binary_bot(),
        run_gear_enchant_and_raid_boss_bot(),
    );

    let agent_results = vec![r1, r2, r3, r4, r5, r6, r7];
    let total_agents = agent_results.len();
    let total_scenarios: usize = agent_results.iter().map(|r| r.scenarios_run).sum();
    let total_passed: usize = agent_results.iter().map(|r| r.scenarios_passed).sum();
    let total_bugs: usize = agent_results.iter().map(|r| r.bugs_found.len()).sum();

    FullQaSimulationReport {
        total_agents,
        total_scenarios,
        total_passed,
        total_bugs,
        agent_results,
        overall_pass: total_bugs == 0 && total_passed == total_scenarios,
    }
}

// ============================================================================
// AI Agent 1: QuestingAndLevelingBot
// ============================================================================

/// Autonomous AI Playtester 1: tests all 4 Veldris NPC quest givers (`Captain Elara`,
/// `Blacksmith Torin`, `Chronicler Maelis`, `Sentinel Varen`), WoW `!` -> `?` -> Done
/// markers, SWTOR 3-choice dialogue (`Tank`/`DPS`/`Heals`), Valenford Prosperity &
/// merchant discounts, and levels 4 separate characters from Lv. 1 to Lv. 60 across
/// each of the 4 independent leveling paths.
pub async fn run_questing_and_leveling_bot() -> AgentPlaytestResult {
    let mut h = AgentHarness::new("QuestingAndLevelingBot", "QUEST");

    // 1. Validate all 4 flagship NPCs & full 8-quest zero-chore living-town catalog.
    let quests = veldris_living_town_quests();
    let catalog_ok = validate_living_quest_catalog(&quests).is_ok() && quests.len() == 8;
    h.check(
        BugSeverity::High,
        "quest_sim::catalog",
        catalog_ok,
        "Living-town quest catalog should contain 8 valid zero-chore missions",
        "8 valid living-town quests",
        format!("len={}, valid={}", quests.len(), validate_living_quest_catalog(&quests).is_ok()),
    );

    let npcs = veldris_npc_quest_givers();
    let npc_names: BTreeSet<&str> = npcs.iter().map(|n| n.npc_name.as_str()).collect();
    let expected_npcs = BTreeSet::from([
        "Captain Elara",
        "Blacksmith Torin",
        "Chronicler Maelis",
        "Sentinel Varen",
    ]);
    let bound_ids: BTreeSet<String> = npcs
        .iter()
        .flat_map(|n| n.quests.iter().map(|q| q.id.clone()))
        .collect();
    let catalog_ids: BTreeSet<String> = quests.iter().map(|q| q.id.clone()).collect();
    h.check(
        BugSeverity::High,
        "quest_sim::npcs",
        npcs.len() == 4 && npc_names == expected_npcs && bound_ids == catalog_ids,
        "All 4 Veldris NPCs must exist and bind all 8 living-town quests",
        "4 flagship NPCs covering all 8 catalog quests",
        format!("npcs={npc_names:?}, bound_count={}", bound_ids.len()),
    );

    // 2. WoW `!` -> `?` (Silver) -> `?` (Gold) -> Done (`None`) marker lifecycle on Blacksmith Torin.
    if let Some(torin) = find_veldris_npc("blacksmith_torin") {
        let mut log = QuestLog::new();
        let mut town_state = TownLivingState::new();
        let mut leveling = LevelingProgress::at_level(7);

        let m_low = torin.compute_marker(&log, 5);
        let m_avail = torin.compute_marker(&log, leveling.level);
        let accept = torin.choose_dialogue_option(0, &mut log, &mut town_state, &mut leveling);
        let s0 = torin.choose_dialogue_option(0, &mut log, &mut town_state, &mut leveling);
        let s1 = torin.choose_dialogue_option(1, &mut log, &mut town_state, &mut leveling);
        let turn_in = torin.choose_dialogue_option(2, &mut log, &mut town_state, &mut leveling);
        let m_done = torin.compute_marker(&log, leveling.level);

        let markers_ok = m_low == NpcQuestMarker::None
            && m_avail == NpcQuestMarker::AvailableGoldBang
            && m_avail.symbol() == "!"
            && accept.as_ref().is_ok_and(|o| {
                o.action_taken == DialogueAction::AcceptQuest
                    && o.next_marker == NpcQuestMarker::InProgressSilverQuestion
                    && o.next_marker.symbol() == "?"
            })
            && s0.as_ref().is_ok_and(|o| {
                o.action_taken == DialogueAction::AdvanceStage
                    && o.next_marker == NpcQuestMarker::InProgressSilverQuestion
            })
            && s1.as_ref().is_ok_and(|o| {
                o.action_taken == DialogueAction::AdvanceStage
                    && o.next_marker == NpcQuestMarker::ReadyToTurnInGoldQuestion
                    && o.next_marker.symbol() == "?"
            })
            && turn_in.as_ref().is_ok_and(|o| {
                o.action_taken == DialogueAction::TurnInQuest
                    && o.stage_outcome.as_ref().is_some_and(|st| st.quest_completed)
                    && o.next_marker == NpcQuestMarker::None
            })
            && m_done == NpcQuestMarker::None;

        h.check(
            BugSeverity::High,
            "quest_sim::wow_markers",
            markers_ok,
            "Blacksmith Torin WoW quest marker lifecycle (! -> Silver ? -> Gold ? -> Done)",
            "None -> AvailableGoldBang(!) -> InProgressSilverQuestion(?) -> ReadyToTurnInGoldQuestion(?) -> None",
            format!("low={m_low:?}, avail={m_avail:?}, done={m_done:?}"),
        );
    } else {
        h.check(
            BugSeverity::Critical,
            "quest_sim::npcs",
            false,
            "Blacksmith Torin NPC missing from Veldris quest giver catalog",
            "Some(NpcQuestGiver)",
            "None",
        );
    }

    // 3. Chronicler Maelis Purple `!` (Lv. 15-25 Class Branch) & OpenLevelingPaths / Close / invalid index.
    if let Some(maelis) = find_veldris_npc("chronicler_maelis") {
        let mut log = QuestLog::new();
        let mut town_state = TownLivingState::new();
        let mut leveling = LevelingProgress::at_level(18);
        let mut branching = RoleBranchingState::new(StarterPath::BasicFighter);

        let purple_before = maelis.compute_marker_with_branching(&log, 18, Some(&branching));
        let bad_idx = maelis.choose_dialogue_option(3, &mut log, &mut town_state, &mut leveling);
        let paths_out = maelis.choose_dialogue_option(1, &mut log, &mut town_state, &mut leveling);
        let close_out = maelis.choose_dialogue_option(2, &mut log, &mut town_state, &mut leveling);
        let branch_res = branching.choose_role(18, PlaystyleRole::Tank, &log.affinity);
        let marker_after_branch = maelis.compute_marker_with_branching(&log, 18, Some(&branching));

        let maelis_ok = purple_before == NpcQuestMarker::ClassBranchPurpleBang
            && bad_idx == Err(DialogueError::InvalidChoiceIndex(3))
            && paths_out.as_ref().is_ok_and(|o| {
                o.action_taken == DialogueAction::OpenLevelingPaths
                    && o.leveling_routes.as_ref().is_some_and(|r| r.len() == 4)
            })
            && close_out
                .as_ref()
                .is_ok_and(|o| o.action_taken == DialogueAction::Close)
            && branch_res.is_ok()
            && marker_after_branch == NpcQuestMarker::AvailableGoldBang;

        h.check(
            BugSeverity::Medium,
            "quest_sim::chronicler_maelis",
            maelis_ok,
            "Chronicler Maelis purple branch marker, 4-path viewer, and dialogue bounds validation",
            "ClassBranchPurpleBang -> InvalidChoiceIndex(3) -> 4 routes -> Close -> AvailableGoldBang after branch",
            format!("before={purple_before:?}, after={marker_after_branch:?}"),
        );
    } else {
        h.check(
            BugSeverity::Critical,
            "quest_sim::npcs",
            false,
            "Chronicler Maelis NPC missing",
            "Some(NpcQuestGiver)",
            "None",
        );
    }

    // 4. SWTOR 3-choice dialogue wheel (Tank / DPS / Heals) on Captain Elara & Sentinel Varen + Valenford Prosperity.
    if let (Some(elara), Some(maelis), Some(varen)) = (
        find_veldris_npc("captain_elara"),
        find_veldris_npc("chronicler_maelis"),
        find_veldris_npc("sentinel_varen"),
    ) {
        let mut log = QuestLog::new();
        let mut town_state = TownLivingState::new();
        let mut leveling = LevelingProgress::at_level(20);

        let elara_node = elara.interact(&log, leveling.level);
        let wheel_ok = elara_node.choices[0].tone == DialogueTone::VanguardNoble
            && elara_node.choices[0].resolution_style == QuestResolutionStyle::VanguardShield
            && elara_node.choices[1].tone == DialogueTone::BoldTactical
            && elara_node.choices[1].resolution_style == QuestResolutionStyle::FlankAndStrike
            && elara_node.choices[2].tone == DialogueTone::CompassionateArcane
            && elara_node.choices[2].resolution_style == QuestResolutionStyle::MendAndProtect;

        h.check(
            BugSeverity::High,
            "quest_sim::swtor_wheel",
            wheel_ok,
            "Captain Elara SWTOR 3-choice dialogue wheel maps slots 0/1/2 to Tank/DPS/Heals",
            "0=VanguardNoble(Tank), 1=BoldTactical(DPS), 2=CompassionateArcane(Heals)",
            format!(
                "tones=[{:?}, {:?}, {:?}]",
                elara_node.choices[0].tone, elara_node.choices[1].tone, elara_node.choices[2].tone
            ),
        );

        let vf_before = town_state.town(TownId::Valenford).prosperity;

        // Complete all 3 Captain Elara Valenford quests using Tank (0), DPS (1), and Heals (2) choices.
        let mut all_dialogue_ok = true;
        for choice_slot in [0u8, 1u8, 2u8] {
            for _step in 0..4 {
                if elara
                    .choose_dialogue_option(choice_slot, &mut log, &mut town_state, &mut leveling)
                    .is_err()
                {
                    all_dialogue_ok = false;
                }
            }
        }
        // Complete Chronicler Maelis's Valenford tavern stage quest (slot 0 accepts on purple bang, then stages 0/1/2).
        for _step in 0..4 {
            if maelis
                .choose_dialogue_option(0, &mut log, &mut town_state, &mut leveling)
                .is_err()
            {
                all_dialogue_ok = false;
            }
        }
        // Also complete Sentinel Varen's first Durnwick quest with Heals (2) choice.
        for _step in 0..4 {
            if varen
                .choose_dialogue_option(2, &mut log, &mut town_state, &mut leveling)
                .is_err()
            {
                all_dialogue_ok = false;
            }
        }

        let vf = town_state.town(TownId::Valenford);
        let affinity_tracked = log.affinity.vanguard_shield_count > 0
            && log.affinity.flank_and_strike_count > 0
            && log.affinity.mend_and_protect_count > 0;
        let prosperity_ok = all_dialogue_ok
            && vf_before == BASELINE_TOWN_PROSPERITY
            && vf.prosperity == MAX_TOWN_PROSPERITY
            && vf.merchant_discount_percent == MAX_MERCHANT_DISCOUNT_PERCENT
            && vf.discounted_price(1_000) == 850
            && vf.militia_strength_multiplier > 1.65
            && vf.has_feature(WorldFeature::NorthernFordBridgeShortcut)
            && vf.has_feature(WorldFeature::GildedStagTavernTournaments)
            && affinity_tracked;

        h.check(
            BugSeverity::High,
            "quest_sim::valenford_prosperity",
            prosperity_ok,
            "Completing all 4 Valenford quests maximizes prosperity (100), merchant discount (15%), militia, and shortcuts",
            "prosperity=100, discount=15%, price(1000)=850, Tank/DPS/Heals affinity > 0",
            format!(
                "ok={all_dialogue_ok}, prosperity={}, discount={}%, price={}, tank={}, dps={}, heals={}",
                vf.prosperity,
                vf.merchant_discount_percent,
                vf.discounted_price(1_000),
                log.affinity.vanguard_shield_count,
                log.affinity.flank_and_strike_count,
                log.affinity.mend_and_protect_count,
            ),
        );
    } else {
        h.check(
            BugSeverity::Critical,
            "quest_sim::npcs",
            false,
            "One or more flagship NPCs missing (Elara/Maelis/Varen)",
            "All 3 NPCs present",
            "Missing NPC",
        );
    }

    // 5. Level 4 separate characters independently from Lv. 1 to Lv. 60 on each of the 4 leveling paths.
    for path in LevelingPathKind::all() {
        let mut progress = LevelingProgress::new();
        let mut saw_branch_window = false;
        let mut saw_max_level = false;
        let mut clears = 0u32;

        while !progress.is_max_level() && clears < 5_000 {
            let route = progress.active_route(path);
            let summary = progress.award_xp(path, route.suggested_xp_per_clear);
            if summary.entered_role_branch_window {
                saw_branch_window = true;
            }
            if summary.reached_max_level {
                saw_max_level = true;
            }
            clears += 1;
        }

        let other_paths_zero = LevelingPathKind::all()
            .into_iter()
            .filter(|&other| other != path)
            .all(|other| progress.xp_for_path(other) == 0);

        let path_ok = progress.level == MAX_PLAYER_LEVEL
            && progress.total_xp >= xp_required_to_reach_level(MAX_PLAYER_LEVEL)
            && saw_branch_window
            && saw_max_level
            && progress.dominant_path() == Some(path)
            && (progress.path_share(path) - 1.0).abs() < 1e-6
            && other_paths_zero;

        h.check(
            BugSeverity::Critical,
            "quest_sim::leveling_paths",
            path_ok,
            format!("Independent Lv. 1 -> Lv. 60 climb on path {:?}", path),
            "level=60, entered_role_branch_window=true, path_share=1.0, zero cross-path leakage",
            format!(
                "level={}, clears={}, branch_win={}, max_ev={}, dom={:?}, share={:.3}",
                progress.level,
                clears,
                saw_branch_window,
                saw_max_level,
                progress.dominant_path(),
                progress.path_share(path),
            ),
        );
    }

    h.finish()
}

// ============================================================================
// AI Agent 2: ExploitAndDupeRedTeamBot
// ============================================================================

/// Autonomous AI Playtester 2: red-team attacker exercising every anti-cheat, anti-scouting,
/// anti-duplication, cap enforcement, lockpick Karma flag, and crash-restart WAL recovery
/// invariant against a live [`UnifiedRealmServer`].
pub async fn run_exploit_and_dupe_red_team_bot() -> AgentPlaytestResult {
    let mut h = AgentHarness::new("ExploitAndDupeRedTeamBot", "REDTEAM");

    let temp_dir = match QaTempDir::new("redteam_wal") {
        Ok(d) => d,
        Err(e) => {
            h.check(
                BugSeverity::Critical,
                "redteam::setup",
                false,
                "Create temporary WAL directory for UnifiedRealmServer",
                "Ok(QaTempDir)",
                format!("Err({e})"),
            );
            return h.finish();
        }
    };

    let cfg = UnifiedServerConfig::default();
    let mut server = match UnifiedRealmServer::boot(temp_dir.path(), cfg.clone()).await {
        Ok(s) => s,
        Err(e) => {
            h.check(
                BugSeverity::Critical,
                "net_mmo::unified_boot",
                false,
                "Boot live UnifiedRealmServer",
                "Ok(UnifiedRealmServer)",
                format!("Err({e})"),
            );
            return h.finish();
        }
    };

    // Spawn attacker (Alice) and estate owner / seller (Bob).
    let alice_entity = match server.spawn_realm_player(
        101,
        "alice_red",
        Race::HighElf,
        PlayableRace::HighElf,
        BaseArchetype::Fighter,
        ZONE_VALENFORD_TOWN,
        [10.0, 0.9, 0.0],
        1_000,
    ) {
        Ok(id) => id,
        Err(e) => {
            h.check(
                BugSeverity::Critical,
                "net_mmo::spawn",
                false,
                "Spawn red-team attacker entity",
                "Ok(entity_id)",
                format!("Err({e})"),
            );
            let _ = server.shutdown().await;
            return h.finish();
        }
    };
    let _ = server.spawn_realm_player(
        202,
        "bob_victim",
        Race::Human,
        PlayableRace::Human,
        BaseArchetype::Mage,
        ZONE_VALENFORD_TOWN,
        [14.0, 0.9, 0.0],
        1_000,
    );

    // 1. Invalid auth token + unauthenticated move rejected BEFORE touching zone actors.
    let rogue_conn = server.open_connection();
    let bad_hs = encode_client_cmd(
        WireCodec::CompactBinary,
        &CanonicalClientCommand::Handshake {
            protocol_version: PROTOCOL_VERSION,
            preferred_codec: WireCodec::CompactBinary,
            session_token: "forged-redteam-token-000".to_string(),
        },
    )
    .unwrap_or_default();
    let auth_res = server
        .handle_wire_frame(rogue_conn, WireCodec::CompactBinary, &bad_hs, 1_050)
        .await;
    let unauth_move = encode_client_cmd(
        WireCodec::CompactBinary,
        &CanonicalClientCommand::Move {
            seq: 1,
            timestamp_ms: 1_100,
            position: [10.5, 0.9, 0.0],
            yaw: 0.0,
            is_sprinting: false,
        },
    )
    .unwrap_or_default();
    let unauth_res = server
        .handle_wire_frame(rogue_conn, WireCodec::CompactBinary, &unauth_move, 1_100)
        .await;
    h.check(
        BugSeverity::Critical,
        "net_proto::session_auth",
        matches!(auth_res, Err(UnifiedError::Session(SessionError::InvalidSessionToken)))
            && matches!(unauth_res, Err(UnifiedError::Session(SessionError::SessionNotAuthenticated)))
            && server.zone_commands_processed() == 0,
        "Forged auth token & unauthenticated move must be rejected before zone actors",
        "InvalidSessionToken + SessionNotAuthenticated + zone_commands_processed=0",
        format!(
            "auth={:?}, unauth={:?}, zone_cmds={}",
            auth_res.err(),
            unauth_res.err(),
            server.zone_commands_processed()
        ),
    );

    // 2. Packet flood rate limit at ingress.
    let mut hit_rate_limit = false;
    for _ in 0..(cfg.ingress_max_burst_packets + 10) {
        if matches!(
            server
                .handle_wire_frame(rogue_conn, WireCodec::CompactBinary, &unauth_move, 1_100)
                .await,
            Err(UnifiedError::RateLimited(_))
        ) {
            hit_rate_limit = true;
            break;
        }
    }
    h.check(
        BugSeverity::Critical,
        "net_proto::rate_limiter",
        hit_rate_limit && server.zone_commands_processed() == 0,
        "Packet flood must trigger ingress TokenBucketRateLimiter before zone actors",
        "RateLimited + zone_commands_processed=0",
        format!(
            "hit_rate_limit={hit_rate_limit}, zone_cmds={}",
            server.zone_commands_processed()
        ),
    );

    // Authenticate Alice on BOTH CompactBinary and JsonNdjson connections.
    let alice_token = server.mint_session_token(101, 7007);
    let alice_bin_conn = server.open_connection();
    let bin_hs = encode_client_cmd(
        WireCodec::CompactBinary,
        &CanonicalClientCommand::Handshake {
            protocol_version: PROTOCOL_VERSION,
            preferred_codec: WireCodec::CompactBinary,
            session_token: alice_token.clone(),
        },
    )
    .unwrap_or_default();
    let _ = server
        .handle_wire_frame(alice_bin_conn, WireCodec::CompactBinary, &bin_hs, 1_100)
        .await;

    let alice_json_conn = server.open_connection();
    let json_hs = encode_client_cmd(
        WireCodec::JsonNdjson,
        &CanonicalClientCommand::Handshake {
            protocol_version: PROTOCOL_VERSION,
            preferred_codec: WireCodec::JsonNdjson,
            session_token: alice_token,
        },
    )
    .unwrap_or_default();
    let _ = server
        .handle_wire_frame(alice_json_conn, WireCodec::JsonNdjson, &json_hs, 1_100)
        .await;

    // Establish legitimate move baseline at [11.0, 0.9, 0.0], t=1200ms (1m in 200ms = 5 m/s).
    let legit_move = encode_client_cmd(
        WireCodec::CompactBinary,
        &CanonicalClientCommand::Move {
            seq: 1,
            timestamp_ms: 1_200,
            position: [11.0, 0.9, 0.0],
            yaw: 0.0,
            is_sprinting: false,
        },
    )
    .unwrap_or_default();
    let legit_res = server
        .handle_wire_frame(alice_bin_conn, WireCodec::CompactBinary, &legit_move, 1_200)
        .await;
    h.check(
        BugSeverity::High,
        "net_proto::movement_baseline",
        matches!(legit_res, Ok((CanonicalServerEvent::WorldDelta { .. }, _))),
        "Legitimate 5.0 m/s walk should be accepted by MovementValidator",
        "Ok(WorldDelta)",
        format!("{:?}", legit_res.map(|(ev, _)| ev)),
    );

    // 3. Speedhack (18 m/s): 3.6m in 200ms while sprinting.
    let speedhack_bytes = encode_client_cmd(
        WireCodec::CompactBinary,
        &CanonicalClientCommand::Move {
            seq: 2,
            timestamp_ms: 1_400,
            position: [14.6, 0.9, 0.0],
            yaw: 0.0,
            is_sprinting: true,
        },
    )
    .unwrap_or_default();
    let speed_err = server
        .handle_wire_frame(alice_bin_conn, WireCodec::CompactBinary, &speedhack_bytes, 1_400)
        .await;
    let pos_after_speed = server.movement_validator().last_accepted(alice_entity);
    h.check(
        BugSeverity::Critical,
        "net_proto::anticheat_speedhack",
        matches!(speed_err, Err(UnifiedError::Movement(MovementRejection::SpeedHack { .. })))
            && pos_after_speed == Some(([11.0, 0.9, 0.0], 1_200))
            && server.movement_validator().strikes(alice_entity) == 1,
        "18 m/s speedhack must be rejected without advancing position",
        "Err(SpeedHack), last_accepted=[11.0, 0.9, 0.0], strikes=1",
        format!(
            "res={:?}, last={pos_after_speed:?}, strikes={}",
            speed_err.err(),
            server.movement_validator().strikes(alice_entity)
        ),
    );

    // 4. Illegal teleport (50m jump even over 10s).
    let teleport_bytes = encode_client_cmd(
        WireCodec::CompactBinary,
        &CanonicalClientCommand::Move {
            seq: 3,
            timestamp_ms: 11_200,
            position: [61.0, 0.9, 0.0],
            yaw: 0.0,
            is_sprinting: true,
        },
    )
    .unwrap_or_default();
    let tp_err = server
        .handle_wire_frame(alice_bin_conn, WireCodec::CompactBinary, &teleport_bytes, 1_500)
        .await;
    h.check(
        BugSeverity::Critical,
        "net_proto::anticheat_teleport",
        matches!(tp_err, Err(UnifiedError::Movement(MovementRejection::IllegalTeleport { .. }))),
        "50m illegal teleport must be rejected by MovementValidator",
        "Err(IllegalTeleport)",
        format!("{:?}", tp_err.err()),
    );

    // 5. Vertical flyhack (+6m climb without jumping).
    let fly_bytes = encode_client_cmd(
        WireCodec::CompactBinary,
        &CanonicalClientCommand::Move {
            seq: 4,
            timestamp_ms: 2_200,
            position: [12.0, 6.9, 0.0],
            yaw: 0.0,
            is_sprinting: false,
        },
    )
    .unwrap_or_default();
    let fly_err = server
        .handle_wire_frame(alice_bin_conn, WireCodec::CompactBinary, &fly_bytes, 1_600)
        .await;
    h.check(
        BugSeverity::Critical,
        "net_proto::anticheat_flyhack",
        matches!(fly_err, Err(UnifiedError::Movement(MovementRejection::VerticalExploit { .. }))),
        "Vertical flyhack (+6m climb) must be rejected by MovementValidator",
        "Err(VerticalExploit)",
        format!("{:?}", fly_err.err()),
    );

    // 6. Exceeding 10,000g & 40-slot Town Banker hard caps.
    let bank_ok = server
        .domains()
        .banker_deposit_gold("alice_red", TOWN_BANKER_GOLD_CAP)
        .await;
    let bank_overflow = server.domains().banker_deposit_gold("alice_red", 1).await;
    let mut all_40_ok = true;
    for slot in 0..TOWN_BANKER_SLOT_CAP {
        if server
            .domains()
            .banker_deposit_item("alice_red", format!("bank_item_{slot:02}"))
            .await
            .is_err()
        {
            all_40_ok = false;
        }
    }
    let slot_41_err = server
        .domains()
        .banker_deposit_item("alice_red", "bank_item_overflow_41")
        .await;
    h.check(
        BugSeverity::High,
        "world_store::banker_caps",
        bank_ok.is_ok()
            && matches!(bank_overflow, Err(DomainError::BankerGoldCapExceeded { .. }))
            && all_40_ok
            && matches!(slot_41_err, Err(DomainError::BankerItemSlotCapExceeded { .. })),
        "Safe-zone Town Banker must enforce 10,000g gold cap and 40-slot item cap",
        "10k ok, +1g BankerGoldCapExceeded, 40 items ok, 41st BankerItemSlotCapExceeded",
        format!(
            "gold_ok={}, gold_over={:?}, all40={}, slot41={:?}",
            bank_ok.is_ok(),
            bank_overflow.err(),
            all_40_ok,
            slot_41_err.err()
        ),
    );

    // 7. 1-castle-per-guild hard cap violation.
    let _ = server
        .domains()
        .register_guild("guild_iron_oath", "Iron Oath")
        .await;
    let c1 = server
        .domains()
        .register_castle("highspire_citadel", Some("guild_iron_oath".into()), 10)
        .await;
    let c2_err = server
        .domains()
        .register_castle("ironhollow_keep", Some("guild_iron_oath".into()), 8)
        .await;
    h.check(
        BugSeverity::Critical,
        "world_store::castle_cap",
        c1.is_ok() && matches!(c2_err, Err(DomainError::GuildAlreadyHoldsCastle { .. })),
        "Single guild must be strictly capped at 1 castle",
        "First castle Ok, second castle Err(GuildAlreadyHoldsCastle)",
        format!("c1_ok={}, c2={:?}", c1.is_ok(), c2_err.err()),
    );

    // 8. Hidden ShadowBaneElite guard inspection across BOTH JSON & Binary BEFORE combat (zero leak!).
    let estate_num = 777u64;
    let guard_eid = 99_001u64;
    let hired = server
        .register_estate_with_guard(
            estate_num,
            "bob_vault_manor",
            "bob_victim",
            guard_eid,
            "shadow_guard_01",
            GuardTier::ShadowBaneElite,
            [18.0, 0.9, 4.0],
        )
        .await;
    let mut pre_combat_redacted_both = hired
        .as_ref()
        .is_ok_and(|g| g.revealed_tier.is_none() && g.display_name == REDACTED_GUARD_LABEL);
    let mut leak_detail = String::new();
    for (conn, codec) in [
        (alice_bin_conn, WireCodec::CompactBinary),
        (alice_json_conn, WireCodec::JsonNdjson),
    ] {
        let req = encode_client_cmd(
            codec,
            &CanonicalClientCommand::InspectEstateGuards {
                estate_id: estate_num,
            },
        )
        .unwrap_or_default();
        match server.handle_wire_frame(conn, codec, &req, 1_700).await {
            Ok((_ev, raw_reply)) => {
                let raw_text = String::from_utf8_lossy(&raw_reply);
                let leaked_text = raw_text.contains("ShadowBaneElite");
                let decoded = decode_server_event(codec, &raw_reply);
                let view_clean = matches!(
                    decoded,
                    Ok(CanonicalServerEvent::EstateGuardView { ref guards, .. })
                    if guards.len() == 1
                        && guards[0].display_label == REDACTED_GUARD_LABEL
                        && guards[0].hidden_guard_tier.is_none()
                );
                if leaked_text || !view_clean {
                    pre_combat_redacted_both = false;
                    leak_detail.push_str(&format!(
                        "{codec:?}: leaked_text={leaked_text}, decoded={decoded:?}; "
                    ));
                }
            }
            Err(e) => {
                pre_combat_redacted_both = false;
                leak_detail.push_str(&format!("{codec:?}: err={e}; "));
            }
        }
    }
    h.check(
        BugSeverity::Critical,
        "net_proto::hidden_guard_redaction",
        pre_combat_redacted_both,
        "ShadowBaneElite guard tier must NEVER leak across JSON or Binary wire before combat",
        "Both codecs show REDACTED_GUARD_LABEL and hidden_guard_tier=None",
        if leak_detail.is_empty() {
            "clean".to_string()
        } else {
            leak_detail
        },
    );

    // Engage in combat and verify reveal works post-combat.
    let reveal_res = server
        .engage_estate_guard_in_combat(alice_bin_conn, estate_num, guard_eid)
        .await;
    h.check(
        BugSeverity::Medium,
        "housing_sim::combat_guard_reveal",
        reveal_res
            .as_ref()
            .is_ok_and(|g| g.revealed_tier == Some(GuardTier::ShadowBaneElite)),
        "Engaging hidden ShadowBaneElite guard in combat reveals true tier",
        "revealed_tier == Some(ShadowBaneElite)",
        format!("{reveal_res:?}"),
    );

    // 9. Breaking a lockpick must NEVER leak sweet_spot_deg and MUST trigger instant Karma flag!
    let mut lock_sess = LockpickSession::new(LockDifficulty::Masterwork, 142.5);
    let sess_json = serde_json::to_string(&lock_sess).unwrap_or_default();
    let sweet_spot_hidden = !sess_json.contains("sweet_spot") && !sess_json.contains("142.5");
    let mut broke_fb = None;
    for _ in 0..12 {
        let fb = lock_sess.attempt_turn(10.0, 1.0, 10);
        if fb.pick_broke {
            broke_fb = Some(fb);
            break;
        }
    }
    let mut sim_world = SimWorld::new();
    let thief_e = sim_world.spawn_player("thief_red", BaseArchetype::Fighter, Vec3::ZERO);
    let karma_from_break = broke_fb
        .as_ref()
        .map_or(0, |fb| fb.karma_penalty);
    let sim_pvp = sim_world.apply_robbery_criminal_flag(thief_e, karma_from_break);
    let helper_pvp = apply_criminal_karma(PvpFlagState::Neutral, karma_from_break);
    let lockpick_ok = sweet_spot_hidden
        && broke_fb.as_ref().is_some_and(|fb| {
            fb.pick_broke
                && fb.alarm_triggered
                && fb.criminal_flag_triggered
                && fb.karma_penalty == LOCKPICK_FAIL_KARMA_PENALTY
        })
        && matches!(
            sim_pvp,
            Ok(PvpFlagState::Chaotic {
                karma,
                pk_count: 0
            }) if karma == LOCKPICK_FAIL_KARMA_PENALTY
        )
        && matches!(
            helper_pvp,
            PvpFlagState::Chaotic {
                karma,
                pk_count: 0
            } if karma == LOCKPICK_FAIL_KARMA_PENALTY
        );
    h.check(
        BugSeverity::Critical,
        "housing_sim::lockpick_karma",
        lockpick_ok,
        "Lockpick sweet spot stays hidden and snapping pick triggers instant Chaotic Karma flag",
        "sweet_spot hidden, pick_broke+alarm+criminal_flag, Chaotic { karma: 200 }",
        format!("hidden={sweet_spot_hidden}, fb={broke_fb:?}, sim_pvp={sim_pvp:?}"),
    );

    // 10. Duplicate Auction `op_id` replay deduplication + payload TAMPER rejection (`IdempotencyConflict`).
    let _ = server
        .domains()
        .credit_gold("alice_red", "op_seed_gold", 5_000)
        .await;
    let _ = server
        .domains()
        .register_item("bob_victim", "op_reg_1", "item_blade_01", "Mythril Blade")
        .await;
    let _ = server
        .domains()
        .register_item("bob_victim", "op_reg_2", "item_crown_02", "Solar Crown")
        .await;
    let _ = server
        .domains()
        .list_item(
            "bob_victim",
            "op_list_1",
            "auc_red_001",
            "item_blade_01",
            1_000,
            "highspire_citadel",
        )
        .await;
    let _ = server
        .domains()
        .list_item(
            "bob_victim",
            "op_list_2",
            "auc_red_002",
            "item_crown_02",
            2_000,
            "highspire_citadel",
        )
        .await;

    let buy1 = server
        .domains()
        .settle_auction("alice_red", "op_buy_red_1", "auc_red_001")
        .await;
    let replay1 = server
        .domains()
        .settle_auction("alice_red", "op_buy_red_1", "auc_red_001")
        .await;
    // Tamper attempt: reuse EXACT same `op_id` ("op_buy_red_1") against DIFFERENT listing ("auc_red_002")!
    let tamper_res = server
        .domains()
        .settle_auction("alice_red", "op_buy_red_1", "auc_red_002")
        .await;

    let bal_alice = server.domains().query_balance("alice_red").await.unwrap_or(0);
    let bal_bob = server.domains().query_balance("bob_victim").await.unwrap_or(0);
    let bal_treasury = server
        .domains()
        .query_balance("guild_treasury:guild_iron_oath")
        .await
        .unwrap_or(0);

    h.check(
        BugSeverity::Critical,
        "world_store::auction_idempotency_tamper",
        buy1.as_ref().is_ok_and(|r| !r.deduplicated && r.total_patron_paid == 1_100)
            && replay1.as_ref().is_ok_and(|r| r.deduplicated)
            && matches!(tamper_res, Err(DomainError::IdempotencyConflict { .. }))
            && bal_alice == 3_900
            && bal_bob == 1_000
            && bal_treasury == 100,
        "Auction op_id must deduplicate exact retries and reject payload-tampered reuse with IdempotencyConflict",
        "buy=1100g, replay deduplicated, tamper Err(IdempotencyConflict), alice=3900, bob=1000, treasury=100",
        format!(
            "buy_ok={}, replay_dedup={}, tamper={:?}, alice={bal_alice}, bob={bal_bob}, treas={bal_treasury}",
            buy1.is_ok(),
            replay1.as_ref().is_ok_and(|r| r.deduplicated),
            tamper_res.err()
        ),
    );

    // 11. Leave unresolved cross-zone TransferIntent, KILL + RESTART UnifiedRealmServer from WAL!
    let intent = server
        .begin_cross_zone_handoff(
            "tx_redteam_crash_abort",
            "bob_victim",
            ZONE_REDRIDGE_MINE,
            [31.5, 0.9, 0.0],
            2_500,
        )
        .await;
    let intent_frozen = intent.as_ref().is_ok_and(|st| st.is_frozen());
    let shutdown_res = server.shutdown().await;

    let rebooted = UnifiedRealmServer::boot(temp_dir.path(), cfg).await;
    match rebooted {
        Ok(srv) => {
            let aborted_matches = srv.recovery_summary().aborted_intents
                == vec!["tx_redteam_crash_abort".to_string()];
            let bob_restored = srv.handoff().authoritative_route("bob_victim")
                == Some((ZONE_VALENFORD_TOWN, 0))
                && srv.handoff().ownership_count("bob_victim") == 1;

            let post_alice = srv.domains().query_balance("alice_red").await.unwrap_or(0);
            let post_bob = srv.domains().query_balance("bob_victim").await.unwrap_or(0);
            let post_treas = srv
                .domains()
                .query_balance("guild_treasury:guild_iron_oath")
                .await
                .unwrap_or(0);
            let custody_ok = srv
                .domains()
                .query_item_custody("item_blade_01")
                .await
                .ok()
                .flatten()
                .is_some_and(|c| c.owner == ItemCustodyOwner::Player("alice_red".to_string()));
            let post_retry = srv
                .domains()
                .settle_auction("alice_red", "op_buy_red_1", "auc_red_001")
                .await;
            let post_retry_dedup = post_retry.as_ref().is_ok_and(|r| r.deduplicated);
            let alice_after_retry = srv.domains().query_balance("alice_red").await.unwrap_or(0);

            h.check(
                BugSeverity::Critical,
                "world_store::wal_crash_recovery",
                intent_frozen
                    && shutdown_res.is_ok()
                    && aborted_matches
                    && bob_restored
                    && post_alice == 3_900
                    && post_bob == 1_000
                    && post_treas == 100
                    && custody_ok
                    && post_retry_dedup
                    && alice_after_retry == 3_900,
                "Server kill+restart from WAL must explicitly abort unresolved TransferIntent with zero gold/item duplication",
                "aborted=['tx_redteam_crash_abort'], bob in Zone 0 (count=1), alice=3900, bob=1000, treas=100, post-restart op_id dedup",
                format!(
                    "aborted={:?}, route={:?}, alice={post_alice}, bob={post_bob}, treas={post_treas}, custody={custody_ok}, dedup={post_retry_dedup}",
                    srv.recovery_summary().aborted_intents,
                    srv.handoff().authoritative_route("bob_victim")
                ),
            );
            let _ = srv.shutdown().await;
        }
        Err(e) => {
            h.check(
                BugSeverity::Critical,
                "world_store::wal_crash_recovery",
                false,
                "Reboot UnifiedRealmServer from WAL after shutdown",
                "Ok(UnifiedRealmServer)",
                format!("Err({e})"),
            );
        }
    }

    h.finish()
}

// ============================================================================
// AI Agent 3: EconomyAndCraftingBot
// ============================================================================

/// Autonomous AI Playtester 3: validates universal race-agnostic crafting across all 9
/// playable races, uniform/tool gates & PvP vulnerability penalties, Lumberjack tree
/// felling & regrowth, Mining->Blacksmithing, Skinning->Leatherworking, Cloth->Weaving,
/// and `Cardsmith` crafting directly into `CardCollection` with owned-card deck-builder gates.
pub async fn run_economy_and_crafting_bot() -> AgentPlaytestResult {
    let mut h = AgentHarness::new("EconomyAndCraftingBot", "CRAFT");

    // 1. Universal race-agnostic crafting across all 9 races & all 13 professions (including Hunting, Fishing, Gardening, Woodworking, Cooking, Apothecary & Cardsmith).
    let mut universal_ok = ALL_PLAYABLE_RACES.len() == 9 && ALL_UNIVERSAL_PROFESSIONS.len() == 13;
    for race in ALL_PLAYABLE_RACES {
        if race.max_professions().is_some() {
            universal_ok = false;
        }
        let mut sheet = CharacterProfessions::new(format!("artisan_{race:?}"), race);
        sheet.learn_all_professions();
        if sheet.learned_count() != 13
            || !ALL_UNIVERSAL_PROFESSIONS
                .iter()
                .all(|&p| race.can_learn_profession(p) && sheet.has_learned(p))
        {
            universal_ok = false;
        }
    }
    h.check(
        BugSeverity::High,
        "crafting_sim::universal_professions",
        universal_ok,
        "All 9 playable races must learn all 13 universal professions with zero caps",
        "9 races x 13 professions, max_professions=None",
        format!(
            "races={}, profs={}, ok={universal_ok}",
            ALL_PLAYABLE_RACES.len(),
            ALL_UNIVERSAL_PROFESSIONS.len()
        ),
    );

    // 2. Uniform/tool gates & PvP vulnerability defense penalty across all 7 professions.
    let combat = EquippedLoadout::combat_ready();
    let mut gates_and_pvp_ok = !combat.uniform.is_vulnerable_in_pvp()
        && (combat.pvp_defense_multiplier() - 1.0).abs() < f32::EPSILON;
    for prof in ALL_UNIVERSAL_PROFESSIONS {
        let req = UniformRequirement::for_profession(prof);
        let combat_rej = matches!(
            req.validate_loadout(&combat),
            Err(ProfessionError::WrongUniform {
                equipped: UniformKind::CombatArmor,
                ..
            })
        );
        let no_tool_rej = matches!(
            req.validate_loadout(&EquippedLoadout::new(req.uniform, None)),
            Err(ProfessionError::MissingOrWrongTool { equipped: None, .. })
        );
        let wrong_tool = if req.tool == ToolKind::Pickaxe {
            ToolKind::FellingAxe
        } else {
            ToolKind::Pickaxe
        };
        let wrong_tool_rej = matches!(
            req.validate_loadout(&EquippedLoadout::new(req.uniform, Some(wrong_tool))),
            Err(ProfessionError::MissingOrWrongTool { .. })
        );
        let valid_ok = req
            .validate_loadout(&EquippedLoadout::for_profession(prof))
            .is_ok();
        let pvp_vuln = req.uniform.is_vulnerable_in_pvp()
            && req.pvp_defense_multiplier() > 0.0
            && req.pvp_defense_multiplier() < 1.0
            && req.effective_pvp_defense(200.0) < 200.0;
        if !(combat_rej && no_tool_rej && wrong_tool_rej && valid_ok && pvp_vuln) {
            gates_and_pvp_ok = false;
        }
    }
    h.check(
        BugSeverity::High,
        "crafting_sim::uniform_tool_pvp_gates",
        gates_and_pvp_ok,
        "All 7 professions must enforce exact uniform+tool loadouts and apply PvP defense vulnerability",
        "CombatArmor rejected, missing/wrong tool rejected, exact gear ok, effective_pvp_defense < 200",
        format!("gates_and_pvp_ok={gates_and_pvp_ok}"),
    );

    // 3. Lumberjack tree felling, falling state rejection, and deterministic regrowth.
    let mut lumber_profs = CharacterProfessions::new("rowan_lumber", PlayableRace::HighElf);
    let lumber_gear = EquippedLoadout::for_profession(ProfessionKind::Lumberjack);
    let mut oak = TimberNode::new("qa_oak_01", TreeSpecies::Oak, 75, 4, 110, 300.0);
    let combat_chop_err = oak.chop(&mut lumber_profs, &combat, 10.0);
    let swing1 = oak.chop(&mut lumber_profs, &lumber_gear, 10.0);
    let swing2 = oak.chop(&mut lumber_profs, &lumber_gear, 11.0);
    let swing3 = oak.chop(&mut lumber_profs, &lumber_gear, 12.0);
    let falling_state = oak.state_at(13.0);
    let falling_chop_err = oak.chop(&mut lumber_profs, &lumber_gear, 13.0);
    let stump_state = oak.state_at(20.0);
    let regrew = oak.sync_regrowth(312.0);
    let regrown_state = oak.state_at(312.0);

    let lumber_ok = matches!(combat_chop_err, Err(ProfessionError::WrongUniform { .. }))
        && matches!(swing1, Ok(ChopOutcome::Damaged { remaining_health: 50, .. }))
        && matches!(swing2, Ok(ChopOutcome::Damaged { remaining_health: 25, .. }))
        && matches!(
            swing3,
            Ok(ChopOutcome::Felled {
                ref item_id,
                quantity: 4,
                regrow_at_sec,
                ..
            }) if item_id == "oak_log" && (regrow_at_sec - 312.0).abs() < 1e-6
        )
        && falling_state == TimberState::Falling
        && matches!(
            falling_chop_err,
            Err(ProfessionError::TimberNodeNotStanding {
                state: TimberState::Falling,
                ..
            })
        )
        && stump_state == TimberState::StumpRegrowing
        && regrew
        && regrown_state == TimberState::Standing
        && oak.health == 75;
    h.check(
        BugSeverity::High,
        "crafting_sim::lumberjack_regrowth",
        lumber_ok,
        "Lumberjack tree felling yields logs, enters Falling -> StumpRegrowing, and regrows at 312s",
        "Felled(oak_log x4) -> Falling -> StumpRegrowing -> Standing(75 HP)",
        format!("falling={falling_state:?}, stump={stump_state:?}, regrew={regrew}, hp={}", oak.health),
    );

    // 4. Mining -> Blacksmithing pipeline (including atomic skill gate rejection).
    let mut smith_profs = CharacterProfessions::new("borin_qa", PlayableRace::StonekinDwarf);
    let miner = EquippedLoadout::for_profession(ProfessionKind::Mining);
    let smith = EquippedLoadout::for_profession(ProfessionKind::Blacksmithing);
    let mut inv = CraftingInventory::new();
    let mut iron = ResourceNode::ore_vein("qa_iron", "iron_ore", 12, 3, 55);
    let mut coal = ResourceNode::ore_vein("qa_coal", "coal", 10, 2, 45);
    for _ in 0..3 {
        if let Ok(g) = iron.harvest(&mut smith_profs, &miner) {
            inv.add(g.item_id, g.quantity);
        }
    }
    for _ in 0..2 {
        if let Ok(g) = coal.harvest(&mut smith_profs, &miner) {
            inv.add(g.item_id, g.quantity);
        }
    }
    for _ in 0..10 {
        let _ = craft_recipe(&mut smith_profs, &smith, &mut inv, "smelt_iron_ingot");
    }
    inv.add("cured_leather", 2);
    inv.add("leather_strip", 1);
    let low_skill_plate = craft_recipe(&mut smith_profs, &smith, &mut inv, "heavy_plate_cuirass");
    let ingots_preserved = inv.count("iron_ingot") == 10;
    smith_profs.set_level(ProfessionKind::Blacksmithing, 20);
    let sword = craft_recipe(&mut smith_profs, &smith, &mut inv, "forged_iron_longsword");
    let plate = craft_recipe(&mut smith_profs, &smith, &mut inv, "heavy_plate_cuirass");
    h.check(
        BugSeverity::High,
        "crafting_sim::mining_blacksmithing",
        matches!(low_skill_plate, Err(CraftError::InsufficientSkill { required: 20, .. }))
            && ingots_preserved
            && sword
                .as_ref()
                .is_ok_and(|o| o.output_item_id == "iron_longsword" && o.output_category == ItemCategory::MeleeWeapon)
            && plate
                .as_ref()
                .is_ok_and(|o| o.output_item_id == "heavy_plate_cuirass" && o.output_category == ItemCategory::HeavyArmor),
        "Mining -> Blacksmithing smelts ingots, enforces Lv. 20 skill gate atomically, and forges sword + plate",
        "InsufficientSkill(20) atomic, forged_iron_longsword + heavy_plate_cuirass crafted",
        format!(
            "low_err={:?}, preserved={ingots_preserved}, sword_ok={}, plate_ok={}",
            low_skill_plate.err(),
            sword.is_ok(),
            plate.is_ok()
        ),
    );

    // 5. Skinning -> Leatherworking pipeline.
    let mut leather_profs = CharacterProfessions::new("grak_qa", PlayableRace::IronhideOrc);
    leather_profs.set_level(ProfessionKind::Leatherworking, 15);
    let skinner = EquippedLoadout::for_profession(ProfessionKind::Skinning);
    let leatherworker = EquippedLoadout::for_profession(ProfessionKind::Leatherworking);
    let mut linv = CraftingInventory::new();
    let mut carcass_depleted_enforced = true;
    for i in 0..8 {
        let mut wolf = ResourceNode::beast_carcass(format!("qa_wolf_{i}"), "raw_beast_hide", 2, 30);
        if let Ok(h_out) = wolf.harvest(&mut leather_profs, &skinner) {
            linv.add(h_out.item_id, h_out.quantity);
        }
        if !matches!(
            wolf.harvest(&mut leather_profs, &skinner),
            Err(ProfessionError::NodeDepleted { .. })
        ) {
            carcass_depleted_enforced = false;
        }
    }
    for _ in 0..8 {
        let _ = craft_recipe(&mut leather_profs, &leatherworker, &mut linv, "cure_beast_leather");
    }
    for _ in 0..2 {
        let _ = craft_recipe(&mut leather_profs, &leatherworker, &mut linv, "cut_leather_strips");
    }
    let ranger_armor = craft_recipe(&mut leather_profs, &leatherworker, &mut linv, "ranger_leather_armor");
    h.check(
        BugSeverity::High,
        "crafting_sim::skinning_leatherworking",
        carcass_depleted_enforced
            && ranger_armor.as_ref().is_ok_and(|o| {
                o.output_item_id == "ranger_leather_armor"
                    && o.output_category == ItemCategory::MediumArmor
            }),
        "Skinning -> Leatherworking enforces carcass depletion, tans hides, and crafts ranger leather armor",
        "NodeDepleted enforced + ranger_leather_armor(MediumArmor)",
        format!("depleted={carcass_depleted_enforced}, armor={ranger_armor:?}"),
    );

    // 6. Cloth -> Weaving pipeline.
    let mut weaver_profs = CharacterProfessions::new("seraphina_qa", PlayableRace::Graveborn);
    weaver_profs.set_level(ProfessionKind::Weaving, 20);
    let weaver = EquippedLoadout::for_profession(ProfessionKind::Weaving);
    let mut winv = CraftingInventory::new();
    let mut flax = ResourceNode::fiber_patch("qa_flax", "flax_fiber", 7, 5, 35);
    for _ in 0..5 {
        if let Ok(g) = flax.harvest(&mut weaver_profs, &weaver) {
            winv.add(g.item_id, g.quantity);
        }
    }
    for _ in 0..10 {
        let _ = craft_recipe(&mut weaver_profs, &weaver, &mut winv, "weave_linen_cloth");
    }
    let bowstring = craft_recipe(&mut weaver_profs, &weaver, &mut winv, "spin_flax_bowstring");
    winv.add("dyed_silk_thread", 4);
    winv.add("house_timber_beam", 1);
    let robes = craft_recipe(&mut weaver_profs, &weaver, &mut winv, "arcane_mage_robes");
    let banner = craft_recipe(&mut weaver_profs, &weaver, &mut winv, "woven_guild_banner");
    h.check(
        BugSeverity::High,
        "crafting_sim::cloth_weaving",
        bowstring.is_ok()
            && robes.as_ref().is_ok_and(|o| o.output_item_id == "arcane_mage_robes")
            && banner.as_ref().is_ok_and(|o| {
                o.output_item_id == "woven_guild_banner"
                    && o.output_category == ItemCategory::GuildBanner
            }),
        "Cloth -> Weaving harvests flax, weaves linen bolts, spins bowstrings, and crafts robes + guild banner",
        "flax_bowstring + arcane_mage_robes + woven_guild_banner",
        format!(
            "bowstring={}, robes={}, banner={}",
            bowstring.is_ok(),
            robes.is_ok(),
            banner.is_ok()
        ),
    );

    // 7. Cardsmith crafting -> persistent CardCollection + owned-card DeckBuilder enforcement!
    let mut cs_profs = CharacterProfessions::new("lyra_cardsmith_qa", PlayableRace::Duskborn);
    let cs_gear = EquippedLoadout::for_profession(ProfessionKind::Cardsmith);
    let mut cs_inv = CraftingInventory::new();
    cs_inv.add(MAT_PINE_PARCHMENT, 20);
    cs_inv.add(MAT_OAK_INK, 20);
    cs_inv.add(MAT_SILVER_FOIL, 15);
    cs_inv.add(MAT_MYTHRIL_DUST, 10);
    cs_inv.add(MAT_ARCANE_ESSENCE, 5);

    // Low-level (Lv. 1) Cardsmith MUST NOT craft Mythic Lv. 90 card, and Arcane Essence stays intact.
    let mythic_blocked = craft_card(&mut cs_profs, &cs_gear, &mut cs_inv, "lore_vaelor_first_smith");
    let essence_intact = cs_inv.count(MAT_ARCANE_ESSENCE) == 5;
    h.check(
        BugSeverity::Critical,
        "crafting_sim::cardsmith_level_gate",
        matches!(
            mythic_blocked,
            Err(CardsmithError::InsufficientCardsmithLevel {
                tier: CardCraftTier::Mythic,
                required: 90,
                actual: 1,
                ..
            })
        ) && essence_intact,
        "Lv. 1 Cardsmith must NOT craft Mythic Lv. 90 cards and materials must remain untouched",
        "Err(InsufficientCardsmithLevel { Mythic, required: 90, actual: 1 }), essence=5",
        format!("res={:?}, essence={}", mythic_blocked.err(), cs_inv.count(MAT_ARCANE_ESSENCE)),
    );

    // Build CardCollection + verify DeckBuilder rejects unowned Mythic, allows 1 after crafting, rejects 2!
    let catalog = veldris_card_catalog();
    let mut collection = CardCollection::new("lyra_cardsmith_qa");
    collection.grant_starter_cards();
    let starter_ids: Vec<String> = starter_veldris_deck().cards.into_iter().map(|c| c.id).collect();

    let mut one_mythic_list = starter_ids.clone();
    one_mythic_list[0] = "lore_vaelor_first_smith".to_string();
    let unowned_deck_err = collection.build_custom_deck("Unowned Test", &one_mythic_list, &catalog);

    // Level Cardsmith to Lv. 90, craft Mythic Lord Vaelor into CardCollection!
    cs_profs.set_level(ProfessionKind::Cardsmith, 90);
    let crafted_mythic = craft_card(&mut cs_profs, &cs_gear, &mut cs_inv, "lore_vaelor_first_smith");
    let owned_after_craft = match &crafted_mythic {
        Ok(out) => collection.add_card(out.card_id.clone(), out.copies_crafted),
        Err(_) => 0,
    };

    let valid_one_copy = collection.build_custom_deck("Vaelor Deck", &one_mythic_list, &catalog);
    let mut two_mythic_list = one_mythic_list.clone();
    two_mythic_list[1] = "lore_vaelor_first_smith".to_string();
    let over_owned_err = collection.build_custom_deck("Greedy Deck", &two_mythic_list, &catalog);

    // Even when owning 3 copies of a card, MAX_COPIES_PER_CARD (2) must still block 3 copies!
    collection.add_card("water_silverglade_initiate", 1);
    let mut three_copy_list = starter_ids;
    three_copy_list[19] = "water_silverglade_initiate".to_string();
    let max_copies_err = collection.build_custom_deck("Three Copies", &three_copy_list, &catalog);

    h.check(
        BugSeverity::Critical,
        "tavern_games::cardsmith_collection_deckbuilder",
        matches!(
            unowned_deck_err,
            Err(CollectionError::InsufficientOwnedCopies {
                requested: 1,
                owned: 0,
                ..
            })
        ) && crafted_mythic
            .as_ref()
            .is_ok_and(|o| o.tier == CardCraftTier::Mythic && o.card_id == "lore_vaelor_first_smith")
            && owned_after_craft == 1
            && valid_one_copy
                .as_ref()
                .is_ok_and(|d| d.len() == MIN_DECK_SIZE && d.validate_official_pool().is_ok())
            && matches!(
                over_owned_err,
                Err(CollectionError::InsufficientOwnedCopies {
                    requested: 2,
                    owned: 1,
                    ..
                })
            )
            && matches!(
                max_copies_err,
                Err(CollectionError::Deck(DeckError::TooManyCopies {
                    copies: 3,
                    max: MAX_COPIES_PER_CARD,
                    ..
                }))
            ),
        "Lv. 90 Cardsmith crafts Mythic into CardCollection and DeckBuilder enforces owned & 2-copy limits",
        "0 owned blocked -> craft 1 -> 1 copy valid -> 2 copies blocked -> 3 owned still capped at 2",
        format!(
            "unowned={:?}, crafted={}, owned={owned_after_craft}, valid1={}, over2={:?}, max3={:?}",
            unowned_deck_err.err(),
            crafted_mythic.is_ok(),
            valid_one_copy.is_ok(),
            over_owned_err.err(),
            max_copies_err.err()
        ),
    );

    // 8. Phase 2 Professions: 6 Named Mines, Gardening (Wild + Estate Plot), Cooking/Apothecary 1+1 Buffs & Strict Blacksmithing vs Woodworking Split!
    let mines = crafting_sim::veldris_named_mines();
    let recipes = crafting_sim::default_veldris_recipes();
    let smith_zero_bows_staves = recipes
        .iter()
        .filter(|r| r.profession == ProfessionKind::Blacksmithing)
        .all(|r| {
            let id = r.output_item_id.to_ascii_lowercase();
            !id.contains("bow") && !id.contains("staff") && !id.contains("stave")
        });
    let woodworker_crafts_bows_staves_and_furniture = recipes
        .iter()
        .any(|r| r.profession == ProfessionKind::Woodworking && r.output_item_id.contains("bow"))
        && recipes
            .iter()
            .any(|r| r.profession == ProfessionKind::Woodworking && r.output_item_id.contains("staff"))
        && recipes
            .iter()
            .any(|r| {
                r.profession == ProfessionKind::Woodworking
                    && r.output_category == crafting_sim::ItemCategory::CastleAndHallFurniture
            });

    let mut active_buffs = crafting_sim::ActiveConsumableBuffs::new();
    let all_buffs = crafting_sim::default_consumable_buffs();
    let meals: Vec<_> = all_buffs
        .iter()
        .filter(|b| b.kind == crafting_sim::ConsumableBuffKind::MealBuff)
        .cloned()
        .collect();
    let elixirs: Vec<_> = all_buffs
        .iter()
        .filter(|b| b.kind == crafting_sim::ConsumableBuffKind::ElixirBuff)
        .cloned()
        .collect();
    let buffs_1_plus_1_ok = if meals.len() >= 2 && !elixirs.is_empty() {
        let _ = active_buffs.apply(meals[0].clone());
        let replaced = active_buffs.apply(meals[1].clone());
        let _ = active_buffs.apply(elixirs[0].clone());
        replaced.is_ok_and(|prev| prev.is_some())
            && active_buffs
                .meal_buff
                .as_ref()
                .is_some_and(|b| b.source_item_id == meals[1].source_item_id)
            && active_buffs.elixir_buff.is_some()
            && active_buffs.active_count() == 2
    } else {
        false
    };

    h.check(
        BugSeverity::High,
        "crafting_sim::phase2_13_professions_mines_woodworking_buffs",
        mines.len() == 6
            && smith_zero_bows_staves
            && woodworker_crafts_bows_staves_and_furniture
            && buffs_1_plus_1_ok,
        "6 Named Mines, strict Blacksmithing metal-only vs Woodworking bows/staves/furniture, and 1-Meal+1-Elixir cap",
        "mines=6, smith_no_bows_staves=true, woodworking=true, buffs_1+1=true",
        format!(
            "mines={}, smith_clean={smith_zero_bows_staves}, wood={woodworker_crafts_bows_staves_and_furniture}, buffs={buffs_1_plus_1_ok}",
            mines.len()
        ),
    );

    h.finish()
}

// ============================================================================
// AI Agent 4: TavernCompetitorBot
// ============================================================================

/// Autonomous AI Playtester 4: enforces Tavern NPC learning gates, runs a full 16-player
/// 4-round Card Tournament (with live card match simulation), a 5v5 Lane Battle, and a
/// 6v6 Medieval Skirmish (zero firearms), validates 5000-start Chess ELO upset math,
/// separate named ranks per game, anti-stall gold payouts, and zero-P2W rating-unlocked
/// skins at `5000 / 5400 / 5800 / 6200`.
pub async fn run_tavern_competitor_bot() -> AgentPlaytestResult {
    let mut h = AgentHarness::new("TavernCompetitorBot", "TAVERN");

    // 1. Tavern NPC learning gate across all 3 multiplayer games.
    let mut learner = TavernGameLearner::new();
    let mut players = Vec::with_capacity(16);
    for i in 1..=16 {
        let pid = format!("tavern_pro_{i:02}");
        let _ = learner.learn_from_tavern_npc(&pid, "valenford_innkeeper_bren");
        players.push(pid);
    }

    let mut tourney = CardTournament::new(
        "qa_veldris_cup",
        "Valenford Grand Tavern Cup",
        DEFAULT_TOURNAMENT_GOLD_POOL,
    );
    let untrained_card = tourney.register_player("untrained_outsider", &learner);
    let mut bad_lane = players[5..10].to_vec();
    bad_lane[4] = "untrained_outsider".to_string();
    let untrained_lane = LaneBattleMatch::new("qa_bad_lane", players[..5].to_vec(), bad_lane, &learner);
    let mut bad_skirmish = players[6..12].to_vec();
    bad_skirmish[5] = "untrained_outsider".to_string();
    let untrained_skirmish =
        SkirmishMatch::new("qa_bad_skirmish", players[..6].to_vec(), bad_skirmish, &learner);

    h.check(
        BugSeverity::High,
        "tavern_games::npc_learning_gate",
        matches!(untrained_card, Err(TournamentError::PlayerNotTrainedByTavernNpc(_)))
            && matches!(untrained_lane, Err(LaneBattleError::PlayerNotTrainedByTavernNpc(_)))
            && matches!(untrained_skirmish, Err(SkirmishError::PlayerNotTrainedByTavernNpc(_))),
        "Untrained players must be rejected from Card Tournament, 5v5 Lane Battle, and 6v6 Skirmish",
        "PlayerNotTrainedByTavernNpc across all 3 games",
        format!(
            "card={:?}, lane={:?}, skirmish={:?}",
            untrained_card.err(),
            untrained_lane.err(),
            untrained_skirmish.err()
        ),
    );

    // 2. Full 16-Player, 4-Round Card Tournament (with real live CardMatch execution in Round 1 Match 1!).
    let mut reg_ok = true;
    for p in &players {
        if tourney.register_player(p, &learner).is_err() {
            reg_ok = false;
        }
    }
    let auto_started = tourney.status == TournamentStatus::InProgress { current_round: 1 }
        && tourney.matches_for_round(1).len() == 8;

    // Play out Round 1 Match 1 via live CardMatch!
    let r1_m1_id = tourney
        .matches_for_round(1)
        .first()
        .map(|m| m.match_id.clone())
        .unwrap_or_default();
    let mut live_match_reported = false;
    if let Ok(mut live_match) = tourney.spawn_card_match(&r1_m1_id, 2026) {
        let mut turns = 0u32;
        while !live_match.is_finished() && turns < 80 {
            let active_id = live_match.active_player().player_id.clone();
            loop {
                if live_match.is_finished() {
                    break;
                }
                let playable = {
                    let active = live_match.active_player();
                    active
                        .hand
                        .iter()
                        .enumerate()
                        .find(|(_, c)| {
                            c.mana_cost <= active.current_mana
                                && (c.is_spell() || active.board.len() < MAX_BOARD_UNITS)
                        })
                        .map(|(i, c)| (i, c.kind))
                };
                let Some((idx, kind)) = playable else {
                    break;
                };
                match kind {
                    CardKind::Unit { .. } => {
                        let _ = live_match.play_unit(&active_id, idx);
                    }
                    CardKind::Spell { damage, .. } => {
                        let tgt = if damage > 0 {
                            SpellTarget::EnemyHero
                        } else {
                            SpellTarget::FriendlyHero
                        };
                        let _ = live_match.cast_spell(&active_id, idx, tgt);
                    }
                }
            }
            loop {
                if live_match.is_finished() {
                    break;
                }
                let next_atk = live_match
                    .active_player()
                    .board
                    .iter()
                    .find(|u| u.can_attack())
                    .map(|u| u.instance_id);
                let Some(atk_id) = next_atk else {
                    break;
                };
                let tgt = live_match
                    .opponent_player()
                    .board
                    .iter()
                    .find(|u| u.is_active_taunt())
                    .map(|u| AttackTarget::EnemyUnit(u.instance_id))
                    .unwrap_or(AttackTarget::EnemyHero);
                let _ = live_match.attack(&active_id, atk_id, tgt);
            }
            if !live_match.is_finished() {
                let _ = live_match.end_turn(&active_id);
            }
            turns += 1;
        }
        if live_match.is_finished() && tourney.report_card_match(&r1_m1_id, &live_match).is_ok() {
            live_match_reported = true;
        }
    }

    // Complete remaining matches across Rounds 1 -> 2 -> 3 -> 4 (15 matches total).
    for round in 1..=4u8 {
        let round_matches: Vec<(String, String)> = tourney
            .matches_for_round(round)
            .into_iter()
            .filter(|m| m.winner_id.is_none())
            .map(|m| (m.match_id.clone(), m.player_one.clone()))
            .collect();
        for (mid, winner) in round_matches {
            let _ = tourney.report_match_result(&mid, &winner);
        }
    }
    let payout = tourney.champion_payout();
    let tourney_ok = reg_ok
        && auto_started
        && live_match_reported
        && tourney.status == TournamentStatus::Completed
        && tourney.matches.len() == 15
        && tourney.champion.is_some()
        && tourney.champion_title.as_deref() == Some(TAVERN_CHAMPION_TITLE)
        && payout.as_ref().is_some_and(|p| p.zero_pay_to_win && p.champion_gold > p.runner_up_gold);

    h.check(
        BugSeverity::Critical,
        "tavern_games::card_tournament_16p",
        tourney_ok,
        "16-player 4-round Card Tournament with live CardMatch crowns Tavern Champion with zero-P2W payout",
        "15 matches, Completed, TAVERN_CHAMPION_TITLE, zero_pay_to_win=true",
        format!(
            "auto_started={auto_started}, live_match={live_match_reported}, status={:?}, matches={}, champ={:?}",
            tourney.status,
            tourney.matches.len(),
            tourney.champion
        ),
    );

    // 3. 5v5 Lane Battle (zero-P2W draft, tower gate, Ancient Keep kill, ELO isolation & gold payout).
    let dawn = players[..5].to_vec();
    let dusk = players[5..10].to_vec();
    let mut ratings = TavernEloRegistry::new();
    let lane_ok = match LaneBattleMatch::new("qa_lane_5v5", dawn.clone(), dusk.clone(), &learner) {
        Ok(mut lane) => {
            let roster = veldris_lane_hero_roster();
            let roster_zero_p2w = roster.len() >= 10 && roster.iter().all(|hero| hero.zero_pay_to_win);
            let _ = lane.draft_hero(&dawn[0], "kaelen_dawnblade", LaneId::Top);
            let dup_hero_rej = matches!(
                lane.draft_hero(&dusk[0], "kaelen_dawnblade", LaneId::Top),
                Err(LaneBattleError::HeroAlreadyDrafted(_))
            );
            let drafted = lane.auto_draft_remaining().is_ok()
                && lane.status == LaneBattleStatus::InProgress;
            let keep_protected = matches!(
                lane.damage_ancient_keep(&dawn[0], 500, 30),
                Err(LaneBattleError::KeepProtectedByTowers)
            );
            let _ = lane.record_hero_kill(&dawn[1], &dusk[1], &[dawn[0].clone()], 420, 300);
            let _ = lane.damage_tower(&dawn[1], LaneId::Mid, OUTER_TOWER_MAX_HP, 360);
            let _ = lane.damage_tower(&dawn[1], LaneId::Mid, INNER_TOWER_MAX_HP, 300);
            let keep_down = lane
                .damage_ancient_keep(&dawn[0], ANCIENT_KEEP_MAX_HP, 240)
                .is_ok_and(|k| k.keep_destroyed);
            let settled = lane.settle_match(&mut ratings);
            let elo_isolated = dawn.iter().all(|p| {
                ratings.elo_of(p, TavernGameKind::LaneBattle5v5) > STARTING_ELO
                    && ratings.elo_of(p, TavernGameKind::CardTournament) == STARTING_ELO
            }) && dusk
                .iter()
                .all(|p| ratings.elo_of(p, TavernGameKind::LaneBattle5v5) < STARTING_ELO);
            roster_zero_p2w
                && dup_hero_rej
                && drafted
                && keep_protected
                && keep_down
                && settled
                    .as_ref()
                    .is_ok_and(|s| s.winning_team == LaneTeam::Dawn && s.zero_pay_to_win && s.winner_payout.winner_gold > 0)
                && elo_isolated
        }
        Err(_) => false,
    };
    h.check(
        BugSeverity::Critical,
        "tavern_games::lane_battle_5v5",
        lane_ok,
        "5v5 Lane Battle enforces zero-P2W hero draft, tower protection, Ancient Keep victory, and isolated ELO",
        "KeepProtectedByTowers -> Outer+Inner+Keep destroyed -> Dawn wins + isolated ELO",
        format!("lane_ok={lane_ok}"),
    );

    // 4. 6v6 Medieval Skirmish (strictly zero firearms, first-to-7 settlement).
    let weapons_medieval = ZERO_FIREARMS
        && MedievalWeapon::all()
            .iter()
            .all(|w| !w.is_firearm() && w.is_period_medieval() && !w.spec().is_firearm);
    let wardens = players[..6].to_vec();
    let raiders = players[6..12].to_vec();
    let skirmish_ok = match SkirmishMatch::new("qa_skirmish_6v6", wardens.clone(), raiders.clone(), &learner) {
        Ok(mut sk) => {
            let smoke_strike_rej = matches!(
                sk.attack_player(&wardens[0], &raiders[0], MedievalWeapon::SmokeFlask, 5),
                Err(SkirmishError::UtilityWeaponCannotStrike)
            );
            let _ = sk.throw_smoke_flask(&wardens[5], 15);
            let _ = sk.equip_weapon(&wardens[0], MedievalWeapon::BucklerAndShortSword);
            let hit_ok = sk
                .attack_player(&raiders[0], &wardens[0], MedievalWeapon::HeavyCrossbow, 10)
                .is_ok_and(|h| h.damage_dealt == 31);
            // Round 1 via 6-man elimination, Rounds 2..=7 via Citadel Banner objective capture.
            for idx in 0..SKIRMISH_TEAM_SIZE {
                let _ = sk.attack_player(&wardens[0], &raiders[idx], MedievalWeapon::HeavyCrossbow, 12);
                let _ = sk.attack_player(&wardens[1], &raiders[idx], MedievalWeapon::Longbow, 12);
            }
            for _ in 0..6 {
                let _ = sk.advance_objective_capture(&wardens[2], ROUND_OBJECTIVE_CAPTURE_GOAL, 90);
            }
            let won = sk.wardens_rounds == SKIRMISH_ROUNDS_TO_WIN
                && sk.winner_team() == Some(SkirmishTeam::Wardens);
            let settled = sk.settle_match(&mut ratings);
            weapons_medieval
                && smoke_strike_rej
                && hit_ok
                && won
                && settled.as_ref().is_ok_and(|s| {
                    s.zero_firearms
                        && s.zero_pay_to_win
                        && s.winning_team == SkirmishTeam::Wardens
                        && s.winner_payout.winner_gold > 0
                })
        }
        Err(_) => false,
    };
    h.check(
        BugSeverity::Critical,
        "tavern_games::skirmish_6v6_zero_firearms",
        skirmish_ok,
        "6v6 Medieval Skirmish enforces zero firearms, tactical smoke/buckler combat, first-to-7, and settlement",
        "ZERO_FIREARMS=true, all weapons medieval, Wardens 7 rounds, settled",
        format!("weapons_medieval={weapons_medieval}, skirmish_ok={skirmish_ok}"),
    );

    // 5. 5000-start Chess ELO upset math & adaptive K-factors.
    let mut underdog = PlayerTavernRatings::new("qa_underdog");
    underdog.rating_mut(TavernGameKind::CardTournament).elo = 4800;
    let mut favorite = PlayerTavernRatings::new("qa_favorite");
    favorite.rating_mut(TavernGameKind::CardTournament).elo = 5200;
    let upset = update_1v1(
        &mut underdog,
        &mut favorite,
        TavernGameKind::CardTournament,
        MatchOutcome::Win,
    );

    let mut fav2 = PlayerTavernRatings::new("qa_fav2");
    fav2.rating_mut(TavernGameKind::CardTournament).elo = 5200;
    let mut dog2 = PlayerTavernRatings::new("qa_dog2");
    dog2.rating_mut(TavernGameKind::CardTournament).elo = 4800;
    let favored = update_1v1(
        &mut fav2,
        &mut dog2,
        TavernGameKind::CardTournament,
        MatchOutcome::Win,
    );

    let elo_math_ok = STARTING_ELO == 5000
        && (expected_score(5000, 5000) - 0.5).abs() < 1e-9
        && (adaptive_k_factor(5000, 0) - 40.0).abs() < f64::EPSILON
        && (adaptive_k_factor(5200, 10) - 32.0).abs() < f64::EPSILON
        && (adaptive_k_factor(5800, 10) - 24.0).abs() < f64::EPSILON
        && match (&upset, &favored) {
            (Ok((u_gain, f_loss)), Ok((f_gain, u_loss))) => {
                u_gain.delta > f_gain.delta
                    && f_loss.delta < u_loss.delta
                    && u_gain.delta == -f_loss.delta
            }
            _ => false,
        };
    h.check(
        BugSeverity::High,
        "tavern_games::chess_elo_upset",
        elo_math_ok,
        "5000-start Chess ELO upset awards strictly more delta to underdog than favorite beats underdog",
        "STARTING_ELO=5000, K=40/32/24, upset_gain > favored_gain, zero-sum symmetry",
        format!("upset={upset:?}, favored={favored:?}"),
    );

    // 6. Separate cool named ranks per game across all 7 tiers.
    let tier_samples = [
        (4199, RankTier::Tier1Novice),
        (4200, RankTier::Tier2Initiate),
        (4600, RankTier::Tier3Adept),
        (5000, RankTier::Tier4Silver),
        (5400, RankTier::Tier5Gilded),
        (5800, RankTier::Tier6Mythril),
        (6200, RankTier::Tier7Sovereign),
    ];
    let mut distinct_titles = BTreeSet::new();
    let mut ranks_ok = true;
    for (elo, expected_tier) in tier_samples {
        if rank_tier(elo) != expected_tier {
            ranks_ok = false;
        }
        for game in TavernGameKind::all() {
            let title = named_rank(game, elo);
            if title.is_empty() || !distinct_titles.insert(title) {
                ranks_ok = false;
            }
        }
    }
    h.check(
        BugSeverity::Medium,
        "tavern_games::named_ranks",
        ranks_ok && distinct_titles.len() == 21,
        "All 3 Tavern games must have 7 unique cool named ranks each (21 distinct titles)",
        "21 unique named rank titles across 7 tiers x 3 games",
        format!("distinct_titles={}, ok={ranks_ok}", distinct_titles.len()),
    );

    // 7. Anti-AFK & anti-stall time-calibrated winner-only gold payouts.
    let afk = compute_winner_payout(TavernGameKind::LaneBattle5v5, 45, 5000, 1);
    let stalled = compute_winner_payout(TavernGameKind::LaneBattle5v5, 10_800, 5000, 3);
    let exact_max = compute_winner_payout(TavernGameKind::LaneBattle5v5, 2_700, 5000, 3);
    let novice = compute_winner_payout(TavernGameKind::MedievalSkirmish6v6, 900, 4000, 7);
    let sovereign = compute_winner_payout(TavernGameKind::MedievalSkirmish6v6, 900, 6300, 7);
    let payouts_ok = afk.was_anti_afk_blocked
        && afk.winner_gold == 0
        && afk.loser_gold == 0
        && stalled.was_anti_stall_clamped
        && stalled.effective_seconds == LANE_BATTLE_MAX_SECONDS
        && stalled.winner_gold == exact_max.winner_gold
        && sovereign.winner_gold > novice.winner_gold
        && sovereign.prestige_multiplier_bps == 12_500
        && sovereign.loser_gold == 0;
    h.check(
        BugSeverity::High,
        "tavern_games::anti_stall_payouts",
        payouts_ok,
        "Gold payouts enforce anti-AFK (<60s=0g), anti-stall clamping, prestige bonus, and winner-only rewards",
        "afk=0g, stalled==exact_max(2700s), sovereign > novice, loser=0g",
        format!(
            "afk={}g, stalled={}g, max={}g, novice={}g, sov={}g",
            afk.winner_gold, stalled.winner_gold, exact_max.winner_gold, novice.winner_gold, sovereign.winner_gold
        ),
    );

    // 8. Zero-P2W Rating-Unlocked Hero/Weapon/Player skins at 5000/5400/5800/6200.
    let skin_catalog = veldris_rating_skin_catalog();
    let catalog_valid = COSMETICS_ZERO_STAT_BONUS
        && SKIN_ELO_MILESTONES == [5000, 5400, 5800, 6200]
        && skin_catalog
            .iter()
            .all(|s| s.validate().is_ok() && s.is_strictly_cosmetic() && s.stat_bonus_zero)
        && SKIN_ELO_MILESTONES.iter().all(|&m| {
            skin_catalog
                .iter()
                .any(|s| s.category == SkinCategory::LaneHeroSkin && s.required_elo == m)
                && skin_catalog
                    .iter()
                    .any(|s| s.category == SkinCategory::SkirmishWeaponSkin && s.required_elo == m)
                && skin_catalog
                    .iter()
                    .any(|s| s.category == SkinCategory::SkirmishPlayerSkin && s.required_elo == m)
        });

    let mut locker = PlayerSkinLocker::new("tavern_pro_01");
    let unowned_equip = locker.equip_lane_hero_skin("lane_hero_silver_dawnblade");
    let unlocked_5400 = locker.evaluate_elo_unlocks(TavernGameKind::LaneBattle5v5, 5400);
    let _ = locker.evaluate_elo_unlocks(TavernGameKind::LaneBattle5v5, 4600); // ELO drop must NEVER revoke!
    let kept_after_drop = locker.owns_skin("lane_hero_gilded_frostweaver");
    let equipped_lane = locker.equip_lane_hero_skin("lane_hero_gilded_frostweaver");

    let mut peak_ratings = PlayerTavernRatings::new("tavern_pro_01");
    {
        let r = peak_ratings.rating_mut(TavernGameKind::MedievalSkirmish6v6);
        r.games_played = 5;
        r.peak_elo = 6200;
    }
    let unlocked_6200 = locker.evaluate_from_ratings(&peak_ratings);
    let equipped_wpn = locker.equip_skirmish_weapon_skin("skirmish_wpn_sovereign_crossbow");
    let equipped_plr = locker.equip_skirmish_player_skin("skirmish_plr_sovereign_warden");

    h.check(
        BugSeverity::High,
        "tavern_games::rating_skins",
        catalog_valid
            && matches!(unowned_equip, Err(SkinError::SkinNotOwned { .. }))
            && unlocked_5400.len() == 2
            && kept_after_drop
            && equipped_lane.as_ref().is_ok_and(|s| s.stat_bonus_zero)
            && !unlocked_6200.is_empty()
            && equipped_wpn.as_ref().is_ok_and(|s| s.stat_bonus_zero)
            && equipped_plr.as_ref().is_ok_and(|s| s.stat_bonus_zero),
        "Zero-P2W rating skins unlock permanently across 5000/5400/5800/6200 for Hero, Weapon, and Player slots",
        "All 4 milestones covered, zero stat bonus, permanent unlock after ELO drop, all 3 categories equip",
        format!(
            "catalog_valid={catalog_valid}, u5400={}, kept={kept_after_drop}, lane={}, wpn={}, plr={}",
            unlocked_5400.len(),
            equipped_lane.is_ok(),
            equipped_wpn.is_ok(),
            equipped_plr.is_ok()
        ),
    );

    h.finish()
}

// ============================================================================
// AI Agent 5: SiegeAndOlympiadBot
// ============================================================================

/// Autonomous AI Playtester 5: verifies 7 Launch + 3 Expansion Castles, Multi-Guild Alliance
/// holding 2 castles (1 per guild), patron-paid Shop/Crafter/AH taxes, weekly Town Protection
/// Tax, all 50 race-class locks (Water=HighElf, Wind=Duskborn, Fire=Human, 5 racial archers,
/// Blade-Cantor/Shadow-Dancer stacking buffs), crowning 50 Olympiad Heroes, Top 10% Sovereign
/// Chat gating, and `audio_engine` seamless crossfade zero-hard-cut verification.
pub async fn run_siege_and_olympiad_bot() -> AgentPlaytestResult {
    let mut h = AgentHarness::new("SiegeAndOlympiadBot", "SIEGE");

    // 1. 7 Launch + 3 Expansion Castles + launch-day lore + sealed gate.
    let mut castles = default_ten_castles();
    let active_launch = castles.iter().filter(|c| c.is_active).count();
    let sealed_exp = castles.iter().filter(|c| !c.is_active).count();
    let lore_count = all_castle_lore_references().len();
    let sealed_tax_rej = matches!(
        castles[8].set_tax_rate(10),
        Err(SiegeError::CastleInactive {
            release_phase: CastleReleasePhase::Expansion2,
            ..
        })
    );
    let exp1_unlocked: usize = castles
        .iter_mut()
        .map(|c| usize::from(c.unlock_if_phase_reached(CastleReleasePhase::Expansion1)))
        .sum();
    h.check(
        BugSeverity::High,
        "siege_sim::ten_castles",
        castles.len() == 10
            && active_launch == 7
            && sealed_exp == 3
            && lore_count == 10
            && sealed_tax_rej
            && exp1_unlocked == 1
            && castles[7].is_active
            && !castles[8].is_active,
        "Veldris world must have 7 active Launch castles + 3 sealed Expansion castles with 10 lore entries",
        "10 castles (7 Launch active, 3 Expansion sealed), 10 lore refs, Expansion1 unlocks only Frostspire Hold",
        format!(
            "total={}, launch={active_launch}, exp={sealed_exp}, lore={lore_count}, exp1_unlocked={exp1_unlocked}",
            castles.len()
        ),
    );

    // 2. Multi-Guild Alliance holding 2 castles (1 per guild) + bi-weekly weekend siege capture.
    let mut guilds = GuildAllianceRegistry::new();
    let _ = guilds.register_guild(Guild::new("guild_dawn", "Order of the Dawn", "aldric"));
    let _ = guilds.register_guild(Guild::new("guild_anvil", "Ironbrow Brotherhood", "durgan"));
    let _ = guilds.register_guild(Guild::new("guild_shadow", "Nyxspire Blades", "vel"));
    let _ = guilds.create_alliance("crown_pact", "Crown Pact", "guild_dawn");
    let _ = guilds.add_guild_to_alliance("crown_pact", "guild_anvil");

    let t1 = transfer_castle_ownership(&mut castles[0], "guild_dawn", &mut guilds);
    let t2 = transfer_castle_ownership(&mut castles[1], "guild_anvil", &mut guilds);
    let cap_block = transfer_castle_ownership(&mut castles[2], "guild_dawn", &mut guilds);
    let alliance_count = guilds.alliance_castle_count("crown_pact").unwrap_or(0);

    // Full weekend siege capture of castles[0] (Highspire Citadel) by guild_shadow!
    let mut siege_captured = false;
    if let Ok(mut sched) = CastleSiegeSchedule::new("highspire_citadel", 5, 18, 2) {
        let ally_blocked = matches!(
            sched.register_attacker("guild_anvil", &castles[0], &guilds),
            Err(SiegeError::AllyCannotAttackAllyHolding { .. })
        );
        let reg_ok = sched
            .register_attacker("guild_shadow", &castles[0], &guilds)
            .is_ok();
        let start_ok = sched
            .start_siege(&mut castles[0], ServerTime::new(5, 18, 0))
            .is_ok();
        let gate_ok = sched
            .damage_castle_gate(&mut castles[0], "guild_shadow", DEFAULT_CASTLE_GATE_HP)
            .is_ok_and(|rem| rem == 0);
        let seal_ok = sched
            .channel_throne_seal(&mut castles[0], "guild_shadow", THRONE_SEAL_DURATION_SEC)
            .is_ok_and(|done| done);
        let cap_ok = sched
            .complete_castle_siege_capture(&mut castles[0], &mut guilds)
            .is_ok_and(|o| o.new_owner_guild_id == "guild_shadow" && o.next_siege_day == 19);
        siege_captured = ally_blocked
            && reg_ok
            && start_ok
            && gate_ok
            && seal_ok
            && cap_ok
            && sched.status == SiegeStatus::Scheduled;
    }

    h.check(
        BugSeverity::Critical,
        "siege_sim::alliance_and_siege",
        t1.is_ok()
            && t2.is_ok()
            && alliance_count == 2
            && matches!(cap_block, Err(SiegeError::GuildAlreadyHoldsCastle { .. }))
            && siege_captured,
        "Multi-guild alliance holds 2 castles (1 per guild), single guild blocked at 2nd, weekend siege flips ownership",
        "alliance_castle_count=2, GuildAlreadyHoldsCastle on 2nd, siege flips Highspire -> guild_shadow",
        format!(
            "alliance_count={alliance_count}, cap_block={:?}, siege_captured={siege_captured}",
            cap_block.err()
        ),
    );

    // 3. Patron-paid NPC Shop / Player Crafter / Auction House taxes + Weekly Town Protection Tax.
    let _ = castles[0].set_tax_rate(10); // Highspire Citadel / Valenford @ 10%
    let npc_r = settle_city_trade_tax(&mut castles[0], TradeVenue::NpcShop, 2_000);
    let crafter_r = settle_city_trade_tax(&mut castles[0], TradeVenue::PlayerCrafterShop, 5_000);
    let ah_r = settle_city_trade_tax(&mut castles[0], TradeVenue::AuctionHouse, 10_000);
    let trade_taxes_ok = npc_r
        .as_ref()
        .is_ok_and(|r| r.breakdown.total_patron_paid == 2_200 && r.breakdown.seller_receives == 2_000 && r.breakdown.tax_gold == 200)
        && crafter_r
            .as_ref()
            .is_ok_and(|r| r.breakdown.total_patron_paid == 5_500 && r.breakdown.seller_receives == 5_000 && r.breakdown.tax_gold == 500)
        && ah_r
            .as_ref()
            .is_ok_and(|r| r.breakdown.total_patron_paid == 11_000 && r.breakdown.seller_receives == 10_000 && r.breakdown.tax_gold == 1_000)
        && castles[0].treasury_gold == 1_700;

    let in_town_hall = InTownGuildHall::new(
        "qa_valenford_hall",
        "guild_dawn",
        "Valenford",
        "highspire_citadel",
        GuildHallKind::InTownPurchasable,
        500_000,
    );
    let conquer_hall = InTownGuildHall::new(
        "qa_wild_stronghold",
        "guild_anvil",
        "Valenford",
        "highspire_citadel",
        GuildHallKind::ConquerableStronghold,
        500_000,
    );
    let prot_receipt = collect_guild_hall_protection_tax(&in_town_hall, &mut castles[0]);
    let exempt_receipt = collect_guild_hall_protection_tax(&conquer_hall, &mut castles[0]);
    let prot_ok = prot_receipt
        .as_ref()
        .is_ok_and(|r| r.tax_gold == 50_000 && r.recipient_guild_id.as_deref() == Some("guild_shadow"))
        && exempt_receipt.as_ref().is_ok_and(|r| r.tax_gold == 0)
        && castles[0].treasury_gold == 51_700;

    h.check(
        BugSeverity::High,
        "siege_sim::patron_and_protection_taxes",
        trade_taxes_ok && prot_ok,
        "Patron-paid Shop/Crafter/AH taxes & weekly in-town Guild Hall protection tax credit castle treasury",
        "Shop=200g, Crafter=500g, AH=1000g, HallProt=50000g, Stronghold=0g, treasury=51700g",
        format!(
            "trade_ok={trade_taxes_ok}, prot_ok={prot_ok}, treasury={}",
            castles[0].treasury_gold
        ),
    );

    // 4. All 50 race-class locks + Blade-Cantor & Shadow-Dancer asymmetric stacking buffs.
    let catalog_valid = validate_class_catalog().is_ok()
        && Race::all().len() == 9
        && ClassId::all().len() == 50;
    let water_users: Vec<ClassId> = ClassId::all()
        .into_iter()
        .filter(|c| c.uses_school(MagicSchool::Water))
        .collect();
    let wind_users: Vec<ClassId> = ClassId::all()
        .into_iter()
        .filter(|c| c.uses_school(MagicSchool::Wind))
        .collect();
    let fire_users: Vec<ClassId> = ClassId::all()
        .into_iter()
        .filter(|c| c.uses_school(MagicSchool::Fire))
        .collect();
    let light_dark_ok = ClassId::all().into_iter().all(|c| {
        (!c.uses_school(MagicSchool::Light)
            || matches!(c.race().alignment(), Alignment::Good | Alignment::Neutral))
            && (!c.uses_school(MagicSchool::Dark)
                || matches!(c.race().alignment(), Alignment::Neutral | Alignment::Evil))
    });
    let archer_races: BTreeSet<Race> = ClassId::all()
        .into_iter()
        .filter(|c| c.spec().is_racial_archer)
        .map(|c| c.race())
        .collect();
    let expected_archers = BTreeSet::from([
        Race::Human,
        Race::HighElf,
        Race::IronhideOrc,
        Race::Duskborn,
        Race::Graveborn,
    ]);
    let healer_races: BTreeSet<Race> = ClassId::all()
        .into_iter()
        .filter(|c| c.uses_school(MagicSchool::Healing))
        .map(|c| c.race())
        .collect();

    let cantor_spec = ClassId::BladeCantor.spec();
    let dancer_spec = ClassId::ShadowDancer.spec();
    let party_eval = PartyBuffEvaluation::evaluate(&[ClassId::BladeCantor, ClassId::ShadowDancer]);
    let solo_eval = PartyBuffEvaluation::evaluate(&[ClassId::BladeCantor]);
    let buffs_stack = cantor_spec.party_buff.stack_channel == BuffStackChannel::SwordHymn
        && dancer_spec.party_buff.stack_channel == BuffStackChannel::WarDance
        && party_eval.bonus_for(BuffTarget::PhysicalDefensePercent) > 0.0
        && party_eval.bonus_for(BuffTarget::PhysicalAttackPercent) > 0.0
        && party_eval.distinct_targets_covered > solo_eval.distinct_targets_covered;

    let classes_ok = catalog_valid
        && water_users == vec![ClassId::Tideweaver, ClassId::SpringKeeper]
        && water_users.iter().all(|c| c.race() == Race::HighElf)
        && wind_users == vec![ClassId::TempestHowler]
        && wind_users.iter().all(|c| c.race() == Race::Duskborn)
        && fire_users == vec![ClassId::SolarPyromancer]
        && fire_users.iter().all(|c| c.race() == Race::Human)
        && light_dark_ok
        && archer_races == expected_archers
        && healer_races.len() == 9
        && buffs_stack;
    h.check(
        BugSeverity::Critical,
        "classes_olympiad::50_class_locks",
        classes_ok,
        "All 50 race-class elemental/alignment/archer locks and Blade-Cantor/Shadow-Dancer stacking buffs hold",
        "Water=HighElf, Wind=Duskborn, Fire=Human, 5 archers, 9 healers, SwordHymn+WarDance stack",
        format!(
            "valid={catalog_valid}, water={water_users:?}, wind={wind_users:?}, fire={fire_users:?}, archers={}, buffs_stack={buffs_stack}",
            archer_races.len()
        ),
    );

    // 5. Crowning all 50 Olympiad Heroes (Lv. 60 gate + Zero-P2W + 50 distinct Hero Weapons).
    let mut cycle = OlympiadCycle::new("qa_veldris_month_01", 1);
    let lowbie_rej = matches!(
        cycle.register_contender("low59", "Low59", Race::Human, ClassId::OathboundPaladin, 59),
        Err(OlympiadError::LevelNotMax { .. })
    );
    let p2w_rej = cycle.attempt_paid_point_grant("champ_00", 500)
        == Err(OlympiadError::ZeroPayToWinViolation);

    let all_classes = ClassId::all();
    for (idx, class_id) in all_classes.iter().enumerate() {
        let race = class_id.race();
        let champ = format!("oly_champ_{idx:02}");
        let rival = format!("oly_rival_{idx:02}");
        let _ = cycle.register_contender(&champ, format!("Champ {idx}"), race, *class_id, 60);
        let _ = cycle.register_contender(&rival, format!("Rival {idx}"), race, *class_id, 60);
        let _ = cycle.evaluate_bout(
            OlympiadMatchKind::ClassGrouped,
            &champ,
            &rival,
            BoutOutcome::Victory {
                winner_id: champ.clone(),
                duration_secs: 88,
            },
        );
    }
    let heroes = cycle.finalize_cycle().unwrap_or_default();
    let unique_weapons: BTreeSet<&str> = heroes
        .iter()
        .map(|hero| hero.weapon.weapon_name.as_str())
        .collect();
    let heroes_ok = lowbie_rej
        && p2w_rej
        && heroes.len() == 50
        && unique_weapons.len() == 50
        && heroes
            .iter()
            .all(|hero| hero.weapon.non_tradeable && hero.weapon.zero_pay_to_win && hero.abilities.len() == 3);
    h.check(
        BugSeverity::Critical,
        "classes_olympiad::fifty_heroes",
        heroes_ok,
        "Monthly Olympiad cycle crowns all 50 distinct (Race, ClassId) Heroes with 50 unique zero-P2W weapons",
        "50 Heroes, 50 unique non-tradeable weapons, 3 Hero abilities each, Lv. 59 & P2W blocked",
        format!(
            "lowbie_rej={lowbie_rej}, p2w_rej={p2w_rej}, heroes={}, unique_weapons={}",
            heroes.len(),
            unique_weapons.len()
        ),
    );

    // 6. Top 10% Sovereign Chat gating (ceil(0.10 * N) + Olympiad Hero pass + zero P2W bypass).
    let mut chat = SovereignChatChannel::default();
    chat.sync_olympiad_heroes(&cycle);
    for i in 1..=20u64 {
        let _ = chat.upsert_player(RealmStandingEntry {
            player_id: format!("citizen_{i:02}"),
            player_name: format!("Citizen {i}"),
            race: Race::Human,
            class_id: Some(ClassId::CrownMarksman),
            level: 60,
            earned_standing_score: i * 100,
            olympiad_points: 50,
        });
    }
    // Add a Hero with low general standing (rank 21/21) -> must still gain Sovereign Hero access!
    let _ = chat.upsert_player(RealmStandingEntry {
        player_id: "oly_champ_00".into(),
        player_name: "Champ 0".into(),
        race: all_classes[0].race(),
        class_id: Some(all_classes[0]),
        level: 60,
        earned_standing_score: 50,
        olympiad_points: 60,
    });
    // 21 players -> ceil(0.10 * 21) = 3 slots (citizen_20, citizen_19, citizen_18 pass; citizen_17 denied).
    let top3_pass = chat.send_global_message("citizen_18", "Valenford rally!", 1_000).is_ok();
    let rank4_denied = matches!(
        chat.send_global_message("citizen_17", "Denied ping", 1_000),
        Err(SovereignChatError::AccessDenied { .. })
    );
    let paid_bypass_rej =
        chat.attempt_paid_broadcast_bypass("citizen_17") == Err(SovereignChatError::ZeroPayToWinViolation);
    let hero_broadcast = chat.send_global_message("oly_champ_00", "Olympiad Hero decree!", 2_000);
    let hero_access_ok = matches!(
        hero_broadcast,
        Ok(ref b) if matches!(b.badge, SovereignAccessBadge::OlympiadHero { .. })
    );
    h.check(
        BugSeverity::High,
        "classes_olympiad::sovereign_chat",
        top_ten_percent_slot_count(21) == 3
            && top3_pass
            && rank4_denied
            && paid_bypass_rej
            && hero_access_ok,
        "Top 10% Sovereign Chat gates exact ceil(0.10*N) slots, grants Olympiad Hero access, and blocks P2W",
        "slots(21)=3, rank 3 ok, rank 4 denied, paid bypass rejected, Olympiad Hero allowed",
        format!(
            "top3={top3_pass}, rank4_denied={rank4_denied}, p2w_rej={paid_bypass_rej}, hero_ok={hero_access_ok}"
        ),
    );

    // 7. `audio_engine` seamless equal-power crossfade & zero-hard-cut verification!
    let mut director = AdaptiveAudioDirector::new();
    let _ = director.prime(AudioContext::new(MusicRegion::ValenfordSafeTown, 11.0));
    let route = [
        AudioContext::new(MusicRegion::DeepMine, 14.0),
        AudioContext::new(MusicRegion::SiegeBattleground, 15.0).with_combat(true, 0.9),
        AudioContext::new(MusicRegion::OlympiadArena, 16.0).with_pvp_flagged(true),
        AudioContext::new(MusicRegion::LumberjackConiferForest, 17.5),
        AudioContext::new(MusicRegion::ValenfordSafeTown, 20.5).with_tavern(true),
        AudioContext::new(MusicRegion::WildernessNight, 23.0),
    ];
    let dt_60fps = 1.0_f32 / 60.0_f32;
    let mut max_delta = 0.0_f32;
    for ctx in route {
        for _ in 0..45 {
            let frame = director.update(ctx, dt_60fps);
            max_delta = max_delta.max(frame.telemetry.max_stem_delta_this_frame);
        }
    }
    // Also verify exact equal-power acoustic energy conservation across 100 crossfade steps.
    let mut weights = StemWeights::new([1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let target = StemWeights::new([0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
    let mut equal_power_ok = true;
    for _ in 0..100 {
        let step_delta = weights.advance_towards(target, 0.02, 2.0);
        if step_delta > 0.025 || (weights.total_power() - 1.0).abs() > 1e-3 {
            equal_power_ok = false;
        }
    }
    let bard_settled = weights[AudioStem::TavernBardAcoustic] > 0.99;

    h.check(
        BugSeverity::High,
        "audio_engine::seamless_crossfade",
        max_delta > 0.0 && max_delta <= 0.05 && equal_power_ok && bard_settled,
        "AdaptiveAudioDirector transitions across 6 abrupt biomes/combat/tavern with zero hard cuts & equal power",
        "0.0 < max_stem_delta <= 0.05, equal_power_conservation=true",
        format!(
            "max_delta={max_delta:.5}, equal_power_ok={equal_power_ok}, bard_settled={bard_settled}"
        ),
    );

    h.finish()
}

// ============================================================================
// AI Agent 6: LiveWireTcpBinaryBot
// ============================================================================

async fn read_next_binary_packet(
    stream: &mut TcpStream,
    rx_buf: &mut Vec<u8>,
) -> Result<BinaryServerPacket, String> {
    let mut tmp = [0u8; 2048];
    loop {
        if rx_buf.len() >= FRAME_HEADER_LEN {
            let payload_len = u16::from_le_bytes([rx_buf[2], rx_buf[3]]) as usize;
            let total_len = FRAME_HEADER_LEN + payload_len;
            if rx_buf.len() >= total_len {
                let frame: Vec<u8> = rx_buf.drain(..total_len).collect();
                return BinaryServerPacket::decode(&frame)
                    .map_err(|e| format!("BinaryServerPacket decode error: {e}"));
            }
        }
        let n = tokio::time::timeout(Duration::from_secs(3), stream.read(&mut tmp))
            .await
            .map_err(|_| "timed out waiting for binary TCP frame".to_string())?
            .map_err(|e| format!("TCP read error: {e}"))?;
        if n == 0 {
            return Err("server closed binary TCP stream unexpectedly".to_string());
        }
        rx_buf.extend_from_slice(&tmp[..n]);
    }
}

/// Autonomous AI Playtester 6: binds a real live `net_mmo` TCP listener on `127.0.0.1:0`,
/// connects BOTH a real `CompactBinary` (`0xA1`) TCP client AND a `JsonNdjson` TCP client
/// on the exact same port, sends real binary `Ping`, `MoveInput`, `Jump`, and `CastSkill`
/// frames, and verifies binary `Pong`, `WorldDeltaBatch`, `ZoneHandoff`, and `CombatHit`
/// decode cleanly over live loopback TCP.
pub async fn run_live_wire_tcp_binary_bot() -> AgentPlaytestResult {
    let mut h = AgentHarness::new("LiveWireTcpBinaryBot", "WIRE");

    let mut sim = SimWorld::new();
    sim.zones.push(ZoneVolume {
        name: "Valenford Safe Town".into(),
        kind: ZoneKind::SafeTown,
        center: Vec3::ZERO,
        radius: 25.0,
        controlling_castle: Some("Highspire Citadel".into()),
        tax_rate_percent: 8.0,
    });
    let world = Arc::new(Mutex::new(sim));
    let cluster = Arc::new(Mutex::new(MultiZoneCluster::new(world, 75.0)));

    // Pre-populate a wilderness sparring target in Zone 1 so CastSkill yields a real CombatHit.
    let (target_entity, target_zone) = {
        let mut c = cluster.lock().expect("cluster lock");
        c.join_player(
            "RedridgeTarget".into(),
            BaseArchetype::Mage,
            Vec3::new(30.0, 0.9, 8.0),
        )
    };
    h.check(
        BugSeverity::High,
        "net_mmo::zone_spawn",
        target_zone.id == ZONE_REDRIDGE_MINE,
        "Wilderness sparring target must spawn in Zone 1 (Redridge Contested Mine)",
        "ZONE_REDRIDGE_MINE (1)",
        format!("zone_id={}", target_zone.id),
    );

    let listener = match TcpListener::bind("127.0.0.1:0").await {
        Ok(l) => l,
        Err(e) => {
            h.check(
                BugSeverity::Critical,
                "net_mmo::tcp_bind",
                false,
                "Bind live TCP gateway listener on 127.0.0.1:0",
                "Ok(TcpListener)",
                format!("Err({e})"),
            );
            return h.finish();
        }
    };
    let addr = match listener.local_addr() {
        Ok(a) => a,
        Err(e) => {
            h.check(
                BugSeverity::Critical,
                "net_mmo::tcp_addr",
                false,
                "Resolve bound ephemeral TCP port",
                "Ok(SocketAddr)",
                format!("Err({e})"),
            );
            return h.finish();
        }
    };

    let server_task = tokio::spawn(serve_mmo_gateway_on_listener(cluster.clone(), listener));

    // 1. Connect real CompactBinary (0xA1) TCP client.
    let mut bin_stream = match TcpStream::connect(addr).await {
        Ok(s) => s,
        Err(e) => {
            h.check(
                BugSeverity::Critical,
                "net_mmo::tcp_connect_binary",
                false,
                "Connect CompactBinary TCP client to live gateway",
                "Ok(TcpStream)",
                format!("Err({e})"),
            );
            server_task.abort();
            return h.finish();
        }
    };
    let mut rx_buf = Vec::with_capacity(4096);

    // 1a. Binary Ping (0xA1) -> Pong.
    let ping_frame = BinaryClientPacket::Ping {
        client_time_ms: 555_123,
        nonce: 0xBEEF_CAFE,
    }
    .encode()
    .unwrap_or_default();
    let magic_ok = ping_frame.first().copied() == Some(PROTOCOL_MAGIC_VERSION);
    let write_ping_ok = bin_stream.write_all(&ping_frame).await.is_ok();
    let mut pong_ok = false;
    let mut pong_detail = String::new();
    if write_ping_ok {
        for _ in 0..8 {
            match read_next_binary_packet(&mut bin_stream, &mut rx_buf).await {
                Ok(BinaryServerPacket::Pong {
                    client_time_ms,
                    server_time_ms,
                    nonce,
                }) => {
                    pong_ok = client_time_ms == 555_123
                        && server_time_ms > 0
                        && nonce == 0xBEEF_CAFE;
                    pong_detail = format!("client_ms={client_time_ms}, server_ms={server_time_ms}, nonce={nonce:#x}");
                    break;
                }
                Ok(BinaryServerPacket::WorldDeltaBatch { .. }) => continue,
                Ok(other) => {
                    pong_detail = format!("unexpected={other:?}");
                    break;
                }
                Err(e) => {
                    pong_detail = e;
                    break;
                }
            }
        }
    }
    h.check(
        BugSeverity::Critical,
        "net_mmo::tcp_binary_ping_pong",
        magic_ok && write_ping_ok && pong_ok,
        "CompactBinary (0xA1) Ping over live loopback TCP returns decoded Pong",
        "magic=0xA1, Pong { client_time_ms=555123, server_time_ms>0, nonce=0xBEEFCAFE }",
        format!("magic_ok={magic_ok}, {pong_detail}"),
    );

    // 1b. Binary MoveInput inside Zone 0 -> WorldDeltaBatch.
    let move_frame = BinaryClientPacket::MoveInput {
        seq: 1,
        timestamp_ms: 1_000,
        position: [24.0, 0.9, 8.0],
        yaw: 0.75,
        is_sprinting: true,
    }
    .encode()
    .unwrap_or_default();
    let _ = bin_stream.write_all(&move_frame).await;

    let mut self_entity_id: Option<u64> = None;
    let mut move_delta_ok = false;
    let mut move_detail = String::new();
    for _ in 0..10 {
        match read_next_binary_packet(&mut bin_stream, &mut rx_buf).await {
            Ok(BinaryServerPacket::WorldDeltaBatch {
                zone_id,
                anchor_pos,
                entities,
                ..
            }) if (anchor_pos[0] - 24.0).abs() <= 0.05 => {
                self_entity_id = entities
                    .iter()
                    .find(|e| e.entity_id != target_entity.id)
                    .map(|e| e.entity_id);
                move_delta_ok = zone_id == ZONE_VALENFORD_TOWN
                    && entities.len() >= 2
                    && self_entity_id.is_some();
                move_detail = format!(
                    "zone={zone_id}, anchor={anchor_pos:?}, entities={}",
                    entities.len()
                );
                break;
            }
            Ok(BinaryServerPacket::WorldDeltaBatch { .. }) => continue,
            Ok(other) => {
                move_detail = format!("unexpected={other:?}");
                break;
            }
            Err(e) => {
                move_detail = e;
                break;
            }
        }
    }
    h.check(
        BugSeverity::Critical,
        "net_mmo::tcp_binary_move_delta",
        move_delta_ok,
        "CompactBinary MoveInput over live TCP returns quantized WorldDeltaBatch with nearby target",
        "zone=0, anchor_x~=24.0, entities>=2",
        move_detail,
    );

    // 1c. Binary Jump across ZONE_BORDER_X (26.0) -> ZoneHandoff + WorldDeltaBatch(is_jumping=true).
    let jump_frame = BinaryClientPacket::Jump {
        seq: 2,
        timestamp_ms: 1_300,
        position: [26.5, 1.8, 8.0],
        yaw: 0.75,
    }
    .encode()
    .unwrap_or_default();
    let _ = bin_stream.write_all(&jump_frame).await;

    let mut saw_handoff = false;
    let mut saw_jumping_delta = false;
    let mut jump_detail = String::new();
    for _ in 0..10 {
        match read_next_binary_packet(&mut bin_stream, &mut rx_buf).await {
            Ok(BinaryServerPacket::ZoneHandoff {
                entity_id,
                from_zone,
                to_zone,
                handoff_token,
                ..
            }) => {
                if Some(entity_id) == self_entity_id
                    && from_zone == ZONE_VALENFORD_TOWN
                    && to_zone == ZONE_REDRIDGE_MINE
                    && handoff_token >= 1
                {
                    saw_handoff = true;
                } else {
                    jump_detail.push_str(&format!(
                        "bad handoff(eid={entity_id}, {from_zone}->{to_zone}, tok={handoff_token}); "
                    ));
                }
            }
            Ok(BinaryServerPacket::WorldDeltaBatch {
                zone_id, entities, ..
            }) if zone_id == ZONE_REDRIDGE_MINE => {
                if let Some(me) = entities.iter().find(|e| Some(e.entity_id) == self_entity_id) {
                    if me.state.is_jumping
                        && me.state.uniform == ProtoProfessionUniform::CombatArmor
                        && me.state.hp_byte == 255
                    {
                        saw_jumping_delta = true;
                    }
                }
            }
            Ok(BinaryServerPacket::WorldDeltaBatch { .. }) => {}
            Ok(other) => {
                jump_detail.push_str(&format!("unexpected={other:?}; "));
                break;
            }
            Err(e) => {
                jump_detail.push_str(&e);
                break;
            }
        }
        if saw_handoff && saw_jumping_delta {
            break;
        }
    }
    h.check(
        BugSeverity::Critical,
        "net_mmo::tcp_binary_jump_handoff",
        saw_handoff && saw_jumping_delta,
        "CompactBinary Jump across Zone 0 -> Zone 1 border emits ZoneHandoff + jumping WorldDeltaBatch",
        "ZoneHandoff(0->1) + WorldDeltaBatch(zone=1, is_jumping=true)",
        format!("saw_handoff={saw_handoff}, saw_jumping={saw_jumping_delta} {jump_detail}"),
    );

    // 1d. Binary CastSkill in Zone 1 wilderness -> CombatHit.
    let cast_frame = BinaryClientPacket::CastSkill {
        skill: ProtoStarterSkill::MageBolt,
        target_entity: Some(target_entity.id),
        aim_yaw: 0.0,
    }
    .encode()
    .unwrap_or_default();
    let _ = bin_stream.write_all(&cast_frame).await;

    let mut combat_hit_ok = false;
    let mut combat_detail = String::new();
    for _ in 0..10 {
        match read_next_binary_packet(&mut bin_stream, &mut rx_buf).await {
            Ok(BinaryServerPacket::CombatHit {
                attacker_id,
                target_id,
                skill,
                damage,
                target_hp_byte,
                attacker_pvp,
                ..
            }) => {
                combat_hit_ok = Some(attacker_id) == self_entity_id
                    && target_id == target_entity.id
                    && skill == ProtoStarterSkill::MageBolt
                    && damage > 0.0
                    && target_hp_byte < 255
                    && attacker_pvp == ProtoPvpFlagState::Flagged;
                combat_detail = format!(
                    "atk={attacker_id}, tgt={target_id}, dmg={damage:.1}, hp_byte={target_hp_byte}, pvp={attacker_pvp:?}"
                );
                break;
            }
            Ok(BinaryServerPacket::WorldDeltaBatch { .. }) => continue,
            Ok(other) => {
                combat_detail = format!("unexpected={other:?}");
                break;
            }
            Err(e) => {
                combat_detail = e;
                break;
            }
        }
    }
    h.check(
        BugSeverity::Critical,
        "net_mmo::tcp_binary_combat_hit",
        combat_hit_ok,
        "CompactBinary CastSkill (MageBolt) in wilderness returns CombatHit with damage & Purple PvP flag",
        "CombatHit(MageBolt, damage>0, hp_byte<255, Flagged)",
        combat_detail,
    );

    // 2. Connect JsonNdjson TCP client on the EXACT SAME port -> auto-negotiates cleanly!
    let json_ok = match TcpStream::connect(addr).await {
        Ok(json_stream) => {
            let (j_reader, mut j_writer) = json_stream.into_split();
            let mut j_lines = BufReader::new(j_reader).lines();

            let join_line = serde_json::to_string(&ClientMessage::Join {
                player_name: "JsonQaExplorer".into(),
                archetype: BaseArchetype::Fighter,
            })
            .unwrap_or_default()
                + "\n";
            let _ = j_writer.write_all(join_line.as_bytes()).await;

            let mut got_welcome = false;
            if let Ok(Ok(Some(line))) =
                tokio::time::timeout(Duration::from_secs(3), j_lines.next_line()).await
            {
                if let Ok(ServerMessage::Welcome { zone, .. }) = serde_json::from_str(&line) {
                    got_welcome = zone.id == ZONE_VALENFORD_TOWN;
                }
            }

            // Equip Miner's Outfit and mine ore over NDJSON on the same live port!
            let equip_line = serde_json::to_string(&ClientMessage::EquipUniform {
                uniform: ProfessionUniform::MinersOutfit,
            })
            .unwrap_or_default()
                + "\n";
            let mine_line =
                serde_json::to_string(&ClientMessage::AttemptMine).unwrap_or_default() + "\n";
            let _ = j_writer.write_all(equip_line.as_bytes()).await;
            let _ = j_writer.write_all(mine_line.as_bytes()).await;

            let mut got_mine_ok = false;
            for _ in 0..8 {
                if let Ok(Ok(Some(line))) =
                    tokio::time::timeout(Duration::from_secs(3), j_lines.next_line()).await
                {
                    if let Ok(ServerMessage::ActionNotice { ok: true, message }) =
                        serde_json::from_str(&line)
                    {
                        if message.contains("Mined ore") {
                            got_mine_ok = true;
                            break;
                        }
                    }
                } else {
                    break;
                }
            }
            drop(j_writer);
            got_welcome && got_mine_ok
        }
        Err(_) => false,
    };

    h.check(
        BugSeverity::Critical,
        "net_mmo::tcp_same_port_json_ndjson",
        json_ok,
        "JsonNdjson TCP client auto-negotiates on exact same port as CompactBinary client and plays cleanly",
        "ServerMessage::Welcome(Zone 0) + EquipUniform + AttemptMine ActionNotice(ok=true)",
        format!("json_ok={json_ok}"),
    );

    drop(bin_stream);
    server_task.abort();

    h.finish()
}

// ============================================================================
// AI Agent 7: GearEnchantAndRaidBossBot (Phase 2 + Adversarial Regressions)
// ============================================================================

/// Autonomous AI Playtester 7: verifies Lv. 1-60 Armor/Weapon tiers, Lv. 30+ 2/3/4/5
/// Set Bonuses, WoW per-weapon proficiency + L2 class locks, Zero-Safe-Floor L2 Enchanting,
/// Multi-Day Epic Raid Bosses & Iconic Jewels, plus regression locks for every CRITICAL/HIGH
/// bug uncovered by Bug Hunter AI #1 & #2!
pub async fn run_gear_enchant_and_raid_boss_bot() -> AgentPlaytestResult {
    use gear_raid_sim::*;
    let mut h = AgentHarness::new("GearEnchantAndRaidBossBot", "GEAR");

    // 1. Lv. 1-60 Cloth/Leather/Plate 3-5 level tiers + Blacksmithing/Woodworking split.
    let armor = default_armor_catalog();
    let weapons = default_weapon_catalog();
    let tiers_ok = GEAR_TIER_LEVELS.windows(2).all(|w| (3..=5).contains(&(w[1] - w[0])))
        && armor.len() == 225
        && weapons.len() == 195
        && weapons.iter().all(|w| {
            if w.category.is_wooden_ranged_or_staff() {
                w.crafting_profession == "Woodworking"
            } else {
                w.crafting_profession == "Blacksmithing"
            }
        });
    h.check(
        BugSeverity::High,
        "gear_raid_sim::tiers_and_crafting_split",
        tiers_ok,
        "Lv. 1-60 gear steps every 3-5 levels (225 armor, 195 weapons) with strict Blacksmithing/Woodworking split",
        "225 armor, 195 weapons, strict split",
        format!("armor={}, weapons={}, ok={tiers_ok}", armor.len(), weapons.len()),
    );

    // 2. Lv. 30+ graduated 2/3/4/5-piece set bonuses ramping smoothly to Lv. 60.
    let lv25: Vec<&ArmorPiece> = armor.iter().filter(|a| a.required_level == 25 && a.weight == ArmorWeight::Plate).collect();
    let lv30: Vec<&ArmorPiece> = armor.iter().filter(|a| a.required_level == 30 && a.weight == ArmorWeight::Plate).collect();
    let lv60: Vec<&ArmorPiece> = armor.iter().filter(|a| a.required_level == 60 && a.weight == ArmorWeight::Plate).collect();
    let p25 = evaluate_equipped_set_bonuses(&lv25).total_bonus_stats.power_score();
    let p30_2 = evaluate_equipped_set_bonuses(&lv30[..2]).total_bonus_stats.power_score();
    let p30_3 = evaluate_equipped_set_bonuses(&lv30[..3]).total_bonus_stats.power_score();
    let p30_4 = evaluate_equipped_set_bonuses(&lv30[..4]).total_bonus_stats.power_score();
    let p30_5 = evaluate_equipped_set_bonuses(&lv30[..5]).total_bonus_stats.power_score();
    let p60_5 = evaluate_equipped_set_bonuses(&lv60[..5]).total_bonus_stats.power_score();
    h.check(
        BugSeverity::High,
        "gear_raid_sim::set_bonuses_lv30_to_lv60",
        p25 == 0 && p30_2 > 0 && p30_3 > p30_2 && p30_4 > p30_3 && p30_5 > p30_4 && p60_5 >= p30_5 * 3,
        "Zero set bonus before Lv. 30; incremental 2/3/4/5 bonuses starting at Lv. 30 scaling strongly to Lv. 60",
        "p25=0 < p30_2 < p30_3 < p30_4 < p30_5, p60_5 >= 3x p30_5",
        format!("p25={p25}, p30=({p30_2},{p30_3},{p30_4},{p30_5}), p60_5={p60_5}"),
    );

    // 3. WoW per-weapon proficiency & L2 class weapon affinities (Bows, Staves, Shields, 2H Swords, Polearms).
    let mut ledger = WeaponProficiencyLedger::new();
    let gained = ledger.record_combat_usage(WeaponCategory::TwoHandSword, 30, 800);
    let weapons_ok = gained > 50
        && ledger.skill_of(WeaponCategory::TwoHandSword) == 150
        && ledger.skill_of(WeaponCategory::Polearm) == 1
        && validate_weapon_loadout(ClassWeaponArchetype::ArcherRanger, WeaponCategory::Bow, false).is_ok()
        && validate_weapon_loadout(ClassWeaponArchetype::ArcherRanger, WeaponCategory::TwoHandSword, false).is_err()
        && validate_weapon_loadout(ClassWeaponArchetype::ArcaneMage, WeaponCategory::TwoHandStaff, false).is_ok()
        && validate_weapon_loadout(ClassWeaponArchetype::ArcaneMage, WeaponCategory::Dagger, false).is_ok()
        && validate_weapon_loadout(ClassWeaponArchetype::VanguardTank, WeaponCategory::OneHandSword, true).is_ok()
        && validate_weapon_loadout(ClassWeaponArchetype::MeleeKnightLancer, WeaponCategory::Polearm, true).is_err();
    h.check(
        BugSeverity::High,
        "gear_raid_sim::wow_proficiency_and_l2_class_locks",
        weapons_ok,
        "WoW per-weapon proficiency levels per weapon type while L2 class weapon & shield rules are enforced",
        "weapons_ok=true",
        format!("gained={gained}, ok={weapons_ok}"),
    );

    // 4. High-stakes L2 enchanting: NO safe +1..+3 floor, shatters into Crystals/Shards on break!
    let break_p1 = attempt_enchant(
        "armor_lv60_chest",
        60,
        0,
        EnchantScrollSource::MonsterDrop,
        9_800,
    );
    let enchant_ok = break_chance_bps(0) > 0
        && break_chance_bps(1) > break_chance_bps(0)
        && break_chance_bps(2) > break_chance_bps(1)
        && matches!(
            break_p1,
            Ok(EnchantOutcome::BrokenIntoCrystals {
                crystal_grade: CrystalGrade::SovereignCrystal,
                crystals_recovered,
                ..
            }) if crystals_recovered > 0
        );
    h.check(
        BugSeverity::Critical,
        "gear_raid_sim::zero_safe_floor_enchanting",
        enchant_ok,
        "Enchanting carries rising break risk from +0->+1 and shatters broken items into Crystals/Shards",
        "break_chance(+0)>0, rising curve, BrokenIntoCrystals on fail",
        format!("b0={}, res={break_p1:?}", break_chance_bps(0)),
    );

    // 5. Multi-day Epic Raid Bosses, Attunement Quests, Randomized Respawn Timers & Iconic Boss Jewels.
    let bosses = default_veldris_raid_bosses();
    let ash = &bosses[4];
    let mut b_state = RaidBossState {
        boss_id: ash.boss_id.clone(),
        is_alive: true,
        last_killed_at_sec: None,
        next_spawn_at_sec: None,
        total_kills: 0,
    };
    let empty_set = std::collections::BTreeSet::new();
    let entry_blocked = validate_lair_entry(ash, "unattuned_hero", &empty_set, &empty_set).is_err();
    let raid_loot = resolve_raid_boss_kill(ash, &mut b_state, 10_000, 72, 100, 9);
    let timer_blocks_rekill = resolve_raid_boss_kill(ash, &mut b_state, 10_000 + 3600, 72, 100, 1).is_err();
    let raid_ok = bosses.len() == 5
        && entry_blocked
        && timer_blocks_rekill
        && raid_loot.as_ref().is_ok_and(|l| {
            l.iconic_jewel_dropped.as_ref().is_some_and(|j| j.zero_pay_to_win)
                && l.next_respawn_hours >= 192
                && l.set_pieces_dropped > ash.base_set_piece_drops
        });
    h.check(
        BugSeverity::High,
        "gear_raid_sim::multi_day_raid_bosses_and_jewels",
        raid_ok,
        "Multi-day Epic Raid Bosses enforce attunement quests, randomized respawn timers, scaled loot & Iconic Jewels",
        "entry_blocked=true, multi-day timer active, scaled loot + iconic jewel",
        format!("raid_ok={raid_ok}"),
    );

    // 6. Adversarial Bug-Hunter Regression Lock (CRITICAL-R2/R4/R5, HIGH-R8/R9/R10, MEDIUM-R15)!
    let sixty_sec = compute_winner_payout(TavernGameKind::LaneBattle5v5, 60, 5000, 0);
    let ten_min = compute_winner_payout(TavernGameKind::LaneBattle5v5, 600, 5000, 0);
    let r8_fixed = sixty_sec.effective_seconds == 60 && sixty_sec.winner_gold < ten_min.winner_gold / 4;

    let fresh_ratings = PlayerTavernRatings::new("zero_game_regression");
    let mut fresh_locker = PlayerSkinLocker::new("zero_game_regression");
    let r9_fixed = fresh_locker.evaluate_from_ratings(&fresh_ratings).is_empty();

    let mut late_branch = RoleBranchingState::new(StarterPath::BasicFighter);
    let r15_fixed = late_branch
        .confirm_recommended_role(35, &quest_sim::PlaystyleAffinity::default())
        .is_ok();

    let secret = b"regression-hmac-secret-32bytes!!";
    let mut auth = net_proto::SessionAuthValidator::with_signing_secret(secret.to_vec());
    let tok = net_proto::SessionAuthValidator::sign_token_with_expiry(9001, 42, 5_000, secret);
    let valid_before_exp = auth.validate_at(&tok, 1_000).is_ok();
    let expired_blocked = auth.validate_at(&tok, 6_000).is_err();
    auth.revoke_token(&tok);
    let revoked_blocked = auth.validate_at(&tok, 1_000).is_err();
    let r5_fixed = valid_before_exp && expired_blocked && revoked_blocked;

    let mut mv = net_proto::MovementValidator::new(net_proto::MovementConfig::default());
    mv.register_player_with_server_time(77, [0.0, 0.9, 0.0], 1_000, 1_000);
    let ts_inflation_blocked = mv
        .validate_move_with_server_time(
            77,
            net_proto::MoveSample {
                position: [400.0, 0.9, 0.0],
                is_sprinting: false,
                is_jumping: false,
                timestamp_ms: 61_000,
            },
            1_100,
        )
        .is_err();

    h.check(
        BugSeverity::Critical,
        "qa_sim::adversarial_regression_locks",
        r8_fixed && r9_fixed && r15_fixed && r5_fixed && ts_inflation_blocked,
        "All critical/high Bug Hunter regressions (60s payout, 0-game skins, Lv35 branch, HMAC expiry/revoke, ts-inflation) stay locked",
        "r8=true, r9=true, r15=true, r5=true, r4=true",
        format!("r8={r8_fixed}, r9={r9_fixed}, r15={r15_fixed}, r5={r5_fixed}, r4={ts_inflation_blocked}"),
    );

    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn all_seven_autonomous_ai_playtesters_pass_with_zero_bugs() {
        let report = run_full_qa_simulation().await;
        assert_eq!(report.total_agents, 7);
        assert!(report.total_scenarios >= 55);
        assert_eq!(
            report.total_bugs, 0,
            "unexpected QA bugs discovered: {:#?}",
            report.agent_results
        );
        assert_eq!(report.total_passed, report.total_scenarios);
        assert!(report.overall_pass);

        // Verify JSON serialization roundtrip of FullQaSimulationReport.
        let json = serde_json::to_string_pretty(&report).expect("serialize QA report");
        let parsed: FullQaSimulationReport =
            serde_json::from_str(&json).expect("deserialize QA report");
        assert_eq!(parsed, report);
    }
}
