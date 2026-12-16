//! Forge Engine Path B Custom PBR 3D Client (Windows DX12 / Linux Vulkan / macOS Metal).
//!
//! Features:
//!   - 4-Pass Real-Time PBR Renderer (2048x2048 PCF Soft Shadows, Atmospheric Sky Dome + Clouds + Stars,
//!     512x512 Albedo + Normal Map Texture Arrays, Smooth Sculpted Medieval Meshes & `.glb` Loader)
//!   - Responsive `Spacebar` Jumping & Gravity Physics on Rolling 3D Highland Terrain
//!   - Classic World of Warcraft 12-Slot Action Skill Bar with Live Cooldowns & Active Highlights
//!   - Full Custom Keybind / Hotkey Remapping UI ([K] key — rebind everything, saved to `keybinds.json`)
//!   - Skyrim-Style Two-Page Parchment Lore Book Reader ([B] key — 25 books x 10-12 pages)
//!   - Permanent 6-Stat Allocation Sheet ([C] key — F1-F6 lock in permanent stats)

mod keybinds;

use agent_bus::AgentBusHub;
use core_ecs::{EntityId, SpatialPosition};
use glam::Vec3;
use keybinds::{GameAction, KeybindManager};
use net_mmo::{ClientMessage, ReplicatedPlayer, ServerMessage};
use renderer_3d::{
    terrain_height_at, ActiveHudPanel, CameraRig, GraphicsQuality, HudSnapshot, Renderer3D,
    SkillBarSlot,
};
use serde::{Deserialize, Serialize};
use sim_kernel::{CharacterSheet, EntitySnapshot, PhysicalSafe, SimWorld, VisualMesh};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};
use world_schema::{
    BaseArchetype, EntityVisualKind, LoreBook, ProfessionUniform, StarterSkill, StatKind,
    WorldManifest, ZoneKind,
};

const GRAVITY: f32 = -25.0;
const JUMP_VELOCITY: f32 = 10.2;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UserSettings {
    graphics_quality: GraphicsQuality,
    vsync: bool,
    visible_skill_bars: u8,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            graphics_quality: GraphicsQuality::High,
            vsync: false, // Unlocked FPS by default so quality scaling is immediately measurable!
            visible_skill_bars: 2,
        }
    }
}

impl UserSettings {
    fn path() -> PathBuf {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("settings.json")
    }

    fn load_or_default() -> Self {
        if let Ok(raw) = std::fs::read_to_string(Self::path()) {
            if let Ok(mut s) = serde_json::from_str::<UserSettings>(&raw) {
                s.visible_skill_bars = s.visible_skill_bars.clamp(1, 6);
                return s;
            }
        }
        Self::default()
    }

    fn save(&self) {
        if let Ok(raw) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), raw);
        }
    }
}

struct ClientConfig {
    connect_addr: Option<String>,
    player_name: String,
    archetype: BaseArchetype,
    region_file: String,
}

impl ClientConfig {
    fn from_args() -> Self {
        let args: Vec<String> = std::env::args().collect();
        let mut connect_addr = None;
        let mut player_name = "Founder".to_string();
        let mut archetype = BaseArchetype::Fighter;
        let mut region_file = "valenford_outskirts.json".to_string();

        let mut i = 1;
        while i < args.len() {
            match args[i].as_str() {
                "--connect" if i + 1 < args.len() => {
                    connect_addr = Some(args[i + 1].clone());
                    i += 2;
                }
                "--name" if i + 1 < args.len() => {
                    player_name = args[i + 1].clone();
                    i += 2;
                }
                "--class" if i + 1 < args.len() => {
                    archetype = match args[i + 1].to_lowercase().as_str() {
                        "mage" => BaseArchetype::Mage,
                        _ => BaseArchetype::Fighter,
                    };
                    i += 2;
                }
                "--region" if i + 1 < args.len() => {
                    region_file = args[i + 1].clone();
                    i += 2;
                }
                _ => i += 1,
            }
        }
        Self {
            connect_addr,
            player_name,
            archetype,
            region_file,
        }
    }
}

#[derive(Default)]
struct NetSharedState {
    connected: bool,
    local_server_entity: Option<EntityId>,
    zone_label: String,
    is_safe_zone: bool,
    world_hour: Option<f32>,
    safe_scale: Option<Vec3>,
    remote_players: Vec<ReplicatedPlayer>,
    last_notice: String,
}

struct ForgeClientApp {
    world: Arc<Mutex<SimWorld>>,
    player_id: EntityId,
    player_name: String,
    safe_id: Option<EntityId>,
    archetype: BaseArchetype,
    books: Vec<LoreBook>,
    book_index: usize,
    book_page: usize,
    active_panel: ActiveHudPanel,
    toast_message: String,
    keybinds: KeybindManager,
    selected_keybind_row: usize,
    awaiting_rebind: bool,
    settings: UserSettings,
    selected_option_row: usize,
    smoothed_fps: f32,
    smoothed_ms: f32,
    // Vertical jump physics & skill cooldowns
    vel_y: f32,
    is_grounded: bool,
    sprint_buff_secs: f32,
    cd_skill1: f32,
    cd_skill2: f32,
    cd_skill3: f32,
    cd_skill4: f32,
    net_tx: Option<mpsc::UnboundedSender<ClientMessage>>,
    net_state: Arc<Mutex<NetSharedState>>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer3D>,
    camera: CameraRig,
    keys: HashSet<KeyCode>,
    right_mouse_down: bool,
    last_cursor: Option<(f64, f64)>,
    last_frame: Instant,
    last_net_send: Instant,
}

