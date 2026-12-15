//! Real PBR Asset & Texture Pipeline:
//!   - Loads real glTF 2.0 (`.glb` / `.gltf`) high-poly sculpted meshes & PNG/JPG PBR textures from `game_data/assets/`
//!   - Synthesizes seamless 512x512 RGBA8 Albedo + Tangent-Space Normal Map texture arrays for 6 medieval materials
//!     (Grass/Moss, Medieval Castle Ashlar Stone, Alpine Granite Rock, Timber/Slate Roof, Forged Armor/Iron, Pine Foliage)
//!     so every surface has crisp tactile relief and zero flat Minecraft-like polygons.

use crate::meshes::{MeshData, MeshVertex};
use std::path::Path;

pub const TEX_SIZE: u32 = 512;
pub const MATERIAL_LAYERS: u32 = 6;

pub const MAT_GRASS: u32 = 0;
pub const MAT_CASTLE_STONE: u32 = 1;
pub const MAT_ALPINE_ROCK: u32 = 2;
pub const MAT_TIMBER_SLATE: u32 = 3;
pub const MAT_FORGED_METAL: u32 = 4;
pub const MAT_PINE_FOLIAGE: u32 = 5;

pub struct PbrTextureSet {
    pub albedo_layers: Vec<Vec<u8>>,
    pub normal_layers: Vec<Vec<u8>>,
}

/// Deterministic tileable value noise (wraps seamlessly on `period`).
fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    let mut n = (x.wrapping_mul(374761393))
        .wrapping_add(y.wrapping_mul(668265263))
        .wrapping_add((seed as i32).wrapping_mul(1442695041)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    ((n ^ (n >> 16)) & 0x00FF_FFFF) as f32 / 16_777_215.0
}

fn tile_noise(u: f32, v: f32, period: i32, seed: u32) -> f32 {
    let fx = u * period as f32;
    let fy = v * period as f32;
    let x0 = fx.floor() as i32;
    let y0 = fy.floor() as i32;
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let sx = tx * tx * (3.0 - 2.0 * tx);
    let sy = ty * ty * (3.0 - 2.0 * ty);

    let rx0 = x0.rem_euclid(period);
    let ry0 = y0.rem_euclid(period);
    let rx1 = (x0 + 1).rem_euclid(period);
    let ry1 = (y0 + 1).rem_euclid(period);

    let c00 = hash2(rx0, ry0, seed);
    let c10 = hash2(rx1, ry0, seed);
    let c01 = hash2(rx0, ry1, seed);
    let c11 = hash2(rx1, ry1, seed);

    let nx0 = c00 + (c10 - c00) * sx;
    let nx1 = c01 + (c11 - c01) * sx;
    nx0 + (nx1 - nx0) * sy
}

fn fbm_tile(u: f32, v: f32, base_period: i32, seed: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.52;
    let mut p = base_period;
    for oct in 0..4 {
        sum += tile_noise(u, v, p, seed + oct * 31) * amp;
        p *= 2;
        amp *= 0.5;
    }
    sum.clamp(0.0, 1.0)
}

fn height_to_normal_map(heights: &[f32], size: u32, strength: f32) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    let s = size as i32;
    let idx = |x: i32, y: i32| -> f32 {
        let rx = x.rem_euclid(s) as usize;
        let ry = y.rem_euclid(s) as usize;
        heights[ry * size as usize + rx]
    };

    for y in 0..s {
        for x in 0..s {
            let dx = (idx(x + 1, y) - idx(x - 1, y)) * strength;
            let dy = (idx(x, y + 1) - idx(x, y - 1)) * strength;
            let len = (dx * dx + dy * dy + 1.0).sqrt();
            let nx = (-dx / len) * 0.5 + 0.5;
            let ny = (-dy / len) * 0.5 + 0.5;
            let nz = (1.0 / len) * 0.5 + 0.5;
            let p = ((y as u32 * size + x as u32) * 4) as usize;
            out[p] = (nx.clamp(0.0, 1.0) * 255.0) as u8;
            out[p + 1] = (ny.clamp(0.0, 1.0) * 255.0) as u8;
            out[p + 2] = (nz.clamp(0.0, 1.0) * 255.0) as u8;
            out[p + 3] = 255;
        }
    }
    out
}

