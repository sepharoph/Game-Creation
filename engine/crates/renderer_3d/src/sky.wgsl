// Physically-Inspired Atmospheric Sky Dome Shader (Rayleigh/Mie Horizon Scattering,
// Glowing Sun/Moon Disc, Drifting Volumetric-Style Procedural Clouds & Night Stars)

struct SkyUniform {
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    sun_dir: vec4<f32>,
    sun_color: vec4<f32>,
    sky_zenith: vec4<f32>,
    sky_horizon: vec4<f32>,
    time_and_night: vec4<f32>, // x = time_secs, y = night_factor (0..1)
};

@group(0) @binding(0)
var<uniform> sky: SkyUniform;

struct SkyOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) vid: u32) -> SkyOut {
    // Full-screen triangle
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

fn hash21(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    let d = dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * d);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn cloud_fbm(p_in: vec2<f32>, octaves: i32) -> f32 {
    var p = p_in;
    var v = 0.0;
    var a = 0.5;
    for (var i = 0; i < octaves; i++) {
        v += a * vnoise(p);
        p = p * 2.06 + vec2<f32>(7.3, 13.1);
        a *= 0.5;
    }
    return v;
}

@fragment
fn fs_sky(in: SkyOut) -> @location(0) vec4<f32> {
    let clip = vec4<f32>(in.ndc, 1.0, 1.0);
    let world_h = sky.inv_view_proj * clip;
    let dir = normalize(world_h.xyz / world_h.w - sky.camera_pos.xyz);

    let elev = clamp(dir.y, 0.0, 1.0);
    let horizon_curve = pow(1.0 - elev, 2.6);
    var col = mix(sky.sky_zenith.rgb, sky.sky_horizon.rgb, horizon_curve);

    // Solar / Lunar Mie halo + sharp sun/moon disc
    let sun_l = normalize(sky.sun_dir.xyz);
    let sun_dot = max(dot(dir, sun_l), 0.0);
    let halo = pow(sun_dot, 12.0) * 0.45 + pow(sun_dot, 96.0) * 0.85;
    let disc = smoothstep(0.9982, 0.9994, sun_dot) * 2.6;
    col += sky.sun_color.rgb * (halo + disc);

    // Layered drifting atmospheric clouds scaled by Graphics Quality (z = 0..3)
    let quality = sky.time_and_night.z;
    if (quality >= 0.5 && dir.y > 0.03) {
        let octaves = select(2, select(4, 6, quality >= 2.5), quality >= 1.5);
        let wind = vec2<f32>(sky.time_and_night.x * 0.014, sky.time_and_night.x * 0.005);
        let plane_uv = (dir.xz / (dir.y + 0.18)) * 0.85 + wind;
        let density = cloud_fbm(plane_uv, octaves);
        let mask = smoothstep(0.47, 0.76, density) * smoothstep(0.03, 0.22, dir.y);
        let cloud_lit = mix(sky.sky_horizon.rgb * 0.65, sky.sun_color.rgb * 1.15, clamp(sun_dot * 0.8 + 0.25, 0.0, 1.0));
        col = mix(col, cloud_lit, mask * 0.72);
    }

    // Crisp starfield at Nighttime (High & Ultra)
    let night = sky.time_and_night.y;
    if (quality >= 1.5 && night > 0.15 && dir.y > 0.08) {
        let star_cell = floor(dir.xz / (dir.y + 0.15) * 95.0);
        let s = hash21(star_cell);
        if (s > 0.994) {
            let twinkle = 0.65 + 0.35 * sin(sky.time_and_night.x * 3.0 + s * 200.0);
            col += vec3<f32>(0.90, 0.94, 1.0) * twinkle * night * smoothstep(0.08, 0.35, dir.y);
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