impl ForgeClientApp {
    #[allow(clippy::too_many_arguments)]
    fn new(
        world: Arc<Mutex<SimWorld>>,
        player_id: EntityId,
        player_name: String,
        safe_id: Option<EntityId>,
        archetype: BaseArchetype,
        books: Vec<LoreBook>,
        net_tx: Option<mpsc::UnboundedSender<ClientMessage>>,
        net_state: Arc<Mutex<NetSharedState>>,
    ) -> Self {
        Self {
            world,
            player_id,
            player_name,
            safe_id,
            archetype,
            books,
            book_index: 0,
            book_page: 0,
            active_panel: ActiveHudPanel::None,
            toast_message: "SPACE JUMP | [O] GRAPHICS & 1-6 SKILL BARS | [K] KEYBINDS | [B] BOOKS".into(),
            keybinds: KeybindManager::load_or_default(),
            selected_keybind_row: 0,
            awaiting_rebind: false,
            settings: UserSettings::load_or_default(),
            selected_option_row: 0,
            smoothed_fps: 60.0,
            smoothed_ms: 16.6,
            vel_y: 0.0,
            is_grounded: true,
            sprint_buff_secs: 0.0,
            cd_skill1: 0.0,
            cd_skill2: 0.0,
            cd_skill3: 0.0,
            cd_skill4: 0.0,
            net_tx,
            net_state,
            window: None,
            renderer: None,
            camera: CameraRig::default(),
            keys: HashSet::new(),
            right_mouse_down: false,
            last_cursor: None,
            last_frame: Instant::now(),
            last_net_send: Instant::now(),
        }
    }

    fn send_net(&self, msg: ClientMessage) {
        if let Some(tx) = &self.net_tx {
            let _ = tx.send(msg);
        }
    }

    fn allocate_stat(&mut self, kind: StatKind) {
        let mut world = self.world.lock().expect("world lock");
        match world.allocate_stat_permanent(self.player_id, kind) {
            Ok(()) => self.toast_message = format!("LOCKED +1 PERMANENT {:?}", kind),
            Err(err) => self.toast_message = format!("{}", err),
        }
    }

    fn trigger_action(&mut self, action: GameAction) {
        match action {
            GameAction::Jump => {
                if self.is_grounded {
                    self.vel_y = JUMP_VELOCITY;
                    self.is_grounded = false;
                }
            }
            GameAction::Skill1 => {
                if self.cd_skill1 > 0.0 {
                    return;
                }
                self.cd_skill1 = 1.5;
                let skill = match self.archetype {
                    BaseArchetype::Fighter => StarterSkill::FighterStrike,
                    BaseArchetype::Mage => StarterSkill::MageBolt,
                };
                if self.net_tx.is_some() {
                    self.send_net(ClientMessage::CastStarterSkill { target: None, skill });
                } else {
                    self.toast_message = format!("CAST {:?}!", skill);
                }
            }
            GameAction::Skill2 => {
                if self.cd_skill2 > 0.0 {
                    return;
                }
                self.cd_skill2 = 8.0;
                self.sprint_buff_secs = 4.0;
                self.toast_message = "SPRINT SURGE ACTIVE (+55% SPEED FOR 4S)!".into();
            }
            GameAction::Skill3 => {
                if self.cd_skill3 > 0.0 {
                    return;
                }
                self.cd_skill3 = 10.0;
                self.toast_message = "BATTLE CRY! PARTY MORALE EMPOWERED!".into();
            }
            GameAction::Skill4 => {
                if self.cd_skill4 > 0.0 {
                    return;
                }
                self.cd_skill4 = 6.0;
                let mut world = self.world.lock().expect("world lock");
                if let Some(sheet) = world.ecs.get_mut::<CharacterSheet>(self.player_id) {
                    let derived = sheet.stats.derive(sheet.level);
                    sheet.hp = (sheet.hp + derived.max_hp * 0.25).min(derived.max_hp);
                    sheet.mp = (sheet.mp + derived.max_mp * 0.20).min(derived.max_mp);
                }
                self.toast_message = "MENDED +25% HP & +20% MP!".into();
            }
            GameAction::MinerOutfit => {
                let next = {
                    let mut world = self.world.lock().expect("world lock");
                    let next = match world
                        .ecs
                        .get::<CharacterSheet>(self.player_id)
                        .map(|s| s.uniform)
                    {
                        Some(ProfessionUniform::MinersOutfit) => ProfessionUniform::CombatArmor,
                        _ => ProfessionUniform::MinersOutfit,
                    };
                    let _ = world.equip_uniform(self.player_id, next);
                    next
                };
                self.toast_message = format!("EQUIPPED {:?}", next);
                self.send_net(ClientMessage::EquipUniform { uniform: next });
            }
            GameAction::MineOre => {
                if self.net_tx.is_some() {
                    self.send_net(ClientMessage::AttemptMine);
                } else {
                    let mut world = self.world.lock().expect("world lock");
                    match world.attempt_mine(self.player_id) {
                        Ok(total) => self.toast_message = format!("MINED ORE! TOTAL: {}", total),
                        Err(err) => self.toast_message = format!("{}", err),
                    }
                }
            }
            GameAction::LoreBooks => {
                self.active_panel = if self.active_panel == ActiveHudPanel::LoreBookReader {
                    ActiveHudPanel::None
                } else {
                    ActiveHudPanel::LoreBookReader
                };
            }
            GameAction::CharacterStats => {
                self.active_panel = if self.active_panel == ActiveHudPanel::CharacterStats {
                    ActiveHudPanel::None
                } else {
                    ActiveHudPanel::CharacterStats
                };
            }
            GameAction::KeybindsMenu => {
                self.awaiting_rebind = false;
                self.active_panel = if self.active_panel == ActiveHudPanel::Keybinds {
                    ActiveHudPanel::None
                } else {
                    ActiveHudPanel::Keybinds
                };
            }
            GameAction::OptionsMenu => {
                self.active_panel = if self.active_panel == ActiveHudPanel::Options {
                    ActiveHudPanel::None
                } else {
                    ActiveHudPanel::Options
                };
            }
            GameAction::ToggleCamera => {
                self.camera.toggle_view();
                self.toast_message = format!("CAMERA: {:?}", self.camera.mode);
            }
            GameAction::AdvanceTime => {
                if self.net_tx.is_some() {
                    self.send_net(ClientMessage::AdvanceClock { hours: 2.0 });
                } else {
                    let mut world = self.world.lock().expect("world lock");
                    world.world_hour = (world.world_hour + 2.0).rem_euclid(24.0);
                    self.toast_message = format!("WORLD CLOCK: {:02}:00", world.world_hour as u32);
                }
            }
            GameAction::DepositSafe => {
                if self.net_tx.is_some() {
                    self.send_net(ClientMessage::DepositSafe { gold: 250_000 });
                } else if let Some(safe_id) = self.safe_id {
                    let mut world = self.world.lock().expect("world lock");
                    if let Ok(scale) = world.deposit_into_safe(safe_id, 250_000) {
                        self.toast_message = format!(
                            "DEPOSITED 250,000G! SAFE SIZE: {:.1}X{:.1}",
                            scale.x, scale.z
                        );
                    }
                }
            }
            _ => {}
        }
    }

