// Hardware-Accelerated 2D In-Game HUD & Parchment Panel Shader (Alpha-Blended Quads + Crisp Font)

struct HudVertexInput {
    @location(0) ndc_pos: vec2<f32>,
    @location(1) color: vec4<f32>,
};

struct HudVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_hud(v: HudVertexInput) -> HudVertexOutput {
    var out: HudVertexOutput;
    out.clip_position = vec4<f32>(v.ndc_pos, 0.0, 1.0);
    out.color = v.color;
    return out;
}

@fragment
fn fs_hud(in: HudVertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}
