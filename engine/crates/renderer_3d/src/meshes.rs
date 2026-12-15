//! Procedural Medieval 3D Meshes & Wavefront `.obj` Loader (Zero External Dependencies).
//!
//! Provides distinctive, readable Lineage 2 x Lord of the Rings silhouettes on GPU:
//!   - Tiered Gothic Castle Citadel (walls, 4 corner towers, peaked central spire)
//!   - Gabled Medieval Tavern & Stone Houses (stone base, pitched roof, chimney)
//!   - Articulated Medieval Humanoid (head, torso, limbs + weapon/pickaxe)
//!   - Monumental Ancient Statue (stepped pedestal + sculpted robed figure)
//!   - Layered Highland Pine Tree (trunk + 3 conical foliage tiers)
//!   - Banded Domed Physical Safe / Treasury Strongbox
//!   - Faceted Crystal-Streaked Ore Vein Cluster
//!   - Plus a clean `.obj` loader so custom Blender models drop straight into `game_data/models/`.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use std::path::Path;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// Local tint multiplier so a single mesh can have stone walls + dark slate roof + warm window trim!
    pub local_tint: [f32; 3],
}

pub struct MeshData {
    pub vertices: Vec<MeshVertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    pub fn new() -> Self {
        Self {
            vertices: Vec::new(),
            indices: Vec::new(),
        }
    }

    fn push_box(&mut self, center: Vec3, size: Vec3, tint: [f32; 3]) {
        let h = size * 0.5;
        let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
            (
                [0.0, 0.0, 1.0],
                [
                    [-h.x, -h.y, h.z],
                    [h.x, -h.y, h.z],
                    [h.x, h.y, h.z],
                    [-h.x, h.y, h.z],
                ],
            ),
            (
                [0.0, 0.0, -1.0],
                [
                    [h.x, -h.y, -h.z],
                    [-h.x, -h.y, -h.z],
                    [-h.x, h.y, -h.z],
                    [h.x, h.y, -h.z],
                ],
            ),
            (
                [0.0, 1.0, 0.0],
                [
                    [-h.x, h.y, h.z],
                    [h.x, h.y, h.z],
                    [h.x, h.y, -h.z],
                    [-h.x, h.y, -h.z],
                ],
            ),
            (
                [0.0, -1.0, 0.0],
                [
                    [-h.x, -h.y, -h.z],
                    [h.x, -h.y, -h.z],
                    [h.x, -h.y, h.z],
                    [-h.x, -h.y, h.z],
                ],
            ),
            (
                [1.0, 0.0, 0.0],
                [
                    [h.x, -h.y, h.z],
                    [h.x, -h.y, -h.z],
                    [h.x, h.y, -h.z],
                    [h.x, h.y, h.z],
                ],
            ),
            (
                [-1.0, 0.0, 0.0],
                [
                    [-h.x, -h.y, -h.z],
                    [-h.x, -h.y, h.z],
                    [-h.x, h.y, h.z],
                    [-h.x, h.y, -h.z],
                ],
            ),
        ];