    fn build_wow_skill_bars(&self, uniform: ProfessionUniform) -> Vec<Vec<SkillBarSlot>> {
        let s1_name = match self.archetype {
            BaseArchetype::Fighter => "STRIKE",
            BaseArchetype::Mage => "BOLT",
        };
        let bar1 = vec![
            SkillBarSlot {
                key_label: self.keybinds.key_name(GameAction::Skill1),
                short_name: s1_name.into(),
                accent_rgb: [0.85, 0.24, 0.20],
                cooldown_frac: (self.cd_skill1 / 1.5).clamp(0.0, 1.0),
                is_active: false,
            },
            SkillBarSlot {
                key_label: self.keybinds.key_name(GameAction::Skill2),
                short_name: "SPRINT".into(),
                accent_rgb: [0.22, 0.72, 0.88],
                cooldown_frac: (self.cd_skill2 / 8.0).clamp(0.0, 1.0),
                is_active: self.sprint_buff_secs > 0.0,
            },
            SkillBarSlot {
                key_label: self.keybinds.key_name(GameAction::Skill3),
                short_name: "WARCRY".into(),
                accent_rgb: [0.92, 0.56, 0.16],
                cooldown_frac: (self.cd_skill3 / 10.0).clamp(0.0, 1.0),
                is_active: false,
            },
            SkillBarSlot {
                key_label: self.keybinds.key_name(GameAction::Skill4),
                short_name: "MEND".into(),
                accent_rgb: [0.24, 0.78, 0.36],
                cooldown_frac: (self.cd_skill4 / 6.0).clamp(0.0, 1.0),
                is_active: false,
            },
            SkillBarSlot {
                key_label: self.keybinds.key_name(GameAction::MinerOutfit),
                short_name: "MINER".into(),
                accent_rgb: [0.82, 0.62, 0.24],
                cooldown_frac: 0.0,
                is_active: uniform == ProfessionUniform::MinersOutfit,
            },
            SkillBarSlot {
                key_label: self.keybinds.key_name(GameAction::MineOre),
                short_name: "MINE".into(),
                accent_rgb: [0.58, 0.64, 0.76],
                cooldown_frac: 0.0,
                is_active: false,
            },
            SkillBarSlot {
                key_label: self.keybinds.key_name(GameAction::Jump),
                short_name: "JUMP".into(),
                accent_rgb: [0.40, 0.76, 0.56],
                cooldown_frac: 0.0,
                is_active: !self.is_grounded,
            },
            SkillBarSlot {
                key_label: self.keybinds.key_name(GameAction::LoreBooks),
                short_name: "BOOKS".into(),
                accent_rgb: [0.76, 0.66, 0.44],
                cooldown_frac: 0.0,
                is_active: self.active_panel == ActiveHudPanel::LoreBookReader,
            },
            SkillBarSlot {
                key_label: self.keybinds.key_name(GameAction::CharacterStats),
                short_name: "STATS".into(),
                accent_rgb: [0.54, 0.44, 0.84],
                cooldown_frac: 0.0,
                is_active: self.active_panel == ActiveHudPanel::CharacterStats,
            },
            SkillBarSlot {
                key_label: self.keybinds.key_name(GameAction::DepositSafe),
                short_name: "SAFE".into(),
                accent_rgb: [0.90, 0.76, 0.24],
                cooldown_frac: 0.0,
                is_active: false,
            },
            SkillBarSlot {
                key_label: self.keybinds.key_name(GameAction::KeybindsMenu),
                short_name: "KEYS".into(),
                accent_rgb: [0.68, 0.70, 0.74],
                cooldown_frac: 0.0,
                is_active: self.active_panel == ActiveHudPanel::Keybinds,
            },
            SkillBarSlot {
                key_label: self.keybinds.key_name(GameAction::OptionsMenu),
                short_name: "OPTS".into(),
                accent_rgb: [0.42, 0.72, 0.90],
                cooldown_frac: 0.0,
                is_active: self.active_panel == ActiveHudPanel::Options,
            },
        ];

        // Bars 2..=6: Classic WoW Secondary Bars (Buffs, Relics, Uniforms, Consumables, Siege/PvP Tools)
        let extra_defs: [[(&str, &str, [f32; 3]); 12]; 5] = [
            // Bar 2: Racial & Class Buffs / Stances
            [
                ("S1", "HYMN", [0.46, 0.72, 0.92]),
                ("S2", "DANCE", [0.78, 0.28, 0.82]),
                ("S3", "WARD", [0.88, 0.78, 0.34]),
                ("S4", "HASTE", [0.30, 0.84, 0.72]),
                ("S5", "FURY", [0.90, 0.32, 0.22]),
                ("S6", "HEX", [0.58, 0.24, 0.74]),
                ("S7", "CLEAN", [0.94, 0.92, 0.76]),
                ("S8", "BREAK", [0.82, 0.18, 0.36]),
                ("S9", "REVL", [0.40, 0.80, 0.95]),
                ("S0", "SHLD", [0.64, 0.68, 0.74]),
                ("S-", "BLNK", [0.38, 0.56, 0.96]),
                ("S=", "HERO", [1.0, 0.84, 0.24]),
            ],
            // Bar 3: Profession Uniforms & Crafting Tools (Last Kingdom Style)
            [
                ("C1", "MINER", [0.82, 0.62, 0.24]),
                ("C2", "SMITH", [0.52, 0.44, 0.48]),
                ("C3", "SKINR", [0.56, 0.40, 0.26]),
                ("C4", "WEAVR", [0.70, 0.62, 0.86]),
                ("C5", "ALCHM", [0.28, 0.76, 0.48]),
                ("C6", "BOWYR", [0.64, 0.50, 0.30]),
                ("C7", "PICK", [0.76, 0.72, 0.64]),
                ("C8", "KNIFE", [0.72, 0.74, 0.78]),
                ("C9", "LOOM", [0.76, 0.66, 0.84]),
                ("C0", "FORGE", [0.92, 0.42, 0.18]),
                ("C-", "LOCKP", [0.82, 0.76, 0.42]),
                ("C=", "BANK", [0.86, 0.72, 0.28]),
            ],
            // Bar 4: Dota-Style Active Relics & Potions
            [
                ("A1", "HPPOT", [0.86, 0.18, 0.22]),
                ("A2", "MPPOT", [0.20, 0.44, 0.90]),
                ("A3", "DUST", [0.74, 0.56, 0.94]),
                ("A4", "WARD", [0.92, 0.84, 0.36]),
                ("A5", "FORCE", [0.34, 0.78, 0.88]),
                ("A6", "REFL", [0.86, 0.42, 0.88]),
                ("A7", "BKB", [0.96, 0.78, 0.22]),
                ("A8", "SMOK", [0.54, 0.56, 0.62]),
                ("A9", "ANTID", [0.30, 0.76, 0.42]),
                ("A0", "FOOD", [0.78, 0.54, 0.30]),
                ("A-", "TORCH", [0.96, 0.62, 0.20]),
                ("A=", "RECAL", [0.46, 0.66, 0.96]),
            ],
            // Bar 5 (Right Vertical Bar 1): Guild, Siege & Heist Commands
            [
                ("R1", "GUILD", [0.72, 0.58, 0.28]),
                ("R2", "ALLY", [0.36, 0.64, 0.88]),
                ("R3", "SIEGE", [0.88, 0.26, 0.22]),
                ("R4", "TAXES", [0.90, 0.76, 0.26]),
                ("R5", "GUARD", [0.68, 0.72, 0.78]),
                ("R6", "HOUSE", [0.64, 0.48, 0.34]),
                ("R7", "STEAL", [0.46, 0.26, 0.66]),
                ("R8", "OLYMP", [0.96, 0.82, 0.34]),
                ("R9", "TOP10", [0.92, 0.64, 0.24]),
                ("R0", "MOUNT", [0.62, 0.44, 0.28]),
                ("R-", "MAP", [0.44, 0.68, 0.52]),
                ("R=", "QUEST", [0.88, 0.78, 0.42]),
            ],
            // Bar 6 (Right Vertical Bar 2): Tavern Mini-Games & Utility
            [
                ("F1", "CARDS", [0.78, 0.32, 0.32]),
                ("F2", "LANE5", [0.30, 0.62, 0.86]),
                ("F3", "SKRM6", [0.84, 0.54, 0.22]),
                ("F4", "TAVRN", [0.72, 0.48, 0.28]),
                ("F5", "TRADE", [0.86, 0.74, 0.30]),
                ("F6", "AUCTN", [0.90, 0.68, 0.22]),
                ("F7", "DUEL", [0.82, 0.26, 0.28]),
                ("F8", "PARTY", [0.34, 0.74, 0.52]),
                ("F9", "LOOT", [0.74, 0.64, 0.36]),
                ("F10", "EMOTE", [0.64, 0.54, 0.82]),
                ("F11", "MUSIC", [0.48, 0.72, 0.86]),
                ("F12", "HELP", [0.62, 0.64, 0.68]),
            ],
        ];

        let mut bars = Vec::with_capacity(6);
        bars.push(bar1);
        for def in extra_defs {
            bars.push(
                def.into_iter()
                    .map(|(k, name, col)| SkillBarSlot {
                        key_label: k.into(),
                        short_name: name.into(),
                        accent_rgb: col,
                        cooldown_frac: 0.0,
                        is_active: false,
                    })
                    .collect(),
            );
        }
        bars
    }

