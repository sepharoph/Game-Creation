//! Forge Engine Photorealistic Cook-Torrance GGX PBR Renderer (`wgpu 23`).
//!
//! Full Photorealistic 4-Pass Pipeline (100% Open-Source MIT Rust + CC0 Photo-Scanned Assets):
//!   1. 2048x2048 Directional Shadow Map Pass (skipped on LOW preset for max FPS)
//!   2. Real Photographed Equirectangular Sky Panorama (Day + Sunset + Starlit Night)
//!   3. 4x MSAA Cook-Torrance GGX PBR + Real Sky IBL Reflections + 1024x1024 Mipmapped 8x Anisotropic
//!      CC0 Photo-Scanned PBR Textures + Multi-Material Photo-Scanned glTF Trees/Statues/Boulders/Grass
//!      + Animated Reflective Highland Water Stream + ACES Filmic Tone Mapping
//!   4. Hardware 2D HUD Pass (1-6 WoW Skill Bars, Options/FPS Scaler, Keybinds, Two-Page 10+ Page Books)

pub mod hud;
pub mod meshes;
pub mod pbr_assets;

pub use hud::{ActiveHudPanel, HudSnapshot, KeybindRowHud, SkillBarSlot};
pub use wgpu::SurfaceError;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use hud::{HudBuilder, HudVertex};
use meshes::{MeshData, MeshVertex};
use pbr_assets::{GltfModelAsset, MATERIAL_LAYERS, SKY_HEIGHT, SKY_WIDTH, TEX_SIZE};
use serde::{Deserialize, Serialize};
use sim_kernel::EntitySnapshot;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;
use world_schema::{CameraViewMode, EntityVisualKind, PvpFlagState};

const SHADOW_MAP_SIZE: u32 = 2048;
const MSAA_SAMPLES: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraphicsQuality {
    Low,
    Medium,
    High,
    Ultra,
}

impl GraphicsQuality {
    pub fn as_f32(self) -> f32 {
        match self {
            GraphicsQuality::Low => 0.0,
            GraphicsQuality::Medium => 1.0,
            GraphicsQuality::High => 2.0,
            GraphicsQuality::Ultra => 3.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GraphicsQuality::Low => "LOW",
            GraphicsQuality::Medium => "MEDIUM",
            GraphicsQuality::High => "HIGH",
            GraphicsQuality::Ultra => "ULTRA",
        }
    }

    pub fn fog_far(self) -> f32 {
        match self {
            GraphicsQuality::Low => 95.0,
            GraphicsQuality::Medium => 145.0,
            GraphicsQuality::High => 185.0,
            GraphicsQuality::Ultra => 260.0,
        }
    }

    pub fn step_prev(self) -> Self {
        match self {
            GraphicsQuality::Low => GraphicsQuality::Low,
            GraphicsQuality::Medium => GraphicsQuality::Low,
            GraphicsQuality::High => GraphicsQuality::Medium,
            GraphicsQuality::Ultra => GraphicsQuality::High,
        }
    }

