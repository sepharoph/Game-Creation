//! Native DX12/Vulkan/Metal 3D Renderer (`wgpu 23`) — Milestone 3 Visual Realism & HUD.
//!
//! Features:
//!   - 8 distinct GPU-baked medieval meshes (Gothic Castles, Gabled Taverns/Houses, Articulated Humanoids,
//!     Ancient Statues, Layered Highland Pine Trees, Banded Physical Safes, Jagged Ore Veins) + `.obj` loader
//!   - Procedural slope/elevation LOTR highland terrain with trade-road blending & PBR specular/Fresnel lighting
//!   - Smooth scroll-wheel Third-Person <-> First-Person camera rig
//!   - Hardware-accelerated 2D In-Game HUD (HP/MP frames, Zone clock, Hotbar, Parchment Lore Book Reader & 6-Stat Sheet)

pub mod hud;
pub mod meshes;

pub use hud::{ActiveHudPanel, HudSnapshot};
pub use wgpu::SurfaceError;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use hud::{HudBuilder, HudVertex};
use meshes::{MeshData, MeshVertex};
use sim_kernel::EntitySnapshot;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;
use world_schema::{CameraViewMode, EntityVisualKind, PvpFlagState};

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct InstanceRaw {
    model_pos: [f32; 3],
    model_scale: [f32; 3],
    yaw: f32,
    color: [f32; 3],
    flags: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    sky_ambient: [f32; 4],
}

struct GpuMesh {
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    num_indices: u32,
}