    fn update_and_render(&mut self) {
        let now = Instant::now();
        let raw_dt = (now - self.last_frame).as_secs_f32().max(0.0001);
        let dt = raw_dt.min(0.08);
        self.last_frame = now;

        // Exponentially smoothed real-time FPS & frame-time (ms) counter
        let inst_ms = raw_dt * 1000.0;
        let inst_fps = (1.0 / raw_dt).min(999.0);
        self.smoothed_ms = self.smoothed_ms * 0.90 + inst_ms * 0.10;
        self.smoothed_fps = self.smoothed_fps * 0.90 + inst_fps * 0.10;

        // Tick skill cooldowns & buffs
        self.cd_skill1 = (self.cd_skill1 - dt).max(0.0);
        self.cd_skill2 = (self.cd_skill2 - dt).max(0.0);
        self.cd_skill3 = (self.cd_skill3 - dt).max(0.0);
        self.cd_skill4 = (self.cd_skill4 - dt).max(0.0);
        self.sprint_buff_secs = (self.sprint_buff_secs - dt).max(0.0);

        let turn_speed = 2.0 * dt;
        let menu_blocking_arrows = matches!(
            self.active_panel,
            ActiveHudPanel::Keybinds | ActiveHudPanel::Options
        );
        if !menu_blocking_arrows {
            if self.keys.contains(&KeyCode::ArrowLeft) {
                self.camera.yaw -= turn_speed;
            }
            if self.keys.contains(&KeyCode::ArrowRight) {
                self.camera.yaw += turn_speed;
            }
            if self.keys.contains(&KeyCode::ArrowUp) {
                self.camera.pitch = (self.camera.pitch + turn_speed * 0.75).clamp(-1.25, 0.95);
            }
            if self.keys.contains(&KeyCode::ArrowDown) {
                self.camera.pitch = (self.camera.pitch - turn_speed * 0.75).clamp(-1.25, 0.95);
            }
        }

        let mut move_vec = Vec3::ZERO;
        if self.active_panel != ActiveHudPanel::Keybinds {
            if self.keybinds.is_held(GameAction::MoveForward, &self.keys) {
                move_vec += self.camera.forward_xz();
            }
            if self.keybinds.is_held(GameAction::MoveBackward, &self.keys) {
                move_vec -= self.camera.forward_xz();
            }
            if self.keybinds.is_held(GameAction::MoveRight, &self.keys) {
                move_vec += self.camera.right_xz();
            }
            if self.keybinds.is_held(GameAction::MoveLeft, &self.keys) {
                move_vec -= self.camera.right_xz();
            }
        }

        let speed = if self.sprint_buff_secs > 0.0 { 15.5 } else { 10.0 };

        let (player_pos, mut world_hour, mut snapshots, local_sheet, mut zone_label, mut is_safe_zone) = {
            let mut world = self.world.lock().expect("world lock");
            if let Some(sp) = world.ecs.get_mut::<SpatialPosition>(self.player_id) {
                if move_vec.length_squared() > 0.001 {
                    let step = move_vec.normalize() * speed * dt;
                    sp.pos.x += step.x;
                    sp.pos.z += step.z;
                    sp.yaw = self.camera.yaw;
                }
                // Vertical Spacebar Jump + Gravity Integration!
                let ground_center_y = terrain_height_at(sp.pos.x, sp.pos.z) + 0.9;
                if !self.is_grounded || sp.pos.y > ground_center_y + 0.02 {
                    self.vel_y += GRAVITY * dt;
                    sp.pos.y += self.vel_y * dt;
                    if sp.pos.y <= ground_center_y {
                        sp.pos.y = ground_center_y;
                        self.vel_y = 0.0;
                        self.is_grounded = true;
                    }
                } else {
                    sp.pos.y = ground_center_y;
                    self.vel_y = 0.0;
                    self.is_grounded = true;
                }
            }
            world.step(dt);

            let player_pos = world
                .ecs
                .get::<SpatialPosition>(self.player_id)
                .map(|s| s.pos)
                .unwrap_or(Vec3::ZERO);

            let sheet = world
                .ecs
                .get::<CharacterSheet>(self.player_id)
                .cloned()
                .unwrap_or_else(|| CharacterSheet::new(self.archetype));

            let (zone_label, is_safe) = match world.zone_at(player_pos) {
                Some(z) => (z.name.clone(), z.kind == ZoneKind::SafeTown),
                None => ("OPEN WILDERNESS (PVP)".into(), false),
            };

            (
                player_pos,
                world.world_hour,
                world.snapshot_entities(),
                sheet,
                zone_label,
                is_safe,
            )
        };

        if self.net_tx.is_some() && now.duration_since(self.last_net_send).as_millis() >= 50 {
            self.last_net_send = now;
            self.send_net(ClientMessage::MoveInput {
                position: player_pos,
                yaw: self.camera.yaw,
            });
        }

        let derived = local_sheet.stats.derive(local_sheet.level);
        let mut hp_frac = (local_sheet.hp / derived.max_hp.max(1.0)).clamp(0.0, 1.0);
        let mp_frac = (local_sheet.mp / derived.max_mp.max(1.0)).clamp(0.0, 1.0);
        let mut uniform = local_sheet.uniform;
        let mut ore = local_sheet.ore_mined;
        let mut pvp_state = local_sheet.pvp_state;
        let mut net_status = "STANDALONE | AGENTBUS :7777".to_string();
        let mut toast = self.toast_message.clone();

        if let Ok(ns) = self.net_state.lock() {
            if ns.connected {
                if let Some(h) = ns.world_hour {
                    world_hour = h;
                }
                if !ns.zone_label.is_empty() {
                    zone_label = ns.zone_label.clone();
                    is_safe_zone = ns.is_safe_zone;
                }
                if let Some(scale) = ns.safe_scale {
                    for snap in &mut snapshots {
                        if let Some(vis) = &mut snap.visual {
                            if vis.kind == EntityVisualKind::PhysicalSafe {
                                vis.scale = scale;
                            }
                        }
                    }
                }
                for rp in &ns.remote_players {
                    if Some(rp.entity) == ns.local_server_entity {
                        uniform = rp.uniform;
                        ore = rp.ore_mined;
                        pvp_state = rp.pvp_state;
                        hp_frac = rp.hp_fraction;
                        for snap in &mut snapshots {
                            if snap.entity == self.player_id {
                                snap.pvp_state = Some(rp.pvp_state);
                                snap.hp_fraction = Some(rp.hp_fraction);
                                if let Some(vis) = &mut snap.visual {
                                    vis.color_rgb = uniform_color(rp.uniform);
                                }
                            }
                        }
                        continue;
                    }
                    snapshots.push(EntitySnapshot {
                        entity: rp.entity,
                        name: rp.name.clone(),
                        position: rp.position,
                        yaw: rp.yaw,
                        visual: Some(VisualMesh {
                            kind: EntityVisualKind::PlayerCharacter,
                            scale: Vec3::new(0.8, 1.8, 0.8),
                            color_rgb: uniform_color(rp.uniform),
                        }),
                        uniform: Some(rp.uniform),
                        pvp_state: Some(rp.pvp_state),
                        hp_fraction: Some(rp.hp_fraction),
                    });
                }
                net_status = format!("ONLINE ({} NEARBY)", ns.remote_players.len());
                if !ns.last_notice.is_empty() {
                    toast = ns.last_notice.clone();
                }
            }
        }

        let current_book = if !self.books.is_empty() {
            let idx = self.book_index % self.books.len();
            Some((idx, self.books.len(), self.book_page, &self.books[idx]))
        } else {
            None
        };
        let skill_bars = self.build_wow_skill_bars(uniform);
        let keybind_rows = self.keybinds.to_hud_rows();

        let hud = HudSnapshot {
            player_name: &self.player_name,
            archetype: self.archetype,
            level: local_sheet.level,
            hp_fraction: hp_frac,
            mp_fraction: mp_frac,
            stats: local_sheet.stats,
            uniform,
            pvp_state,
            ore_mined: ore,
            zone_name: &zone_label,
            is_safe_zone,
            world_hour,
            camera_mode: self.camera.mode,
            network_status: &net_status,
            toast_message: &toast,
            active_panel: self.active_panel,
            current_book,
            skill_bars: &skill_bars,
            visible_skill_bars: self.settings.visible_skill_bars,
            keybind_rows: &keybind_rows,
            selected_keybind_row: self.selected_keybind_row,
            awaiting_rebind: self.awaiting_rebind,
            fps: self.smoothed_fps,
            frame_ms: self.smoothed_ms,
            quality_label: self.settings.graphics_quality.label(),
            vsync_on: self.settings.vsync,
            selected_option_row: self.selected_option_row,
        };

        if let Some(renderer) = &mut self.renderer {
            renderer.set_vsync(self.settings.vsync);
            match renderer.render_world(
                &self.camera,
                player_pos,
                self.player_id.id,
                world_hour,
                self.settings.graphics_quality,
                &snapshots,
                &hud,
            ) {
                Ok(()) => {}
                Err(renderer_3d::SurfaceError::Lost) => {
                    if let Some(win) = &self.window {
                        let sz = win.inner_size();
                        renderer.resize(sz.width, sz.height);
                    }
                }
                Err(e) => log::warn!("Render error: {:?}", e),
            }
        }
    }
}