    pub fn step_next(self) -> Self {
        match self {
            GraphicsQuality::Low => GraphicsQuality::Medium,
            GraphicsQuality::Medium => GraphicsQuality::High,
            GraphicsQuality::High => GraphicsQuality::Ultra,
            GraphicsQuality::Ultra => GraphicsQuality::Ultra,
        }
    }
}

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
    light_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    sky_zenith: [f32; 4],
    sky_horizon: [f32; 4],
    quality_params: [f32; 4],
    night_params: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct SkyUniform {
    inv_view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    sun_dir: [f32; 4],
    sun_color: [f32; 4],
    sky_zenith: [f32; 4],
    sky_horizon: [f32; 4],
    time_and_night: [f32; 4],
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

struct GpuGltfPart {
    mesh: GpuMesh,
    mat_bind_group: wgpu::BindGroup,
}

struct GpuGltfModel {
    parts: Vec<GpuGltfPart>,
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
    MeadowGrass,
}

pub fn terrain_height_at(x: f32, z: f32) -> f32 {
    let dist_from_square = (x * x + z * z).sqrt();
    let flat_blend = ((dist_from_square - 20.0) / 14.0).clamp(0.0, 1.0);

    let rolling = (x * 0.045).sin() * (z * 0.04).cos() * 2.2
        + ((x + z) * 0.025).sin() * 1.4;

    let citadel_bluff = ((-z - 38.0) / 34.0).clamp(0.0, 1.0).powf(1.6) * 11.0;
    let mine_ridge = ((x - 32.0) / 26.0).clamp(0.0, 1.0).powf(1.4) * 4.5;

    // Gentle carved river basin running South-West of Valenford for reflective valley water!
    let stream_d = ((x + 24.0) * 0.65 + (z - 22.0) * 0.75).abs();
    let basin = (1.0 - (stream_d / 12.0).clamp(0.0, 1.0)).powf(2.0) * -2.1;

    (rolling + citadel_bluff + mine_ridge + basin) * flat_blend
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
            pitch: -0.20,
            fov_y_radians: 58.0_f32.to_radians(),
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

        let head_pos = player_pos + Vec3::new(0.0, 0.72, 0.0);
        let (eye, target) = match self.mode {
            CameraViewMode::FirstPerson => (head_pos, head_pos + look_dir),
            CameraViewMode::ThirdPerson { distance } => {
                let mut eye = head_pos - look_dir * distance + Vec3::new(0.0, 1.35, 0.0);
                let min_y = terrain_height_at(eye.x, eye.z) + 0.55;
                if eye.y < min_y {
                    eye.y = min_y;
                }
                (eye, head_pos)
            }
        };

        let view = Mat4::look_at_rh(eye, target, Vec3::Y);
        let proj = Mat4::perspective_rh(self.fov_y_radians, aspect.max(0.1), 0.15, 500.0);
        (eye, proj * view)
    }
}

pub struct Renderer3D {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    shadow_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    world_pipeline: wgpu::RenderPipeline,
    gltf_pipeline: wgpu::RenderPipeline,
    hud_pipeline: wgpu::RenderPipeline,
    meshes: HashMap<MeshKey, GpuMesh>,
    gltf_models: HashMap<MeshKey, GpuGltfModel>,
    grass_instances_buf: Option<(wgpu::Buffer, u32)>,
    terrain_mesh: GpuMesh,
    terrain_instance_buf: wgpu::Buffer,
    water_mesh: GpuMesh,
    water_instance_buf: wgpu::Buffer,
    camera_buffer: wgpu::Buffer,
    world_bind_group: wgpu::BindGroup,
    shadow_bind_group: wgpu::BindGroup,
    sky_buffer: wgpu::Buffer,
    sky_bind_group: wgpu::BindGroup,
    shadow_view: wgpu::TextureView,
    msaa_color_view: wgpu::TextureView,
    msaa_depth_view: wgpu::TextureView,
    start_instant: std::time::Instant,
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
                label: Some("forge_pbr_device"),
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
            present_mode: wgpu::PresentMode::AutoNoVsync,
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let msaa_color_view = create_msaa_color_view(&device, config.width, config.height, config.format);
        let msaa_depth_view = create_depth_view(&device, config.width, config.height, MSAA_SAMPLES);

        // 1. Load REAL 1024x1024 Photo-Scanned CC0 PBR Texture Arrays with Full Mipmaps + 8x Anisotropy!
        let pbr_set = pbr_assets::load_medieval_pbr_textures();
        let albedo_view = upload_mipmapped_texture_array(
            &device,
            &queue,
            "pbr_albedo_array",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            &pbr_set.albedo_layers,
            TEX_SIZE,
        );
        let normal_view = upload_mipmapped_texture_array(
            &device,
            &queue,
            "pbr_normal_array",
            wgpu::TextureFormat::Rgba8Unorm,
            &pbr_set.normal_layers,
            TEX_SIZE,
        );

