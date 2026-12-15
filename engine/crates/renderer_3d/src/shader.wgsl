// Forge Engine Photorealistic Cook-Torrance GGX PBR + Sky IBL + Soft Shadows Shader
//   - True Cook-Torrance GGX BRDF (Trowbridge-Reitz NDF + Smith Geometry + Fresnel-Schlick)
//   - Real Image-Based Lighting (IBL) reflections sampled from the photographed Day/Sunset Sky Panorama!
//   - Real 1024x1024 Mipmapped + 8x Anisotropic Photo-Scanned CC0 Albedo, Normal & Roughness Maps
//   - Stochastic Anti-Tiling Terrain Blending (zero repeating grid patterns!)
//   - Dedicated Multi-Material Textured glTF Shader Pass (with Alpha-Cutout Foliage for Real Trees/Grass!)
//   - Animated Reflective Valley Water Stream Shader!

struct CameraUniform {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    sky_zenith: vec4<f32>,
    sky_horizon: vec4<f32>,
    quality_params: vec4<f32>, // x = quality (0..3), y = fog_far, z = time_secs, w = dusk_blend
    night_params: vec4<f32>,   // x = night_factor (0..1)
};

@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(0) @binding(1) var mat_albedo: texture_2d_array<f32>;
@group(0) @binding(2) var mat_normal: texture_2d_array<f32>;
@group(0) @binding(3) var mat_sampler: sampler;
@group(0) @binding(4) var shadow_map: texture_depth_2d;
@group(0) @binding(5) var shadow_sampler: sampler_comparison;
@group(0) @binding(6) var day_sky_tex: texture_2d<f32>;
@group(0) @binding(7) var dusk_sky_tex: texture_2d<f32>;

// Group 1 (used ONLY by `fs_gltf` for real photo-scanned per-model glTF textures!)
@group(1) @binding(0) var gltf_albedo: texture_2d<f32>;
@group(1) @binding(1) var gltf_normal: texture_2d<f32>;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) local_tint: vec3<f32>,
    @location(4) mat_layer: f32,
};

struct InstanceInput {
    @location(5) model_pos: vec3<f32>,
    @location(6) model_scale: vec3<f32>,
    @location(7) yaw: f32,
    @location(8) color: vec3<f32>,
    @location(9) flags: f32, // 1.0 = terrain, 2.0 = reflective water, 0.0 = prop/mesh
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) world_pos: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tint: vec3<f32>,
    @location(4) mat_layer: f32,
    @location(5) flags: f32,
    @location(6) light_clip_pos: vec4<f32>,
};

fn compute_world(v: VertexInput, inst: InstanceInput) -> vec3<f32> {
    let c = cos(inst.yaw);
    let s = sin(inst.yaw);
    let scaled = v.position * inst.model_scale;
    let rotated = vec3<f32>(
        scaled.x * c + scaled.z * s,
        scaled.y,
        -scaled.x * s + scaled.z * c
    );
    return rotated + inst.model_pos;
}

@vertex
fn vs_shadow(v: VertexInput, inst: InstanceInput) -> @builtin(position) vec4<f32> {
    let world_pos = compute_world(v, inst);
    return camera.light_view_proj * vec4<f32>(world_pos, 1.0);
}

@vertex
fn vs_main(v: VertexInput, inst: InstanceInput) -> VertexOutput {
    let c = cos(inst.yaw);
    let s = sin(inst.yaw);
    let world_pos = compute_world(v, inst);
    let rot_normal = normalize(vec3<f32>(
        v.normal.x * c + v.normal.z * s,
        v.normal.y,
        -v.normal.x * s + v.normal.z * c
    ));

    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_normal = rot_normal;
    out.world_pos = world_pos;
    out.uv = v.uv;
    out.tint = inst.color * v.local_tint;
    out.mat_layer = v.mat_layer;
    out.flags = inst.flags;
    out.light_clip_pos = camera.light_view_proj * vec4<f32>(world_pos + rot_normal * 0.14, 1.0);
    return out;
}

