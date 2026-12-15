// Forge Engine Milestone 1 Shader — Physically Inspired Directional Sun/Moon + Hemisphere Sky

struct CameraUniform {
    view_proj: mat4x4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    sky_ambient: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
};

struct InstanceInput {
    @location(2) model_pos: vec3<f32>,
    @location(3) model_scale: vec3<f32>,
    @location(4) yaw: f32,
    @location(5) color: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_normal: vec3<f32>,
    @location(1) base_color: vec3<f32>,
    @location(2) world_pos: vec3<f32>,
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
    out.base_color = inst.color;
    out.world_pos = world_pos;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let n = normalize(in.world_normal);
    let l = normalize(camera.sun_dir.xyz);

    let n_dot_l = max(dot(n, l), 0.0);
    let hemi = 0.5 + 0.5 * n.y;
    let ambient = mix(camera.sky_ambient.rgb * 0.45, camera.sky_ambient.rgb, hemi);
    let diffuse = camera.sun_color.rgb * n_dot_l;

    // Subtle atmospheric distance fog for sweeping L2 x LOTR sightlines
    let dist = length(in.world_pos);
    let fog_factor = clamp((dist - 55.0) / 110.0, 0.0, 0.55);

    let lit = in.base_color * (ambient + diffuse);
    let final_rgb = mix(lit, camera.sky_ambient.rgb, fog_factor);
    return vec4<f32>(final_rgb, 1.0);
}
