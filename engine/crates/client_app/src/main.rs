//! Forge Engine Milestone 2 — Cross-Platform 3D Client (Windows DX12 / Linux Vulkan / macOS Metal).
//!
//! Supports BOTH:
//!   1. Standalone Mode (default): Local world + live AI Agent Bus on tcp://127.0.0.1:7777
//!   2. Authoritative Multiplayer Mode:
//!      cargo run -p client_app -- --connect 127.0.0.1:8000 --name Aldric --class fighter
//!
//! Controls:
//!   W/A/S/D           : Move across rolling 3D highland terrain
//!   Right-Click Drag  : Smooth Mouse-Look (or Arrow Keys)
//!   Mouse Wheel / V   : Zoom / Toggle Third-Person <-> First-Person view
//!   1                 : Cast Starter Skill (Basic Fighter Strike or Basic Mage Bolt)
//!   M                 : Equip / Unequip Last Kingdom Miner's Outfit
//!   E                 : Attempt to mine ore (requires Miner's Outfit)
//!   T                 : Advance world clock +2 hours (watch Day/Night & NPC schedules)
//!   G                 : Deposit 250,000g into Guild Treasury Safe (watch 3D safe expand)

use agent_bus::AgentBusHub;
use core_ecs::{EntityId, SpatialPosition};
use glam::Vec3;
use net_mmo::{ClientMessage, ReplicatedPlayer, ServerMessage};
use renderer_3d::{terrain_height_at, CameraRig, Renderer3D};
use sim_kernel::{CharacterSheet, EntitySnapshot, PhysicalSafe, SimWorld, VisualMesh};
use std::collections::HashSet;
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
    BaseArchetype, EntityVisualKind, ProfessionUniform, PvpFlagState, StarterSkill, WorldManifest,
};

struct ClientConfig {
    connect_addr: Option<String>,
    player_name: String,
    archetype: BaseArchetype,
}

impl ClientConfig {
    fn from_args() -> Self {
        let args: Vec<String> = std::env::args().collect();
        let mut connect_addr = None;
        let mut player_name = "Founder".to_string();
        let mut archetype = BaseArchetype::Fighter;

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
                _ => i += 1,
            }
        }
        Self {
            connect_addr,
            player_name,
            archetype,
        }
    }
}

#[derive(Default)]
struct NetSharedState {
    connected: bool,
    local_server_entity: Option<EntityId>,
    zone_label: String,
    world_hour: Option<f32>,
    safe_scale: Option<Vec3>,
    remote_players: Vec<ReplicatedPlayer>,
    last_notice: String,
}