/// Generate all 6 seamless 512x512 medieval PBR albedo + tangent-space normal maps.
pub fn generate_medieval_pbr_textures() -> PbrTextureSet {
    let n = (TEX_SIZE * TEX_SIZE) as usize;
    let mut albedo_layers = Vec::with_capacity(MATERIAL_LAYERS as usize);
    let mut normal_layers = Vec::with_capacity(MATERIAL_LAYERS as usize);

    for mat in 0..MATERIAL_LAYERS {
        let mut albedo = vec![255u8; n * 4];
        let mut heights = vec![0.5f32; n];

        for y in 0..TEX_SIZE {
            let v = y as f32 / TEX_SIZE as f32;
            for x in 0..TEX_SIZE {
                let u = x as f32 / TEX_SIZE as f32;
                let idx = (y * TEX_SIZE + x) as usize;
                let (r, g, b, h, rough_alpha): (f32, f32, f32, f32, f32) = match mat {
                    MAT_GRASS => {
                        let broad = fbm_tile(u, v, 8, 11);
                        let blades = tile_noise(u, v, 64, 97);
                        let moss = fbm_tile(u, v, 16, 43);
                        let r = 0.16 + broad * 0.14 + blades * 0.05;
                        let g = 0.28 + broad * 0.19 + moss * 0.08 + blades * 0.06;
                        let b = 0.11 + broad * 0.07;
                        (r, g, b, broad * 0.4 + blades * 0.6, 0.88)
                    }
                    MAT_CASTLE_STONE => {
                        // Staggered carved medieval limestone ashlar blocks with recessed mortar!
                        let rows = 8.0;
                        let cols = 4.0;
                        let row_f = v * rows;
                        let row_i = row_f.floor();
                        let stagger = if (row_i as i32) % 2 == 0 { 0.0 } else { 0.5 };
                        let col_f = (u * cols + stagger).fract();
                        let row_frac = row_f.fract();

                        let edge_x = col_f.min(1.0 - col_f);
                        let edge_y = row_frac.min(1.0 - row_frac);
                        let mortar = if edge_x < 0.028 || edge_y < 0.055 { 0.0 } else { 1.0 };

                        let block_tone = hash2(
                            ((u * cols + stagger).floor() as i32).rem_euclid(cols as i32),
                            row_i as i32,
                            501,
                        );
                        let grain = fbm_tile(u, v, 16, 203);
                        let base = (0.58 + block_tone * 0.16 + grain * 0.14) * (0.48 + 0.52 * mortar);
                        let h = mortar * (0.7 + grain * 0.3) + (1.0 - mortar) * 0.12;
                        (base * 1.02, base * 0.99, base * 0.93, h, 0.78)
                    }
                    MAT_ALPINE_ROCK => {
                        let crag = fbm_tile(u, v, 6, 307);
                        let strata = ((v * 14.0 + crag * 3.2).sin() * 0.5 + 0.5) * 0.25;
                        let fine = tile_noise(u, v, 48, 331);
                        let shade = 0.28 + crag * 0.34 + strata * 0.22 + fine * 0.08;
                        (shade * 0.96, shade * 0.97, shade * 1.02, crag * 0.65 + strata + fine * 0.15, 0.84)
                    }
                    MAT_TIMBER_SLATE => {
                        // Overlapping medieval slate shingles / weathered timber grain
                        let rows = 12.0;
                        let cols = 10.0;
                        let rf = (v * rows).fract();
                        let stagger = if ((v * rows).floor() as i32) % 2 == 0 { 0.0 } else { 0.5 };
                        let cf = (u * cols + stagger).fract();
                        let seam = if rf < 0.08 || cf < 0.05 { 0.55 } else { 1.0 };
                        let grain = fbm_tile(u * 0.5, v * 2.0, 12, 613);
                        let base = (0.34 + grain * 0.26) * seam;
                        let h = (0.35 + (1.0 - rf) * 0.5 + grain * 0.15) * seam;
                        (base * 1.04, base * 0.98, base * 0.94, h, 0.72)
                    }
                    MAT_FORGED_METAL => {
                        // Hammered steel & gilded trim with fine brushed directional sheen
                        let brush = fbm_tile(u * 2.0, v * 0.4, 16, 709);
                        let dent = tile_noise(u, v, 24, 733);
                        let base = 0.56 + brush * 0.26 + dent * 0.12;
                        (base * 0.97, base * 0.98, base * 1.04, brush * 0.5 + dent * 0.5, 0.28)
                    }
                    _ => {
                        // Deep highland evergreen pine fronds
                        let frond = fbm_tile(u, v, 14, 821);
                        let needle = tile_noise(u, v, 64, 857);
                        let r = 0.10 + frond * 0.10 + needle * 0.04;
                        let g = 0.22 + frond * 0.22 + needle * 0.09;
                        let b = 0.11 + frond * 0.09;
                        (r, g, b, frond * 0.45 + needle * 0.55, 0.86)
                    }
                };

                let p = idx * 4;
                albedo[p] = (r.clamp(0.0, 1.0) * 255.0) as u8;
                albedo[p + 1] = (g.clamp(0.0, 1.0) * 255.0) as u8;
                albedo[p + 2] = (b.clamp(0.0, 1.0) * 255.0) as u8;
                // Store roughness cleanly in alpha channel!
                albedo[p + 3] = (rough_alpha.clamp(0.05, 1.0) * 255.0) as u8;
                heights[idx] = h;
            }
        }

        let norm_strength = match mat {
            MAT_CASTLE_STONE | MAT_ALPINE_ROCK => 4.2,
            MAT_TIMBER_SLATE => 3.5,
            MAT_FORGED_METAL => 2.2,
            _ => 2.8,
        };
        normal_layers.push(height_to_normal_map(&heights, TEX_SIZE, norm_strength));
        albedo_layers.push(albedo);
    }

    PbrTextureSet {
        albedo_layers,
        normal_layers,
    }
}