        let mat_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("pbr_aniso8_sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });

        // 2. Load REAL Photographed Equirectangular Day & Sunset Sky Panoramas (for Sky Dome + IBL Reflections!)
        let (day_sky_rgba, dusk_sky_rgba) = pbr_assets::load_sky_panoramas();
        let day_sky_view = upload_2d_texture(
            &device,
            &queue,
            "day_sky_panorama",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            &day_sky_rgba,
            SKY_WIDTH,
            SKY_HEIGHT,
            false,
        );
        let dusk_sky_view = upload_2d_texture(
            &device,
            &queue,
            "dusk_sky_panorama",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            &dusk_sky_rgba,
            SKY_WIDTH,
            SKY_HEIGHT,
            false,
        );
        let sky_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sky_sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        // 3. 2048x2048 Directional Shadow Map
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("directional_shadow_map"),
            size: wgpu::Extent3d {
                width: SHADOW_MAP_SIZE,
                height: SHADOW_MAP_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow_cmp_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        // 4. Uniforms & Bind Group Layouts
        let camera_uniform = CameraUniform {
            view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            light_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            camera_pos: [0.0, 5.0, 12.0, 1.0],
            sun_dir: [0.4, 0.8, 0.3, 0.0],
            sun_color: [1.0, 0.96, 0.88, 1.0],
            sky_zenith: [0.16, 0.36, 0.72, 1.0],
            sky_horizon: [0.58, 0.72, 0.86, 1.0],
            quality_params: [2.0, 185.0, 0.0, 0.0],
            night_params: [0.0, 0.0, 0.0, 0.0],
        };
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("camera_uniform_buf"),
            contents: bytemuck::cast_slice(&[camera_uniform]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let shadow_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow_bg"),
            layout: &shadow_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        let world_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("world_pbr_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let world_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("world_pbr_bg"),
            layout: &world_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: camera_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&albedo_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&normal_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&mat_sampler) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&shadow_view) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(&shadow_sampler) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&day_sky_view) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&dusk_sky_view) },
            ],
        });

        let gltf_mat_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("gltf_mat_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let sky_uniform = SkyUniform {
            inv_view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            camera_pos: [0.0, 5.0, 12.0, 1.0],
            sun_dir: [0.4, 0.8, 0.3, 0.0],
            sun_color: [1.0, 0.96, 0.88, 1.0],
            sky_zenith: [0.16, 0.36, 0.72, 1.0],
            sky_horizon: [0.58, 0.72, 0.86, 1.0],
            time_and_night: [0.0, 0.0, 2.0, 0.0],
        };
        let sky_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sky_uniform_buf"),
            contents: bytemuck::cast_slice(&[sky_uniform]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let sky_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sky_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sky_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sky_bg"),
            layout: &sky_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: sky_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&day_sky_view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&dusk_sky_view) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&sky_sampler) },
            ],
        });

        // 5. Shaders & 4x MSAA Pipelines
        let world_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forge_pbr_ggx_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forge_sky_panorama_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("sky.wgsl").into()),
        });
        let hud_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("forge_hud_shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("hud.wgsl").into()),
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MeshVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x3 },
                wgpu::VertexAttribute { offset: 12, shader_location: 1, format: wgpu::VertexFormat::Float32x3 },
                wgpu::VertexAttribute { offset: 24, shader_location: 2, format: wgpu::VertexFormat::Float32x2 },
                wgpu::VertexAttribute { offset: 32, shader_location: 3, format: wgpu::VertexFormat::Float32x3 },
                wgpu::VertexAttribute { offset: 44, shader_location: 4, format: wgpu::VertexFormat::Float32 },
            ],
        };
        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<InstanceRaw>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute { offset: 0, shader_location: 5, format: wgpu::VertexFormat::Float32x3 },
                wgpu::VertexAttribute { offset: 12, shader_location: 6, format: wgpu::VertexFormat::Float32x3 },
                wgpu::VertexAttribute { offset: 24, shader_location: 7, format: wgpu::VertexFormat::Float32 },
                wgpu::VertexAttribute { offset: 28, shader_location: 8, format: wgpu::VertexFormat::Float32x3 },
                wgpu::VertexAttribute { offset: 40, shader_location: 9, format: wgpu::VertexFormat::Float32 },
            ],
        };

        let shadow_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow_pl"),
            bind_group_layouts: &[&shadow_bgl],
            push_constant_ranges: &[],
        });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("forge_shadow_pipeline"),
            layout: Some(&shadow_pl),
            vertex: wgpu::VertexState {
                module: &world_shader,
                entry_point: Some("vs_shadow"),
                buffers: &[vertex_layout.clone(), instance_layout.clone()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: Some(wgpu::Face::Front),
                front_face: wgpu::FrontFace::Ccw,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: wgpu::CompareFunction::Less,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let msaa_state = wgpu::MultisampleState {
            count: MSAA_SAMPLES,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };

        let sky_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sky_pl"),
            bind_group_layouts: &[&sky_bgl],
            push_constant_ranges: &[],
        });
        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("forge_sky_pipeline"),
            layout: Some(&sky_pl),
            vertex: wgpu::VertexState {
                module: &sky_shader,
                entry_point: Some("vs_sky"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sky_shader,
                entry_point: Some("fs_sky"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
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
            multisample: msaa_state,
            multiview: None,
            cache: None,
        });

        let world_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("world_pl"),
            bind_group_layouts: &[&world_bgl],
            push_constant_ranges: &[],
        });
        let world_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("forge_world_pipeline"),
            layout: Some(&world_pl),
            vertex: wgpu::VertexState {
                module: &world_shader,
                entry_point: Some("vs_main"),
                buffers: &[vertex_layout.clone(), instance_layout.clone()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &world_shader,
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
            multisample: msaa_state,
            multiview: None,
            cache: None,
        });

        // Multi-Material Photo-Scanned glTF Pipeline (double-sided for real foliage & alpha-cutout leaves!)
        let gltf_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("gltf_pl"),
            bind_group_layouts: &[&world_bgl, &gltf_mat_bgl],
            push_constant_ranges: &[],
        });
        let gltf_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("forge_gltf_pipeline"),
            layout: Some(&gltf_pl),
            vertex: wgpu::VertexState {
                module: &world_shader,
                entry_point: Some("vs_main"),
                buffers: &[vertex_layout, instance_layout],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &world_shader,
                entry_point: Some("fs_gltf"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None, // Real scanned tree foliage & grass cards render cleanly both sides!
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
            multisample: msaa_state,
            multiview: None,
            cache: None,
        });

        let hud_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("hud_pl"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });
        let hud_vlayout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<HudVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x2 },
                wgpu::VertexAttribute { offset: 8, shader_location: 1, format: wgpu::VertexFormat::Float32x4 },
            ],
        };
        let hud_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("forge_hud_pipeline"),
            layout: Some(&hud_pl),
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

        // 6. Upload Procedural Medieval Architectural Meshes (Textured with 1K Photo-Scanned Castle Brick / Slate / Metal!)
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

        // 7. Upload REAL PHOTO-SCANNED CC0 glTF 2.0 3D Models (Real Trees, Gothic Statues, Boulders, 3D Meadow Grass!)
        let mut gltf_models = HashMap::new();
        for (key, folder) in [
            (MeshKey::PineTree, "pine_tree"),
            (MeshKey::OreVein, "ore_vein"),
            (MeshKey::Statue, "statue"),
            (MeshKey::MeadowGrass, "meadow_grass"),
        ] {
            if let Some(asset) = pbr_assets::load_textured_gltf_folder(folder) {
                gltf_models.insert(key, upload_gltf_model(&device, &queue, &gltf_mat_bgl, &asset));
            }
        }

        // Scatter 90 real photo-scanned 3D meadow grass tufts organically across the sunlit hills!
        let grass_instances_buf = if gltf_models.contains_key(&MeshKey::MeadowGrass) {
            let mut tufts = Vec::with_capacity(96);
            for i in 0..90 {
                let ang = (i as f32) * 2.399963;
                let r = 22.5 + ((i * 37 % 100) as f32 / 100.0) * 44.0;
                let x = ang.cos() * r;
                let z = ang.sin() * r;
                let gy = terrain_height_at(x, z);
                if gy < -0.7 {
                    continue; // Don't put grass underwater in the valley stream
                }
                let sc = 1.0 + ((i * 19 % 10) as f32) * 0.08;
                tufts.push(InstanceRaw {
                    model_pos: [x, gy + sc * 0.42, z],
                    model_scale: [sc * 1.4, sc, sc * 1.4],
                    yaw: ang,
                    color: [1.0, 1.0, 1.0],
                    flags: 0.0,
                });
            }
            let buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("meadow_grass_inst"),
                contents: bytemuck::cast_slice(&tufts),
                usage: wgpu::BufferUsages::VERTEX,
            });
            Some((buf, tufts.len() as u32))
        } else {
            None
        };

        // Highland 3D Terrain Mesh + Reflective Valley Stream Water Plane
        let terrain_data = build_highland_terrain_mesh(112, 260.0);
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

        let mut water_data = MeshData::new();
        water_data.push_box(Vec3::ZERO, Vec3::new(90.0, 0.05, 90.0), [1.0, 1.0, 1.0], 2, 1.0);
        let water_mesh = GpuMesh::upload(&device, "valley_water", &water_data);
        let water_instance = InstanceRaw {
            model_pos: [-24.0, -0.85, 22.0],
            model_scale: [1.0, 1.0, 1.0],
            yaw: 0.0,
            color: [1.0, 1.0, 1.0],
            flags: 2.0,
        };
        let water_instance_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water_inst"),
            contents: bytemuck::cast_slice(&[water_instance]),
            usage: wgpu::BufferUsages::VERTEX,
        });

        Self {
            surface,
            device,
            queue,
            config,
            shadow_pipeline,
            sky_pipeline,
            world_pipeline,
            gltf_pipeline,
            hud_pipeline,
            meshes: mesh_map,
            gltf_models,
            grass_instances_buf,
            terrain_mesh,
            terrain_instance_buf,
            water_mesh,
            water_instance_buf,
            camera_buffer,
            world_bind_group,
            shadow_bind_group,
            sky_buffer,
            sky_bind_group,
            shadow_view,
            msaa_color_view,
            msaa_depth_view,
            start_instant: std::time::Instant::now(),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            self.msaa_color_view =
                create_msaa_color_view(&self.device, width, height, self.config.format);
            self.msaa_depth_view = create_depth_view(&self.device, width, height, MSAA_SAMPLES);
        }
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        let mode = if vsync {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        if self.config.present_mode != mode {
            self.config.present_mode = mode;
            self.surface.configure(&self.device, &self.config);
        }
    }

    pub fn render_world(
        &mut self,
        camera: &CameraRig,
        player_pos: Vec3,
        player_id: u64,
        world_hour: f32,
        quality: GraphicsQuality,
        entities: &[EntitySnapshot],
        hud: &HudSnapshot<'_>,
    ) -> Result<(), wgpu::SurfaceError> {
        let aspect = self.config.width as f32 / self.config.height.max(1) as f32;
        let (eye, view_proj) = camera.compute_eye_and_view_proj(player_pos, aspect);
        let (sun_dir, sun_color, sky_zenith, sky_horizon, night_factor, dusk_blend) =
            day_night_atmosphere(world_hour);
        let elapsed = self.start_instant.elapsed().as_secs_f32();

        let light_target = Vec3::new(player_pos.x, terrain_height_at(player_pos.x, player_pos.z), player_pos.z);
        let light_eye = light_target + sun_dir * 95.0;
        let light_view = Mat4::look_at_rh(light_eye, light_target, Vec3::Y);
        let light_proj = Mat4::orthographic_rh(-72.0, 72.0, -72.0, 72.0, 5.0, 220.0);
        let light_view_proj = light_proj * light_view;

        let cam_uniform = CameraUniform {
            view_proj: view_proj.to_cols_array_2d(),
            light_view_proj: light_view_proj.to_cols_array_2d(),
            camera_pos: [eye.x, eye.y, eye.z, 1.0],
            sun_dir: [sun_dir.x, sun_dir.y, sun_dir.z, 0.0],
            sun_color: [sun_color.x, sun_color.y, sun_color.z, 1.0],
            sky_zenith: [sky_zenith.x, sky_zenith.y, sky_zenith.z, 1.0],
            sky_horizon: [sky_horizon.x, sky_horizon.y, sky_horizon.z, 1.0],
            quality_params: [quality.as_f32(), quality.fog_far(), elapsed, dusk_blend],
            night_params: [night_factor, 0.0, 0.0, 0.0],
        };
        self.queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&[cam_uniform]));

        let sky_uniform = SkyUniform {
            inv_view_proj: view_proj.inverse().to_cols_array_2d(),
            camera_pos: [eye.x, eye.y, eye.z, 1.0],
            sun_dir: [sun_dir.x, sun_dir.y, sun_dir.z, 0.0],
            sun_color: [sun_color.x, sun_color.y, sun_color.z, 1.0],
            sky_zenith: [sky_zenith.x, sky_zenith.y, sky_zenith.z, 1.0],
            sky_horizon: [sky_horizon.x, sky_horizon.y, sky_horizon.z, 1.0],
            time_and_night: [elapsed, night_factor, quality.as_f32(), dusk_blend],
        };
        self.queue
            .write_buffer(&self.sky_buffer, 0, bytemuck::cast_slice(&[sky_uniform]));

        let mut batches: HashMap<MeshKey, Vec<InstanceRaw>> = HashMap::new();

        // Zone 0 / Zone 1 boundary gothic statues at x = 26.0
        for z in [-14.0_f32, 14.0_f32] {
            let gy = terrain_height_at(26.0, z);
            batches.entry(MeshKey::Statue).or_default().push(InstanceRaw {
                model_pos: [26.0, gy + 2.4, z],
                model_scale: [4.8, 4.8, 4.8],
                yaw: -1.57,
                color: [1.0, 1.0, 1.0],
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
                let placed_y = if vis.kind == EntityVisualKind::PlayerCharacter {
                    snap.position.y
                } else {
                    ground_y + vis.scale.y * 0.5 - 0.12
                };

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

                // For normalized real glTF models (unit height, uniform proportions), scale uniformly by Y!
                let scale = if self.gltf_models.contains_key(&key) {
                    let s = match key {
                        MeshKey::PineTree => vis.scale.y * 1.15,
                        MeshKey::OreVein => vis.scale.y * 1.35,
                        MeshKey::Statue => vis.scale.y * 1.05,
                        _ => vis.scale.y,
                    };
                    [s, s, s]
                } else {
                    vis.scale.to_array()
                };

                batches.entry(key).or_default().push(InstanceRaw {
                    model_pos: [snap.position.x, placed_y, snap.position.z],
                    model_scale: scale,
                    yaw: snap.yaw,
                    color: vis.color_rgb,
                    flags: 0.0,
                });

                if vis.kind == EntityVisualKind::PlayerCharacter {
                    let flag_color = match snap.pvp_state {
                        Some(PvpFlagState::Chaotic { .. }) => [0.96, 0.14, 0.14],
                        Some(PvpFlagState::Flagged { .. }) => [0.74, 0.26, 0.98],
                        _ => [0.92, 0.94, 0.96],
                    };
                    let hp_w = (snap.hp_fraction.unwrap_or(1.0) * 1.1).max(0.15);
                    batches.entry(MeshKey::Cube).or_default().push(InstanceRaw {
                        model_pos: [snap.position.x, placed_y + vis.scale.y * 0.5 + 0.45, snap.position.z],
                        model_scale: [hp_w, 0.12, 0.12],
                        yaw: snap.yaw,
                        color: flag_color,
                        flags: 0.0,
                    });
                }
            }
        }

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
        let swapchain_view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("forge_pbr_frame"),
            });

        // PASS 1: 2048x2048 Directional Shadow Map (skipped on LOW preset for max FPS!)
        if quality != GraphicsQuality::Low {
            let mut spass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow_pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            spass.set_pipeline(&self.shadow_pipeline);
            spass.set_bind_group(0, &self.shadow_bind_group, &[]);
            for (key, inst_buf, count) in &uploaded_batches {
                if let Some(gmodel) = self.gltf_models.get(key) {
                    for part in &gmodel.parts {
                        spass.set_vertex_buffer(0, part.mesh.vbuf.slice(..));
                        spass.set_vertex_buffer(1, inst_buf.slice(..));
                        spass.set_index_buffer(part.mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                        spass.draw_indexed(0..part.mesh.num_indices, 0, 0..*count);
                    }
                } else if let Some(gpu_mesh) = self.meshes.get(key) {
                    spass.set_vertex_buffer(0, gpu_mesh.vbuf.slice(..));
                    spass.set_vertex_buffer(1, inst_buf.slice(..));
                    spass.set_index_buffer(gpu_mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                    spass.draw_indexed(0..gpu_mesh.num_indices, 0, 0..*count);
                }
            }
        }

        // PASS 2 + 3: 4x MSAA Sky Panorama + Cook-Torrance GGX PBR World + Photo-Scanned glTF Models (Resolved to Swapchain!)
        {
            let mut sky_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("msaa_sky_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.msaa_color_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            sky_pass.set_pipeline(&self.sky_pipeline);
            sky_pass.set_bind_group(0, &self.sky_bind_group, &[]);
            sky_pass.draw(0..3, 0..1);
        }

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("msaa_pbr_world_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.msaa_color_view,
                    resolve_target: Some(&swapchain_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.msaa_depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            // 3A. Draw Photo-Scanned Textured Highland Terrain, Reflective Water & Medieval Architecture
            pass.set_pipeline(&self.world_pipeline);
            pass.set_bind_group(0, &self.world_bind_group, &[]);

            pass.set_vertex_buffer(0, self.terrain_mesh.vbuf.slice(..));
            pass.set_vertex_buffer(1, self.terrain_instance_buf.slice(..));
            pass.set_index_buffer(self.terrain_mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.terrain_mesh.num_indices, 0, 0..1);

            pass.set_vertex_buffer(0, self.water_mesh.vbuf.slice(..));
            pass.set_vertex_buffer(1, self.water_instance_buf.slice(..));
            pass.set_index_buffer(self.water_mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.water_mesh.num_indices, 0, 0..1);

            for (key, inst_buf, count) in &uploaded_batches {
                if self.gltf_models.contains_key(key) {
                    continue;
                }
                if let Some(gpu_mesh) = self.meshes.get(key) {
                    pass.set_vertex_buffer(0, gpu_mesh.vbuf.slice(..));
                    pass.set_vertex_buffer(1, inst_buf.slice(..));
                    pass.set_index_buffer(gpu_mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..gpu_mesh.num_indices, 0, 0..*count);
                }
            }

            // 3B. Draw REAL Photo-Scanned Multi-Material glTF Models (Trees, Statues, Boulders, 3D Meadow Grass!)
            pass.set_pipeline(&self.gltf_pipeline);
            pass.set_bind_group(0, &self.world_bind_group, &[]);

            for (key, inst_buf, count) in &uploaded_batches {
                if let Some(gmodel) = self.gltf_models.get(key) {
                    for part in &gmodel.parts {
                        pass.set_bind_group(1, &part.mat_bind_group, &[]);
                        pass.set_vertex_buffer(0, part.mesh.vbuf.slice(..));
                        pass.set_vertex_buffer(1, inst_buf.slice(..));
                        pass.set_index_buffer(part.mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..part.mesh.num_indices, 0, 0..*count);
                    }
                }
            }

            // Instanced 3D Photo-Scanned Meadow Grass (disabled on LOW preset for extra FPS!)
            if quality != GraphicsQuality::Low {
                if let (Some(grass_model), Some((grass_buf, grass_count))) = (
                    self.gltf_models.get(&MeshKey::MeadowGrass),
                    &self.grass_instances_buf,
                ) {
                    for part in &grass_model.parts {
                        pass.set_bind_group(1, &part.mat_bind_group, &[]);
                        pass.set_vertex_buffer(0, part.mesh.vbuf.slice(..));
                        pass.set_vertex_buffer(1, grass_buf.slice(..));
                        pass.set_index_buffer(part.mesh.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..part.mesh.num_indices, 0, 0..*grass_count);
                    }
                }
            }
        }

        // PASS 4: Crisp Hardware 2D HUD Overlay (1-6 Skill Bars, FPS, Options, Keybinds, 10-Page Books)
        if let Some(ref hbuf) = hud_vbuf {
            let mut hud_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("hud_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &swapchain_view,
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

fn upload_gltf_model(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    bgl: &wgpu::BindGroupLayout,
    asset: &GltfModelAsset,
) -> GpuGltfModel {
    let mut parts = Vec::with_capacity(asset.parts.len());
    for (idx, p) in asset.parts.iter().enumerate() {
        let mesh = GpuMesh::upload(device, &format!("gltf_part_{}", idx), &p.mesh);
        let a_view = upload_2d_texture(
            device,
            queue,
            "gltf_albedo",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            &p.albedo_rgba,
            p.tex_size,
            p.tex_size,
            true,
        );
        let n_view = upload_2d_texture(
            device,
            queue,
            "gltf_normal",
            wgpu::TextureFormat::Rgba8Unorm,
            &p.normal_rgba,
            p.tex_size,
            p.tex_size,
            true,
        );
        let mat_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gltf_part_bg"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&a_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&n_view) },
            ],
        });
        parts.push(GpuGltfPart { mesh, mat_bind_group });
    }
    GpuGltfModel { parts }
}

fn upload_2d_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    format: wgpu::TextureFormat,
    rgba: &[u8],
    width: u32,
    height: u32,
    with_mips: bool,
) -> wgpu::TextureView {
    let mips = if with_mips {
        pbr_assets::build_mip_chain(rgba, width, height)
    } else {
        vec![(width, height, rgba.to_vec())]
    };
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: mips.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, (mw, mh, bytes)) in mips.iter().enumerate() {
        queue.write_texture(
            wgpu::ImageCopyTexture {
                texture: &tex,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytes,
            wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(mw * 4),
                rows_per_image: Some(*mh),
            },
            wgpu::Extent3d { width: *mw, height: *mh, depth_or_array_layers: 1 },
        );
    }
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn upload_mipmapped_texture_array(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    format: wgpu::TextureFormat,
    layers: &[Vec<u8>],
    size: u32,
) -> wgpu::TextureView {
    let mip_count = (size as f32).log2().floor() as u32 + 1;
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: MATERIAL_LAYERS,
        },
        mip_level_count: mip_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    for (layer_idx, base_bytes) in layers.iter().enumerate() {
        let mips = pbr_assets::build_mip_chain(base_bytes, size, size);
        for (level, (mw, mh, bytes)) in mips.iter().enumerate() {
            queue.write_texture(
                wgpu::ImageCopyTexture {
                    texture: &tex,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: layer_idx as u32 },
                    aspect: wgpu::TextureAspect::All,
                },
                bytes,
                wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(mw * 4),
                    rows_per_image: Some(*mh),
                },
                wgpu::Extent3d { width: *mw, height: *mh, depth_or_array_layers: 1 },
            );
        }
    }

    tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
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
                uv: [x * 0.14, z * 0.14],
                local_tint: [1.0, 1.0, 1.0],
                mat_layer: 0.0,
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

