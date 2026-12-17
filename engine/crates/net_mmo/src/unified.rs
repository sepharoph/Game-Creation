//! Unified Authoritative Live Realm Server (`UnifiedRealmServer`).
//!
//! Connects every converged Round 2 production subsystem for **Fate of the Future (World of Veldris)**
//! into one end-to-end authoritative runtime:
//! - **Ingress Security & Canonical Wire Pipeline (`net_proto`)**:
//!   - [`SessionAuthValidator`] + per-socket [`TokenBucketRateLimiter`] at ingress (rejecting
//!     unauthenticated sessions and packet floods before they ever reach zone or domain actors).
//!   - [`NegotiatedSession`] (`WireCodec::JsonNdjson` or `WireCodec::CompactBinary`) decoding into
//!     ONE canonical [`CanonicalClientCommand`] pipeline and encoding [`CanonicalServerEvent`]
//!     in the negotiated codec.
//! - **In-Zone Movement Anti-Cheat & Crash-Safe Handoffs (`net_proto` + `world_store`)**:
//!   - [`MovementValidator`] executes strictly inside the zone authority (never bypassed by ingress).
//!   - [`HandoffCoordinator`] enforces monotonic ownership epochs, `±5 m` border hysteresis + 2s
//!     cooldown, 64-slot destination staging pools, and Freeze-then-Intent -> Commit / Explicit-Abort
//!     backed by [`WriteAheadStore`].
//! - **4 Independent Domain Actors (`world_store::RealmDomainHub`)**:
//!   - `EconomyActor` (single custody writer with atomic patron-taxed Auctions & `op_id` dedup),
//!   - `CastleGuildActor` (1-castle-per-guild cap, alliances, siege flips syncing tax beneficiaries),
//!   - `CompetitiveActor` (5,000-start Tavern ELO, rating skin unlocks, Level 60 Olympiad),
//!   - `HousingEstatesActor` (10k gold / 40-slot Town Banker cap, unlimited Estate Safes, hidden-tier guards).
//! - **Living World Progression & Social Pillars**:
//!   - `quest_sim` (`TownLivingState`, `QuestLog`, `RoleBranchingState` — GTA-style living town quests & Lv. 15–25 branching),
//!   - `crafting_sim` + `tavern_games` (`Cardsmith` crafting directly into `CardCollection`),
//!   - `classes_olympiad` (9-race / 50-class transfers & Top 10% `SovereignChatChannel`).

use crate::{
    proto_pvp_from_schema, proto_uniform_from_schema, SKILL_GCD_MS, ZONE_BORDER_X,
    ZONE_REDRIDGE_MINE, ZONE_VALENFORD_TOWN,
};
use classes_olympiad::{
    CharacterProgression, ClassError, ClassId, ClassSpec, Race, RealmStandingEntry, RoleNarrowing,
    SovereignBroadcast, SovereignChatChannel, SovereignChatError,
};
use core_ecs::{EntityId, SpatialPosition};
use crafting_sim::{
    craft_card, CardCraftOutcome, CardsmithError, CharacterProfessions, CraftingInventory,
    EquippedLoadout, PlayableRace, ProfessionKind,
};
use glam::Vec3;
use net_proto::{
    decode_client_cmd, filter_entity_for_viewer, AuthoritativeEntitySnapshot,
    CanonicalClientCommand, CanonicalServerEvent, MoveSample, MovementConfig, MovementRejection,
    MovementValidator, NegotiatedSession, PackedEntityState, ProfessionUniform as ProtoUniform,
    PvpFlagState as ProtoPvpFlag, SessionAuthValidator, SessionError,
    StarterSkill as ProtoStarterSkill, TokenBucketRateLimiter, ViewerPermissions, WireCodec,
};
use quest_sim::{
    veldris_living_town_quests, BranchingError, LivingTownQuest, PlaystyleRole, QuestError,
    QuestLog, QuestResolutionStyle, RoleBranchDecision, RoleBranchingState, StageAdvanceOutcome,
    TownLivingState,
};
use sim_kernel::{CharacterSheet, SimWorld};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use tavern_games::CardCollection;
use thiserror::Error;
use world_schema::{BaseArchetype, StarterSkill, ZoneKind, ZoneVolume};
use world_store::{
    compute_patron_castle_tax, BorderHysteresisDecision, DomainError, FrozenPlayerSnapshot,
    GuardTier, HandoffCoordinator, HandoffError, HandoffRecoverySummary, HandoffState,
    PersistMutation, PlayerStatsSnapshot, PublicGuardView, RealmDomainConfig, RealmDomainHub,
    WalError, WriteAheadStore, ZoneId,
};

