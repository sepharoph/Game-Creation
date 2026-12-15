//! Native DX12/Vulkan/Metal 3D Renderer (`wgpu 23`) with:
//!   - Procedural 3D rolling highland terrain (Valenford valley + Highspire rise + Redridge cliffs)
//!   - Dynamic 24-hour Day/Night directional sun/moon lighting & atmospheric distance fog
//!   - Smooth scroll-wheel Third-Person <-> First-Person camera rig
//!   - Live 3D overhead HP & Lineage 2 PvP Flag (White / Purple / Red PK) indicators

pub use wgpu::SurfaceError;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use sim_kernel::EntitySnapshot;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;
use world_schema::{CameraViewMode, EntityVisualKind, PvpFlagState};

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct InstanceRaw {
    model_pos: [f32; 3],
    model_scale: [f32; 3],
    yaw: f32,
    color: [f32; 3],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    sky_ambient: [f32; 4],
}

/// Deterministic 3D highland terrain elevation shared by physics/movement and rendering.
/// Keeps Valenford Village Square flat while rising organically toward Highspire Citadel & Redridge cliffs.
pub fn terrain_height_at(x: f32, z: f32) -> f32 {
    let dist_from_square = (x * x + z * z).sqrt();
    let flat_blend = ((dist_from_square - 20.0) / 14.0).clamp(0.0, 1.0);

    let rolling = (x * 0.045).sin() * (z * 0.04).cos() * 2.2
        + ((x + z) * 0.025).sin() * 1.4;

    // Gentle chalk bluff rising northward beneath Highspire Citadel (-Z)
    let citadel_bluff = ((-z - 38.0) / 34.0).clamp(0.0, 1.0).powf(1.6) * 11.0;

    // Rocky ridge eastward around Redridge Iron Outcrop (+X)
    let mine_ridge = ((x - 32.0) / 26.0).clamp(0.0, 1.0).powf(1.4) * 4.5;

    (rolling + citadel_bluff + mine_ridge) * flat_blend
}

/// Player-controlled 3D camera supporting instant toggle AND smooth scroll zoom (3rd <-> 1st person).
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

    /// Smooth WoW/L2 scroll-wheel zoom: scrolling in past 1.8m snaps seamlessly to First-Person.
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

    pub fn build_view_proj(&self, player_pos: Vec3, aspect: f32) -> Mat4 {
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
        proj * view
    }
}