fn day_night_atmosphere(hour: f32) -> (Vec3, Vec3, Vec3, Vec3, f32, f32) {
    let angle = ((hour - 6.0) / 24.0) * std::f32::consts::TAU;
    let sun_y = angle.sin();
    let sun_dir = Vec3::new(angle.cos() * 0.72, sun_y.max(0.16), 0.42).normalize();

    if sun_y > 0.25 {
        // Golden natural alpine daylight
        (
            sun_dir,
            Vec3::new(1.30, 1.22, 1.08),
            Vec3::new(0.18, 0.38, 0.70),
            Vec3::new(0.62, 0.74, 0.86),
            0.0,
            0.0,
        )
    } else if sun_y > -0.15 {
        // Photorealistic golden-hour sunset / sunrise
        let dusk_t = ((0.25 - sun_y) / 0.40).clamp(0.0, 1.0);
        (
            sun_dir,
            Vec3::new(1.45, 0.72, 0.36),
            Vec3::new(0.20, 0.18, 0.36),
            Vec3::new(0.78, 0.44, 0.28),
            dusk_t * 0.22,
            1.0,
        )
    } else {
        // Deep moonlit starry night
        (
            Vec3::new(-0.32, 0.68, -0.45).normalize(),
            Vec3::new(0.30, 0.42, 0.70),
            Vec3::new(0.02, 0.03, 0.08),
            Vec3::new(0.06, 0.09, 0.16),
            1.0,
            0.4,
        )
    }
}

fn create_msaa_color_view(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("msaa_4x_color"),
        size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: MSAA_SAMPLES,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

fn create_depth_view(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    samples: u32,
) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("depth_tex"),
        size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: samples,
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
    fn obj_loader_and_photo_pbr_pipeline_work() {
        let tmp = std::env::temp_dir().join("forge_test_tower.obj");
        let obj = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nvn 0 0 1\nf 1//1 2//1 3//1 4//1\n";
        std::fs::write(&tmp, obj).unwrap();
        let mesh = meshes::load_obj_file(&tmp).expect("parse quad obj");
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(mesh.indices.len(), 6);

        let mips = pbr_assets::build_mip_chain(&vec![128u8; 16 * 16 * 4], 16, 16);
        assert_eq!(mips.len(), 5); // 16 -> 8 -> 4 -> 2 -> 1
    }
}
