// Real Photographed Equirectangular Sky Panorama Shader (CC0 Poly Haven Day + Sunset Blend + Starlit Night)

struct SkyUniform {
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    sky_zenith: vec4<f32>,
    sky_horizon: vec4<f32>,
    time_and_night: vec4<f32>, // x = time, y = night_factor (0..1), z = quality, w = dusk_blend (0..1)
};

@group(0) @binding(0) var<uniform> sky: SkyUniform;
@group(0) @binding(1) var day_sky_tex: texture_2d<f32>;
@group(0) @binding(2) var dusk_sky_tex: texture_2d<f32>;
@group(0) @binding(3) var sky_sampler: sampler;

struct SkyOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) vid: u32) -> SkyOut {
    var pts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0)
    );
    var out: SkyOut;
    out.pos = vec4<f32>(pts[vid], 0.9999, 1.0);
    out.ndc = pts[vid];
    return out;
}

fn dir_to_equirect_uv(dir: vec3<f32>, rot_offset: f32) -> vec2<f32> {
    let phi = atan2(dir.z, dir.x) + rot_offset;
    let theta = acos(clamp(dir.y, -1.0, 1.0));
    let u = fract(phi / 6.2831853 + 0.5);
    let v = clamp(theta / 3.14159265, 0.002, 0.998);
    return vec2<f32>(u, v);
}

fn hash21(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    let d = dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * d);
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let clip = vec4<f32>(in.ndc, 1.0, 1.0);
    let world_h = sky.inv_view_proj * clip;
    let dir = normalize(world_h.xyz / world_h.w - sky.camera_pos.xyz);

    // Subtle slow cloud drift via sky panorama azimuth rotation
    let drift = sky.time_and_night.x * 0.004;
    let uv = dir_to_equirect_uv(dir, drift);

    let day_col = textureSample(day_sky_tex, sky_sampler, uv).rgb;
    let dusk_col = textureSample(dusk_sky_tex, sky_sampler, uv).rgb;
    let dusk_blend = sky.time_and_night.w;
    let night = sky.time_and_night.y;

    // Seamless blend: real photographed daylight -> golden sunset -> moonlit night
    var col = mix(day_col, dusk_col, dusk_blend);
    let night_sky = mix(vec3<f32>(0.012, 0.018, 0.042), vec3<f32>(0.04, 0.06, 0.11), pow(1.0 - max(dir.y, 0.0), 2.5));
    col = mix(col, night_sky + col * 0.12, night);

    // Subtle atmospheric sun/moon glow
    let sun_l = normalize(sky.sun_dir.xyz);
    let sun_dot = max(dot(dir, sun_l), 0.0);
    col += sky.sun_color.rgb * (pow(sun_dot, 32.0) * 0.30 + smoothstep(0.9986, 0.9996, sun_dot) * 1.4);

    // Crisp night starfield on High & Ultra
    if (sky.time_and_night.z >= 1.5 && night > 0.25 && dir.y > 0.08) {
        let cell = floor(dir.xz / (dir.y + 0.15) * 110.0);
        let s = hash21(cell);
        if (s > 0.995) {
            let twinkle = 0.6 + 0.4 * sin(sky.time_and_night.x * 2.5 + s * 200.0);
            col += vec3<f32>(0.90, 0.95, 1.0) * twinkle * night * smoothstep(0.08, 0.35, dir.y);
        }
    }

    // ACES filmic tone mapping
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    let mapped = clamp((col * (a * col + b)) / (col * (c * col + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(mapped, 1.0);
}