fn uniform_color(u: ProfessionUniform) -> [f32; 3] {
    match u {
        ProfessionUniform::CombatArmor => [0.26, 0.50, 0.86],
        ProfessionUniform::MinersOutfit => [0.84, 0.62, 0.24],
        ProfessionUniform::LumberjackGear => [0.74, 0.26, 0.22],
        ProfessionUniform::SkinnersGear => [0.50, 0.36, 0.24],
        ProfessionUniform::BlacksmithApron => [0.36, 0.32, 0.34],
        ProfessionUniform::WeaversRobes => [0.70, 0.64, 0.84],
    }
}

impl ApplicationHandler for ForgeClientApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            let attrs = Window::default_attributes()
                .with_title("Fate of the Future — Veldris (Forge Engine 3D PBR | Shadows, Sky, 6 Skill Bars & Keybinds)")
                .with_inner_size(winit::dpi::LogicalSize::new(1360.0, 820.0));
            let win = Arc::new(event_loop.create_window(attrs).expect("create window"));
            win.focus_window();
            let mut renderer = Renderer3D::new(win.clone());
            renderer.set_vsync(self.settings.vsync);
            self.window = Some(win);
            self.renderer = Some(renderer);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(new_size.width, new_size.height);
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state,
                ..
            } => {
                self.right_mouse_down = state == ElementState::Pressed;
                if !self.right_mouse_down {
                    self.last_cursor = None;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self.right_mouse_down {
                    if let Some((lx, ly)) = self.last_cursor {
                        let dx = (position.x - lx) as f32;
                        let dy = (position.y - ly) as f32;
                        self.camera.rotate_mouse(dx, dy);
                    }
                    self.last_cursor = Some((position.x, position.y));
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scroll_y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y as f32) * 0.03,
                };
                self.camera.adjust_zoom(scroll_y);
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state,
                        repeat: false,
                        ..
                    },
                ..
            } => match state {
                ElementState::Pressed => {
                    self.keys.insert(code);

                    // 0. Interactive Graphics & 1-6 Skill Bars Options Menu (`O` key)
                    if self.active_panel == ActiveHudPanel::Options {
                        match code {
                            KeyCode::Escape => {
                                self.active_panel = ActiveHudPanel::None;
                                return;
                            }
                            KeyCode::ArrowDown => {
                                self.selected_option_row = (self.selected_option_row + 1) % 3;
                                return;
                            }
                            KeyCode::ArrowUp => {
                                self.selected_option_row = (self.selected_option_row + 2) % 3;
                                return;
                            }
                            KeyCode::ArrowLeft => {
                                match self.selected_option_row {
                                    0 => {
                                        self.settings.graphics_quality =
                                            self.settings.graphics_quality.step_prev();
                                        self.toast_message = format!(
                                            "GRAPHICS QUALITY: {}",
                                            self.settings.graphics_quality.label()
                                        );
                                    }
                                    1 => {
                                        self.settings.vsync = !self.settings.vsync;
                                        self.toast_message = format!(
                                            "VSYNC: {}",
                                            if self.settings.vsync { "ON" } else { "OFF (MAX FPS)" }
                                        );
                                    }
                                    _ => {
                                        self.settings.visible_skill_bars =
                                            self.settings.visible_skill_bars.saturating_sub(1).max(1);
                                        self.toast_message = format!(
                                            "SKILL BARS ON SCREEN: {} / 6",
                                            self.settings.visible_skill_bars
                                        );
                                    }
                                }
                                self.settings.save();
                                return;
                            }
                            KeyCode::ArrowRight | KeyCode::Enter => {
                                match self.selected_option_row {
                                    0 => {
                                        self.settings.graphics_quality =
                                            self.settings.graphics_quality.step_next();
                                        self.toast_message = format!(
                                            "GRAPHICS QUALITY: {}",
                                            self.settings.graphics_quality.label()
                                        );
                                    }
                                    1 => {
                                        self.settings.vsync = !self.settings.vsync;
                                        self.toast_message = format!(
                                            "VSYNC: {}",
                                            if self.settings.vsync { "ON" } else { "OFF (MAX FPS)" }
                                        );
                                    }
                                    _ => {
                                        self.settings.visible_skill_bars =
                                            (self.settings.visible_skill_bars + 1).min(6);
                                        self.toast_message = format!(
                                            "SKILL BARS ON SCREEN: {} / 6",
                                            self.settings.visible_skill_bars
                                        );
                                    }
                                }
                                self.settings.save();
                                return;
                            }
                            _ => {}
                        }
                    }

                    // 1. Live Keybind Listening Mode inside the Keybinds UI
                    if self.active_panel == ActiveHudPanel::Keybinds {
                        if self.awaiting_rebind {
                            if code == KeyCode::Escape {
                                self.awaiting_rebind = false;
                                return;
                            }
                            let act = GameAction::ALL[self.selected_keybind_row];
                            if let Some(bound_name) = self.keybinds.rebind(act, code) {
                                self.toast_message =
                                    format!("REBOUND {} -> [{}]", act.display_name(), bound_name);
                                self.awaiting_rebind = false;
                            } else {
                                self.toast_message = "KEY NOT SUPPORTED — PRESS A-Z, 0-9, SPACE, TAB, SHIFT, CTRL, ALT".into();
                            }
                            return;
                        }
                        match code {
                            KeyCode::Escape => {
                                self.active_panel = ActiveHudPanel::None;
                                return;
                            }
                            KeyCode::ArrowDown => {
                                self.selected_keybind_row =
                                    (self.selected_keybind_row + 1) % GameAction::ALL.len();
                                return;
                            }
                            KeyCode::ArrowUp => {
                                self.selected_keybind_row = (self.selected_keybind_row
                                    + GameAction::ALL.len()
                                    - 1)
                                    % GameAction::ALL.len();
                                return;
                            }
                            KeyCode::Enter => {
                                self.awaiting_rebind = true;
                                return;
                            }
                            KeyCode::Backspace => {
                                self.keybinds.reset_defaults();
                                self.toast_message = "KEYBINDS RESET TO DEFAULTS!".into();
                                return;
                            }
                            _ => {}
                        }
                    }

                    // 2. Global Escape, Book Page Turning & Stat Allocation Keys
                    match code {
                        KeyCode::Escape => {
                            if self.active_panel != ActiveHudPanel::None {
                                self.active_panel = ActiveHudPanel::None;
                            } else {
                                event_loop.exit();
                            }
                            return;
                        }
                        KeyCode::BracketRight if !self.books.is_empty() => {
                            self.book_index = (self.book_index + 1) % self.books.len();
                            self.book_page = 0;
                            return;
                        }
                        KeyCode::BracketLeft if !self.books.is_empty() => {
                            self.book_index =
                                (self.book_index + self.books.len() - 1) % self.books.len();
                            self.book_page = 0;
                            return;
                        }
                        KeyCode::Period if !self.books.is_empty() => {
                            let idx = self.book_index % self.books.len();
                            let total = self.books[idx].pages.len();
                            if self.book_page + 2 < total {
                                self.book_page += 2;
                            }
                            return;
                        }
                        KeyCode::Comma if !self.books.is_empty() => {
                            self.book_page = self.book_page.saturating_sub(2);
                            return;
                        }
                        KeyCode::F1 => { self.allocate_stat(StatKind::Strength); return; }
                        KeyCode::F2 => { self.allocate_stat(StatKind::Dexterity); return; }
                        KeyCode::F3 => { self.allocate_stat(StatKind::Constitution); return; }
                        KeyCode::F4 => { self.allocate_stat(StatKind::Intelligence); return; }
                        KeyCode::F5 => { self.allocate_stat(StatKind::Wisdom); return; }
                        KeyCode::F6 => { self.allocate_stat(StatKind::Focus); return; }
                        _ => {}
                    }

                    // 3. Dispatch Any Custom-Rebound Action!
                    for &action in GameAction::ALL {
                        if matches!(
                            action,
                            GameAction::MoveForward
                                | GameAction::MoveBackward
                                | GameAction::MoveLeft
                                | GameAction::MoveRight
                        ) {
                            continue;
                        }
                        if self.keybinds.matches(action, code) {
                            self.trigger_action(action);
                        }
                    }
                }
                ElementState::Released => {
                    self.keys.remove(&code);
                }
            },
            WindowEvent::RedrawRequested => self.update_and_render(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(win) = &self.window {
            win.request_redraw();
        }
    }
}

