//! High-Detail Smooth-Shaded Procedural Medieval 3D Meshes (Cylinders, Cones, Spheres,
//! Rounded Gothic Towers, Shingled Gabled Houses, Organic Pine Boughs & Articulated Knights)
//! with Full UVs & Material Layer Indices for 512x512 PBR Normal/Albedo Sampling.

use crate::pbr_assets::{
    MAT_ALPINE_ROCK, MAT_CASTLE_STONE, MAT_FORGED_METAL, MAT_GRASS, MAT_PINE_FOLIAGE,
    MAT_TIMBER_SLATE,
};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::f32::consts::TAU;
use std::path::Path;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub local_tint: [f32; 3],
    pub mat_layer: f32,
}

pub struct MeshData {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
}

impl Default for MeshData {
    fn default() -> Self {
        Self::new()
    }
}

impl MeshData {
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
        }
    }

    pub fn push_box(&mut self, center: Vec3, size: Vec3, tint: [f32; 3], mat: u32, uv_scale: f32) {
        let h = size * 0.5;
        let faces: [([f32; 3], [[f32; 3]; 4], [[f32; 2]; 4]); 6] = [
            (
                [0.0, 0.0, 1.0],
                [[-h.x, -h.y, h.z], [h.x, -h.y, h.z], [h.x, h.y, h.z], [-h.x, h.y, h.z]],
                [[0.0, size.y], [size.x, size.y], [size.x, 0.0], [0.0, 0.0]],
            ),
            (
                [0.0, 0.0, -1.0],
                [[h.x, -h.y, -h.z], [-h.x, -h.y, -h.z], [-h.x, h.y, -h.z], [h.x, h.y, -h.z]],
                [[0.0, size.y], [size.x, size.y], [size.x, 0.0], [0.0, 0.0]],
            ),
            (
                [0.0, 1.0, 0.0],
                [[-h.x, h.y, h.z], [h.x, h.y, h.z], [h.x, h.y, -h.z], [-h.x, h.y, -h.z]],
                [[0.0, size.z], [size.x, size.z], [size.x, 0.0], [0.0, 0.0]],
            ),
            (
                [0.0, -1.0, 0.0],
                [[-h.x, -h.y, -h.z], [h.x, -h.y, -h.z], [h.x, -h.y, h.z], [-h.x, -h.y, h.z]],
                [[0.0, size.z], [size.x, size.z], [size.x, 0.0], [0.0, 0.0]],
            ),
            (
                [1.0, 0.0, 0.0],
                [[h.x, -h.y, h.z], [h.x, -h.y, -h.z], [h.x, h.y, -h.z], [h.x, h.y, h.z]],
                [[0.0, size.y], [size.z, size.y], [size.z, 0.0], [0.0, 0.0]],
            ),
            (
                [-1.0, 0.0, 0.0],
                [[-h.x, -h.y, -h.z], [-h.x, -h.y, h.z], [-h.x, h.y, h.z], [-h.x, h.y, -h.z]],
                [[0.0, size.y], [size.z, size.y], [size.z, 0.0], [0.0, 0.0]],
            ),
        ];

        for (normal, corners, uvs) in faces {
            let base = self.vertices.len() as u32;
            for i in 0..4 {
                self.vertices.push(MeshVertex {
                    position: [
                        center.x + corners[i][0],
                        center.y + corners[i][1],
                        center.z + corners[i][2],
                    ],
                    normal,
                    uv: [uvs[i][0] * uv_scale, uvs[i][1] * uv_scale],
                    local_tint: tint,
                    mat_layer: mat as f32,
                });
            }
            self.indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    /// Smooth-shaded tapered cylinder (used for rounded castle towers, limbs, tree trunks, columns).
    #[allow(clippy::too_many_arguments)]
    pub fn push_cylinder(
        &mut self,
        base_center: Vec3,
        r_bottom: f32,
        r_top: f32,
        height: f32,
        segments: u32,
        tint: [f32; 3],
        mat: u32,
        uv_repeat: f32,
    ) {
        let base_idx = self.vertices.len() as u32;
        let slope_y = (r_bottom - r_top) / height.max(0.001);

        for i in 0..=segments {
            let t = i as f32 / segments as f32;
            let ang = t * TAU;
            let (s, c) = ang.sin_cos();
            let n = Vec3::new(c, slope_y, s).normalize().to_array();

            self.vertices.push(MeshVertex {
                position: [
                    base_center.x + c * r_bottom,
                    base_center.y,
                    base_center.z + s * r_bottom,
                ],
                normal: n,
                uv: [t * uv_repeat * 2.0, height * uv_repeat],
                local_tint: tint,
                mat_layer: mat as f32,
            });
            self.vertices.push(MeshVertex {
                position: [
                    base_center.x + c * r_top,
                    base_center.y + height,
                    base_center.z + s * r_top,
                ],
                normal: n,
                uv: [t * uv_repeat * 2.0, 0.0],
                local_tint: tint,
                mat_layer: mat as f32,
            });
        }

        for i in 0..segments {
            let i0 = base_idx + i * 2;
            let i1 = i0 + 1;
            let i2 = i0 + 2;
            let i3 = i0 + 3;
            self.indices.extend_from_slice(&[i0, i1, i2, i2, i1, i3]);
        }

        // Top cap if open radius > 0
        if r_top > 0.002 {
            let cap_center = self.vertices.len() as u32;
            self.vertices.push(MeshVertex {
                position: [base_center.x, base_center.y + height, base_center.z],
                normal: [0.0, 1.0, 0.0],
                uv: [0.5, 0.5],
                local_tint: tint,
                mat_layer: mat as f32,
            });
            for i in 0..=segments {
                let ang = (i as f32 / segments as f32) * TAU;
                let (s, c) = ang.sin_cos();
                self.vertices.push(MeshVertex {
                    position: [
                        base_center.x + c * r_top,
                        base_center.y + height,
                        base_center.z + s * r_top,
                    ],
                    normal: [0.0, 1.0, 0.0],
                    uv: [0.5 + c * 0.5, 0.5 + s * 0.5],
                    local_tint: tint,
                    mat_layer: mat as f32,
                });
            }
            for i in 0..segments {
                self.indices
                    .extend_from_slice(&[cap_center, cap_center + 2 + i, cap_center + 1 + i]);
            }
        }
    }

    /// Smooth conical roof or conifer foliage bough.
    #[allow(clippy::too_many_arguments)]
    pub fn push_cone(
        &mut self,
        base_center: Vec3,
        radius: f32,
        height: f32,
        segments: u32,
        tint: [f32; 3],
        mat: u32,
        uv_repeat: f32,
    ) {
        self.push_cylinder(base_center, radius, 0.002, height, segments, tint, mat, uv_repeat);
    }

    /// Smooth UV sphere (used for helms/heads, sculpted shoulders, organic rocks, domes).
    pub fn push_sphere(
        &mut self,
        center: Vec3,
        radii: Vec3,
        stacks: u32,
        slices: u32,
        tint: [f32; 3],
        mat: u32,
    ) {
        let base_idx = self.vertices.len() as u32;
        for st in 0..=stacks {
            let v = st as f32 / stacks as f32;
            let phi = v * std::f32::consts::PI;
            let sp = phi.sin();
            let cp = phi.cos();
            for sl in 0..=slices {
                let u = sl as f32 / slices as f32;
                let theta = u * TAU;
                let (st_a, ct_a) = theta.sin_cos();
                let dir = Vec3::new(sp * ct_a, cp, sp * st_a);
                let pos = center + dir * radii;
                let n = Vec3::new(dir.x / radii.x.max(0.01), dir.y / radii.y.max(0.01), dir.z / radii.z.max(0.01))
                    .normalize()
                    .to_array();
                self.vertices.push(MeshVertex {
                    position: pos.to_array(),
                    normal: n,
                    uv: [u * 2.0, v * 2.0],
                    local_tint: tint,
                    mat_layer: mat as f32,
                });
            }
        }
        let stride = slices + 1;
        for st in 0..stacks {
            for sl in 0..slices {
                let a = base_idx + st * stride + sl;
                let b = a + 1;
                let c = a + stride;
                let d = c + 1;
                self.indices.extend_from_slice(&[a, b, c, b, d, c]);
            }
        }
    }

    fn push_quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, tint: [f32; 3], mat: u32, uv_s: f32) {
        let n = (b - a).cross(c - a).normalize_or_zero().to_array();
        let base = self.vertices.len() as u32;
        let uvs = [[0.0, uv_s], [uv_s, uv_s], [uv_s, 0.0], [0.0, 0.0]];
        for (i, p) in [a, b, c, d].into_iter().enumerate() {
            self.vertices.push(MeshVertex {
                position: p.to_array(),
                normal: n,
                uv: uvs[i],
                local_tint: tint,
                mat_layer: mat as f32,
            });
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    fn push_tri(&mut self, a: Vec3, b: Vec3, c: Vec3, tint: [f32; 3], mat: u32) {
        let n = (b - a).cross(c - a).normalize_or_zero().to_array();
        let base = self.vertices.len() as u32;
        let uvs = [[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]];
        for (i, p) in [a, b, c].into_iter().enumerate() {
            self.vertices.push(MeshVertex {
                position: p.to_array(),
                normal: n,
                uv: uvs[i],
                local_tint: tint,
                mat_layer: mat as f32,
            });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    fn push_gable_roof(&mut self, base_center: Vec3, width: f32, depth: f32, height: f32, tint: [f32; 3]) {
        let hw = width * 0.5;
        let hd = depth * 0.5;
        let fl = base_center + Vec3::new(-hw, 0.0, hd);
        let fr = base_center + Vec3::new(hw, 0.0, hd);
        let br = base_center + Vec3::new(hw, 0.0, -hd);
        let bl = base_center + Vec3::new(-hw, 0.0, -hd);
        let rf = base_center + Vec3::new(0.0, height, hd);
        let rb = base_center + Vec3::new(0.0, height, -hd);

        self.push_quad(bl, fl, rf, rb, tint, MAT_TIMBER_SLATE, 2.2);
        self.push_quad(fr, br, rb, rf, tint, MAT_TIMBER_SLATE, 2.2);
        self.push_tri(fl, fr, rf, [0.95, 0.90, 0.80], MAT_CASTLE_STONE);
        self.push_tri(br, bl, rb, [0.95, 0.90, 0.80], MAT_CASTLE_STONE);
    }
}

pub fn unit_cube_mesh() -> MeshData {
    let mut m = MeshData::new();
    m.push_box(Vec3::ZERO, Vec3::ONE, [1.0, 1.0, 1.0], MAT_CASTLE_STONE, 4.0);
    m
}

/// Medieval timber-and-stone house / tavern with stone foundation, timber columns, shingled roof & warm glow.
pub fn medieval_house_mesh(is_tavern: bool) -> MeshData {
    let mut m = MeshData::new();
    // Carved stone base foundation
    m.push_box(Vec3::new(0.0, -0.36, 0.0), Vec3::new(0.98, 0.28, 0.96), [0.92, 0.90, 0.86], MAT_CASTLE_STONE, 2.4);
    // Warm plaster upper story
    m.push_box(Vec3::new(0.0, -0.04, 0.0), Vec3::new(0.92, 0.38, 0.90), [1.05, 0.99, 0.90], MAT_CASTLE_STONE, 1.6);
    // Corner dark timber beams
    for (bx, bz) in [(-0.46, -0.45), (0.46, -0.45), (-0.46, 0.45), (0.46, 0.45)] {
        m.push_box(Vec3::new(bx, -0.04, bz), Vec3::new(0.07, 0.42, 0.07), [0.50, 0.36, 0.24], MAT_TIMBER_SLATE, 1.5);
    }
    // Shingled pitched roof
    let roof_tint = if is_tavern { [0.85, 0.44, 0.32] } else { [0.64, 0.68, 0.76] };
    m.push_gable_roof(Vec3::new(0.0, 0.14, 0.0), 1.10, 1.04, 0.38, roof_tint);
    // Stone chimney
    m.push_box(Vec3::new(0.28, 0.36, -0.22), Vec3::new(0.14, 0.34, 0.14), [0.85, 0.83, 0.80], MAT_CASTLE_STONE, 3.0);
    // Recessed oak door + glowing warm tavern windows
    m.push_box(Vec3::new(0.0, -0.30, 0.48), Vec3::new(0.20, 0.36, 0.06), [0.56, 0.34, 0.20], MAT_TIMBER_SLATE, 2.0);
    m.push_box(Vec3::new(-0.28, -0.02, 0.46), Vec3::new(0.14, 0.15, 0.05), [1.45, 1.10, 0.52], MAT_FORGED_METAL, 1.0);
    m.push_box(Vec3::new(0.28, -0.02, 0.46), Vec3::new(0.14, 0.15, 0.05), [1.45, 1.10, 0.52], MAT_FORGED_METAL, 1.0);
    m
}

/// Lineage 2 x Lord of the Rings Gothic Citadel with 20-segment ROUNDED watchtowers, conical spires & battlements.
pub fn gothic_castle_mesh() -> MeshData {
    let mut m = MeshData::new();
    // Outer ashlar curtain walls
    m.push_box(Vec3::new(0.0, -0.32, 0.0), Vec3::new(0.98, 0.36, 0.98), [1.0, 0.98, 0.94], MAT_CASTLE_STONE, 4.0);
    // Inner keep tier
    m.push_box(Vec3::new(0.0, -0.02, 0.0), Vec3::new(0.58, 0.44, 0.58), [1.05, 1.03, 0.98], MAT_CASTLE_STONE, 3.5);
    // Soaring rounded central bell-keep spire + gilded bronze conical roof
    m.push_cylinder(Vec3::new(0.0, 0.14, 0.0), 0.19, 0.16, 0.32, 20, [1.08, 1.05, 1.0], MAT_CASTLE_STONE, 2.5);
    m.push_cone(Vec3::new(0.0, 0.46, 0.0), 0.23, 0.30, 20, [1.10, 0.88, 0.42], MAT_FORGED_METAL, 2.0);
    // 4 tall ROUNDED corner towers with conical blue-slate gothic roofs!
    for (cx, cz) in [(-0.46, -0.46), (0.46, -0.46), (-0.46, 0.46), (0.46, 0.46)] {
        m.push_cylinder(Vec3::new(cx, -0.50, cz), 0.15, 0.13, 0.82, 18, [1.02, 1.0, 0.95], MAT_CASTLE_STONE, 2.6);
        m.push_cone(Vec3::new(cx, 0.32, cz), 0.18, 0.24, 18, [0.56, 0.62, 0.78], MAT_TIMBER_SLATE, 2.2);
    }
    // Battlement merlons along the front curtain wall
    for i in -3..=3 {
        m.push_box(
            Vec3::new(i as f32 * 0.11, -0.11, 0.48),
            Vec3::new(0.06, 0.07, 0.06),
            [1.05, 1.03, 0.98],
            MAT_CASTLE_STONE,
            2.0,
        );
    }
    // Iron-bound grand portcullis gate (+Z)
    m.push_box(Vec3::new(0.0, -0.36, 0.50), Vec3::new(0.24, 0.28, 0.06), [0.32, 0.28, 0.26], MAT_FORGED_METAL, 2.0);
    m
}

/// Sculpted smooth-shaded medieval knight/adventurer (cylindrical limbs, rounded helm, pauldrons, cloak & blade).
pub fn humanoid_mesh() -> MeshData {
    let mut m = MeshData::new();
    // Rounded greaves / legs
    m.push_cylinder(Vec3::new(-0.14, -0.50, 0.0), 0.10, 0.11, 0.42, 12, [0.62, 0.58, 0.54], MAT_FORGED_METAL, 1.5);
    m.push_cylinder(Vec3::new(0.14, -0.50, 0.0), 0.10, 0.11, 0.42, 12, [0.62, 0.58, 0.54], MAT_FORGED_METAL, 1.5);
    // Tapered armored torso / tunic
    m.push_cylinder(Vec3::new(0.0, -0.10, 0.0), 0.21, 0.27, 0.42, 16, [1.0, 1.0, 1.0], MAT_FORGED_METAL, 1.8);
    // Rounded pauldrons & cylindrical arms
    m.push_sphere(Vec3::new(-0.32, 0.25, 0.0), Vec3::new(0.13, 0.11, 0.13), 8, 12, [0.95, 0.95, 0.98], MAT_FORGED_METAL);
    m.push_sphere(Vec3::new(0.32, 0.25, 0.0), Vec3::new(0.13, 0.11, 0.13), 8, 12, [0.95, 0.95, 0.98], MAT_FORGED_METAL);
    m.push_cylinder(Vec3::new(-0.34, -0.08, 0.0), 0.07, 0.09, 0.32, 10, [0.86, 0.86, 0.90], MAT_FORGED_METAL, 1.2);
    m.push_cylinder(Vec3::new(0.34, -0.08, 0.0), 0.07, 0.09, 0.32, 10, [0.86, 0.86, 0.90], MAT_FORGED_METAL, 1.2);
    // Flowing cloak drape down back (+Z)
    m.push_box(Vec3::new(0.0, -0.02, 0.20), Vec3::new(0.46, 0.64, 0.05), [0.82, 0.24, 0.22], MAT_TIMBER_SLATE, 1.2);
    // Sculpted rounded head / helm
    m.push_sphere(Vec3::new(0.0, 0.44, 0.0), Vec3::new(0.16, 0.17, 0.17), 10, 14, [0.98, 0.88, 0.78], MAT_CASTLE_STONE);
    // Forged steel blade / weapon in right hand
    m.push_box(Vec3::new(0.42, 0.02, -0.26), Vec3::new(0.05, 0.09, 0.78), [1.15, 1.18, 1.24], MAT_FORGED_METAL, 1.5);
    m
}

/// Weathered 5,000-year ancient monument statue with stepped stone plinth & sculpted robed warlord.
pub fn ancient_statue_mesh() -> MeshData {
    let mut m = MeshData::new();
    m.push_box(Vec3::new(0.0, -0.44, 0.0), Vec3::new(1.0, 0.12, 1.0), [0.88, 0.88, 0.86], MAT_CASTLE_STONE, 2.0);
    m.push_cylinder(Vec3::new(0.0, -0.38, 0.0), 0.42, 0.36, 0.24, 16, [0.94, 0.94, 0.92], MAT_CASTLE_STONE, 2.0);
    m.push_cylinder(Vec3::new(0.0, -0.14, 0.0), 0.26, 0.22, 0.48, 16, [1.0, 0.99, 0.96], MAT_CASTLE_STONE, 2.0);
    m.push_sphere(Vec3::new(0.0, 0.42, 0.0), Vec3::new(0.14, 0.15, 0.14), 10, 14, [1.02, 1.0, 0.96], MAT_CASTLE_STONE);
    m.push_cylinder(Vec3::new(0.28, -0.10, 0.08), 0.04, 0.04, 0.56, 10, [0.95, 0.88, 0.68], MAT_FORGED_METAL, 1.5);
    m
}

/// Organic multi-tiered highland evergreen pine (smooth bark trunk + 4 rounded conical needle boughs).
pub fn pine_tree_mesh() -> MeshData {
    let mut m = MeshData::new();
    m.push_cylinder(Vec3::new(0.0, -0.50, 0.0), 0.13, 0.08, 0.44, 12, [0.64, 0.44, 0.28], MAT_TIMBER_SLATE, 2.0);
    m.push_cone(Vec3::new(0.0, -0.24, 0.0), 0.52, 0.38, 14, [0.82, 0.94, 0.80], MAT_PINE_FOLIAGE, 2.2);
    m.push_cone(Vec3::new(0.0, -0.02, 0.0), 0.42, 0.34, 14, [0.88, 1.0, 0.84], MAT_PINE_FOLIAGE, 2.0);
    m.push_cone(Vec3::new(0.0, 0.18, 0.0), 0.30, 0.30, 14, [0.94, 1.06, 0.88], MAT_PINE_FOLIAGE, 1.8);
    m.push_cone(Vec3::new(0.0, 0.35, 0.0), 0.17, 0.24, 12, [1.0, 1.10, 0.92], MAT_PINE_FOLIAGE, 1.5);
    m
}

/// Banded iron-and-gold Physical Safe / Vault strongbox with curved vaulted crown.
pub fn physical_safe_mesh() -> MeshData {
    let mut m = MeshData::new();
    m.push_box(Vec3::new(0.0, -0.12, 0.0), Vec3::new(0.94, 0.66, 0.82), [0.95, 0.88, 0.72], MAT_FORGED_METAL, 2.0);
    m.push_box(Vec3::new(0.0, 0.28, 0.0), Vec3::new(0.84, 0.18, 0.70), [1.10, 0.96, 0.50], MAT_FORGED_METAL, 2.0);
    m.push_box(Vec3::new(0.0, -0.04, 0.43), Vec3::new(0.22, 0.28, 0.08), [1.25, 1.04, 0.36], MAT_FORGED_METAL, 1.0);
    m.push_box(Vec3::new(-0.34, -0.04, 0.0), Vec3::new(0.08, 0.78, 0.86), [0.42, 0.44, 0.48], MAT_FORGED_METAL, 1.5);
    m.push_box(Vec3::new(0.34, -0.04, 0.0), Vec3::new(0.08, 0.78, 0.86), [0.42, 0.44, 0.48], MAT_FORGED_METAL, 1.5);
    m
}

/// Sculpted granite boulder cluster laced with shimmering metallic iron/gold ore seams.
pub fn ore_vein_mesh() -> MeshData {
    let mut m = MeshData::new();
    m.push_sphere(Vec3::new(-0.10, -0.08, 0.05), Vec3::new(0.46, 0.42, 0.44), 8, 12, [0.92, 0.94, 1.0], MAT_ALPINE_ROCK);
    m.push_sphere(Vec3::new(0.26, -0.16, -0.14), Vec3::new(0.32, 0.30, 0.30), 7, 10, [0.82, 0.84, 0.92], MAT_ALPINE_ROCK);
    m.push_box(Vec3::new(0.10, 0.14, 0.24), Vec3::new(0.20, 0.26, 0.18), [1.25, 0.98, 0.42], MAT_FORGED_METAL, 1.0);
    m.push_box(Vec3::new(-0.22, 0.04, -0.18), Vec3::new(0.18, 0.22, 0.18), [1.05, 1.10, 1.25], MAT_FORGED_METAL, 1.0);
    m
}

/// Clean Wavefront `.obj` 3D model loader for custom Blender models.
pub fn load_obj_file(path: &Path) -> Result<MeshData, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut mesh = MeshData::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        match parts.as_slice() {
            ["v", x, y, z, ..] => {
                if let (Ok(x), Ok(y), Ok(z)) = (x.parse(), y.parse(), z.parse()) {
                    positions.push([x, y, z]);
                }
            }
            ["vn", x, y, z, ..] => {
                if let (Ok(x), Ok(y), Ok(z)) = (x.parse(), y.parse(), z.parse()) {
                    normals.push([x, y, z]);
                }
            }
            ["f", rest @ ..] if rest.len() >= 3 => {
                let mut face_verts = Vec::with_capacity(rest.len());
                for token in rest {
                    let segs: Vec<&str> = token.split('/').collect();
                    let vi: usize = segs
                        .first()
                        .and_then(|s| s.parse::<usize>().ok())
                        .ok_or_else(|| format!("invalid OBJ vertex index: {}", token))?;
                    let ni: Option<usize> = segs.get(2).and_then(|s| s.parse::<usize>().ok());
                    let pos = *positions
                        .get(vi.saturating_sub(1))
                        .ok_or_else(|| "OBJ vertex index out of bounds".to_string())?;
                    let norm = ni
                        .and_then(|idx| normals.get(idx.saturating_sub(1)).copied())
                        .unwrap_or([0.0, 1.0, 0.0]);
                    face_verts.push((pos, norm));
                }
                for i in 1..(face_verts.len() - 1) {
                    let base = mesh.vertices.len() as u32;
                    for (pos, normal) in [face_verts[0], face_verts[i], face_verts[i + 1]] {
                        mesh.vertices.push(MeshVertex {
                            position: pos,
                            normal,
                            uv: [pos[0], pos[2]],
                            local_tint: [1.0, 1.0, 1.0],
                            mat_layer: MAT_CASTLE_STONE as f32,
                        });
                    }
                    mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
                }
            }
            _ => {}
        }
    }
    let _ = MAT_GRASS;
    Ok(mesh)
}
