// Forge Engine Path B PBR Shader:
//   - Real 2048x2048 Directional 3x3 PCF Soft Shadow Mapping
//   - 512x512 Albedo + Roughness + Tangent-Space Normal Map Texture2DArray Sampling
//   - Multi-Biome Blended Highland Terrain (Grass, Cobblestone Plaza, Alpine Cliffs, Chalk Bluff, Dirt Road)
//   - GGX/Blinn PBR Specular, Sky Hemisphere IBL, Atmospheric Horizon Haze & ACES Filmic Tone Mapping

struct CameraUniform {
    view_proj: mat4x4<f32>,
    light_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    sky_zenith: vec4<f32>,
    sky_horizon: vec4<f32>,
    quality_params: vec4<f32>, // x = quality (0=Low,1=Med,2=High,3=Ultra), y = fog_far
};

@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(0) @binding(1) var mat_albedo: texture_2d_array<f32>;
@group(0) @binding(2) var mat_normal: texture_2d_array<f32>;
@group(0) @binding(3) var mat_sampler: sampler;
@group(0) @binding(4) var shadow_map: texture_depth_2d;
@group(0) @binding(5) var shadow_sampler: sampler_comparison;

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
    @location(9) flags: f32, // 1.0 = highland terrain, 0.0 = standard prop/mesh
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

fn sample_pcf_shadow(light_clip: vec4<f32>, quality: f32) -> f32 {
    if (quality < 0.5) {
        // LOW preset: shadows completely disabled for maximum FPS & stability
        return 1.0;
    }
    let ndc = light_clip.xyz / light_clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if (uv.x < 0.01 || uv.x > 0.99 || uv.y < 0.01 || uv.y > 0.99 || ndc.z < 0.0 || ndc.z > 1.0) {
        return 1.0;
    }
    let texel = 1.0 / 2048.0;
    let bias = 0.0018;

    if (quality < 1.5) {
        // MEDIUM preset: single crisp shadow tap (9x faster than PCF)
        return textureSampleCompare(shadow_map, shadow_sampler, uv, ndc.z - bias);
    }

    let radius = select(1, 2, quality >= 2.5); // HIGH: 3x3 (9 taps), ULTRA: 5x5 (25 taps)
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
    let local = normalize(vec3<f32>(map_n.x * strength, map_n.y * strength, map_n.z));
    return normalize(t * local.x + b * local.y + n * local.z);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let quality = camera.quality_params.x;
    let fog_far = camera.quality_params.y;
    let base_n = normalize(in.world_normal);
    let l = normalize(camera.sun_dir.xyz);
    let v = normalize(camera.camera_pos.xyz - in.world_pos);

    var albedo: vec3<f32>;
    var roughness: f32;
    var n: vec3<f32>;

    if (in.flags > 0.5) {
        let tuv = in.world_pos.xz * 0.14;
        let grass_s = textureSample(mat_albedo, mat_sampler, tuv, 0i);
        let rock_s = textureSample(mat_albedo, mat_sampler, tuv * 0.75, 2i);
        let stone_s = textureSample(mat_albedo, mat_sampler, in.world_pos.xz * 0.28, 1i);

        let slope = 1.0 - clamp(base_n.y, 0.0, 1.0);
        let rock_blend = smoothstep(0.07, 0.24, slope);
        let bluff_blend = smoothstep(5.5, 11.5, in.world_pos.y);
        let dist_sq = length(in.world_pos.xz);
        let cobble_blend = 1.0 - smoothstep(18.5, 21.5, dist_sq);

        var col = mix(grass_s.rgb, rock_s.rgb, rock_blend);
        col = mix(col, stone_s.rgb * vec3<f32>(1.04, 1.01, 0.94), bluff_blend * 0.75);
        col = mix(col, stone_s.rgb * vec3<f32>(0.88, 0.85, 0.79), cobble_blend);

        let road_d = abs(in.world_pos.z + in.world_pos.x * 0.22);
        if (in.world_pos.x > 17.0 && in.world_pos.x < 52.0 && road_d < 3.6) {
            let rb = 1.0 - smoothstep(1.6, 3.6, road_d);
            col = mix(col, rock_s.rgb * vec3<f32>(0.82, 0.68, 0.50), rb * 0.85);
        }

        albedo = col;
        roughness = mix(grass_s.a, rock_s.a, rock_blend);
        if (quality >= 0.5) {
            let grass_n = textureSample(mat_normal, mat_sampler, tuv, 0i).xyz * 2.0 - 1.0;
            let rock_n = textureSample(mat_normal, mat_sampler, tuv * 0.75, 2i).xyz * 2.0 - 1.0;
            let stone_n = textureSample(mat_normal, mat_sampler, in.world_pos.xz * 0.28, 1i).xyz * 2.0 - 1.0;
            let blended_mn = normalize(mix(mix(grass_n, rock_n, rock_blend), stone_n, cobble_blend));
            n = perturb_normal(base_n, blended_mn, 0.85);
        } else {
            n = base_n;
        }
    } else {
        let layer = i32(clamp(round(in.mat_layer), 0.0, 5.0));
        let tex = textureSample(mat_albedo, mat_sampler, in.uv, layer);
        albedo = tex.rgb * in.tint;
        roughness = tex.a;
        if (quality >= 0.5) {
            let map_n = textureSample(mat_normal, mat_sampler, in.uv, layer).xyz * 2.0 - 1.0;
            n = perturb_normal(base_n, map_n, 0.95);
        } else {
            n = base_n;
        }
    }

    let shadow = sample_pcf_shadow(in.light_clip_pos, quality);
    let n_dot_l = max(dot(n, l), 0.0);

    let hemi = 0.5 + 0.5 * n.y;
    let ambient_light = mix(camera.sky_horizon.rgb * 0.32, camera.sky_zenith.rgb * 0.85 + vec3<f32>(0.08), hemi);
    let direct_diffuse = camera.sun_color.rgb * n_dot_l * shadow * 1.35;

    var lit = albedo * (ambient_light + direct_diffuse);

    if (quality >= 0.5) {
        let h = normalize(l + v);
        let smooth_f = clamp(1.0 - roughness, 0.05, 0.95);
        let spec_pow = mix(8.0, 96.0, smooth_f * smooth_f);
        let spec_int = mix(0.04, 0.85, smooth_f * smooth_f);
        let specular = pow(max(dot(n, h), 0.0), spec_pow) * spec_int * camera.sun_color.rgb * shadow;
        let fresnel = pow(1.0 - max(dot(n, v), 0.0), 4.0) * 0.16 * camera.sky_horizon.rgb;
        lit += specular + fresnel;
    }

    let dist = length(camera.camera_pos.xyz - in.world_pos);
    let fog = clamp((dist - fog_far * 0.28) / fog_far, 0.0, 0.78);
    lit = mix(lit, camera.sky_horizon.rgb, fog);

    // ACES Filmic Tone Mapping for rich cinema contrast
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    let mapped = clamp((lit * (a * lit + b)) / (lit * (c * lit + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(mapped, 1.0);
}
