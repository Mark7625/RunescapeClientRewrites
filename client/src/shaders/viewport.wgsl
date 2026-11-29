struct VertexIn {
    @location(0) world: vec3<f32>,
    @location(2) hsl: u32,
    @location(3) uv: vec2<f32>,
    @location(4) texture_id: i32,
}

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) texture_id: i32,
    @location(3) fog_amount: f32,
}

struct Viewport {
    world_proj: mat4x4<f32>,
    brightness: f32,
    use_fog: f32,
    fog_depth: f32,
    draw_distance: f32,
    fog_colour: vec4<f32>,
    camera_x: f32,
    camera_z: f32,
    scene_edge_min: f32,
    scene_edge_max: f32,
    texture_light_mode: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
}

const TILE_SIZE: f32 = 128.0;
const FOG_CORNER_ROUNDING: f32 = 1.5;
const FOG_CORNER_ROUNDING_SQUARED: f32 = 2.25;

@group(0) @binding(0) var<uniform> viewport: Viewport;

fn hsl_to_rgb(packed: u32, brightness: f32) -> vec3<f32> {
    let hue = f32((packed >> 10u) & 63u) / 64.0 + 0.0078125;
    let sat = f32((packed >> 7u) & 7u) / 8.0 + 0.0625;
    let lum = f32(packed & 127u) / 128.0;

    var high: f32;
    if (lum < 0.5) {
        high = lum * (1.0 + sat);
    } else {
        high = lum + sat - lum * sat;
    }
    let low = 2.0 * lum - high;

    var hue_r = hue + 0.3333333333333333;
    if (hue_r > 1.0) {
        hue_r = hue_r - 1.0;
    }
    var hue_b = hue - 0.3333333333333333;
    if (hue_b < 0.0) {
        hue_b = hue_b + 1.0;
    }

    var rgb = vec3<f32>(lum, lum, lum);
    let channels = array<f32, 3>(hue_r, hue, hue_b);
    for (var i = 0; i < 3; i = i + 1) {
        let h = channels[i];
        var value: f32;
        if (6.0 * h < 1.0) {
            value = low + (high - low) * 6.0 * h;
        } else if (2.0 * h < 1.0) {
            value = high;
        } else if (3.0 * h < 2.0) {
            value = low + (high - low) * (0.6666666666666666 - h) * 6.0;
        } else {
            value = low;
        }
        rgb[i] = value;
    }

    let quantised = floor(rgb * 256.0) / 256.0;
    let adjusted = pow(quantised, vec3<f32>(brightness, brightness, brightness));
    return floor(adjusted * 256.0) / 255.0;
}

// Distance-from-the-scene-edge fog, the same shape as the gpu plugin's: the fade follows
// whichever edge of the drawn area is nearest, with the corners rounded off so the two fades
// don't cross in a visible diagonal.
fn fog_amount(world: vec3<f32>) -> f32 {
    if (viewport.use_fog <= 0.0 || viewport.fog_depth <= 0.0) {
        return 0.0;
    }
    let fog_west = max(viewport.scene_edge_min, viewport.camera_x - viewport.draw_distance);
    let fog_east = min(viewport.scene_edge_max, viewport.camera_x + viewport.draw_distance);
    let fog_south = max(viewport.scene_edge_min, viewport.camera_z - viewport.draw_distance);
    let fog_north = min(viewport.scene_edge_max, viewport.camera_z + viewport.draw_distance);

    let x_dist = min(world.x - fog_west, fog_east - world.x);
    let z_dist = min(world.z - fog_south, fog_north - world.z);
    let nearest = min(x_dist, z_dist);
    let second_nearest = max(x_dist, z_dist);
    let distance = nearest
        - FOG_CORNER_ROUNDING * TILE_SIZE
            * max(
                0.0,
                (nearest + FOG_CORNER_ROUNDING_SQUARED)
                    / (second_nearest + FOG_CORNER_ROUNDING_SQUARED),
            );
    let end = viewport.fog_depth * TILE_SIZE;
    return 1.0 - clamp(distance / end, 0.0, 1.0);
}

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.position = viewport.world_proj * vec4<f32>(in.world, 1.0);
    if (in.texture_id < 0) {
        out.color = vec4<f32>(hsl_to_rgb(in.hsl, viewport.brightness), 1.0);
    } else if (viewport.texture_light_mode > 0.5) {
        out.color = vec4<f32>(1.0, 1.0, 1.0, 1.0);
    } else {
        let intensity = 0.625 + 0.375 * f32(in.hsl & 127u) / 127.0;
        out.color = vec4<f32>(intensity, intensity, intensity, 1.0);
    }
    out.uv = in.uv;
    out.texture_id = in.texture_id;
    out.fog_amount = fog_amount(in.world);
    return out;
}

@group(0) @binding(1) var textures: texture_2d_array<f32>;
@group(0) @binding(2) var texture_sampler: sampler;

fn with_fog(colour: vec3<f32>, amount: f32) -> vec4<f32> {
    return vec4<f32>(mix(colour, viewport.fog_colour.rgb, amount), 1.0);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // Sampled before anything branches on the texture id, and from a layer clamped into range
    // for the untextured case. textureSample works out which mip to read from the rate the uv
    // changes between neighbouring pixels, which it can only do where every pixel in the group
    // reaches it - so WGSL only allows it from uniform control flow, and the texture id is not
    // uniform across a draw. Chrome enforces that; naga lets it pass, so the desktop and WebGL
    // builds were happy with a version WebGPU refused to compile at all.
    let layer = max(in.texture_id, 0);
    // The keyed-out texels are flagged by a zero alpha in mip 0 rather than being tested for
    // black here, so that mipmapped and filtered samples can't blend the key into the edges.
    let keyed = textureSampleLevel(textures, texture_sampler, in.uv, layer, 0.0);
    let texel = textureSample(textures, texture_sampler, in.uv, layer);

    if (in.texture_id < 0) {
        return with_fog(in.color.rgb, in.fog_amount);
    }
    if (keyed.a < 0.5) {
        discard;
    }
    return with_fog(texel.rgb * in.color.rgb, in.fog_amount);
}