fn spawn_multiplayer_worker(
    addr: String,
    player_name: String,
    archetype: BaseArchetype,
    shared: Arc<Mutex<NetSharedState>>,
) -> mpsc::UnboundedSender<ClientMessage> {
    let (tx, mut rx) = mpsc::unbounded_channel::<ClientMessage>();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        rt.block_on(async move {
            match TcpStream::connect(&addr).await {
                Ok(stream) => {
                    {
                        let mut s = shared.lock().expect("net lock");
                        s.connected = true;
                        s.is_safe_zone = true;
                    }
                    let (reader, mut writer) = stream.into_split();
                    let mut lines = BufReader::new(reader).lines();

                    let join = ClientMessage::Join {
                        player_name,
                        archetype,
                    };
                    let mut line = serde_json::to_string(&join).unwrap_or_default();
                    line.push('\n');
                    let _ = writer.write_all(line.as_bytes()).await;

                    loop {
                        tokio::select! {
                            Some(out_msg) = rx.recv() => {
                                let mut s = serde_json::to_string(&out_msg).unwrap_or_default();
                                s.push('\n');
                                if writer.write_all(s.as_bytes()).await.is_err() {
                                    break;
                                }
                            }
                            Ok(Some(in_line)) = lines.next_line() => {
                                if let Ok(srv_msg) = serde_json::from_str::<ServerMessage>(&in_line) {
                                    let mut s = shared.lock().expect("net lock");
                                    match srv_msg {
                                        ServerMessage::Welcome { entity, zone } => {
                                            s.local_server_entity = Some(entity);
                                            s.zone_label = zone.name;
                                            s.is_safe_zone = zone.is_safe_town;
                                            s.last_notice = "JOINED REALM!".into();
                                        }
                                        ServerMessage::ZoneHandoff { to_zone, .. } => {
                                            s.zone_label = to_zone.name.clone();
                                            s.is_safe_zone = to_zone.is_safe_town;
                                            s.last_notice = format!("ENTERED {}", to_zone.name);
                                        }
                                        ServerMessage::WorldDelta {
                                            world_hour,
                                            zone,
                                            safe_scale,
                                            nearby_players,
                                            ..
                                        } => {
                                            s.world_hour = Some(world_hour);
                                            s.zone_label = zone.name;
                                            s.is_safe_zone = zone.is_safe_town;
                                            s.safe_scale = safe_scale;
                                            s.remote_players = nearby_players;
                                        }
                                        ServerMessage::CombatEvent { outcome } => {
                                            s.last_notice = format!(
                                                "HIT {:.0} DMG! ({:?})",
                                                outcome.damage, outcome.attacker_pvp_state
                                            );
                                        }
                                        ServerMessage::ActionNotice { message, .. } => {
                                            s.last_notice = message;
                                        }
                                    }
                                }
                            }
                            else => break,
                        }
                    }
                }
                Err(e) => {
                    log::error!("Could not connect to MMO server at {}: {}", addr, e);
                }
            }
        });
    });
    tx
}