impl GpuMesh {
    fn upload(device: &wgpu::Device, label: &str, data: &MeshData) -> Self {
        let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(&data.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(&data.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        Self {
            vbuf,
            ibuf,
            num_indices: data.indices.len() as u32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum MeshKey {
    Cube,
    House,
    Tavern,
    Castle,
    Humanoid,
    Statue,
    PineTree,
    Safe,
    OreVein,
}

/// Deterministic 3D highland terrain elevation shared by movement and rendering.
pub fn terrain_height_at(x: f32, z: f32) -> f32 {
    let dist_from_square = (x * x + z * z).sqrt();
    let flat_blend = ((dist_from_square - 20.0) / 14.0).clamp(0.0, 1.0);

    let rolling = (x * 0.045).sin() * (z * 0.04).cos() * 2.2
        + ((x + z) * 0.025).sin() * 1.4;

    let citadel_bluff = ((-z - 38.0) / 34.0).clamp(0.0, 1.0).powf(1.6) * 11.0;
    let mine_ridge = ((x - 32.0) / 26.0).clamp(0.0, 1.0).powf(1.4) * 4.5;

    (rolling + citadel_bluff + mine_ridge) * flat_blend
}

pub struct CameraRig {
    pub mode: CameraViewMode,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y_radians: f32,
}

impl Default for CameraRig {
    fn default() -> Self {
        Self {
            mode: CameraViewMode::ThirdPerson { distance: 8.5 },
            yaw: 0.0,
            pitch: -0.22,
            fov_y_radians: 60.0_f32.to_radians(),
        }
    }
}

impl CameraRig {
    pub fn toggle_view(&mut self) {
        self.mode = match self.mode {
            CameraViewMode::FirstPerson => CameraViewMode::ThirdPerson { distance: 8.5 },
            CameraViewMode::ThirdPerson { .. } => CameraViewMode::FirstPerson,
        };
    }

    pub fn adjust_zoom(&mut self, scroll_delta: f32) {
        match self.mode {
            CameraViewMode::FirstPerson => {
                if scroll_delta < 0.0 {
                    self.mode = CameraViewMode::ThirdPerson { distance: 2.5 };
                }
            }
            CameraViewMode::ThirdPerson { distance } => {
                let next = distance - scroll_delta * 1.1;
                if next < 1.8 {
                    self.mode = CameraViewMode::FirstPerson;
                } else {
                    self.mode = CameraViewMode::ThirdPerson {
                        distance: next.clamp(1.8, 18.0),
                    };
                }
            }
        }
    }

    pub fn rotate_mouse(&mut self, dx: f32, dy: f32) {
        self.yaw += dx * 0.0055;
        self.pitch = (self.pitch - dy * 0.0045).clamp(-1.25, 0.95);
    }

    pub fn forward_xz(&self) -> Vec3 {
        Vec3::new(self.yaw.sin(), 0.0, -self.yaw.cos()).normalize_or_zero()
    }

    pub fn right_xz(&self) -> Vec3 {
        Vec3::new(self.yaw.cos(), 0.0, self.yaw.sin()).normalize_or_zero()
    }

    pub fn compute_eye_and_view_proj(&self, player_pos: Vec3, aspect: f32) -> (Vec3, Mat4) {
        let look_dir = Vec3::new(
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            -self.yaw.cos() * self.pitch.cos(),
        )
        .normalize();

        let head_pos = player_pos + Vec3::new(0.0, 1.55, 0.0);
        let (eye, target) = match self.mode {
            CameraViewMode::FirstPerson => (head_pos, head_pos + look_dir),
            CameraViewMode::ThirdPerson { distance } => {
                let mut eye = head_pos - look_dir * distance + Vec3::new(0.0, 1.2, 0.0);
                let min_y = terrain_height_at(eye.x, eye.z) + 0.55;
                if eye.y < min_y {
                    eye.y = min_y;
                }
                (eye, head_pos)
            }
        };

        let view = Mat4::look_at_rh(eye, target, Vec3::Y);
        let proj = Mat4::perspective_rh(self.fov_y_radians, aspect.max(0.1), 0.15, 450.0);
        (eye, proj * view)
    }
}

pub struct Renderer3D {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    world_pipeline: wgpu::RenderPipeline,
    hud_pipeline: wgpu::RenderPipeline,
    meshes: HashMap<MeshKey, GpuMesh>,
    terrain_mesh: GpuMesh,
    terrain_instance_buf: wgpu::Buffer,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    depth_view: wgpu::TextureView,
}

impl Renderer3D {
    pub fn new(window: Arc<Window>) -> Self {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
        let surface = instance
            .create_surface(window)
            .expect("failed to create wgpu surface");

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .expect("no compatible GPU adapter found");

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("forge_engine_device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::default(),
            },
            None,
        ))
        .expect("failed to request GPU device");

        let surface_caps = surface.get_capabilities(&adapter);
        let format = surface_caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(surface_caps.formats[0]);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let depth_view = create_depth_view(&device, config.width, config.height);

        let camera_uniform = CameraUniform {
            view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            camera_pos: [0.0, 5.0, 12.0, 1.0],
            sun_dir: [0.4, 0.8, 0.3, 0.0],
            sun_color: [1.0, 0.96, 0.88, 1.0],
            sky_ambient: [0.35, 0.45, 0.62, 1.0],
        };
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("camera_uniform_buf"),
            contents: bytemuck::cast_slice(&[camera_uniform]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let camera_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("camera_bgl"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera_bg"),
            layout: &camera_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        // 3D World Pipeline
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forge_pbr_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let world_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("world_pipeline_layout"),
            bind_group_layouts: &[&camera_bind_group_layout],
            push_constant_ranges: &[],
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MeshVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x3,
                },
            ],
        };

        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<InstanceRaw>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 5,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    offset: 28,
                    shader_location: 6,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 40,
                    shader_location: 7,
                    format: wgpu::VertexFormat::Float32,
                },
            ],
        };

