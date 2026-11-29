struct VertexIn {
    @location(0) pos: vec2<f32>,
    @location(1) depth: f32,
    @location(2) color: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) texture_id: i32,
}

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) texture_id: i32,
}

struct Viewport {
    width: f32,
    height: f32,
}

@group(0) @binding(0) var<uniform> viewport: Viewport;

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    let ndc_x = (in.pos.x / viewport.width) * 2.0 - 1.0;
    let ndc_y = 1.0 - (in.pos.y / viewport.height) * 2.0;
    out.position = vec4<f32>(ndc_x * in.depth, ndc_y * in.depth, 0.0, in.depth);
    out.color = in.color;
    out.uv = in.uv;
    out.texture_id = in.texture_id;
    return out;
}

@group(0) @binding(1) var textures: texture_2d_array<f32>;
@group(0) @binding(2) var texture_sampler: sampler;

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    if (in.texture_id < 0) {
        return in.color;
    }
    let texel = textureSample(textures, texture_sampler, in.uv, in.texture_id);
    if (texel.r == 0.0 && texel.g == 0.0 && texel.b == 0.0) {
        discard;
    }
    return vec4<f32>(texel.rgb * in.color.rgb, 1.0);
}