        for (normal, corners) in faces {
            let base = self.vertices.len() as u32;
            for c in corners {
                self.vertices.push(MeshVertex {
                    position: [center.x + c[0], center.y + c[1], center.z + c[2]],
                    normal,
                    local_tint: tint,
                });
            }
            self.indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    fn push_pyramid(&mut self, base_center: Vec3, width: f32, depth: f32, height: f32, tint: [f32; 3]) {
        let hw = width * 0.5;
        let hd = depth * 0.5;
        let apex = base_center + Vec3::new(0.0, height, 0.0);
        let c0 = base_center + Vec3::new(-hw, 0.0, hd);
        let c1 = base_center + Vec3::new(hw, 0.0, hd);
        let c2 = base_center + Vec3::new(hw, 0.0, -hd);
        let c3 = base_center + Vec3::new(-hw, 0.0, -hd);

        for (a, b) in [(c0, c1), (c1, c2), (c2, c3), (c3, c0)] {
            let n = (b - a).cross(apex - a).normalize_or_zero().to_array();
            let base = self.vertices.len() as u32;
            for p in [a, b, apex] {
                self.vertices.push(MeshVertex {
                    position: p.to_array(),
                    normal: n,
                    local_tint: tint,
                });
            }
            self.indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
    }

    /// Gabled pitched roof along Z axis.
    fn push_gable_roof(&mut self, base_center: Vec3, width: f32, depth: f32, height: f32, tint: [f32; 3]) {
        let hw = width * 0.5;
        let hd = depth * 0.5;
        let fl = base_center + Vec3::new(-hw, 0.0, hd);
        let fr = base_center + Vec3::new(hw, 0.0, hd);
        let br = base_center + Vec3::new(hw, 0.0, -hd);
        let bl = base_center + Vec3::new(-hw, 0.0, -hd);
        let rf = base_center + Vec3::new(0.0, height, hd);
        let rb = base_center + Vec3::new(0.0, height, -hd);

        // Left slope quad
        self.push_quad(bl, fl, rf, rb, tint);
        // Right slope quad
        self.push_quad(fr, br, rb, rf, tint);
        // Front & back gable triangles
        self.push_tri(fl, fr, rf, [0.95, 0.90, 0.82]);
        self.push_tri(br, bl, rb, [0.95, 0.90, 0.82]);
    }

    fn push_quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, tint: [f32; 3]) {
        let n = (b - a).cross(c - a).normalize_or_zero().to_array();
        let base = self.vertices.len() as u32;
        for p in [a, b, c, d] {
            self.vertices.push(MeshVertex {
                position: p.to_array(),
                normal: n,
                local_tint: tint,
            });
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    fn push_tri(&mut self, a: Vec3, b: Vec3, c: Vec3, tint: [f32; 3]) {
        let n = (b - a).cross(c - a).normalize_or_zero().to_array();
        let base = self.vertices.len() as u32;
        for p in [a, b, c] {
            self.vertices.push(MeshVertex {
                position: p.to_array(),
                normal: n,
                local_tint: tint,
            });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }
}

pub fn unit_cube_mesh() -> MeshData {
    let mut m = MeshData::new();
    m.push_box(Vec3::ZERO, Vec3::ONE, [1.0, 1.0, 1.0]);
    m
}

/// Medieval timber-and-stone house / tavern with pitched roof, doorway & chimney (normalized ~1x1x1).
pub fn medieval_house_mesh(is_tavern: bool) -> MeshData {
    let mut m = MeshData::new();
    // Heavy stone foundation + lower walls
    m.push_box(Vec3::new(0.0, -0.36, 0.0), Vec3::new(0.96, 0.28, 0.94), [0.76, 0.75, 0.74]);
    // Timber & plaster upper story
    m.push_box(Vec3::new(0.0, -0.04, 0.0), Vec3::new(0.92, 0.38, 0.90), [1.0, 0.96, 0.90]);
    // Pitched roof (terracotta warm slate for Tavern, weathered slate for houses)
    let roof_tint = if is_tavern {
        [0.72, 0.34, 0.24]
    } else {
        [0.44, 0.46, 0.52]
    };
    m.push_gable_roof(Vec3::new(0.0, 0.14, 0.0), 1.08, 1.02, 0.38, roof_tint);
    // Stone chimney
    m.push_box(Vec3::new(0.28, 0.36, -0.22), Vec3::new(0.14, 0.32, 0.14), [0.58, 0.56, 0.54]);
    // Warm timber door + glowing amber windows on front (+Z)
    m.push_box(Vec3::new(0.0, -0.30, 0.48), Vec3::new(0.20, 0.36, 0.06), [0.42, 0.26, 0.16]);
    m.push_box(Vec3::new(-0.28, -0.02, 0.46), Vec3::new(0.14, 0.14, 0.05), [1.15, 0.92, 0.48]);
    m.push_box(Vec3::new(0.28, -0.02, 0.46), Vec3::new(0.14, 0.14, 0.05), [1.15, 0.92, 0.48]);
    m
}

/// Lineage 2 x Lord of the Rings tiered gothic Castle Citadel (normalized ~1x1x1).
pub fn gothic_castle_mesh() -> MeshData {
    let mut m = MeshData::new();
    // Outer curtain fortress base
    m.push_box(Vec3::new(0.0, -0.32, 0.0), Vec3::new(1.0, 0.36, 1.0), [0.88, 0.87, 0.84]);
    // Inner keep tier
    m.push_box(Vec3::new(0.0, -0.02, 0.0), Vec3::new(0.62, 0.46, 0.62), [0.96, 0.95, 0.92]);
    // Central bell-spire + gilded bronze pointed roof
    m.push_box(Vec3::new(0.0, 0.24, 0.0), Vec3::new(0.28, 0.32, 0.28), [1.0, 0.98, 0.95]);
    m.push_pyramid(Vec3::new(0.0, 0.40, 0.0), 0.34, 0.34, 0.26, [0.88, 0.72, 0.34]);
    // 4 soaring corner watch-towers with peaked gothic roofs
    for (cx, cz) in [(-0.44, -0.44), (0.44, -0.44), (-0.44, 0.44), (0.44, 0.44)] {
        m.push_box(Vec3::new(cx, -0.10, cz), Vec3::new(0.22, 0.78, 0.22), [0.92, 0.90, 0.86]);
        m.push_pyramid(Vec3::new(cx, 0.29, cz), 0.28, 0.28, 0.20, [0.46, 0.50, 0.60]);
    }
    // Grand siege archway gate (+Z)
    m.push_box(Vec3::new(0.0, -0.36, 0.51), Vec3::new(0.24, 0.26, 0.06), [0.22, 0.18, 0.16]);
    m
}

/// Articulated medieval humanoid silhouette (boots, tunic/armor, shoulders, head, carried blade/tool).
pub fn humanoid_mesh() -> MeshData {
    let mut m = MeshData::new();
    // Legs
    m.push_box(Vec3::new(-0.16, -0.30, 0.0), Vec3::new(0.22, 0.40, 0.24), [0.55, 0.52, 0.48]);
    m.push_box(Vec3::new(0.16, -0.30, 0.0), Vec3::new(0.22, 0.40, 0.24), [0.55, 0.52, 0.48]);
    // Armored torso / uniform coat
    m.push_box(Vec3::new(0.0, 0.06, 0.0), Vec3::new(0.58, 0.42, 0.34), [1.0, 1.0, 1.0]);
    // Pauldrons / arms
    m.push_box(Vec3::new(-0.38, 0.06, 0.0), Vec3::new(0.18, 0.38, 0.22), [0.88, 0.88, 0.90]);
    m.push_box(Vec3::new(0.38, 0.06, 0.0), Vec3::new(0.18, 0.38, 0.22), [0.88, 0.88, 0.90]);
    // Head / helm
    m.push_box(Vec3::new(0.0, 0.39, 0.0), Vec3::new(0.30, 0.22, 0.28), [0.96, 0.86, 0.76]);
    // Carried weapon/tool on right hand (longsword / pickaxe silhouette)
    m.push_box(Vec3::new(0.46, 0.02, -0.22), Vec3::new(0.08, 0.10, 0.72), [0.82, 0.84, 0.90]);
    m
}

/// Weathered 5,000-year-old ancient monument statue on stepped stone pedestal.
pub fn ancient_statue_mesh() -> MeshData {
    let mut m = MeshData::new();
    // Stepped plinth
    m.push_box(Vec3::new(0.0, -0.43, 0.0), Vec3::new(1.0, 0.14, 1.0), [0.76, 0.76, 0.74]);
    m.push_box(Vec3::new(0.0, -0.26, 0.0), Vec3::new(0.72, 0.22, 0.72), [0.84, 0.84, 0.82]);
    // Sculpted robed warlord / smith figure holding anvil-blade
    m.push_box(Vec3::new(0.0, 0.08, 0.0), Vec3::new(0.46, 0.48, 0.38), [0.96, 0.95, 0.92]);
    m.push_box(Vec3::new(0.0, 0.41, 0.0), Vec3::new(0.24, 0.18, 0.24), [1.0, 0.99, 0.96]);
    m.push_box(Vec3::new(0.30, 0.14, 0.12), Vec3::new(0.10, 0.52, 0.10), [0.90, 0.86, 0.72]);
    m
}

/// Layered highland pine / cypress tree (LOTR mountain & valley foliage).
pub fn pine_tree_mesh() -> MeshData {
    let mut m = MeshData::new();
    // Wooden trunk
    m.push_box(Vec3::new(0.0, -0.35, 0.0), Vec3::new(0.22, 0.34, 0.22), [0.46, 0.30, 0.18]);
    // Three stacked needle-bough pyramids
    m.push_pyramid(Vec3::new(0.0, -0.22, 0.0), 1.0, 1.0, 0.42, [0.22, 0.44, 0.22]);
    m.push_pyramid(Vec3::new(0.0, 0.02, 0.0), 0.78, 0.78, 0.38, [0.25, 0.50, 0.25]);
    m.push_pyramid(Vec3::new(0.0, 0.24, 0.0), 0.52, 0.52, 0.34, [0.29, 0.56, 0.29]);
    m
}

/// Banded iron-and-gold Physical Safe / Treasury Strongbox (scales visually with stored wealth).
pub fn physical_safe_mesh() -> MeshData {
    let mut m = MeshData::new();
    // Main iron-clad chest body
    m.push_box(Vec3::new(0.0, -0.08, 0.0), Vec3::new(0.96, 0.72, 0.84), [0.82, 0.76, 0.64]);
    // Beveled crown lid
    m.push_box(Vec3::new(0.0, 0.34, 0.0), Vec3::new(0.84, 0.18, 0.72), [0.92, 0.82, 0.42]);
    // Heavy gold lock-plate & iron bands
    m.push_box(Vec3::new(0.0, -0.02, 0.44), Vec3::new(0.22, 0.28, 0.08), [1.10, 0.90, 0.30]);
    m.push_box(Vec3::new(-0.34, 0.0, 0.0), Vec3::new(0.08, 0.82, 0.88), [0.36, 0.36, 0.40]);
    m.push_box(Vec3::new(0.34, 0.0, 0.0), Vec3::new(0.08, 0.82, 0.88), [0.36, 0.36, 0.40]);
    m
}

/// Jagged ore outcrop with exposed metallic iron/gold mineral seams.
pub fn ore_vein_mesh() -> MeshData {
    let mut m = MeshData::new();
    m.push_pyramid(Vec3::new(-0.12, -0.45, 0.05), 0.92, 0.88, 0.88, [0.68, 0.70, 0.76]);
    m.push_pyramid(Vec3::new(0.26, -0.45, -0.14), 0.66, 0.64, 0.66, [0.58, 0.60, 0.68]);
    // Shimmering metallic ore crystal chunks protruding out
    m.push_box(Vec3::new(0.10, 0.08, 0.22), Vec3::new(0.22, 0.28, 0.20), [0.95, 0.78, 0.38]);
    m.push_box(Vec3::new(-0.22, -0.04, -0.18), Vec3::new(0.18, 0.24, 0.18), [0.85, 0.88, 0.98]);
    m
}

/// Clean Wavefront `.obj` 3D model loader for importing custom Blender medieval models.
/// Supports `v`, `vn`, and triangulated or quad `f` faces (e.g. `f v1//n1 v2//n2 v3//n3`).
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
                // Fan-triangulate polygons (tris & quads)
                for i in 1..(face_verts.len() - 1) {
                    let base = mesh.vertices.len() as u32;
                    let (p0, n0) = face_verts[0];
                    let (p1, n1) = face_verts[i];
                    let (p2, n2) = face_verts[i + 1];
                    for (pos, normal) in [(p0, n0), (p1, n1), (p2, n2)] {
                        mesh.vertices.push(MeshVertex {
                            position: pos,
                            normal,
                            local_tint: [1.0, 1.0, 1.0],
                        });
                    }
                    mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
                }
            }
            _ => {}
        }
    }
    Ok(mesh)
}