        let world_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("forge_world_pipeline"),
            layout: Some(&world_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[vertex_layout, instance_layout],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Back),
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // 2D Hardware HUD Overlay Pipeline (Alpha Blended, No Depth Test)
        let hud_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forge_hud_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("hud.wgsl").into()),
        });
        let hud_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hud_pipeline_layout"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });
        let hud_vlayout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<HudVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    offset: 8,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };
        let hud_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("forge_hud_pipeline"),
            layout: Some(&hud_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &hud_shader,
                entry_point: Some("vs_hud"),
                buffers: &[hud_vlayout],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &hud_shader,
                entry_point: Some("fs_hud"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        // Upload Medieval Procedural Meshes to GPU
        let mut mesh_map = HashMap::new();
        mesh_map.insert(MeshKey::Cube, GpuMesh::upload(&device, "cube", &meshes::unit_cube_mesh()));
        mesh_map.insert(MeshKey::House, GpuMesh::upload(&device, "house", &meshes::medieval_house_mesh(false)));
        mesh_map.insert(MeshKey::Tavern, GpuMesh::upload(&device, "tavern", &meshes::medieval_house_mesh(true)));
        mesh_map.insert(MeshKey::Castle, GpuMesh::upload(&device, "castle", &meshes::gothic_castle_mesh()));
        mesh_map.insert(MeshKey::Humanoid, GpuMesh::upload(&device, "humanoid", &meshes::humanoid_mesh()));
        mesh_map.insert(MeshKey::Statue, GpuMesh::upload(&device, "statue", &meshes::ancient_statue_mesh()));
        mesh_map.insert(MeshKey::PineTree, GpuMesh::upload(&device, "pine", &meshes::pine_tree_mesh()));
        mesh_map.insert(MeshKey::Safe, GpuMesh::upload(&device, "safe", &meshes::physical_safe_mesh()));
        mesh_map.insert(MeshKey::OreVein, GpuMesh::upload(&device, "ore", &meshes::ore_vein_mesh()));

        // Upload Highland 3D Terrain Mesh
        let terrain_data = build_highland_terrain_mesh(96, 240.0);
        let terrain_mesh = GpuMesh::upload(&device, "terrain", &terrain_data);
        let terrain_instance = InstanceRaw {
            model_pos: [0.0, 0.0, 0.0],
            model_scale: [1.0, 1.0, 1.0],
            yaw: 0.0,
            color: [1.0, 1.0, 1.0],
            flags: 1.0,
        };
        let terrain_instance_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("terrain_inst"),
            contents: bytemuck::cast_slice(&[terrain_instance]),
            usage: wgpu::BufferUsages::VERTEX,
        });

        Self {
            surface,
            device,
            queue,
            config,
            world_pipeline,
            hud_pipeline,
            meshes: mesh_map,
            terrain_mesh,
            terrain_instance_buf,
            camera_buffer,
            camera_bind_group,
            depth_view,
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.depth_view = create_depth_view(&self.device, width, height);
        }
    }

    pub fn render_world(
        &mut self,
        camera: &CameraRig,
        player_pos: Vec3,
        player_id: u64,
        world_hour: f32,
        entities: &[EntitySnapshot],
        hud: &HudSnapshot<'_>,
    ) -> Result<(), wgpu::SurfaceError> {
        let aspect = self.config.width as f32 / self.config.height.max(1) as f32;
        let (eye, view_proj) = camera.compute_eye_and_view_proj(player_pos, aspect);
        let (sun_dir, sun_color, sky_rgb) = day_night_lighting(world_hour);

        let uniform = CameraUniform {
            view_proj: view_proj.to_cols_array_2d(),
            camera_pos: [eye.x, eye.y, eye.z, 1.0],
            sun_dir: [sun_dir.x, sun_dir.y, sun_dir.z, 0.0],
            sun_color: [sun_color.x, sun_color.y, sun_color.z, 1.0],
            sky_ambient: [sky_rgb.x, sky_rgb.y, sky_rgb.z, 1.0],
        };
        self.queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&[uniform]));

        // Group instances by MeshKey for ultra-fast batched GPU instancing!
        let mut batches: HashMap<MeshKey, Vec<InstanceRaw>> = HashMap::new();

        // Safe Town cobblestone plaza + Zone 0/1 border pillars
        let cube_batch = batches.entry(MeshKey::Cube).or_default();
        cube_batch.push(InstanceRaw {
            model_pos: [0.0, 0.03, 0.0],
            model_scale: [40.0, 0.08, 40.0],
            yaw: 0.0,
            color: [0.47, 0.45, 0.41],
            flags: 0.0,
        });
        for z in [-14.0_f32, 14.0_f32] {
            let gy = terrain_height_at(26.0, z);
            cube_batch.push(InstanceRaw {
                model_pos: [26.0, gy + 2.2, z],
                model_scale: [1.1, 4.4, 1.1],
                yaw: 0.0,
                color: [0.76, 0.28, 0.20],
                flags: 0.0,
            });
        }

        let hide_self = matches!(camera.mode, CameraViewMode::FirstPerson);
        for snap in entities {
            if hide_self && snap.entity.id == player_id {
                continue;
            }
            if let Some(vis) = &snap.visual {
                let ground_y = terrain_height_at(snap.position.x, snap.position.z);
                let placed_y = ground_y + vis.scale.y * 0.5 - 0.08;
                let key = match vis.kind {
                    EntityVisualKind::PlayerCharacter
                    | EntityVisualKind::TownNpc
                    | EntityVisualKind::TownGuard => MeshKey::Humanoid,
                    EntityVisualKind::BuildingStoneHouse => MeshKey::House,
                    EntityVisualKind::BuildingTavern => MeshKey::Tavern,
                    EntityVisualKind::CastleSpire => MeshKey::Castle,
                    EntityVisualKind::AncientStatue => MeshKey::Statue,
                    EntityVisualKind::TreePine => MeshKey::PineTree,
                    EntityVisualKind::PhysicalSafe => MeshKey::Safe,
                    EntityVisualKind::OreVein => MeshKey::OreVein,
                };
                batches.entry(key).or_default().push(InstanceRaw {
                    model_pos: [snap.position.x, placed_y, snap.position.z],
                    model_scale: vis.scale.to_array(),
                    yaw: snap.yaw,
                    color: vis.color_rgb,
                    flags: 0.0,
                });

                // Overhead 3D HP & Lineage 2 PvP Flag bar above every PlayerCharacter
                if vis.kind == EntityVisualKind::PlayerCharacter {
                    let flag_color = match snap.pvp_state {
                        Some(PvpFlagState::Chaotic { .. }) => [0.96, 0.14, 0.14],
                        Some(PvpFlagState::Flagged { .. }) => [0.74, 0.26, 0.98],
                        _ => [0.92, 0.94, 0.96],
                    };
                    let hp_w = (snap.hp_fraction.unwrap_or(1.0) * 1.1).max(0.15);
                    batches.entry(MeshKey::Cube).or_default().push(InstanceRaw {
                        model_pos: [snap.position.x, placed_y + vis.scale.y * 0.5 + 0.45, snap.position.z],
                        model_scale: [hp_w, 0.14, 0.14],
                        yaw: snap.yaw,
                        color: flag_color,
                        flags: 0.0,
                    });
                }
            }
        }

        // Upload instanced batch buffers
        let mut uploaded_batches: Vec<(MeshKey, wgpu::Buffer, u32)> = Vec::new();
        for (key, list) in batches {
            if list.is_empty() {
                continue;
            }
            let buf = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("batch_inst"),
                    contents: bytemuck::cast_slice(&list),
                    usage: wgpu::BufferUsages::VERTEX,
                });
            uploaded_batches.push((key, buf, list.len() as u32));
        }

        // Build Hardware 2D HUD Vertices
        let hud_verts = HudBuilder::build_hud(self.config.width, self.config.height, hud);
        let hud_vbuf = if !hud_verts.is_empty() {
            Some(
                self.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("hud_vbuf"),
                        contents: bytemuck::cast_slice(&hud_verts),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
            )
        } else {
            None
        };

        let output = self.surface.get_current_texture()?;
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("forge_frame_encoder"),
            });

        // Pass 1: 3D World Render Pass
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("forge_3d_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: sky_rgb.x as f64,
                            g: sky_rgb.y as f64,
                            b: sky_rgb.z as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            pass.set_pipeline(&self.world_pipeline);
            pass.set_bind_group(0, &self.camera_bind_group, &[]);

            // Draw Rolling Highland Terrain
            pass.set_vertex_buffer(0, self.terrain_mesh.vbuf.slice(..));
            pass.set_vertex_buffer(1, self.terrain_instance_buf.slice(..));
            pass.set_index_buffer(self.terrain_mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.terrain_mesh.num_indices, 0, 0..1);

            // Draw All Batched Medieval 3D Meshes
            for (key, inst_buf, count) in &uploaded_batches {
                if let Some(gpu_mesh) = self.meshes.get(key) {
                    pass.set_vertex_buffer(0, gpu_mesh.vbuf.slice(..));
                    pass.set_vertex_buffer(1, inst_buf.slice(..));
                    pass.set_index_buffer(gpu_mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..gpu_mesh.num_indices, 0, 0..*count);
                }
            }
        }

        // Pass 2: 2D Hardware HUD & Modal Panels Overlay
        if let Some(ref hbuf) = hud_vbuf {
            let mut hud_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("forge_hud_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            hud_pass.set_pipeline(&self.hud_pipeline);
            hud_pass.set_vertex_buffer(0, hbuf.slice(..));
            hud_pass.draw(0..hud_verts.len() as u32, 0..1);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        Ok(())
    }
}

