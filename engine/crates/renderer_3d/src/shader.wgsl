// Forge Engine Milestone 3 Shader — PBR-Inspired Lighting, Slope/Elevation Highland Terrain,
// Specular Highlights, Sky Fresnel Rim & L2 x LOTR Atmospheric Distance Haze

struct CameraUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    sky_ambient: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) local_tint: vec3<f32>,
};

struct InstanceInput {
    @location(3) model_pos: vec3<f32>,
    @location(4) model_scale: vec3<f32>,
    @location(5) yaw: f32,
    @location(6) color: vec3<f32>,
    @location(7) flags: f32, // 1.0 = highland terrain procedural biome blend, 0.0 = standard prop/mesh
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) base_color: vec3<f32>,
    @location(2) world_pos: vec3<f32>,
    @location(3) flags: f32,
};

@vertex
fn vs_main(v: VertexInput, inst: InstanceInput) -> VertexOutput {
    let c = cos(inst.yaw);
    let s = sin(inst.yaw);

    let scaled = v.position * inst.model_scale;
    let rotated = vec3<f32>(
        scaled.x * c + scaled.z * s,
        scaled.y,
        -scaled.x * s + scaled.z * c
    );
    let world_pos = rotated + inst.model_pos;

    let rot_normal = normalize(vec3<f32>(
        v.normal.x * c + v.normal.z * s,
        v.normal.y,
        -v.normal.x * s + v.normal.z * c
    ));

    var out: VertexOutput;
    out.clip_position = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_normal = rot_normal;
    out.base_color = inst.color * v.local_tint;
    out.world_pos = world_pos;
    out.flags = inst.flags;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let n = normalize(in.world_normal);
    let l = normalize(camera.sun_dir.xyz);
    let v = normalize(camera.camera_pos.xyz - in.world_pos);
    let h = normalize(l + v);

    var albedo = in.base_color;

    // Procedural LOTR highland terrain biome shading (mossy valley grass -> granite cliffs -> chalk bluff)
    if (in.flags > 0.5) {
        let slope = 1.0 - clamp(n.y, 0.0, 1.0);
        let grain = 0.92 + 0.08 * sin(in.world_pos.x * 0.45) * cos(in.world_pos.z * 0.45);
        let grass = vec3<f32>(0.26, 0.38, 0.20) * grain;
        let alpine_rock = vec3<f32>(0.42, 0.42, 0.44);
        let chalk_bluff = vec3<f32>(0.68, 0.66, 0.60);

        var t_col = mix(grass, alpine_rock, smoothstep(0.08, 0.28, slope));
        t_col = mix(t_col, chalk_bluff, smoothstep(5.5, 11.5, in.world_pos.y));

        // Dirt trade road running East from Valenford (+X) toward the Redridge Iron Mine
        let road_dist = abs(in.world_pos.z + in.world_pos.x * 0.22);
        if (in.world_pos.x > 16.0 && in.world_pos.x < 48.0 && road_dist < 3.6) {
            let road_blend = 1.0 - smoothstep(1.8, 3.6, road_dist);
            t_col = mix(t_col, vec3<f32>(0.46, 0.39, 0.30), road_blend);
        }
        albedo = t_col;
    }

    let n_dot_l = max(dot(n, l), 0.0);
    let hemi = 0.5 + 0.5 * n.y;
    let ambient = mix(camera.sky_ambient.rgb * 0.38, camera.sky_ambient.rgb * 0.95, hemi);
    let diffuse = camera.sun_color.rgb * n_dot_l;

    // Subtle Blinn-Phong specular glint on armor, stone spires, safes & ore seams
    let spec_pow = select(28.0, 6.0, in.flags > 0.5);
    let spec_strength = select(0.28, 0.04, in.flags > 0.5);
    let spec = pow(max(dot(n, h), 0.0), spec_pow) * spec_strength * camera.sun_color.rgb;

    // Crisp atmospheric Fresnel rim
    let fresnel = pow(1.0 - max(dot(n, v), 0.0), 3.0) * 0.14 * camera.sky_ambient.rgb;

    // Sweeping distance haze toward horizon
    let dist = length(camera.camera_pos.xyz - in.world_pos);
    let fog_factor = clamp((dist - 55.0) / 145.0, 0.0, 0.62);

    let lit = albedo * (ambient + diffuse) + spec + fresnel;
    let final_rgb = mix(lit, camera.sky_ambient.rgb, fog_factor);
    return vec4<f32>(final_rgb, 1.0);
}