fn resolve_game_data_path(subpath: &[&str]) -> Option<PathBuf> {
    let mut search_roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        search_roots.push(cwd.clone());
        if let Some(parent) = cwd.parent() {
            search_roots.push(parent.to_path_buf());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().take(5) {
            search_roots.push(ancestor.to_path_buf());
        }
    }
    for root in search_roots {
        let mut candidate = root.join("game_data");
        for seg in subpath {
            candidate = candidate.join(seg);
        }
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn load_world_and_books(
    region_file: &str,
    name: &str,
    archetype: BaseArchetype,
) -> (SimWorld, EntityId, Option<EntityId>, Vec<LoreBook>) {
    let mut world = SimWorld::new();
    if let Some(path) = resolve_game_data_path(&["regions", region_file]) {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(manifest) = serde_json::from_str::<WorldManifest>(&raw) {
                log::info!("Loaded region '{}' from {}", manifest.region_name, path.display());
                world.load_manifest(manifest);
            }
        }
    }

    let mut books = Vec::new();
    if let Some(bpath) = resolve_game_data_path(&["books", "starter_lore_books.json"]) {
        if let Ok(raw) = std::fs::read_to_string(&bpath) {
            if let Ok(parsed) = serde_json::from_str::<Vec<LoreBook>>(&raw) {
                log::info!("Loaded {} multi-page Lore Books", parsed.len());
                books = parsed;
            }
        }
    }
    if books.is_empty() {
        books = world.books.clone();
    }

    let safe_id = world
        .ecs
        .iter_component::<PhysicalSafe>()
        .first()
        .map(|(e, _)| *e);
    let player_id = world.spawn_player(name, archetype, Vec3::new(0.0, 0.9, 8.0));
    (world, player_id, safe_id, books)
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let cfg = ClientConfig::from_args();
    let (world, player_id, safe_id, books) =
        load_world_and_books(&cfg.region_file, &cfg.player_name, cfg.archetype);
    let shared_world = Arc::new(Mutex::new(world));
    let net_state = Arc::new(Mutex::new(NetSharedState::default()));

    let net_tx = if let Some(addr) = cfg.connect_addr {
        Some(spawn_multiplayer_worker(
            addr,
            cfg.player_name.clone(),
            cfg.archetype,
            net_state.clone(),
        ))
    } else {
        let bus_hub = AgentBusHub::new(shared_world.clone());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
            rt.block_on(async move {
                if let Err(e) = bus_hub.serve_tcp("127.0.0.1:7777").await {
                    log::error!("Agent Bus failed: {}", e);
                }
            });
        });
        None
    };

    let event_loop = EventLoop::new().expect("create event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = ForgeClientApp::new(
        shared_world,
        player_id,
        cfg.player_name,
        safe_id,
        cfg.archetype,
        books,
        net_tx,
        net_state,
    );
    event_loop.run_app(&mut app).expect("run 3D client");
}