pub struct Renderer3D {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    render_pipeline: wgpu::RenderPipeline,
    cube_vbuf: wgpu::Buffer,
    cube_ibuf: wgpu::Buffer,
    cube_indices: u32,
    terrain_vbuf: wgpu::Buffer,
    terrain_ibuf: wgpu::Buffer,
    terrain_indices: u32,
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

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forge_pbr_basic_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("main_pipeline_layout"),
            bind_group_layouts: &[&camera_bind_group_layout],
            push_constant_ranges: &[],
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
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
            ],
        };

        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<InstanceRaw>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 12,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x3,
                },
                wgpu::VertexAttribute {
                    offset: 24,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    offset: 28,
                    shader_location: 5,
                    format: wgpu::VertexFormat::Float32x3,
                },
            ],
        };

        let render_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("forge_main_pipeline"),
            layout: Some(&pipeline_layout),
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

        let (cube_verts, cube_inds) = unit_cube_mesh();
        let cube_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cube_vbuf"),
            contents: bytemuck::cast_slice(&cube_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let cube_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("cube_ibuf"),
            contents: bytemuck::cast_slice(&cube_inds),
            usage: wgpu::BufferUsages::INDEX,
        });

        // Build rolling 3D highland terrain mesh (96x96 grid across 240m x 240m)
        let (terrain_verts, terrain_inds) = build_highland_terrain_mesh(96, 240.0);
        let terrain_vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("terrain_vbuf"),
            contents: bytemuck::cast_slice(&terrain_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let terrain_ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("terrain_ibuf"),
            contents: bytemuck::cast_slice(&terrain_inds),
            usage: wgpu::BufferUsages::INDEX,
        });
        let terrain_instance = InstanceRaw {
            model_pos: [0.0, 0.0, 0.0],
            model_scale: [1.0, 1.0, 1.0],
            yaw: 0.0,
            color: [0.29, 0.38, 0.23],
        };
        let terrain_instance_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("terrain_inst_buf"),
            contents: bytemuck::cast_slice(&[terrain_instance]),
            usage: wgpu::BufferUsages::VERTEX,
        });

        Self {
            surface,
            device,
            queue,
            config,
            render_pipeline,
            cube_vbuf,
            cube_ibuf,
            cube_indices: cube_inds.len() as u32,
            terrain_vbuf,
            terrain_ibuf,
            terrain_indices: terrain_inds.len() as u32,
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
    ) -> Result<(), wgpu::SurfaceError> {
        let aspect = self.config.width as f32 / self.config.height.max(1) as f32;
        let view_proj = camera.build_view_proj(player_pos, aspect);
        let (sun_dir, sun_color, sky_rgb) = day_night_lighting(world_hour);

        let uniform = CameraUniform {
            view_proj: view_proj.to_cols_array_2d(),
            sun_dir: [sun_dir.x, sun_dir.y, sun_dir.z, 0.0],
            sun_color: [sun_color.x, sun_color.y, sun_color.z, 1.0],
            sky_ambient: [sky_rgb.x, sky_rgb.y, sky_rgb.z, 1.0],
        };
        self.queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&[uniform]));

        let mut instances = Vec::with_capacity(entities.len() * 2 + 4);

        // Safe Town cobblestone square marker (flat center of Valenford)
        instances.push(InstanceRaw {
            model_pos: [0.0, 0.03, 0.0],
            model_scale: [40.0, 0.08, 40.0],
            yaw: 0.0,
            color: [0.47, 0.45, 0.41],
        });

        // Zone 0 / Zone 1 border boundary pillars (x = 26.0 — marks Safe Town exit into Contested Mine!)
        for z in [-14.0_f32, 14.0_f32] {
            let gy = terrain_height_at(26.0, z);
            instances.push(InstanceRaw {
                model_pos: [26.0, gy + 2.2, z],
                model_scale: [1.1, 4.4, 1.1],
                yaw: 0.0,
                color: [0.76, 0.28, 0.20],
            });
        }

        let hide_self = matches!(camera.mode, CameraViewMode::FirstPerson);
        for snap in entities {
            if hide_self && snap.entity.id == player_id {
                continue;
            }
            if let Some(vis) = &snap.visual {
                let ground_y = terrain_height_at(snap.position.x, snap.position.z);
                let placed_y = if vis.kind == EntityVisualKind::PlayerCharacter
                    || vis.kind == EntityVisualKind::TownNpc
                    || vis.kind == EntityVisualKind::TownGuard
                {
                    ground_y + vis.scale.y * 0.5
                } else {
                    ground_y + vis.scale.y * 0.5 - 0.15
                };

                instances.push(InstanceRaw {
                    model_pos: [snap.position.x, placed_y, snap.position.z],
                    model_scale: vis.scale.to_array(),
                    yaw: snap.yaw,
                    color: vis.color_rgb,
                });

                // Render live overhead 3D Health & L2 PvP Flag bar above every PlayerCharacter!
                if vis.kind == EntityVisualKind::PlayerCharacter {
                    let flag_color = match snap.pvp_state {
                        Some(PvpFlagState::Chaotic { .. }) => [0.95, 0.12, 0.12], // Red PK!
                        Some(PvpFlagState::Flagged { .. }) => [0.72, 0.24, 0.96], // Purple PvP Flag!
                        _ => [0.92, 0.94, 0.96],                                  // Neutral White
                    };
                    let hp_w = (snap.hp_fraction.unwrap_or(1.0) * 1.1).max(0.15);
                    instances.push(InstanceRaw {
                        model_pos: [snap.position.x, placed_y + vis.scale.y * 0.5 + 0.45, snap.position.z],
                        model_scale: [hp_w, 0.16, 0.16],
                        yaw: snap.yaw,
                        color: flag_color,
                    });
                }
            }
        }

        let instance_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("frame_instances"),
                contents: bytemuck::cast_slice(&instances),
                usage: wgpu::BufferUsages::VERTEX,
            });

        let output = self.surface.get_current_texture()?;
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("forge_frame_encoder"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("forge_main_pass"),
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

            pass.set_pipeline(&self.render_pipeline);
            pass.set_bind_group(0, &self.camera_bind_group, &[]);

            // 1. Draw rolling 3D highland terrain
            pass.set_vertex_buffer(0, self.terrain_vbuf.slice(..));
            pass.set_vertex_buffer(1, self.terrain_instance_buf.slice(..));
            pass.set_index_buffer(self.terrain_ibuf.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.terrain_indices, 0, 0..1);

            // 2. Draw instanced buildings, castles, NPCs, players & PvP flag bars
            pass.set_vertex_buffer(0, self.cube_vbuf.slice(..));
            pass.set_vertex_buffer(1, instance_buffer.slice(..));
            pass.set_index_buffer(self.cube_ibuf.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..self.cube_indices, 0, 0..instances.len() as u32);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        Ok(())
    }
}