/// Errors produced by [`UnifiedRealmServer`] across ingress, zone authority, domain actors, and living-world modules.
#[derive(Debug, Error)]
pub enum UnifiedError {
    #[error("connection {0} not found")]
    ConnectionNotFound(u64),
    #[error("rate limit exceeded on connection {0} before touching zone actors")]
    RateLimited(u64),
    #[error("session error: {0}")]
    Session(#[from] SessionError),
    #[error("movement rejected by zone authority: {0}")]
    Movement(#[from] MovementRejection),
    #[error("cross-zone handoff error: {0}")]
    Handoff(#[from] HandoffError),
    #[error("domain actor error: {0}")]
    Domain(#[from] DomainError),
    #[error("WAL persistence error: {0}")]
    Wal(#[from] WalError),
    #[error("quest error: {0}")]
    Quest(#[from] QuestError),
    #[error("role branching error: {0}")]
    Branching(#[from] BranchingError),
    #[error("cardsmith error: {0}")]
    Cardsmith(#[from] CardsmithError),
    #[error("class progression error: {0}")]
    Class(#[from] ClassError),
    #[error("sovereign chat error: {0}")]
    SovereignChat(#[from] SovereignChatError),
    #[error("player '{0}' not registered in realm")]
    PlayerNotFound(String),
    #[error("quest '{0}' not found in Veldris living-town catalog")]
    QuestNotFound(String),
}

/// Configuration for booting [`UnifiedRealmServer`].
#[derive(Debug, Clone)]
pub struct UnifiedServerConfig {
    pub auth_signing_secret: Vec<u8>,
    pub ingress_max_burst_packets: u32,
    pub ingress_refill_packets_per_sec: f64,
    pub movement_config: MovementConfig,
    pub domain_config: RealmDomainConfig,
}

impl Default for UnifiedServerConfig {
    fn default() -> Self {
        Self {
            auth_signing_secret: b"veldris-stage2-realm-secret-v1".to_vec(),
            ingress_max_burst_packets: 40,
            ingress_refill_packets_per_sec: 25.0,
            movement_config: MovementConfig::default(),
            domain_config: RealmDomainConfig::default(),
        }
    }
}

/// Per-socket connection state living at the realm ingress boundary.
pub struct ClientConnection {
    pub connection_id: u64,
    pub player_id: Option<String>,
    pub entity_id: Option<u64>,
    pub rate_limiter: TokenBucketRateLimiter,
    pub session: NegotiatedSession,
    pub viewer_perms: ViewerPermissions,
}

/// Per-player living-world RPG profile integrated with the authoritative realm server.
pub struct PlayerRealmProfile {
    pub player_id: String,
    pub entity_id: u64,
    pub archetype: BaseArchetype,
    pub level: u32,
    pub quest_log: QuestLog,
    pub role_branching: RoleBranchingState,
    pub professions: CharacterProfessions,
    pub crafting_inventory: CraftingInventory,
    pub card_collection: CardCollection,
    pub class_progression: CharacterProgression,
}

/// Authoritative estate guard record bridging `HousingEstatesActor` and pre-baseline `net_proto` redaction.
#[derive(Debug, Clone)]
struct EstateGuardEntry {
    estate_key: String,
    guard_key: String,
    snapshot: AuthoritativeEntitySnapshot,
}

#[inline]
fn guard_tier_level(tier: GuardTier) -> u8 {
    match tier {
        GuardTier::Militia => 1,
        GuardTier::Veteran => 2,
        GuardTier::ArcaneSentinel => 3,
        GuardTier::ShadowBaneElite => 4,
    }
}

#[inline]
fn clamp_wire_text(mut text: String) -> String {
    if text.len() > 256 {
        let mut end = 256;
        while !text.is_char_boundary(end) && end > 0 {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// End-to-end authoritative Veldris realm server uniting ingress security, single canonical
/// JSON/Binary wire framing, in-zone movement anti-cheat & crash-safe handoffs, 4 independent
/// WAL-backed domain actors, living-town quests, Cardsmith -> CardCollection crafting,
/// 50-class progression, and Top 10% Sovereign Chat.
pub struct UnifiedRealmServer {
    wal_dir: PathBuf,
    wal: WriteAheadStore,
    domains: RealmDomainHub,
    handoff: HandoffCoordinator,
    recovery_summary: HandoffRecoverySummary,
    auth: SessionAuthValidator,
    config: UnifiedServerConfig,
    sim: SimWorld,
    sim_entities: HashMap<u64, EntityId>,
    sim_to_wire_entity: HashMap<EntityId, u64>,
    last_skill_cast_ms: HashMap<u64, u64>,
    wire_auction_listings: HashMap<u64, (String, u32, u32)>,
    default_auction_castle: String,
    movement_validator: MovementValidator,
    connections: HashMap<u64, ClientConnection>,
    account_to_player: HashMap<u64, (String, u64)>,
    player_profiles: HashMap<String, PlayerRealmProfile>,
    estate_guards: HashMap<u64, Vec<EstateGuardEntry>>,
    town_state: TownLivingState,
    living_quests: Vec<LivingTownQuest>,
    sovereign_chat: SovereignChatChannel,
    next_connection_id: u64,
    next_entity_id: u64,
    next_handoff_seq: u64,
    next_auction_listing_num: u64,
    next_economy_op_seq: u64,
    zone_commands_processed: u64,
}

impl UnifiedRealmServer {
    /// Boots (or restarts) a [`UnifiedRealmServer`] against `wal_dir`:
    /// 1. Opens the Two-Class [`WriteAheadStore`] WAL.
    /// 2. Runs [`HandoffCoordinator::recover_from_wal`] BEFORE admitting any sessions,
    ///    explicitly durably aborting any unresolved `TransferIntent` and restoring origin ownership.
    /// 3. Hydrates all 4 independent domain actors in [`RealmDomainHub`] from `wal_dir`.
    /// 4. Re-registers recovered players into the in-zone [`MovementValidator`].
    pub async fn boot(
        wal_dir: impl AsRef<Path>,
        config: UnifiedServerConfig,
    ) -> Result<Self, UnifiedError> {
        let wal_dir = wal_dir.as_ref().to_path_buf();
        let wal = WriteAheadStore::open(&wal_dir)?;

        // Mandatory startup journal recovery BEFORE session admission!
        let (handoff, recovery_summary) = HandoffCoordinator::recover_from_wal(&wal_dir, &wal).await?;
        let domains = RealmDomainHub::recover_from_dir(&wal_dir, wal.clone(), config.domain_config)?;

        let auth = SessionAuthValidator::with_signing_secret(config.auth_signing_secret.clone());
        let mut sim = SimWorld::new();
        sim.zones.push(ZoneVolume {
            name: "Valenford Safe Town".into(),
            kind: ZoneKind::SafeTown,
            center: Vec3::ZERO,
            radius: 25.0,
            controlling_castle: Some("highspire_citadel".into()),
            tax_rate_percent: 10.0,
        });

        let movement_validator = MovementValidator::new(config.movement_config);

        Ok(Self {
            wal_dir,
            wal,
            domains,
            handoff,
            recovery_summary,
            auth,
            config,
            sim,
            sim_entities: HashMap::new(),
            sim_to_wire_entity: HashMap::new(),
            last_skill_cast_ms: HashMap::new(),
            wire_auction_listings: HashMap::new(),
            default_auction_castle: "highspire_citadel".to_string(),
            movement_validator,
            connections: HashMap::new(),
            account_to_player: HashMap::new(),
            player_profiles: HashMap::new(),
            estate_guards: HashMap::new(),
            town_state: TownLivingState::new(),
            living_quests: veldris_living_town_quests(),
            sovereign_chat: SovereignChatChannel::default(),
            next_connection_id: 1,
            next_entity_id: 1_000,
            next_handoff_seq: 0,
            next_auction_listing_num: 1,
            next_economy_op_seq: 1,
            zone_commands_processed: 0,
        })
    }

    /// Directory backing this server's Two-Class WAL and consistent-cut snapshots.
    pub fn wal_dir(&self) -> &Path {
        &self.wal_dir
    }

    /// Summary of cross-zone handoff journal recovery executed on startup before session admission.
    pub fn recovery_summary(&self) -> &HandoffRecoverySummary {
        &self.recovery_summary
    }

    /// Access the 4 independent WAL-backed domain actors (`Economy`, `CastleGuild`, `Competitive`, `HousingEstates`).
    pub fn domains(&self) -> &RealmDomainHub {
        &self.domains
    }

    /// Access the underlying crash-safe [`WriteAheadStore`].
    pub fn wal(&self) -> &WriteAheadStore {
        &self.wal
    }

    /// Access the crash-safe [`HandoffCoordinator`].
    pub fn handoff(&self) -> &HandoffCoordinator {
        &self.handoff
    }

    /// Access the in-zone [`MovementValidator`].
    pub fn movement_validator(&self) -> &MovementValidator {
        &self.movement_validator
    }

    /// Access the living-town state (`Valenford` and `Durnwick`).
    pub fn town_state(&self) -> &TownLivingState {
        &self.town_state
    }

    /// Access the Top 10% / Olympiad Hero `SovereignChatChannel`.
    pub fn sovereign_chat(&self) -> &SovereignChatChannel {
        &self.sovereign_chat
    }

    /// Mutable access to `SovereignChatChannel` for updating realm standings or syncing Olympiad Heroes.
    pub fn sovereign_chat_mut(&mut self) -> &mut SovereignChatChannel {
        &mut self.sovereign_chat
    }

    /// Number of gameplay commands that passed ingress auth & rate-limiting to reach zone authority.
    pub fn zone_commands_processed(&self) -> u64 {
        self.zone_commands_processed
    }

    /// Mint a valid signed session token for `(account_id, session_id)`.
    pub fn mint_session_token(&self, account_id: u64, session_id: u64) -> String {
        SessionAuthValidator::sign_token(account_id, session_id, &self.config.auth_signing_secret)
    }

    /// Open a new unauthenticated client socket connection at ingress.
    pub fn open_connection(&mut self) -> u64 {
        let conn_id = self.next_connection_id;
        self.next_connection_id += 1;
        self.connections.insert(
            conn_id,
            ClientConnection {
                connection_id: conn_id,
                player_id: None,
                entity_id: None,
                rate_limiter: TokenBucketRateLimiter::new(
                    self.config.ingress_max_burst_packets,
                    self.config.ingress_refill_packets_per_sec,
                ),
                session: NegotiatedSession::new(),
                viewer_perms: ViewerPermissions::new(0),
            },
        );
        conn_id
    }

    /// Bind an authenticated `account_id` to an in-world player character, admitting them into
    /// `HandoffCoordinator`, `MovementValidator`, `SimWorld`, and living-world progression profiles.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_realm_player(
        &mut self,
        account_id: u64,
        player_id: impl Into<String>,
        race: Race,
        crafting_race: PlayableRace,
        archetype: BaseArchetype,
        zone_id: ZoneId,
        spawn_pos: [f32; 3],
        now_ms: u64,
    ) -> Result<u64, UnifiedError> {
        let player_id = player_id.into();
        let entity_id = self.next_entity_id;
        self.next_entity_id += 1;

        let sim_entity = self.sim.spawn_player(
            player_id.clone(),
            archetype,
            Vec3::new(spawn_pos[0], spawn_pos[1], spawn_pos[2]),
        );
        self.sim_entities.insert(entity_id, sim_entity);
        self.sim_to_wire_entity.insert(sim_entity, entity_id);
        self.movement_validator
            .register_player(entity_id, spawn_pos, now_ms);

        // Admit into HandoffCoordinator if not already recovered from WAL.
        if self.handoff.player_record(&player_id).is_none() {
            let snap = FrozenPlayerSnapshot::new(
                player_id.clone(),
                zone_id,
                0,
                spawn_pos,
                0.0,
                1,
                0,
                0,
                PlayerStatsSnapshot::default(),
            );
            self.handoff.admit_player(snap)?;
        }

        let mut card_collection = CardCollection::new(player_id.clone());
        card_collection.grant_starter_cards();

        let mut professions = CharacterProfessions::new(player_id.clone(), crafting_race);
        professions.learn_all_professions();

        let profile = PlayerRealmProfile {
            player_id: player_id.clone(),
            entity_id,
            archetype,
            level: 1,
            quest_log: QuestLog::new(),
            role_branching: RoleBranchingState::from_base_archetype(archetype),
            professions,
            crafting_inventory: CraftingInventory::new(),
            card_collection,
            class_progression: CharacterProgression::new(race, archetype),
        };

        self.account_to_player
            .insert(account_id, (player_id.clone(), entity_id));
        self.player_profiles.insert(player_id, profile);
        Ok(entity_id)
    }

    /// Look up the real `SimWorld` [`EntityId`] backing wire `entity_id`.
    pub fn sim_entity_for_wire_id(&self, wire_entity_id: u64) -> Option<EntityId> {
        self.sim_entities.get(&wire_entity_id).copied()
    }

    /// Access a player's living-world profile.
    pub fn player_profile(&self, player_id: &str) -> Option<&PlayerRealmProfile> {
        self.player_profiles.get(player_id)
    }

    /// Mutable access to a player's living-world profile (e.g. granting materials or leveling up).
    pub fn player_profile_mut(&mut self, player_id: &str) -> Option<&mut PlayerRealmProfile> {
        self.player_profiles.get_mut(player_id)
    }

    /// Register an estate in `HousingEstatesActor` and hire a hidden-tier guard whose wire view
    /// passes through `net_proto::filter_entity_for_viewer` across BOTH JSON & Binary codecs.
    #[allow(clippy::too_many_arguments)]
    pub async fn register_estate_with_guard(
        &mut self,
        estate_id_num: u64,
        estate_key: impl Into<String>,
        owner_id: impl Into<String>,
        guard_entity_id: u64,
        guard_key: impl Into<String>,
        tier: GuardTier,
        position: [f32; 3],
    ) -> Result<PublicGuardView, UnifiedError> {
        let estate_key = estate_key.into();
        let owner_id = owner_id.into();
        let guard_key = guard_key.into();

        self.domains
            .register_estate(estate_key.clone(), owner_id.clone())
            .await?;
        if let Some(owner_profile) = self.player_profiles.get(&owner_id) {
            self.domains
                .set_estate_viewer_access(
                    estate_key.clone(),
                    Some(owner_profile.entity_id),
                    BTreeSet::new(),
                )
                .await?;
        }
        let public_view = self
            .domains
            .hire_estate_guard(estate_key.clone(), guard_key.clone(), tier)
            .await?;

        let snapshot = AuthoritativeEntitySnapshot {
            entity_id: guard_entity_id,
            position,
            yaw: 0.0,
            state: PackedEntityState {
                pvp_flag: ProtoPvpFlag::Neutral,
                uniform: ProtoUniform::CombatArmor,
                is_jumping: false,
                hp_byte: 255,
            },
            zone_id: ZONE_VALENFORD_TOWN,
            display_label: format!("{tier:?}"),
            is_estate_guard: true,
            estate_id: Some(estate_id_num),
            hidden_guard_tier: Some(guard_tier_level(tier)),
        };

        self.estate_guards
            .entry(estate_id_num)
            .or_default()
            .push(EstateGuardEntry {
                estate_key,
                guard_key,
                snapshot,
            });

        Ok(public_view)
    }

    /// Engage a specific estate guard in active combat on `conn_id`, revealing its true tier
    /// strictly for that viewer in both `HousingEstatesActor` (`trigger_guard_combat_for_viewer`)
    /// and the connection's `ViewerPermissions`.
    pub async fn engage_estate_guard_in_combat(
        &mut self,
        conn_id: u64,
        estate_id_num: u64,
        guard_entity_id: u64,
    ) -> Result<PublicGuardView, UnifiedError> {
        let viewer_id = self
            .connections
            .get(&conn_id)
            .ok_or(UnifiedError::ConnectionNotFound(conn_id))?
            .viewer_perms
            .viewer_id;

        let (estate_key, guard_key) = self
            .estate_guards
            .get(&estate_id_num)
            .and_then(|list| {
                list.iter()
                    .find(|g| g.snapshot.entity_id == guard_entity_id)
                    .map(|g| (g.estate_key.clone(), g.guard_key.clone()))
            })
            .ok_or_else(|| DomainError::EstateNotFound(format!("estate:{estate_id_num}")))?;

        let revealed = self
            .domains
            .trigger_guard_combat_for_viewer(estate_key, guard_key, viewer_id)
            .await?;

        let conn = self
            .connections
            .get_mut(&conn_id)
            .ok_or(UnifiedError::ConnectionNotFound(conn_id))?;
        conn.viewer_perms
            .active_combat_entities
            .insert(guard_entity_id);

        Ok(revealed)
    }

    /// Process a single raw wire frame (`JsonNdjson` or `CompactBinary`) through:
    /// 1. Ingress O(1) `TokenBucketRateLimiter` (drops floods BEFORE touching zone actors),
    /// 2. Canonical wire decoding (`net_proto::session`),
    /// 3. `SessionAuthValidator` handshake / auth gate,
    /// 4. Single canonical gameplay command pipeline (in-zone `MovementValidator`,
    ///    `HandoffCoordinator` epoch & border hysteresis, pre-baseline redacted `InspectEstateGuards`),
    /// 5. Negotiated wire encoding back to raw bytes (`JsonNdjson` or `CompactBinary`).
    pub async fn handle_wire_frame(
        &mut self,
        conn_id: u64,
        initial_codec: WireCodec,
        frame_bytes: &[u8],
        now_ms: u64,
    ) -> Result<(CanonicalServerEvent, Vec<u8>), UnifiedError> {
        // 1. Ingress rate-limit BEFORE decoding or touching zone/domain actors.
        let (cmd, negotiated_codec) = {
            let conn = self
                .connections
                .get_mut(&conn_id)
                .ok_or(UnifiedError::ConnectionNotFound(conn_id))?;
            if !conn.rate_limiter.allow(now_ms) {
                return Err(UnifiedError::RateLimited(conn_id));
            }
            let decode_codec = conn.session.negotiated_codec().unwrap_or(initial_codec);
            let cmd = decode_client_cmd(decode_codec, frame_bytes)?;
            (cmd, conn.session.negotiated_codec())
        };

        // 2. Auth handshake & session admission gate.
        let handshake_ack = {
            let conn = self
                .connections
                .get_mut(&conn_id)
                .ok_or(UnifiedError::ConnectionNotFound(conn_id))?;
            let maybe_ack = conn.session.admit_command(&cmd, &self.auth)?;
            if maybe_ack.is_some() {
                if let Some(identity) = conn.session.identity() {
                    if let Some((pid, eid)) = self.account_to_player.get(&identity.account_id) {
                        conn.player_id = Some(pid.clone());
                        conn.entity_id = Some(*eid);
                        conn.viewer_perms.viewer_id = *eid;
                    }
                }
            }
            maybe_ack
        };

        if let Some(ack) = handshake_ack {
            let encoded = {
                let conn = self
                    .connections
                    .get(&conn_id)
                    .ok_or(UnifiedError::ConnectionNotFound(conn_id))?;
                conn.session.encode_outgoing(&ack)?
            };
            return Ok((ack, encoded));
        }

        // 3. Authenticated canonical gameplay dispatch into zone / domain authority!
        let _ = negotiated_codec;
        self.zone_commands_processed += 1;

        let (player_id, entity_id, viewer_perms) = {
            let conn = self
                .connections
                .get(&conn_id)
                .ok_or(UnifiedError::ConnectionNotFound(conn_id))?;
            (
                conn.player_id.clone(),
                conn.entity_id,
                conn.viewer_perms.clone(),
            )
        };

        let event = match cmd {
            CanonicalClientCommand::Move {
                timestamp_ms,
                position,
                yaw,
                is_sprinting,
                ..
            } => {
                self.handle_zone_move(
                    player_id.as_deref(),
                    entity_id,
                    position,
                    yaw,
                    timestamp_ms,
                    is_sprinting,
                    false,
                )
                .await?
            }
            CanonicalClientCommand::Jump {
                timestamp_ms,
                position,
                yaw,
                ..
            } => {
                self.handle_zone_move(
                    player_id.as_deref(),
                    entity_id,
                    position,
                    yaw,
                    timestamp_ms,
                    false,
                    true,
                )
                .await?
            }
            CanonicalClientCommand::InspectEstateGuards { estate_id } => {
                let entries = self.estate_guards.get(&estate_id).cloned().unwrap_or_default();
                let mut guards = Vec::with_capacity(entries.len());
                for entry in entries {
                    let domain_view = self
                        .domains
                        .guard_snapshot_for_viewer(
                            entry.estate_key.clone(),
                            entry.guard_key.clone(),
                            viewer_perms.viewer_id,
                        )
                        .await?;
                    let mut effective_perms = viewer_perms.clone();
                    if domain_view.revealed_tier.is_some() {
                        effective_perms
                            .active_combat_entities
                            .insert(entry.snapshot.entity_id);
                    } else {
                        effective_perms
                            .active_combat_entities
                            .remove(&entry.snapshot.entity_id);
                        effective_perms.owned_or_co_owned_estates.remove(&estate_id);
                    }
                    guards.push(filter_entity_for_viewer(&entry.snapshot, &effective_perms));
                }
                CanonicalServerEvent::EstateGuardView { estate_id, guards }
            }
            CanonicalClientCommand::Ping {
                client_time_ms,
                nonce,
            } => CanonicalServerEvent::Pong {
                client_time_ms,
                server_time_ms: now_ms,
                nonce,
            },
            CanonicalClientCommand::CastSkill {
                skill,
                target_entity,
                aim_yaw,
            } => {
                self.handle_wire_cast_skill(entity_id, skill, target_entity, aim_yaw, now_ms)?
            }
            CanonicalClientCommand::ListAuction {
                item_id,
                quantity,
                buyout_copper,
                ..
            } => {
                self.handle_wire_list_auction(
                    conn_id,
                    player_id.as_deref(),
                    item_id,
                    quantity,
                    buyout_copper,
                )
                .await?
            }
            CanonicalClientCommand::BuyAuction {
                listing_id,
                max_copper,
            } => {
                self.handle_wire_buy_auction(
                    conn_id,
                    player_id.as_deref(),
                    listing_id,
                    max_copper,
                )
                .await?
            }
            CanonicalClientCommand::Handshake { .. } => {
                return Err(UnifiedError::Session(
                    SessionError::HandshakeAlreadyCompleted,
                ));
            }
        };

        let encoded = {
            let conn = self
                .connections
                .get(&conn_id)
                .ok_or(UnifiedError::ConnectionNotFound(conn_id))?;
            conn.session.encode_outgoing(&event)?
        };
        Ok((event, encoded))
    }

    fn handle_wire_cast_skill(
        &mut self,
        attacker_wire_id: Option<u64>,
        skill: ProtoStarterSkill,
        target_entity: Option<u64>,
        aim_yaw: f32,
        now_ms: u64,
    ) -> Result<CanonicalServerEvent, UnifiedError> {
        let attacker_wire_id = attacker_wire_id
            .ok_or_else(|| UnifiedError::PlayerNotFound("<unmapped>".to_string()))?;
        let Some(&sim_attacker) = self.sim_entities.get(&attacker_wire_id) else {
            return Ok(CanonicalServerEvent::ErrorNotice {
                code: 404,
                message: format!("attacker entity {attacker_wire_id} not found"),
            });
        };

        // Strictly reject self-targeting!
        if target_entity == Some(attacker_wire_id) {
            return Ok(CanonicalServerEvent::ErrorNotice {
                code: 400,
                message: "cannot target self with combat skill".to_string(),
            });
        }

        // Enforce authoritative 1.2s server-side global cooldown (SKILL_GCD_MS).
        if let Some(&last_cast_ms) = self.last_skill_cast_ms.get(&attacker_wire_id) {
            let elapsed = now_ms.saturating_sub(last_cast_ms);
            if elapsed < SKILL_GCD_MS {
                return Ok(CanonicalServerEvent::ErrorNotice {
                    code: 429,
                    message: format!(
                        "skill on global cooldown ({}ms remaining)",
                        SKILL_GCD_MS - elapsed
                    ),
                });
            }
        }

        if aim_yaw.is_finite() {
            if let Some(sp) = self.sim.ecs.get_mut::<SpatialPosition>(sim_attacker) {
                sp.yaw = aim_yaw;
            }
        }

        let sim_target = match target_entity {
            Some(target_wire_id) => match self.sim_entities.get(&target_wire_id).copied() {
                Some(e) => e,
                None => {
                    return Ok(CanonicalServerEvent::ErrorNotice {
                        code: 404,
                        message: format!("target entity {target_wire_id} not found"),
                    });
                }
            },
            None => {
                let Some(a_pos) = self
                    .sim
                    .ecs
                    .get::<SpatialPosition>(sim_attacker)
                    .map(|sp| sp.pos)
                else {
                    return Ok(CanonicalServerEvent::ErrorNotice {
                        code: 404,
                        message: "attacker spatial state missing".to_string(),
                    });
                };
                let mut best: Option<(EntityId, f32)> = None;
                for (e, _) in self.sim.ecs.iter_component::<CharacterSheet>() {
                    if e == sim_attacker {
                        continue;
                    }
                    if let Some(sp) = self.sim.ecs.get::<SpatialPosition>(e) {
                        let d_sq = a_pos.distance_squared(sp.pos);
                        if best.map(|(_, bd)| d_sq < bd).unwrap_or(true) {
                            best = Some((e, d_sq));
                        }
                    }
                }
                match best {
                    Some((e, _)) => e,
                    None => {
                        return Ok(CanonicalServerEvent::ErrorNotice {
                            code: 404,
                            message: "no other players in world to target".to_string(),
                        });
                    }
                }
            }
        };

        if sim_target == sim_attacker {
            return Ok(CanonicalServerEvent::ErrorNotice {
                code: 400,
                message: "cannot target self with combat skill".to_string(),
            });
        }

        let schema_skill = match skill {
            ProtoStarterSkill::FighterStrike => StarterSkill::FighterStrike,
            ProtoStarterSkill::MageBolt => StarterSkill::MageBolt,
        };

        match self
            .sim
            .cast_starter_skill(sim_attacker, sim_target, schema_skill, false)
        {
            Ok(outcome) => {
                self.last_skill_cast_ms.insert(attacker_wire_id, now_ms);
                let max_hp = self
                    .sim
                    .ecs
                    .get::<CharacterSheet>(outcome.target)
                    .map(|s| s.stats.derive(s.level).max_hp.max(1.0))
                    .unwrap_or(100.0);
                let target_hp_byte = PackedEntityState::hp_byte_from_fraction(
                    (outcome.target_hp_remaining / max_hp).clamp(0.0, 1.0),
                );
                let target_wire_id = self
                    .sim_to_wire_entity
                    .get(&outcome.target)
                    .copied()
                    .unwrap_or(outcome.target.id);
                Ok(CanonicalServerEvent::CombatEvent {
                    attacker_id: attacker_wire_id,
                    target_id: target_wire_id,
                    skill,
                    damage: outcome.damage,
                    target_hp_byte,
                    lethal_kill: outcome.lethal_kill,
                    attacker_pvp: proto_pvp_from_schema(outcome.attacker_pvp_state),
                })
            }
            Err(sim_err) => Ok(CanonicalServerEvent::ErrorNotice {
                code: 403,
                message: clamp_wire_text(sim_err.to_string()),
            }),
        }
    }

    async fn handle_wire_list_auction(
        &mut self,
        conn_id: u64,
        player_id: Option<&str>,
        item_id: u32,
        quantity: u32,
        buyout_copper: u64,
    ) -> Result<CanonicalServerEvent, UnifiedError> {
        let seller_id = player_id
            .ok_or_else(|| UnifiedError::PlayerNotFound("<unmapped>".to_string()))?;
        if quantity == 0 || buyout_copper == 0 {
            return Ok(CanonicalServerEvent::AuctionReceipt {
                listing_id: 0,
                item_id,
                quantity,
                total_copper: buyout_copper,
                accepted: false,
                note: "quantity and buyout_copper must be > 0".to_string(),
            });
        }

        let listing_num = self.next_auction_listing_num;
        self.next_auction_listing_num = self.next_auction_listing_num.saturating_add(1);
        let op_seq = self.next_economy_op_seq;
        self.next_economy_op_seq = self.next_economy_op_seq.saturating_add(1);

        let listing_key = format!("auc_{listing_num}");
        let item_key = format!("item_{item_id}");
        let op_id = format!("wire_list_{conn_id}_{op_seq}");
        let castle_id = self.default_auction_castle.clone();

        match self
            .domains
            .list_item(
                seller_id,
                op_id,
                listing_key.clone(),
                item_key,
                buyout_copper,
                castle_id,
            )
            .await
        {
            Ok(receipt) => {
                self.wire_auction_listings
                    .insert(listing_num, (listing_key, item_id, quantity));
                Ok(CanonicalServerEvent::AuctionReceipt {
                    listing_id: listing_num,
                    item_id,
                    quantity,
                    total_copper: receipt.price_gold,
                    accepted: true,
                    note: clamp_wire_text(format!(
                        "listed:{}:wal_seq={}",
                        receipt.listing_id, receipt.wal_seq
                    )),
                })
            }
            Err(err) => Ok(CanonicalServerEvent::AuctionReceipt {
                listing_id: 0,
                item_id,
                quantity,
                total_copper: buyout_copper,
                accepted: false,
                note: clamp_wire_text(err.to_string()),
            }),
        }
    }

    async fn handle_wire_buy_auction(
        &mut self,
        conn_id: u64,
        player_id: Option<&str>,
        listing_id: u64,
        max_copper: u64,
    ) -> Result<CanonicalServerEvent, UnifiedError> {
        let buyer_id = player_id
            .ok_or_else(|| UnifiedError::PlayerNotFound("<unmapped>".to_string()))?;
        let (listing_key, item_id, quantity) = self
            .wire_auction_listings
            .get(&listing_id)
            .cloned()
            .unwrap_or_else(|| (format!("auc_{listing_id}"), 0, 1));

        // Check active listing & patron-taxed total against buyer's `max_copper` cap before settling.
        let Some(listing) = self.domains.query_listing(&listing_key).await? else {
            return Ok(CanonicalServerEvent::AuctionReceipt {
                listing_id,
                item_id,
                quantity,
                total_copper: 0,
                accepted: false,
                note: clamp_wire_text(format!("auction listing '{listing_key}' not found")),
            });
        };
        if !listing.active {
            return Ok(CanonicalServerEvent::AuctionReceipt {
                listing_id,
                item_id,
                quantity,
                total_copper: listing.price_gold,
                accepted: false,
                note: format!("auction listing '{listing_key}' is already closed"),
            });
        }
        let tax_rate = self
            .domains
            .query_castle_beneficiary(&listing.castle_id)
            .await?
            .map_or(0, |c| c.tax_rate_percent);
        let (_, total_patron_paid) = compute_patron_castle_tax(listing.price_gold, tax_rate);
        if total_patron_paid > max_copper {
            return Ok(CanonicalServerEvent::AuctionReceipt {
                listing_id,
                item_id,
                quantity,
                total_copper: total_patron_paid,
                accepted: false,
                note: format!(
                    "total price {total_patron_paid} exceeds max_copper {max_copper}"
                ),
            });
        }

        let op_seq = self.next_economy_op_seq;
        self.next_economy_op_seq = self.next_economy_op_seq.saturating_add(1);
        let op_id = format!("wire_buy_{conn_id}_{op_seq}");

        match self
            .domains
            .settle_auction(buyer_id, op_id, listing_key)
            .await
        {
            Ok(receipt) => Ok(CanonicalServerEvent::AuctionReceipt {
                listing_id,
                item_id,
                quantity,
                total_copper: receipt.total_patron_paid,
                accepted: true,
                note: clamp_wire_text(format!(
                    "settled:{}:tax={}:wal_seq={}",
                    receipt.listing_id, receipt.castle_tax_gold, receipt.wal_seq
                )),
            }),
            Err(err) => Ok(CanonicalServerEvent::AuctionReceipt {
                listing_id,
                item_id,
                quantity,
                total_copper: total_patron_paid,
                accepted: false,
                note: clamp_wire_text(err.to_string()),
            }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn handle_zone_move(
        &mut self,
        player_id: Option<&str>,
        entity_id: Option<u64>,
        position: [f32; 3],
        yaw: f32,
        timestamp_ms: u64,
        is_sprinting: bool,
        is_jumping: bool,
    ) -> Result<CanonicalServerEvent, UnifiedError> {
        let player_id = player_id
            .ok_or_else(|| UnifiedError::PlayerNotFound("<unmapped>".to_string()))?;
        let entity_id = entity_id
            .ok_or_else(|| UnifiedError::PlayerNotFound(player_id.to_string()))?;

        // Enforce monotonic zone/epoch fencing & reject frozen players in TransferIntent!
        let (zone, epoch) = self
            .handoff
            .authoritative_route(player_id)
            .ok_or_else(|| {
                if let Some(HandoffState::TransferIntent {
                    transfer_id,
                    from_zone,
                    to_zone,
                    ..
                }) = self.handoff.player_state(player_id)
                {
                    HandoffError::PlayerFrozenInTransfer {
                        player_id: player_id.to_string(),
                        transfer_id: transfer_id.clone(),
                        from_zone: *from_zone,
                        to_zone: *to_zone,
                    }
                } else {
                    HandoffError::PlayerNotFound(player_id.to_string())
                }
            })?;
        self.handoff.validate_zone_command(player_id, zone, epoch)?;

        // Run authoritative MovementValidator strictly INSIDE zone authority!
        if !yaw.is_finite() {
            return Err(UnifiedError::Movement(MovementRejection::NonFinitePosition));
        }
        if let Err(rej) = self.movement_validator.validate_move(
            entity_id,
            MoveSample {
                position,
                timestamp_ms,
                is_sprinting,
                is_jumping,
            },
        ) {
            return Err(UnifiedError::Movement(rej));
        }

        // Sync accepted authoritative position into SimWorld ECS entity.
        if let Some(&sim_entity) = self.sim_entities.get(&entity_id) {
            if let Some(sp) = self.sim.ecs.get_mut::<SpatialPosition>(sim_entity) {
                sp.pos = Vec3::from_array(position);
                sp.yaw = yaw;
            }
        }

        // Evaluate ±5 m border hysteresis between Zone 0 (Valenford) and Zone 1 (Redridge)
        // and initiate durable WAL-backed Freeze-then-Intent -> Commit handoff when triggered!
        let signed_border_dist = position[0] - ZONE_BORDER_X;
        let border_decision = self.handoff.evaluate_player_border(
            player_id,
            ZONE_VALENFORD_TOWN,
            ZONE_REDRIDGE_MINE,
            signed_border_dist,
            timestamp_ms,
        )?;

        let level = self
            .player_profiles
            .get(player_id)
            .map_or(1, |p| p.level);
        let mut effective_zone = zone;
        if let BorderHysteresisDecision::TriggerHandoff {
            from_zone,
            to_zone,
        } = border_decision
        {
            self.next_handoff_seq = self.next_handoff_seq.saturating_add(1);
            let transfer_id = format!("auto_handoff_{player_id}_{}", self.next_handoff_seq);
            let frozen = FrozenPlayerSnapshot::new(
                player_id.to_string(),
                from_zone,
                epoch,
                position,
                yaw,
                level,
                0,
                0,
                PlayerStatsSnapshot::default(),
            );
            match self
                .handoff
                .begin_transfer_intent(
                    transfer_id.clone(),
                    player_id,
                    from_zone,
                    to_zone,
                    epoch,
                    frozen,
                    timestamp_ms,
                    &self.wal,
                )
                .await
            {
                Ok(_) => match self
                    .handoff
                    .commit_transfer(&transfer_id, timestamp_ms, &self.wal)
                    .await
                {
                    Ok(_) => {
                        effective_zone = to_zone;
                        self.movement_validator.grant_zone_handoff(
                            entity_id,
                            position,
                            6.0,
                            timestamp_ms.saturating_add(2_000),
                        );
                    }
                    Err(commit_err) => {
                        let _ = self
                            .handoff
                            .abort_transfer(
                                &transfer_id,
                                format!("commit_failed: {commit_err}"),
                                &self.wal,
                            )
                            .await;
                        return Err(UnifiedError::Handoff(commit_err));
                    }
                },
                Err(HandoffError::DestinationStagingPoolFull { .. })
                | Err(HandoffError::CooldownActive { .. }) => {
                    // Backpressure/cooldown: player stays Active in origin zone without freezing.
                }
                Err(e) => return Err(UnifiedError::Handoff(e)),
            }
        }

        // Record non-blocking Class A position checkpoint to WAL.
        let _ = self.wal.try_record(PersistMutation::PlayerProgress {
            player_id: player_id.to_string(),
            stats: PlayerStatsSnapshot::default(),
            karma: 0,
            level,
            gold: 0,
            zone: effective_zone,
        });

        let (pvp_flag, uniform, hp_byte) = self
            .sim_entities
            .get(&entity_id)
            .and_then(|&sim_e| self.sim.ecs.get::<CharacterSheet>(sim_e))
            .map(|sheet| {
                let max_hp = sheet.stats.derive(sheet.level).max_hp.max(1.0);
                let hp_frac = (sheet.hp / max_hp).clamp(0.0, 1.0);
                (
                    proto_pvp_from_schema(sheet.pvp_state),
                    proto_uniform_from_schema(sheet.uniform),
                    PackedEntityState::hp_byte_from_fraction(hp_frac),
                )
            })
            .unwrap_or((ProtoPvpFlag::Neutral, ProtoUniform::CombatArmor, 255));

        Ok(CanonicalServerEvent::WorldDelta {
            tick: self.sim.tick_count,
            world_hour: self.sim.world_hour,
            zone_id: effective_zone,
            anchor_pos: position,
            entities: vec![net_proto::CompactEntityDelta {
                entity_id,
                position,
                yaw,
                state: PackedEntityState {
                    pvp_flag,
                    uniform,
                    is_jumping,
                    hp_byte,
                },
                zone_id: effective_zone,
            }],
        })
    }

    /// Evaluate `±5 m` border hysteresis for `player_id` at `x_pos`.
    pub fn evaluate_border_crossing(
        &self,
        player_id: &str,
        x_pos: f32,
        now_ms: u64,
    ) -> Result<BorderHysteresisDecision, UnifiedError> {
        let signed_distance = x_pos - ZONE_BORDER_X;
        Ok(self.handoff.evaluate_player_border(
            player_id,
            ZONE_VALENFORD_TOWN,
            ZONE_REDRIDGE_MINE,
            signed_distance,
            now_ms,
        )?)
    }

    /// Step 1 of Freeze-then-Intent cross-zone handoff backed by durable Class B WAL commit.
    pub async fn begin_cross_zone_handoff(
        &mut self,
        transfer_id: impl Into<String>,
        player_id: impl Into<String>,
        to_zone: ZoneId,
        position: [f32; 3],
        now_ms: u64,
    ) -> Result<HandoffState, UnifiedError> {
        let player_id = player_id.into();
        let (from_zone, epoch) = self
            .handoff
            .authoritative_route(&player_id)
            .ok_or_else(|| HandoffError::PlayerNotFound(player_id.clone()))?;
        let level = self
            .player_profiles
            .get(&player_id)
            .map_or(1, |p| p.level);
        let frozen = FrozenPlayerSnapshot::new(
            player_id.clone(),
            from_zone,
            epoch,
            position,
            0.0,
            level,
            0,
            0,
            PlayerStatsSnapshot::default(),
        );
        Ok(self
            .handoff
            .begin_transfer_intent(
                transfer_id,
                player_id,
                from_zone,
                to_zone,
                epoch,
                frozen,
                now_ms,
                &self.wal,
            )
            .await?)
    }

    /// Step 2a: Durably commit an in-flight cross-zone handoff to `(B, epoch + 1)`.
    pub async fn commit_cross_zone_handoff(
        &mut self,
        transfer_id: &str,
        now_ms: u64,
    ) -> Result<HandoffState, UnifiedError> {
        Ok(self
            .handoff
            .commit_transfer(transfer_id, now_ms, &self.wal)
            .await?)
    }

    /// Step 2b: Explicitly and durably abort an in-flight handoff, restoring origin zone A.
    pub async fn abort_cross_zone_handoff(
        &mut self,
        transfer_id: &str,
        reason: impl Into<String>,
    ) -> Result<HandoffState, UnifiedError> {
        Ok(self
            .handoff
            .abort_transfer(transfer_id, reason, &self.wal)
            .await?)
    }

    /// Accept and complete a GTA-style living-town quest (`quest_sim`), visibly improving
    /// Valenford or Durnwick prosperity, merchant discounts, militia strength, and world features.
    pub fn complete_living_town_quest(
        &mut self,
        player_id: &str,
        quest_id: &str,
        player_level: u32,
        style: QuestResolutionStyle,
    ) -> Result<StageAdvanceOutcome, UnifiedError> {
        let quest = self
            .living_quests
            .iter()
            .find(|q| q.id == quest_id)
            .cloned()
            .ok_or_else(|| UnifiedError::QuestNotFound(quest_id.to_string()))?;

        let profile = self
            .player_profiles
            .get_mut(player_id)
            .ok_or_else(|| UnifiedError::PlayerNotFound(player_id.to_string()))?;
        profile.level = profile.level.max(player_level);
        profile.quest_log.accept_quest(&quest, player_level)?;

        let mut last_outcome = None;
        for _ in 0..quest.stage_count() {
            last_outcome = Some(profile.quest_log.advance_stage(
                &quest,
                style,
                &mut self.town_state,
            )?);
        }
        Ok(last_outcome.expect("every Veldris living-town quest has >= 3 stages"))
    }

    /// Confirm or choose a player's Lv. 15–25 organic playstyle role (`Tank` / `DPS` / `Heals`).
    pub fn narrow_player_role(
        &mut self,
        player_id: &str,
        level: u32,
        explicit_role: Option<PlaystyleRole>,
    ) -> Result<RoleBranchDecision, UnifiedError> {
        let profile = self
            .player_profiles
            .get_mut(player_id)
            .ok_or_else(|| UnifiedError::PlayerNotFound(player_id.to_string()))?;
        profile.level = profile.level.max(level);
        let decision = match explicit_role {
            Some(role) => profile
                .role_branching
                .choose_role(level, role, &profile.quest_log.affinity)?,
            None => profile
                .role_branching
                .confirm_recommended_role(level, &profile.quest_log.affinity)?,
        };
        Ok(decision)
    }

    /// Perform 1st (Lv. 15+) and 2nd (Lv. 35+) 50-class progression transfers via `classes_olympiad`.
    pub fn advance_player_class(
        &mut self,
        player_id: &str,
        level: u32,
        role: RoleNarrowing,
        target_class: ClassId,
    ) -> Result<&'static ClassSpec, UnifiedError> {
        let profile = self
            .player_profiles
            .get_mut(player_id)
            .ok_or_else(|| UnifiedError::PlayerNotFound(player_id.to_string()))?;
        profile.level = profile.level.max(level);
        profile
            .class_progression
            .set_level(level.min(u8::MAX as u32) as u8)?;
        let _ = profile.class_progression.perform_first_transfer(role)?;
        let spec = profile
            .class_progression
            .perform_second_transfer(target_class)?;
        Ok(spec)
    }

    /// Broadcast a global realm announcement through the Top 10% / Olympiad Hero `SovereignChatChannel`.
    pub fn broadcast_sovereign_message(
        &mut self,
        player_id: &str,
        message: &str,
        now_secs: u64,
    ) -> Result<SovereignBroadcast, UnifiedError> {
        Ok(self
            .sovereign_chat
            .send_global_message(player_id, message, now_secs)?)
    }

    /// Upsert a player's earned realm standing into `SovereignChatChannel`.
    pub fn upsert_sovereign_standing(
        &mut self,
        entry: RealmStandingEntry,
    ) -> Result<(), UnifiedError> {
        Ok(self.sovereign_chat.upsert_player(entry)?)
    }

    /// Craft a Chronicles of Veldris card via universal `Cardsmith` (`crafting_sim`) and insert the
    /// minted copy directly into the player's `tavern_games::CardCollection`!
    pub fn craft_cardsmith_card_into_collection(
        &mut self,
        player_id: &str,
        card_id: &str,
    ) -> Result<(CardCraftOutcome, u32), UnifiedError> {
        let profile = self
            .player_profiles
            .get_mut(player_id)
            .ok_or_else(|| UnifiedError::PlayerNotFound(player_id.to_string()))?;
        let loadout = EquippedLoadout::for_profession(ProfessionKind::Cardsmith);
        let outcome = craft_card(
            &mut profile.professions,
            &loadout,
            &mut profile.crafting_inventory,
            card_id,
        )?;
        let new_owned = profile
            .card_collection
            .add_card(outcome.card_id.clone(), outcome.copies_crafted);
        Ok((outcome, new_owned))
    }

    /// Gracefully drains all 4 domain actors and flushes/shuts down the WAL store.
    pub async fn shutdown(self) -> Result<u64, UnifiedError> {
        self.domains.shutdown().await;
        let seq = self.wal.shutdown().await?;
        Ok(seq)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crafting_sim::{MAT_OAK_INK, MAT_PINE_PARCHMENT};
    use net_proto::{
        decode_server_event, encode_client_cmd, PROTOCOL_VERSION, REDACTED_GUARD_LABEL,
    };
    use quest_sim::{TownId, WorldFeature};
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use world_store::{ItemCustodyOwner, TAVERN_STARTING_ELO, TOWN_BANKER_GOLD_CAP};

    static UNIFIED_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

    struct TempRealmDir {
        path: PathBuf,
    }

    impl TempRealmDir {
        fn new(label: &str) -> Self {
            let seq = UNIFIED_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "veldris_unified_{label}_{}_{}",
                std::process::id(),
                seq
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp unified WAL dir");
            Self { path }
        }
    }

    impl Drop for TempRealmDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[tokio::test]
    async fn unified_e2e_auth_anticheat_redacted_guards_auction_elo_cardsmith_and_restart_recovery()
    {
        let wal_dir = TempRealmDir::new("e2e_full");
        let cfg = UnifiedServerConfig::default();

        // Boot live UnifiedRealmServer backed by WAL in `wal_dir`.
        let mut server = UnifiedRealmServer::boot(&wal_dir.path, cfg.clone())
            .await
            .expect("boot UnifiedRealmServer");

        // Spawn Alice (buyer/scout, HighElf Fighter) and Bob (seller/crafter, Human Mage).
        let alice_entity = server
            .spawn_realm_player(
                101,
                "alice",
                Race::HighElf,
                PlayableRace::HighElf,
                BaseArchetype::Fighter,
                ZONE_VALENFORD_TOWN,
                [10.0, 0.9, 0.0],
                1_000,
            )
            .expect("spawn alice");
        let _bob_entity = server
            .spawn_realm_player(
                202,
                "bob",
                Race::Human,
                PlayableRace::Human,
                BaseArchetype::Mage,
                ZONE_VALENFORD_TOWN,
                [14.0, 0.9, 0.0],
                1_000,
            )
            .expect("spawn bob");

        // ------------------------------------------------------------------
        // (a) Invalid auth token & unauthenticated commands rejected BEFORE zone actors!
        // ------------------------------------------------------------------
        let rogue_conn = server.open_connection();
        let bad_handshake = encode_client_cmd(
            WireCodec::CompactBinary,
            &CanonicalClientCommand::Handshake {
                protocol_version: PROTOCOL_VERSION,
                preferred_codec: WireCodec::CompactBinary,
                session_token: "forged-invalid-token".to_string(),
            },
        )
        .unwrap();
        let auth_err = server
            .handle_wire_frame(rogue_conn, WireCodec::CompactBinary, &bad_handshake, 1_050)
            .await
            .unwrap_err();
        assert!(matches!(
            auth_err,
            UnifiedError::Session(SessionError::InvalidSessionToken)
        ));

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
        .unwrap();
        let unauth_err = server
            .handle_wire_frame(rogue_conn, WireCodec::CompactBinary, &unauth_move, 1_100)
            .await
            .unwrap_err();
        assert!(matches!(
            unauth_err,
            UnifiedError::Session(SessionError::SessionNotAuthenticated)
        ));
        assert_eq!(
            server.zone_commands_processed(),
            0,
            "unauthenticated commands must never reach zone actors"
        );

        // Flood rogue connection past ingress burst capacity -> rejected by TokenBucketRateLimiter
        // BEFORE ever reaching zone actors!
        let mut hit_rate_limit = false;
        for _ in 0..(cfg.ingress_max_burst_packets + 5) {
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
        assert!(
            hit_rate_limit,
            "flooding connection must be rejected by ingress TokenBucketRateLimiter"
        );
        assert_eq!(server.zone_commands_processed(), 0);

        // Authenticate Alice on BOTH a CompactBinary connection and a JsonNdjson connection!
        let alice_token = server.mint_session_token(101, 9001);
        let alice_bin_conn = server.open_connection();
        let bin_hs = encode_client_cmd(
            WireCodec::CompactBinary,
            &CanonicalClientCommand::Handshake {
                protocol_version: PROTOCOL_VERSION,
                preferred_codec: WireCodec::CompactBinary,
                session_token: alice_token.clone(),
            },
        )
        .unwrap();
        let (ack_bin, _) = server
            .handle_wire_frame(alice_bin_conn, WireCodec::CompactBinary, &bin_hs, 1_100)
            .await
            .expect("binary handshake succeeds");
        assert!(matches!(
            ack_bin,
            CanonicalServerEvent::HandshakeAck {
                negotiated_codec: WireCodec::CompactBinary,
                accepted: true,
                ..
            }
        ));

        let alice_json_conn = server.open_connection();
        let json_hs = encode_client_cmd(
            WireCodec::JsonNdjson,
            &CanonicalClientCommand::Handshake {
                protocol_version: PROTOCOL_VERSION,
                preferred_codec: WireCodec::JsonNdjson,
                session_token: alice_token,
            },
        )
        .unwrap();
        let (ack_json, _) = server
            .handle_wire_frame(alice_json_conn, WireCodec::JsonNdjson, &json_hs, 1_100)
            .await
            .expect("json handshake succeeds");
        assert!(matches!(
            ack_json,
            CanonicalServerEvent::HandshakeAck {
                negotiated_codec: WireCodec::JsonNdjson,
                accepted: true,
                ..
            }
        ));

        // ------------------------------------------------------------------
        // (b) In-zone MovementValidator rejects speedhack & tracks strikes!
        // ------------------------------------------------------------------
        let legit_move = encode_client_cmd(
            WireCodec::CompactBinary,
            &CanonicalClientCommand::Move {
                seq: 1,
                timestamp_ms: 1_200,
                position: [11.0, 0.9, 0.0], // 1.0 m in 200 ms = 5.0 m/s (valid walk)
                yaw: 0.25,
                is_sprinting: false,
            },
        )
        .unwrap();
        let (ev_ok, _) = server
            .handle_wire_frame(alice_bin_conn, WireCodec::CompactBinary, &legit_move, 1_200)
            .await
            .expect("legitimate walk passes in-zone MovementValidator");
        assert!(matches!(ev_ok, CanonicalServerEvent::WorldDelta { .. }));
        assert_eq!(server.movement_validator().strikes(alice_entity), 0);

        // Speedhack: 15.0 m in 100 ms = 150 m/s -> strictly rejected!
        let speedhack_move = encode_client_cmd(
            WireCodec::CompactBinary,
            &CanonicalClientCommand::Move {
                seq: 2,
                timestamp_ms: 1_300,
                position: [26.0, 0.9, 0.0],
                yaw: 0.25,
                is_sprinting: true,
            },
        )
        .unwrap();
        let move_err = server
            .handle_wire_frame(
                alice_bin_conn,
                WireCodec::CompactBinary,
                &speedhack_move,
                1_300,
            )
            .await
            .unwrap_err();
        assert!(matches!(
            move_err,
            UnifiedError::Movement(MovementRejection::SpeedHack { .. })
        ));
        assert_eq!(server.movement_validator().strikes(alice_entity), 1);
        // Position must not have advanced on rejected speedhack!
        assert_eq!(
            server.movement_validator().last_accepted(alice_entity),
            Some(([11.0, 0.9, 0.0], 1_200))
        );

        // Border hysteresis check: 28.0 m is +2.0 m past border (< +5 m deadband -> Stay);
        // 32.0 m is +6.0 m past border (>= +5 m -> TriggerHandoff Zone 0 -> Zone 1).
        assert_eq!(
            server
                .evaluate_border_crossing("alice", 28.0, 1_400)
                .unwrap(),
            BorderHysteresisDecision::Stay
        );
        assert_eq!(
            server
                .evaluate_border_crossing("alice", 32.0, 1_400)
                .unwrap(),
            BorderHysteresisDecision::TriggerHandoff {
                from_zone: ZONE_VALENFORD_TOWN,
                to_zone: ZONE_REDRIDGE_MINE,
            }
        );

        // ------------------------------------------------------------------
        // (c) Hidden ShadowBaneElite guard strictly redacted across BOTH JSON & Binary until combat!
        // ------------------------------------------------------------------
        let estate_num = 500u64;
        let guard_eid = 88_001u64;
        let hired = server
            .register_estate_with_guard(
                estate_num,
                "bob_manor",
                "bob",
                guard_eid,
                "gate_warden_01",
                GuardTier::ShadowBaneElite,
                [18.0, 0.9, 4.0],
            )
            .await
            .expect("register estate & hire ShadowBaneElite guard");
        assert_eq!(hired.revealed_tier, None);
        assert_eq!(hired.display_name, REDACTED_GUARD_LABEL);

        // Verify Town Banker 10k gold hard cap enforcement via HousingEstatesActor!
        server
            .domains()
            .banker_deposit_gold("alice", TOWN_BANKER_GOLD_CAP)
            .await
            .expect("10k banker deposit succeeds");
        assert!(matches!(
            server.domains().banker_deposit_gold("alice", 1).await,
            Err(DomainError::BankerGoldCapExceeded { .. })
        ));

        // Scout via CompactBinary AND via JsonNdjson — NEITHER may leak ShadowBaneElite or tier 4!
        for (conn, codec) in [
            (alice_bin_conn, WireCodec::CompactBinary),
            (alice_json_conn, WireCodec::JsonNdjson),
        ] {
            let inspect_bytes = encode_client_cmd(
                codec,
                &CanonicalClientCommand::InspectEstateGuards {
                    estate_id: estate_num,
                },
            )
            .unwrap();
            let (ev, raw_reply) = server
                .handle_wire_frame(conn, codec, &inspect_bytes, 1_500)
                .await
                .expect("inspect estate guards");
            let wire_str = String::from_utf8_lossy(&raw_reply);
            assert!(
                !wire_str.contains("ShadowBaneElite"),
                "wire bytes ({codec:?}) leaked hidden guard tier before combat!"
            );
            let decoded = decode_server_event(codec, &raw_reply).expect("roundtrip guard view");
            assert_eq!(decoded, ev);
            let CanonicalServerEvent::EstateGuardView { guards, .. } = decoded else {
                panic!("expected EstateGuardView");
            };
            assert_eq!(guards.len(), 1);
            assert_eq!(guards[0].display_label, REDACTED_GUARD_LABEL);
            assert_eq!(guards[0].hidden_guard_tier, None);
        }

        // Engage guard in combat -> now BOTH codecs reveal ShadowBaneElite tier 4!
        let combat_reveal = server
            .engage_estate_guard_in_combat(alice_bin_conn, estate_num, guard_eid)
            .await
            .expect("engage guard in combat on bin conn");
        assert_eq!(combat_reveal.revealed_tier, Some(GuardTier::ShadowBaneElite));
        server
            .engage_estate_guard_in_combat(alice_json_conn, estate_num, guard_eid)
            .await
            .expect("engage guard in combat on json conn");

        for (conn, codec) in [
            (alice_bin_conn, WireCodec::CompactBinary),
            (alice_json_conn, WireCodec::JsonNdjson),
        ] {
            let inspect_bytes = encode_client_cmd(
                codec,
                &CanonicalClientCommand::InspectEstateGuards {
                    estate_id: estate_num,
                },
            )
            .unwrap();
            let (_, raw_reply) = server
                .handle_wire_frame(conn, codec, &inspect_bytes, 1_600)
                .await
                .expect("inspect revealed guard");
            let decoded = decode_server_event(codec, &raw_reply).unwrap();
            let CanonicalServerEvent::EstateGuardView { guards, .. } = decoded else {
                panic!("expected EstateGuardView");
            };
            assert_eq!(guards[0].display_label, "ShadowBaneElite");
            assert_eq!(guards[0].hidden_guard_tier, Some(4));
        }

        // ------------------------------------------------------------------
        // (d) Atomic EconomyActor Auction with Patron-Paid Castle Tax & `op_id` Deduplication!
        // ------------------------------------------------------------------
        server
            .domains()
            .register_guild("silver_vanguard", "Silver Vanguard")
            .await
            .unwrap();
        server
            .domains()
            .register_castle("highspire_citadel", Some("silver_vanguard".into()), 10)
            .await
            .unwrap();
        // Verify 1-castle-per-guild hard cap!
        assert!(matches!(
            server
                .domains()
                .register_castle("durnwick_keep", Some("silver_vanguard".into()), 8)
                .await,
            Err(DomainError::GuildAlreadyHoldsCastle { .. })
        ));

        // Fund Alice with 2,000g, register Mythril Blade to Bob, list for 1,000g (+10% = 100g patron tax).
        server
            .domains()
            .credit_gold("alice", "op_seed_alice", 2_000)
            .await
            .unwrap();
        server
            .domains()
            .register_item("bob", "op_reg_blade", "item_mythril_blade", "Mythril Longsword")
            .await
            .unwrap();
        server
            .domains()
            .list_item(
                "bob",
                "op_list_blade",
                "auc_001",
                "item_mythril_blade",
                1_000,
                "highspire_citadel",
            )
            .await
            .unwrap();

        let receipt = server
            .domains()
            .settle_auction("alice", "op_buy_auc_001", "auc_001")
            .await
            .expect("atomic patron-taxed auction settlement");
        assert!(!receipt.deduplicated);
        assert_eq!(receipt.sale_price_gold, 1_000);
        assert_eq!(receipt.castle_tax_gold, 100);
        assert_eq!(receipt.total_patron_paid, 1_100);
        assert_eq!(receipt.seller_net_gold, 1_000);

        // Retry exact same `op_id` -> deduplicated with ZERO extra gold or tax transfer!
        let dup_receipt = server
            .domains()
            .settle_auction("alice", "op_buy_auc_001", "auc_001")
            .await
            .expect("idempotent retry");
        assert!(dup_receipt.deduplicated);
        assert_eq!(server.domains().query_balance("alice").await.unwrap(), 900);
        assert_eq!(server.domains().query_balance("bob").await.unwrap(), 1_000);
        assert_eq!(
            server
                .domains()
                .query_balance("guild_treasury:silver_vanguard")
                .await
                .unwrap(),
            100
        );
        assert_eq!(
            server
                .domains()
                .query_item_custody("item_mythril_blade")
                .await
                .unwrap()
                .unwrap()
                .owner,
            ItemCustodyOwner::Player("alice".to_string())
        );

        // ------------------------------------------------------------------
        // (e) 5000-Start Tavern ELO unlocks rating skin + Cardsmith crafts into CardCollection!
        // ------------------------------------------------------------------
        let start_rating = server.domains().query_tavern_rating("alice").await.unwrap();
        assert_eq!(start_rating.elo, TAVERN_STARTING_ELO);
        assert!(start_rating.unlocked_skins.is_empty());

        // Win Tavern matches up the 5000-start ladder:
        // "silver_crest_cardback" unlocks at 5,000 and "gilded_veldris_cloak" unlocks at 5,400!
        let mut unlocked_silver = false;
        let mut unlocked_gilded = false;
        for m in 0..120u32 {
            let rep = server
                .domains()
                .record_tavern_match("alice", format!("tavern_rival_{m:03}"))
                .await
                .unwrap();
            if rep
                .newly_unlocked_winner_skins
                .iter()
                .any(|s| s == "silver_crest_cardback")
            {
                unlocked_silver = true;
            }
            if rep
                .newly_unlocked_winner_skins
                .iter()
                .any(|s| s == "gilded_veldris_cloak")
            {
                unlocked_gilded = true;
                break;
            }
        }
        assert!(
            unlocked_silver,
            "5000-start Tavern ELO must unlock 'silver_crest_cardback' at 5,000"
        );
        assert!(
            unlocked_gilded,
            "5000-start Tavern ELO climbing past 5,400 must unlock 'gilded_veldris_cloak'"
        );
        let alice_elo_before_restart = server.domains().query_tavern_rating("alice").await.unwrap();
        assert!(alice_elo_before_restart.elo >= 5_400);
        assert!(alice_elo_before_restart
            .unlocked_skins
            .contains("silver_crest_cardback"));
        assert!(alice_elo_before_restart
            .unlocked_skins
            .contains("gilded_veldris_cloak"));

        // Cardsmith crafts a Common card directly into Bob's `tavern_games::CardCollection`!
        let before_copies = server
            .player_profile("bob")
            .unwrap()
            .card_collection
            .owned_copies("light_alderwatch_dawn_mend");
        {
            let bob_prof = server.player_profile_mut("bob").unwrap();
            bob_prof.crafting_inventory.add(MAT_PINE_PARCHMENT, 6);
            bob_prof.crafting_inventory.add(MAT_OAK_INK, 6);
        }
        let (craft_out, after_copies) = server
            .craft_cardsmith_card_into_collection("bob", "light_alderwatch_dawn_mend")
            .expect("cardsmith crafts card into CardCollection");
        assert_eq!(craft_out.card_id, "light_alderwatch_dawn_mend");
        assert_eq!(after_copies, before_copies + 1);

        // ------------------------------------------------------------------
        // (f) Living Town Quest visibly improves Valenford + 50-Class Transfer + Sovereign Chat!
        // ------------------------------------------------------------------
        assert_eq!(
            server.town_state().town(TownId::Valenford).prosperity,
            quest_sim::BASELINE_TOWN_PROSPERITY
        );
        let q_out = server
            .complete_living_town_quest(
                "alice",
                "vf_burned_bridge",
                18,
                QuestResolutionStyle::FlankAndStrike,
            )
            .expect("complete Valenford bridge living quest");
        assert!(q_out.quest_completed);
        let vf = server.town_state().town(TownId::Valenford);
        assert!(vf.prosperity > quest_sim::BASELINE_TOWN_PROSPERITY);
        assert!(vf.merchant_discount_percent > 0);
        assert!(vf.has_feature(WorldFeature::NorthernFordBridgeShortcut));

        // Organic Lv. 15-25 Role Narrowing + Lv. 36 HighElf 50-Class Transfer + Top 10% Sovereign Chat!
        let branch = server
            .narrow_player_role("alice", 18, None)
            .expect("organic role narrowing at Lv. 18");
        assert_eq!(branch.chosen_role, PlaystyleRole::Dps);
        let class_spec = server
            .advance_player_class("alice", 36, RoleNarrowing::Dps, ClassId::BladeCantor)
            .expect("HighElf Blade-Cantor 2nd transfer");
        assert_eq!(class_spec.name, "Blade-Cantor");

        server
            .upsert_sovereign_standing(RealmStandingEntry {
                player_id: "alice".into(),
                player_name: "Alice".into(),
                race: Race::HighElf,
                class_id: Some(ClassId::BladeCantor),
                level: 60,
                earned_standing_score: 9_900,
                olympiad_points: 60,
            })
            .unwrap();
        let broadcast = server
            .broadcast_sovereign_message("alice", "Highspire siege rally at West Gate!", 1_000)
            .expect("Top 10% Sovereign Chat broadcast");
        assert_eq!(broadcast.sequence, 1);

        // ------------------------------------------------------------------
        // (g) Leave an unresolved cross-zone TransferIntent, KILL & RESTART server from same WAL dir!
        // ------------------------------------------------------------------
        let intent = server
            .begin_cross_zone_handoff(
                "tx_crash_mid_handoff",
                "bob",
                ZONE_REDRIDGE_MINE,
                [31.5, 0.9, 0.0],
                2_000,
            )
            .await
            .expect("begin Freeze-then-Intent cross-zone handoff");
        assert!(intent.is_frozen());

        // Shut down (simulating process stop right after durable TransferIntent before Commit!)
        server.shutdown().await.expect("clean WAL shutdown");

        // Reboot brand-new UnifiedRealmServer from exact same WAL directory!
        let rebooted = UnifiedRealmServer::boot(&wal_dir.path, cfg)
            .await
            .expect("reboot UnifiedRealmServer from WAL");

        // 1. Unresolved TransferIntent must be explicitly durably aborted & Bob restored to Zone 0!
        assert_eq!(
            rebooted.recovery_summary().aborted_intents,
            vec!["tx_crash_mid_handoff".to_string()]
        );
        assert_eq!(
            rebooted.handoff().authoritative_route("bob"),
            Some((ZONE_VALENFORD_TOWN, 0))
        );
        assert_eq!(rebooted.handoff().ownership_count("bob"), 1);

        // 2. Zero gold/item duplication: balances, item custody, castle tax treasury & op_id dedup all recovered!
        assert_eq!(rebooted.domains().query_balance("alice").await.unwrap(), 900);
        assert_eq!(rebooted.domains().query_balance("bob").await.unwrap(), 1_000);
        assert_eq!(
            rebooted
                .domains()
                .query_balance("guild_treasury:silver_vanguard")
                .await
                .unwrap(),
            100
        );
        assert_eq!(
            rebooted
                .domains()
                .query_castle_beneficiary("highspire_citadel")
                .await
                .unwrap()
                .unwrap()
                .treasury_gold,
            100
        );
        assert_eq!(
            rebooted
                .domains()
                .query_item_custody("item_mythril_blade")
                .await
                .unwrap()
                .unwrap()
                .owner,
            ItemCustodyOwner::Player("alice".to_string())
        );

        // Replaying the pre-crash auction `op_id` AFTER restart MUST still deduplicate with zero double-debit!
        let post_restart_retry = rebooted
            .domains()
            .settle_auction("alice", "op_buy_auc_001", "auc_001")
            .await
            .expect("post-restart op_id retry must deduplicate");
        assert!(post_restart_retry.deduplicated);
        assert_eq!(rebooted.domains().query_balance("alice").await.unwrap(), 900);
        assert_eq!(rebooted.domains().query_balance("bob").await.unwrap(), 1_000);

        // 3. Recovered Tavern ELO & unlocked cosmetic rating skins!
        let recovered_elo = rebooted
            .domains()
            .query_tavern_rating("alice")
            .await
            .unwrap();
        assert_eq!(recovered_elo.elo, alice_elo_before_restart.elo);
        assert!(recovered_elo
            .unlocked_skins
            .contains("silver_crest_cardback"));
        assert!(recovered_elo
            .unlocked_skins
            .contains("gilded_veldris_cloak"));

        rebooted.shutdown().await.expect("final shutdown");
    }

    #[tokio::test]
    async fn unified_wire_cast_skill_gcd_self_target_real_auctions_border_handoff_and_per_viewer_guard_isolation()
    {
        let wal_dir = TempRealmDir::new("wire_real_wiring");
        let cfg = UnifiedServerConfig::default();
        let mut server = UnifiedRealmServer::boot(&wal_dir.path, cfg)
            .await
            .expect("boot UnifiedRealmServer");

        // Spawn Alice & Bob near border and Charlie (independent scout).
        let alice_eid = server
            .spawn_realm_player(
                101,
                "alice",
                Race::HighElf,
                PlayableRace::HighElf,
                BaseArchetype::Fighter,
                ZONE_VALENFORD_TOWN,
                [24.0, 0.9, 0.0],
                1_000,
            )
            .expect("spawn alice");
        let bob_eid = server
            .spawn_realm_player(
                202,
                "bob",
                Race::Human,
                PlayableRace::Human,
                BaseArchetype::Mage,
                ZONE_REDRIDGE_MINE,
                [34.0, 0.9, 0.0],
                1_000,
            )
            .expect("spawn bob");
        let _charlie_eid = server
            .spawn_realm_player(
                303,
                "charlie",
                Race::Human,
                PlayableRace::Human,
                BaseArchetype::Fighter,
                ZONE_VALENFORD_TOWN,
                [10.0, 0.9, 0.0],
                1_000,
            )
            .expect("spawn charlie");

        // Real SimWorld EntityId mapping is retained.
        assert!(server.sim_entity_for_wire_id(alice_eid).is_some());
        assert!(server.sim_entity_for_wire_id(bob_eid).is_some());

        // Authenticate Alice, Bob, and Charlie on CompactBinary connections.
        let auth_conn = |srv: &mut UnifiedRealmServer, acct: u64, sess: u64| {
            let conn = srv.open_connection();
            let tok = srv.mint_session_token(acct, sess);
            let hs = encode_client_cmd(
                WireCodec::CompactBinary,
                &CanonicalClientCommand::Handshake {
                    protocol_version: PROTOCOL_VERSION,
                    preferred_codec: WireCodec::CompactBinary,
                    session_token: tok,
                },
            )
            .unwrap();
            (conn, hs)
        };
        let (alice_conn, alice_hs) = auth_conn(&mut server, 101, 1);
        server
            .handle_wire_frame(alice_conn, WireCodec::CompactBinary, &alice_hs, 1_000)
            .await
            .unwrap();
        let (bob_conn, bob_hs) = auth_conn(&mut server, 202, 2);
        server
            .handle_wire_frame(bob_conn, WireCodec::CompactBinary, &bob_hs, 1_000)
            .await
            .unwrap();
        let (charlie_conn, charlie_hs) = auth_conn(&mut server, 303, 3);
        server
            .handle_wire_frame(charlie_conn, WireCodec::CompactBinary, &charlie_hs, 1_000)
            .await
            .unwrap();

        // 1. Walk Alice across ZONE_BORDER_X + 5.0 (x = 31.5) via handle_wire_frame -> triggers real
        //    WAL-backed HandoffCoordinator transition Zone 0 -> Zone 1 (epoch 0 -> 1)!
        let step1 = encode_client_cmd(
            WireCodec::CompactBinary,
            &CanonicalClientCommand::Move {
                seq: 1,
                timestamp_ms: 2_000,
                position: [31.5, 0.9, 0.0], // 7.5 m in 1.0 s while sprinting (valid)
                yaw: 0.0,
                is_sprinting: true,
            },
        )
        .unwrap();
        let (ev_handoff, _) = server
            .handle_wire_frame(alice_conn, WireCodec::CompactBinary, &step1, 2_000)
            .await
            .expect("legitimate border crossing triggers real handoff");
        assert!(matches!(
            ev_handoff,
            CanonicalServerEvent::WorldDelta {
                zone_id: ZONE_REDRIDGE_MINE,
                ..
            }
        ));
        assert_eq!(
            server.handoff().authoritative_route("alice"),
            Some((ZONE_REDRIDGE_MINE, 1))
        );

        // 2. Real CastSkill: reject self-target, succeed on Bob (within 5m melee), enforce 1.2s GCD!
        let self_cast = encode_client_cmd(
            WireCodec::CompactBinary,
            &CanonicalClientCommand::CastSkill {
                skill: ProtoStarterSkill::FighterStrike,
                target_entity: Some(alice_eid),
                aim_yaw: 0.0,
            },
        )
        .unwrap();
        let (self_ev, _) = server
            .handle_wire_frame(alice_conn, WireCodec::CompactBinary, &self_cast, 2_100)
            .await
            .unwrap();
        assert!(matches!(
            self_ev,
            CanonicalServerEvent::ErrorNotice { code: 400, .. }
        ));

        let real_cast = encode_client_cmd(
            WireCodec::CompactBinary,
            &CanonicalClientCommand::CastSkill {
                skill: ProtoStarterSkill::FighterStrike,
                target_entity: Some(bob_eid),
                aim_yaw: 0.0,
            },
        )
        .unwrap();
        let (hit_ev, _) = server
            .handle_wire_frame(alice_conn, WireCodec::CompactBinary, &real_cast, 2_200)
            .await
            .unwrap();
        assert!(matches!(
            hit_ev,
            CanonicalServerEvent::CombatEvent {
                attacker_id,
                target_id,
                damage,
                target_hp_byte,
                ..
            } if attacker_id == alice_eid && target_id == bob_eid && damage > 0.0 && target_hp_byte < 255
        ));

        // Immediate second cast 300ms later MUST be blocked by 1.2s GCD!
        let (gcd_ev, _) = server
            .handle_wire_frame(alice_conn, WireCodec::CompactBinary, &real_cast, 2_500)
            .await
            .unwrap();
        assert!(matches!(
            gcd_ev,
            CanonicalServerEvent::ErrorNotice { code: 429, .. }
        ));

        // Cast after 1,250ms succeeds!
        let (hit2_ev, _) = server
            .handle_wire_frame(alice_conn, WireCodec::CompactBinary, &real_cast, 3_450)
            .await
            .unwrap();
        assert!(matches!(hit2_ev, CanonicalServerEvent::CombatEvent { .. }));

        // 3. Real ListAuction & BuyAuction wired to domains.economy (with real custody & castle tax)!
        server
            .domains()
            .register_guild("iron_crown", "Iron Crown")
            .await
            .unwrap();
        server
            .domains()
            .register_castle("highspire_citadel", Some("iron_crown".into()), 10)
            .await
            .unwrap();
        server
            .domains()
            .credit_gold("alice", "seed_alice_wire", 1_500)
            .await
            .unwrap();
        server
            .domains()
            .register_item("bob", "seed_bob_item_42", "item_42", "Runed Greatsword")
            .await
            .unwrap();

        let list_cmd = encode_client_cmd(
            WireCodec::CompactBinary,
            &CanonicalClientCommand::ListAuction {
                item_id: 42,
                quantity: 1,
                buyout_copper: 500,
                duration_hours: 24,
            },
        )
        .unwrap();
        let (list_ev, _) = server
            .handle_wire_frame(bob_conn, WireCodec::CompactBinary, &list_cmd, 3_500)
            .await
            .unwrap();
        let listing_id = match list_ev {
            CanonicalServerEvent::AuctionReceipt {
                listing_id,
                accepted: true,
                total_copper: 500,
                ..
            } => listing_id,
            other => panic!("expected accepted ListAuction receipt, got {other:?}"),
        };

        // Buy with max_copper too low (500 + 10% tax = 550 > 510) -> rejected cleanly!
        let low_buy = encode_client_cmd(
            WireCodec::CompactBinary,
            &CanonicalClientCommand::BuyAuction {
                listing_id,
                max_copper: 510,
            },
        )
        .unwrap();
        let (low_buy_ev, _) = server
            .handle_wire_frame(alice_conn, WireCodec::CompactBinary, &low_buy, 3_600)
            .await
            .unwrap();
        assert!(matches!(
            low_buy_ev,
            CanonicalServerEvent::AuctionReceipt {
                accepted: false,
                total_copper: 550,
                ..
            }
        ));

        // Buy with sufficient max_copper (600 >= 550) -> settles atomically in EconomyActor!
        let real_buy = encode_client_cmd(
            WireCodec::CompactBinary,
            &CanonicalClientCommand::BuyAuction {
                listing_id,
                max_copper: 600,
            },
        )
        .unwrap();
        let (buy_ev, _) = server
            .handle_wire_frame(alice_conn, WireCodec::CompactBinary, &real_buy, 3_700)
            .await
            .unwrap();
        assert!(matches!(
            buy_ev,
            CanonicalServerEvent::AuctionReceipt {
                accepted: true,
                total_copper: 550,
                ..
            }
        ));
        assert_eq!(server.domains().query_balance("alice").await.unwrap(), 950);
        assert_eq!(server.domains().query_balance("bob").await.unwrap(), 500);
        assert_eq!(
            server
                .domains()
                .query_balance("guild_treasury:iron_crown")
                .await
                .unwrap(),
            50
        );
        assert_eq!(
            server
                .domains()
                .query_item_custody("item_42")
                .await
                .unwrap()
                .unwrap()
                .owner,
            ItemCustodyOwner::Player("alice".to_string())
        );

        // 4. Per-viewer hidden guard isolation: Alice engages guard -> revealed for Alice,
        //    but Charlie inspecting the same estate STILL sees REDACTED_GUARD_LABEL!
        let estate_num = 601u64;
        let guard_eid = 77_001u64;
        server
            .register_estate_with_guard(
                estate_num,
                "bob_citadel_manor",
                "bob",
                guard_eid,
                "shadow_sentinel",
                GuardTier::ShadowBaneElite,
                [15.0, 0.9, 0.0],
            )
            .await
            .unwrap();
        server
            .engage_estate_guard_in_combat(alice_conn, estate_num, guard_eid)
            .await
            .unwrap();

        let inspect_cmd = encode_client_cmd(
            WireCodec::CompactBinary,
            &CanonicalClientCommand::InspectEstateGuards {
                estate_id: estate_num,
            },
        )
        .unwrap();
        let (alice_view, _) = server
            .handle_wire_frame(alice_conn, WireCodec::CompactBinary, &inspect_cmd, 3_800)
            .await
            .unwrap();
        assert!(matches!(
            alice_view,
            CanonicalServerEvent::EstateGuardView { ref guards, .. }
            if guards.len() == 1 && guards[0].hidden_guard_tier == Some(4)
        ));

        let (charlie_view, charlie_raw) = server
            .handle_wire_frame(charlie_conn, WireCodec::CompactBinary, &inspect_cmd, 3_800)
            .await
            .unwrap();
        assert!(!String::from_utf8_lossy(&charlie_raw).contains("ShadowBaneElite"));
        assert!(matches!(
            charlie_view,
            CanonicalServerEvent::EstateGuardView { ref guards, .. }
            if guards.len() == 1
                && guards[0].display_label == REDACTED_GUARD_LABEL
                && guards[0].hidden_guard_tier.is_none()
        ));

        server.shutdown().await.expect("clean shutdown");
    }
}