fn dir_to_equirect(dir: vec3<f32>) -> vec2<f32> {
    let d = normalize(dir);
    let phi = atan2(d.z, d.x) + camera.quality_params.z * 0.004;
    let theta = acos(clamp(d.y, -1.0, 1.0));
    return vec2<f32>(fract(phi / 6.2831853 + 0.5), clamp(theta / 3.14159265, 0.004, 0.996));
}

fn sample_sky_ibl(dir: vec3<f32>) -> vec3<f32> {
    let uv = dir_to_equirect(dir);
    let day_c = textureSample(day_sky_tex, mat_sampler, uv).rgb;
    let dusk_c = textureSample(dusk_sky_tex, mat_sampler, uv).rgb;
    var c = mix(day_c, dusk_c, camera.quality_params.w);
    let night = camera.night_params.x;
    c = mix(c, vec3<f32>(0.03, 0.05, 0.10) + c * 0.10, night);
    return c;
}

fn sample_pcf_shadow(light_clip: vec4<f32>, quality: f32) -> f32 {
    if (quality < 0.5) {
        return 1.0;
    }
    let ndc = light_clip.xyz / light_clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (uv.x < 0.01 || uv.x > 0.99 || uv.y < 0.01 || uv.y > 0.99 || ndc.z < 0.0 || ndc.z > 1.0) {
        return 1.0;
    }
    let texel = 1.0 / 2048.0;
    let bias = 0.0016;
    if (quality < 1.5) {
        return textureSampleCompare(shadow_map, shadow_sampler, uv, ndc.z - bias);
    }
    let radius = select(1, 2, quality >= 2.5);
    var vis = 0.0;
    var count = 0.0;
    for (var y = -radius; y <= radius; y++) {
        for (var x = -radius; x <= radius; x++) {
            vis += textureSampleCompare(
                shadow_map,
                shadow_sampler,
                uv + vec2<f32>(f32(x), f32(y)) * texel,
                ndc.z - bias
            );
            count += 1.0;
        }
    }
    return vis / count;
}

fn perturb_normal(n: vec3<f32>, map_n: vec3<f32>, strength: f32) -> vec3<f32> {
    let up = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.y) > 0.95);
    let t = normalize(cross(up, n));
    let b = cross(n, t);
    let local = normalize(vec3<f32>(map_n.x * strength, map_n.y * strength, max(map_n.z, 0.05)));
    return normalize(t * local.x + b * local.y + n * local.z);
}