struct ForgeClientApp {
    world: Arc<Mutex<SimWorld>>,
    player_id: EntityId,
    safe_id: Option<EntityId>,
    archetype: BaseArchetype,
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
    fn new(
        world: Arc<Mutex<SimWorld>>,
        player_id: EntityId,
        safe_id: Option<EntityId>,
        archetype: BaseArchetype,
        net_tx: Option<mpsc::UnboundedSender<ClientMessage>>,
        net_state: Arc<Mutex<NetSharedState>>,
    ) -> Self {
        Self {
            world,
            player_id,
            safe_id,
            archetype,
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

    fn update_and_render(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;

        // Keyboard camera fallback
        let turn_speed = 2.0 * dt;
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

        let mut move_vec = Vec3::ZERO;
        if self.keys.contains(&KeyCode::KeyW) {
            move_vec += self.camera.forward_xz();
        }
        if self.keys.contains(&KeyCode::KeyS) {
            move_vec -= self.camera.forward_xz();
        }
        if self.keys.contains(&KeyCode::KeyD) {
            move_vec += self.camera.right_xz();
        }
        if self.keys.contains(&KeyCode::KeyA) {
            move_vec -= self.camera.right_xz();
        }

        let (player_pos, mut world_hour, mut snapshots, local_status) = {
            let mut world = self.world.lock().expect("world lock");
            if move_vec.length_squared() > 0.001 {
                let step = move_vec.normalize() * 10.0 * dt;
                if let Some(sp) = world.ecs.get_mut::<SpatialPosition>(self.player_id) {
                    sp.pos.x += step.x;
                    sp.pos.z += step.z;
                    sp.pos.y = terrain_height_at(sp.pos.x, sp.pos.z) + 0.9;
                    sp.yaw = self.camera.yaw;
                }
            } else if let Some(sp) = world.ecs.get_mut::<SpatialPosition>(self.player_id) {
                sp.pos.y = terrain_height_at(sp.pos.x, sp.pos.z) + 0.9;
            }
            world.step(dt);

            let player_pos = world
                .ecs
                .get::<SpatialPosition>(self.player_id)
                .map(|s| s.pos)
                .unwrap_or(Vec3::ZERO);

            let (uniform, ore, pvp_state) = world
                .ecs
                .get::<CharacterSheet>(self.player_id)
                .map(|s| (s.uniform, s.ore_mined, s.pvp_state))
                .unwrap_or((ProfessionUniform::CombatArmor, 0, PvpFlagState::Neutral));

            let zone_label = world
                .zone_at(player_pos)
                .map(|z| format!("{} ({:?})", z.name, z.kind))
                .unwrap_or_else(|| "Open Wilderness (PvP Active)".into());

            (
                player_pos,
                world.world_hour,
                world.snapshot_entities(),
                (uniform, ore, pvp_state, zone_label),
            )
        };

        // Stream player position at 20 Hz to authoritative server when in multiplayer mode
        if self.net_tx.is_some() && now.duration_since(self.last_net_send).as_millis() >= 50 {
            self.last_net_send = now;
            self.send_net(ClientMessage::MoveInput {
                position: player_pos,
                yaw: self.camera.yaw,
            });
        }

        // Merge authoritative multiplayer state (remote players, server zone, PvP flags, safe size)
        let mut net_banner = "Standalone | AgentBus :7777".to_string();
        let (mut uniform, mut ore, mut pvp_state, mut zone_label) = local_status;
        if let Ok(ns) = self.net_state.lock() {
            if ns.connected {
                if let Some(h) = ns.world_hour {
                    world_hour = h;
                }
                if !ns.zone_label.is_empty() {
                    zone_label = ns.zone_label.clone();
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
                        // Sync local avatar's PvP flag & uniform color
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
                let notice = if ns.last_notice.is_empty() {
                    String::new()
                } else {
                    format!(" | {}", ns.last_notice)
                };
                net_banner = format!(
                    "ONLINE ({} nearby) | {:?}{}",
                    ns.remote_players.len(),
                    pvp_state,
                    notice
                );
            }
        }

        let title = format!(
            "Forge Engine M2 | {:02}:{:02} | {:?} | {:?} (Ore:{}) | {} | {}",
            world_hour as u32,
            ((world_hour.fract()) * 60.0) as u32,
            self.camera.mode,
            uniform,
            ore,
            zone_label,
            net_banner
        );

        if let Some(win) = &self.window {
            win.set_title(&title);
        }

        if let Some(renderer) = &mut self.renderer {
            match renderer.render_world(
                &self.camera,
                player_pos,
                self.player_id.id,
                world_hour,
                &snapshots,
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
        ProfessionUniform::CombatArmor => [0.22, 0.48, 0.86],
        ProfessionUniform::MinersOutfit => [0.78, 0.56, 0.22],
        ProfessionUniform::SkinnersGear => [0.46, 0.34, 0.22],
        ProfessionUniform::BlacksmithApron => [0.32, 0.28, 0.30],
        ProfessionUniform::WeaversRobes => [0.68, 0.62, 0.82],
    }
}

impl ApplicationHandler for ForgeClientApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            let attrs = Window::default_attributes()
                .with_title("Forge Engine — Milestone 2 (Valenford & Redridge)");
            let win = Arc::new(event_loop.create_window(attrs).expect("create window"));
            let renderer = Renderer3D::new(win.clone());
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
                    match code {
                        KeyCode::Escape => event_loop.exit(),
                        KeyCode::KeyV => {
                            self.camera.toggle_view();
                            log::info!("Camera mode: {:?}", self.camera.mode);
                        }
                        KeyCode::Digit1 => {
                            let skill = match self.archetype {
                                BaseArchetype::Fighter => StarterSkill::FighterStrike,
                                BaseArchetype::Mage => StarterSkill::MageBolt,
                            };
                            if self.net_tx.is_some() {
                                self.send_net(ClientMessage::CastStarterSkill {
                                    target: None,
                                    skill,
                                });
                            } else {
                                log::info!(
                                    "Cast {:?} (connect to mmo_server with --connect 127.0.0.1:8000 for live PvP)",
                                    skill
                                );
                            }
                        }
                        KeyCode::KeyM => {
                            let next = {
                                let mut world = self.world.lock().expect("world lock");
                                let next = match world
                                    .ecs
                                    .get::<CharacterSheet>(self.player_id)
                                    .map(|s| s.uniform)
                                {
                                    Some(ProfessionUniform::MinersOutfit) => {
                                        ProfessionUniform::CombatArmor
                                    }
                                    _ => ProfessionUniform::MinersOutfit,
                                };
                                let _ = world.equip_uniform(self.player_id, next);
                                next
                            };
                            self.send_net(ClientMessage::EquipUniform { uniform: next });
                        }
                        KeyCode::KeyE => {
                            if self.net_tx.is_some() {
                                self.send_net(ClientMessage::AttemptMine);
                            } else {
                                let mut world = self.world.lock().expect("world lock");
                                match world.attempt_mine(self.player_id) {
                                    Ok(total) => log::info!("Mined ore! Total: {}", total),
                                    Err(err) => log::warn!("Mining blocked: {}", err),
                                }
                            }
                        }
                        KeyCode::KeyT => {
                            if self.net_tx.is_some() {
                                self.send_net(ClientMessage::AdvanceClock { hours: 2.0 });
                            } else {
                                let mut world = self.world.lock().expect("world lock");
                                world.world_hour = (world.world_hour + 2.0).rem_euclid(24.0);
                            }
                        }
                        KeyCode::KeyG => {
                            if self.net_tx.is_some() {
                                self.send_net(ClientMessage::DepositSafe { gold: 250_000 });
                            } else if let Some(safe_id) = self.safe_id {
                                let mut world = self.world.lock().expect("world lock");
                                let _ = world.deposit_into_safe(safe_id, 250_000);
                            }
                        }
                        _ => {}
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
                    log::info!("Connected to Authoritative MMO Gateway at tcp://{}", addr);
                    {
                        let mut s = shared.lock().expect("net lock");
                        s.connected = true;
                    }
                    let (reader, mut writer) = stream.into_split();
                    let mut lines = BufReader::new(reader).lines();

                    // Send initial Join handshake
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
                                            s.last_notice = "Joined Realm!".into();
                                        }
                                        ServerMessage::ZoneHandoff { from_zone, to_zone } => {
                                            log::info!(
                                                "Seamless Zone Handoff: {} -> {}",
                                                from_zone.name,
                                                to_zone.name
                                            );
                                            s.zone_label = to_zone.name.clone();
                                            s.last_notice = format!("Entered {}", to_zone.name);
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
                                            s.safe_scale = safe_scale;
                                            s.remote_players = nearby_players;
                                        }
                                        ServerMessage::CombatEvent { outcome } => {
                                            s.last_notice = format!(
                                                "Hit {:.0} dmg! ({:?})",
                                                outcome.damage, outcome.attacker_pvp_state
                                            );
                                            log::info!("Combat event: {:?}", outcome);
                                        }
                                        ServerMessage::ActionNotice { message, .. } => {
                                            s.last_notice = message.clone();
                                            log::info!("Server notice: {}", message);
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

fn resolve_region_manifest_path(filename: &str) -> Option<std::path::PathBuf> {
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
        let candidate = root.join("game_data").join("regions").join(filename);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn load_valenford_world(name: &str, archetype: BaseArchetype) -> (SimWorld, EntityId, Option<EntityId>) {
    let mut world = SimWorld::new();
    if let Some(path) = resolve_region_manifest_path("valenford_outskirts.json") {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(manifest) = serde_json::from_str::<WorldManifest>(&raw) {
                world.load_manifest(manifest);
            }
        }
    }
    let safe_id = world
        .ecs
        .iter_component::<PhysicalSafe>()
        .first()
        .map(|(e, _)| *e);
    let player_id = world.spawn_player(name, archetype, Vec3::new(0.0, 0.9, 8.0));
    (world, player_id, safe_id)
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let cfg = ClientConfig::from_args();
    let (world, player_id, safe_id) = load_valenford_world(&cfg.player_name, cfg.archetype);
    let shared_world = Arc::new(Mutex::new(world));
    let net_state = Arc::new(Mutex::new(NetSharedState::default()));

    let net_tx = if let Some(addr) = cfg.connect_addr {
        Some(spawn_multiplayer_worker(
            addr,
            cfg.player_name,
            cfg.archetype,
            net_state.clone(),
        ))
    } else {
        // Standalone mode also exposes live AI Agent Bus on :7777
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
        safe_id,
        cfg.archetype,
        net_tx,
        net_state,
    );
    event_loop.run_app(&mut app).expect("run 3D client");
}
