//! Forge Engine Milestone 1 — Playable 3D Client + Live AI Agent Bus Server.
//!
//! Controls:
//!   W/A/S/D           : Move character
//!   Arrow Keys        : Rotate camera (yaw / pitch)
//!   V                 : Toggle Third-Person <-> First-Person view
//!   M                 : Equip/Unequip Last Kingdom Miner's Outfit
//!   E                 : Attempt to mine ore (requires Miner's Outfit!)
//!   T                 : Advance world clock +2 hours (watch Day/Night & NPC schedules!)
//!   G                 : Deposit 250,000 gold into the Guild Treasury Safe (watch it expand!)
//!
//! Live AI Agent Bus:
//!   Listening on tcp://127.0.0.1:7777 (newline-delimited JSON-RPC + Agent Pub/Sub)

use agent_bus::AgentBusHub;
use core_ecs::{EntityId, SpatialPosition};
use glam::Vec3;
use renderer_3d::{CameraRig, Renderer3D};
use sim_kernel::{CharacterSheet, PhysicalSafe, SimWorld};
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};
use world_schema::{BaseArchetype, ProfessionUniform, WorldManifest};

struct ForgeClientApp {
    world: Arc<Mutex<SimWorld>>,
    player_id: EntityId,
    safe_id: Option<EntityId>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer3D>,
    camera: CameraRig,
    keys: HashSet<KeyCode>,
    last_frame: Instant,
}

impl ForgeClientApp {
    fn new(world: Arc<Mutex<SimWorld>>, player_id: EntityId, safe_id: Option<EntityId>) -> Self {
        Self {
            world,
            player_id,
            safe_id,
            window: None,
            renderer: None,
            camera: CameraRig::default(),
            keys: HashSet::new(),
            last_frame: Instant::now(),
        }
    }

    fn update_and_render(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.1);
        self.last_frame = now;

        // Camera rotation via arrow keys
        let turn_speed = 2.0 * dt;
        if self.keys.contains(&KeyCode::ArrowLeft) {
            self.camera.yaw -= turn_speed;
        }
        if self.keys.contains(&KeyCode::ArrowRight) {
            self.camera.yaw += turn_speed;
        }
        if self.keys.contains(&KeyCode::ArrowUp) {
            self.camera.pitch = (self.camera.pitch + turn_speed * 0.75).clamp(-1.2, 0.9);
        }
        if self.keys.contains(&KeyCode::ArrowDown) {
            self.camera.pitch = (self.camera.pitch - turn_speed * 0.75).clamp(-1.2, 0.9);
        }

        // Player WASD movement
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

        let (player_pos, world_hour, snapshots, title_status) = {
            let mut world = self.world.lock().expect("world lock");
            if move_vec.length_squared() > 0.001 {
                let step = move_vec.normalize() * 9.0 * dt;
                if let Some(sp) = world.ecs.get_mut::<SpatialPosition>(self.player_id) {
                    sp.pos += step;
                    sp.yaw = self.camera.yaw;
                }
            }
            world.step(dt);

            let player_pos = world
                .ecs
                .get::<SpatialPosition>(self.player_id)
                .map(|s| s.pos)
                .unwrap_or(Vec3::ZERO);

            let uniform = world
                .ecs
                .get::<CharacterSheet>(self.player_id)
                .map(|s| (s.uniform, s.ore_mined))
                .unwrap_or((ProfessionUniform::CombatArmor, 0));

            let zone_label = world
                .zone_at(player_pos)
                .map(|z| format!("{} ({:?})", z.name, z.kind))
                .unwrap_or_else(|| "Open Wilderness (PvP Active)".into());

            let status = format!(
                "Forge Engine M1 | {:02}:{:02} | {:?} | {:?} (Ore: {}) | {} | AgentBus :7777",
                world.world_hour as u32,
                ((world.world_hour.fract()) * 60.0) as u32,
                self.camera.mode,
                uniform.0,
                uniform.1,
                zone_label
            );

            (player_pos, world.world_hour, world.snapshot_entities(), status)
        };

        if let Some(win) = &self.window {
            win.set_title(&title_status);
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

impl ApplicationHandler for ForgeClientApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            let attrs = Window::default_attributes()
                .with_title("Forge Engine — Milestone 1 (Valenford Outskirts)");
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
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state,
                        repeat: false,
                        ..
                    },
                ..
            } => {
                match state {
                    ElementState::Pressed => {
                        self.keys.insert(code);
                        match code {
                            KeyCode::Escape => event_loop.exit(),
                            KeyCode::KeyV => {
                                self.camera.toggle_view();
                                log::info!("Switched camera view: {:?}", self.camera.mode);
                            }
                            KeyCode::KeyM => {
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
                                log::info!("Equipped uniform: {:?}", next);
                            }
                            KeyCode::KeyE => {
                                let mut world = self.world.lock().expect("world lock");
                                match world.attempt_mine(self.player_id) {
                                    Ok(total) => log::info!("Mined ore! Total ore: {}", total),
                                    Err(err) => log::warn!("Mining blocked: {}", err),
                                }
                            }
                            KeyCode::KeyT => {
                                let mut world = self.world.lock().expect("world lock");
                                world.world_hour = (world.world_hour + 2.0).rem_euclid(24.0);
                                log::info!("World clock advanced to {:.1}h", world.world_hour);
                            }
                            KeyCode::KeyG => {
                                if let Some(safe_id) = self.safe_id {
                                    let mut world = self.world.lock().expect("world lock");
                                    if let Ok(scale) = world.deposit_into_safe(safe_id, 250_000) {
                                        log::info!(
                                            "Deposited 250,000g into Safe! New 3D footprint: {:?}",
                                            scale
                                        );
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    ElementState::Released => {
                        self.keys.remove(&code);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.update_and_render();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(win) = &self.window {
            win.request_redraw();
        }
    }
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

fn load_valenford_world() -> (SimWorld, EntityId, Option<EntityId>) {
    let mut world = SimWorld::new();
    if let Some(path) = resolve_region_manifest_path("valenford_outskirts.json") {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(manifest) = serde_json::from_str::<WorldManifest>(&raw) {
                log::info!(
                    "Loaded declarative region '{}' from {} ({} books, {} zones)",
                    manifest.region_name,
                    path.display(),
                    manifest.books.len(),
                    manifest.zones.len()
                );
                world.load_manifest(manifest);
            }
        }
    } else {
        log::warn!("Could not locate game_data/regions/valenford_outskirts.json; running empty world");
    }

    let safe_id = world
        .ecs
        .iter_component::<PhysicalSafe>()
        .first()
        .map(|(e, _)| *e);

    let player_id = world.spawn_player("Founder", BaseArchetype::Fighter, Vec3::new(0.0, 0.9, 8.0));
    (world, player_id, safe_id)
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let (world, player_id, safe_id) = load_valenford_world();
    let shared_world = Arc::new(Mutex::new(world));

    // Launch live AI Agent-to-Agent & Agent-to-Engine Bus on background Tokio runtime
    let bus_hub = AgentBusHub::new(shared_world.clone());
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        rt.block_on(async move {
            if let Err(e) = bus_hub.serve_tcp("127.0.0.1:7777").await {
                log::error!("Agent Bus server failed: {}", e);
            }
        });
    });

    let event_loop = EventLoop::new().expect("create event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = ForgeClientApp::new(shared_world, player_id, safe_id);
    event_loop.run_app(&mut app).expect("run 3D client");
}