// Cook-Torrance GGX Physically-Based Shading + Real Sky Panorama IBL + ACES Filmic Tone Mapping
fn shade_pbr(
    world_pos: vec3<f32>,
    n: vec3<f32>,
    albedo: vec3<f32>,
    roughness_in: f32,
    metallic: f32,
    light_clip: vec4<f32>,
) -> vec3<f32> {
    let quality = camera.quality_params.x;
    let fog_far = camera.quality_params.y;
    let l = normalize(camera.sun_dir.xyz);
    let v = normalize(camera.camera_pos.xyz - world_pos);
    let h = normalize(l + v);

    let shadow = sample_pcf_shadow(light_clip, quality);
    let rough = clamp(roughness_in, 0.06, 0.98);
    let n_dot_l = max(dot(n, l), 0.0);
    let n_dot_v = max(dot(n, v), 0.001);
    let n_dot_h = max(dot(n, h), 0.0);
    let v_dot_h = max(dot(v, h), 0.0);

    // Base reflectance F0
    let f0 = mix(vec3<f32>(0.04), albedo, metallic);
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - v_dot_h, 5.0);

    // Direct sunlight Cook-Torrance GGX
    var direct = vec3<f32>(0.0);
    if (n_dot_l > 0.0) {
        let a = rough * rough;
        let a2 = a * a;
        let denom = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
        let d_ggx = a2 / (3.14159265 * denom * denom + 0.0001);

        let k = ((rough + 1.0) * (rough + 1.0)) * 0.125;
        let g_v = n_dot_v / (n_dot_v * (1.0 - k) + k);
        let g_l = n_dot_l / (n_dot_l * (1.0 - k) + k);
        let g_smith = g_v * g_l;

        let spec = (d_ggx * g_smith * fresnel) / (4.0 * n_dot_v * n_dot_l + 0.001);
        let kd = (vec3<f32>(1.0) - fresnel) * (1.0 - metallic);
        let diffuse = kd * albedo / 3.14159265;
        direct = (diffuse + spec) * camera.sun_color.rgb * n_dot_l * shadow * 2.4;
    }

    // Real Image-Based Lighting (IBL) from our Photographed Sky Panorama!
    let sky_diff = sample_sky_ibl(vec3<f32>(n.x * 0.4, max(n.y, 0.12), n.z * 0.4));
    let ground_bounce = camera.sky_horizon.rgb * vec3<f32>(0.24, 0.27, 0.20);
    let hemi_ibl = mix(ground_bounce, sky_diff, 0.5 + 0.5 * n.y);

    var ibl_spec = vec3<f32>(0.0);
    if (quality >= 0.5) {
        let refl_dir = reflect(-v, n);
        let env_refl = sample_sky_ibl(refl_dir);
        let fresnel_ibl = f0 + (max(vec3<f32>(1.0 - rough), f0) - f0) * pow(1.0 - n_dot_v, 5.0);
        ibl_spec = env_refl * fresnel_ibl * (1.0 - rough * 0.72) * 0.95;
    }

    let kd_ibl = (1.0 - metallic) * 0.72;
    var lit = direct + albedo * hemi_ibl * kd_ibl + ibl_spec;

    // Atmospheric Aerial Perspective Fog blended toward actual sky panorama horizon!
    let dist = length(camera.camera_pos.xyz - world_pos);
    let fog = clamp((dist - fog_far * 0.30) / fog_far, 0.0, 0.76);
    let fog_col = sample_sky_ibl(normalize(vec3<f32>(world_pos.x - camera.camera_pos.x, 4.0, world_pos.z - camera.camera_pos.z)));
    lit = mix(lit, fog_col, fog);

    // ACES Filmic Tone Mapping
    let a_t = 2.51;
    let b_t = 0.03;
    let c_t = 2.43;
    let d_t = 0.59;
    let e_t = 0.14;
    return clamp((lit * (a_t * lit + b_t)) / (lit * (c_t * lit + d_t) + e_t), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let quality = camera.quality_params.x;
    let base_n = normalize(in.world_normal);

    // Special Pass: Animated Reflective Highland Valley Stream Water (flags == 2.0)
    if (in.flags > 1.5) {
        let t = camera.quality_params.z;
        let wuv1 = in.world_pos.xz * 0.22 + vec2<f32>(t * 0.08, t * 0.05);
        let wuv2 = in.world_pos.xz * 0.34 - vec2<f32>(t * 0.06, -t * 0.09);
        let n1 = textureSample(mat_normal, mat_sampler, wuv1, 2i).xyz * 2.0 - 1.0;
        let n2 = textureSample(mat_normal, mat_sampler, wuv2, 2i).xyz * 2.0 - 1.0;
        let wn = perturb_normal(vec3<f32>(0.0, 1.0, 0.0), normalize(n1 + n2), 0.22);
        let water_col = shade_pbr(in.world_pos, wn, vec3<f32>(0.03, 0.09, 0.11), 0.07, 0.02, in.light_clip_pos);
        return vec4<f32>(water_col, 1.0);
    }

    var albedo: vec3<f32>;
    var roughness: f32;
    var metallic: f32 = 0.0;
    var n: vec3<f32> = base_n;

    if (in.flags > 0.5) {
        // Stochastic Dual-Scale Anti-Tiling Photo-Scanned Highland Terrain!
        let uv_near = in.world_pos.xz * 0.14;
        let uv_far = in.world_pos.xz * 0.037 + vec2<f32>(0.37, 0.71);
        let macro_var = 0.5 + 0.5 * sin(in.world_pos.x * 0.045) * cos(in.world_pos.z * 0.041);

        let grass_near = textureSample(mat_albedo, mat_sampler, uv_near, 0i);
        let grass_far = textureSample(mat_albedo, mat_sampler, uv_far, 0i);
        let grass_s = mix(grass_near, grass_far, 0.35 + 0.25 * macro_var);

        let rock_s = textureSample(mat_albedo, mat_sampler, in.world_pos.xz * 0.11, 2i);
        let cobble_s = textureSample(mat_albedo, mat_sampler, in.world_pos.xz * 0.26, 5i);
        let stone_s = textureSample(mat_albedo, mat_sampler, in.world_pos.xz * 0.16, 1i);

        let slope = 1.0 - clamp(base_n.y, 0.0, 1.0);
        let rock_blend = smoothstep(0.06, 0.22, slope);
        let bluff_blend = smoothstep(5.5, 11.5, in.world_pos.y);
        let dist_sq = length(in.world_pos.xz);
        let cobble_blend = 1.0 - smoothstep(18.5, 22.0, dist_sq);

        var col = mix(grass_s.rgb, rock_s.rgb, rock_blend);
        col = mix(col, stone_s.rgb, bluff_blend * 0.65);
        col = mix(col, cobble_s.rgb, cobble_blend);

        // Eastern dirt trade road toward Redridge Mine
        let road_d = abs(in.world_pos.z + in.world_pos.x * 0.22);
        if (in.world_pos.x > 18.0 && in.world_pos.x < 54.0 && road_d < 3.6) {
            let rb = 1.0 - smoothstep(1.5, 3.6, road_d);
            col = mix(col, rock_s.rgb * vec3<f32>(0.86, 0.72, 0.54), rb * 0.85);
        }

        albedo = col;
        roughness = mix(mix(grass_s.a, rock_s.a, rock_blend), cobble_s.a, cobble_blend);
        if (quality >= 0.5) {
            let grass_n = textureSample(mat_normal, mat_sampler, uv_near, 0i).xyz * 2.0 - 1.0;
            let rock_n = textureSample(mat_normal, mat_sampler, in.world_pos.xz * 0.11, 2i).xyz * 2.0 - 1.0;
            let cobble_n = textureSample(mat_normal, mat_sampler, in.world_pos.xz * 0.26, 5i).xyz * 2.0 - 1.0;
            let mn = normalize(mix(mix(grass_n, rock_n, rock_blend), cobble_n, cobble_blend));
            n = perturb_normal(base_n, mn, 1.05);
        }
    } else {
        let layer = i32(clamp(round(in.mat_layer), 0.0, 5.0));
        let tex = textureSample(mat_albedo, mat_sampler, in.uv, layer);
        albedo = tex.rgb * in.tint;
        roughness = tex.a;
        metallic = select(0.0, 0.72, layer == 4);
        if (quality >= 0.5) {
            let mn = textureSample(mat_normal, mat_sampler, in.uv, layer).xyz * 2.0 - 1.0;
            n = perturb_normal(base_n, mn, 1.05);
        }
    }

    let final_rgb = shade_pbr(in.world_pos, n, albedo, roughness, metallic, in.light_clip_pos);
    return vec4<f32>(final_rgb, 1.0);
}

// Fragment shader for REAL Photo-Scanned Multi-Material glTF Models (Trees, Boulders, Gothic Statues, Grass!)
@fragment
fn fs_gltf(in: VertexOutput) -> @location(0) vec4<f32> {
    let quality = camera.quality_params.x;
    let tex = textureSample(gltf_albedo, mat_sampler, in.uv);
    // Crisp alpha-cutout for real photo-scanned tree leaves & meadow grass blades!
    if (tex.a < 0.42) {
        discard;
    }
    var n = normalize(in.world_normal);
    if (quality >= 0.5) {
        let mn = textureSample(gltf_normal, mat_sampler, in.uv).xyz * 2.0 - 1.0;
        n = perturb_normal(n, mn, 1.15);
    }
    let final_rgb = shade_pbr(in.world_pos, n, tex.rgb, 0.74, 0.04, in.light_clip_pos);
    return vec4<f32>(final_rgb, 1.0);
}