/// Load a real PNG/JPG texture from disk (e.g. Poly Haven 2K CC0 PBR stone/wood/grass textures)
/// resized cleanly to `TEX_SIZE x TEX_SIZE` RGBA8.
pub fn load_external_texture_rgba(path: &Path) -> Result<Vec<u8>, String> {
    let img = image::open(path).map_err(|e| format!("failed to open texture {:?}: {}", path, e))?;
    let resized = img
        .resize_exact(TEX_SIZE, TEX_SIZE, image::imageops::FilterType::Triangle)
        .to_rgba8();
    Ok(resized.into_raw())
}

/// Load a real high-poly sculpted glTF 2.0 (`.glb` or `.gltf`) 3D mesh from disk!
/// Drop any Blender or CC0 medieval castle, armor, knight, or tree `.glb` into `game_data/assets/`.
pub fn load_gltf_mesh(path: &Path, material_layer: f32) -> Result<MeshData, String> {
    let (doc, buffers, _images) =
        gltf::import(path).map_err(|e| format!("failed to import glTF {:?}: {}", path, e))?;

    let mut mesh_out = MeshData::new();
    for mesh in doc.meshes() {
        for prim in mesh.primitives() {
            let reader = prim.reader(|b| Some(&buffers[b.index()]));
            let Some(positions) = reader.read_positions() else {
                continue;
            };
            let pos_vec: Vec<[f32; 3]> = positions.collect();
            let norm_vec: Vec<[f32; 3]> = reader
                .read_normals()
                .map(|iter| iter.collect())
                .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; pos_vec.len()]);
            let uv_vec: Vec<[f32; 2]> = reader
                .read_tex_coords(0)
                .map(|tc| tc.into_f32().collect())
                .unwrap_or_else(|| {
                    pos_vec
                        .iter()
                        .map(|p| [p[0] * 0.5, p[2] * 0.5])
                        .collect()
                });

            let base_idx = mesh_out.vertices.len() as u32;
            for i in 0..pos_vec.len() {
                mesh_out.vertices.push(MeshVertex {
                    position: pos_vec[i],
                    normal: *norm_vec.get(i).unwrap_or(&[0.0, 1.0, 0.0]),
                    uv: *uv_vec.get(i).unwrap_or(&[0.0, 0.0]),
                    local_tint: [1.0, 1.0, 1.0],
                    mat_layer: material_layer,
                });
            }

            if let Some(indices) = reader.read_indices() {
                for idx in indices.into_u32() {
                    mesh_out.indices.push(base_idx + idx);
                }
            } else {
                for i in 0..(pos_vec.len() as u32) {
                    mesh_out.indices.push(base_idx + i);
                }
            }
        }
    }

    if mesh_out.vertices.is_empty() {
        return Err(format!("glTF {:?} contained no renderable triangles", path));
    }
    Ok(mesh_out)
}