fn build_highland_terrain_mesh(grid: u32, size: f32) -> MeshData {
    let half = size * 0.5;
    let step = size / grid as f32;
    let row = grid + 1;

    let mut vertices = Vec::with_capacity((row * row) as usize);
    for gz in 0..=grid {
        for gx in 0..=grid {
            let x = -half + gx as f32 * step;
            let z = -half + gz as f32 * step;
            let y = terrain_height_at(x, z);

            let eps = 0.6;
            let h_l = terrain_height_at(x - eps, z);
            let h_r = terrain_height_at(x + eps, z);
            let h_d = terrain_height_at(x, z - eps);
            let h_u = terrain_height_at(x, z + eps);
            let n = Vec3::new(h_l - h_r, 2.0 * eps, h_d - h_u).normalize();

            vertices.push(MeshVertex {
                position: [x, y, z],
                normal: n.to_array(),
                local_tint: [1.0, 1.0, 1.0],
            });
        }
    }

    let mut indices = Vec::with_capacity((grid * grid * 6) as usize);
    for gz in 0..grid {
        for gx in 0..grid {
            let i0 = gz * row + gx;
            let i1 = i0 + 1;
            let i2 = i0 + row;
            let i3 = i2 + 1;
            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }

    MeshData { vertices, indices }
}

fn day_night_lighting(hour: f32) -> (Vec3, Vec3, Vec3) {
    let angle = ((hour - 6.0) / 24.0) * std::f32::consts::TAU;
    let sun_y = angle.sin();
    let sun_dir = Vec3::new(angle.cos() * 0.7, sun_y.max(0.18), 0.45).normalize();

    if sun_y > 0.2 {
        (
            sun_dir,
            Vec3::new(1.0, 0.94, 0.82),
            Vec3::new(0.42, 0.58, 0.78),
        )
    } else if sun_y > -0.15 {
        (
            sun_dir,
            Vec3::new(0.95, 0.52, 0.30),
            Vec3::new(0.42, 0.30, 0.38),
        )
    } else {
        (
            Vec3::new(-0.3, 0.7, -0.4).normalize(),
            Vec3::new(0.28, 0.36, 0.58),
            Vec3::new(0.06, 0.08, 0.15),
        )
    }
}

fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("depth_tex"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obj_loader_parses_triangle_and_quad() {
        let tmp = std::env::temp_dir().join("forge_test_tower.obj");
        let obj = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvn 0 0 1\nf 1//1 2//1 3//1 4//1\n";
        std::fs::write(&tmp, obj).unwrap();
        let mesh = meshes::load_obj_file(&tmp).expect("parse quad obj");
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(mesh.indices.len(), 6);
        assert_eq!(mesh.vertices.len(), 6);
    }
}