fn build_highland_terrain_mesh(grid: u32, size: f32) -> (Vec<Vertex>, Vec<u32>) {
    let half = size * 0.5;
    let step = size / grid as f32;
    let row = grid + 1;

    let mut vertices = Vec::with_capacity((row * row) as usize);
    for gz in 0..=grid {
        for gx in 0..=grid {
            let x = -half + gx as f32 * step;
            let z = -half + gz as f32 * step;
            let y = terrain_height_at(x, z);

            // Finite-difference surface normal for crisp sunlit highland hills
            let eps = 0.6;
            let h_l = terrain_height_at(x - eps, z);
            let h_r = terrain_height_at(x + eps, z);
            let h_d = terrain_height_at(x, z - eps);
            let h_u = terrain_height_at(x, z + eps);
            let n = Vec3::new(h_l - h_r, 2.0 * eps, h_d - h_u).normalize();

            vertices.push(Vertex {
                position: [x, y, z],
                normal: n.to_array(),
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
            // Counter-clockwise upward-facing triangles
            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }

    (vertices, indices)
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

fn unit_cube_mesh() -> (Vec<Vertex>, Vec<u16>) {
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        (
            [0.0, 0.0, 1.0],
            [
                [-0.5, -0.5, 0.5],
                [0.5, -0.5, 0.5],
                [0.5, 0.5, 0.5],
                [-0.5, 0.5, 0.5],
            ],
        ),
        (
            [0.0, 0.0, -1.0],
            [
                [0.5, -0.5, -0.5],
                [-0.5, -0.5, -0.5],
                [-0.5, 0.5, -0.5],
                [0.5, 0.5, -0.5],
            ],
        ),
        (
            [0.0, 1.0, 0.0],
            [
                [-0.5, 0.5, 0.5],
                [0.5, 0.5, 0.5],
                [0.5, 0.5, -0.5],
                [-0.5, 0.5, -0.5],
            ],
        ),
        (
            [0.0, -1.0, 0.0],
            [
                [-0.5, -0.5, -0.5],
                [0.5, -0.5, -0.5],
                [0.5, -0.5, 0.5],
                [-0.5, -0.5, 0.5],
            ],
        ),
        (
            [1.0, 0.0, 0.0],
            [
                [0.5, -0.5, 0.5],
                [0.5, -0.5, -0.5],
                [0.5, 0.5, -0.5],
                [0.5, 0.5, 0.5],
            ],
        ),
        (
            [-1.0, 0.0, 0.0],
            [
                [-0.5, -0.5, -0.5],
                [-0.5, -0.5, 0.5],
                [-0.5, 0.5, 0.5],
                [-0.5, 0.5, -0.5],
            ],
        ),
    ];

    let mut vertices = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (i, (normal, corners)) in faces.into_iter().enumerate() {
        let base = (i * 4) as u16;
        for pos in corners {
            vertices.push(Vertex {
                position: pos,
                normal,
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (vertices, indices)
}
