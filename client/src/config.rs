// Rust-only: settings for client-side additions not part of the original 317 client, so they
// can be switched back to original behavior instead of being a silent, permanent deviation.
use std::path::Path;
use std::sync::atomic::{AtomicI32, Ordering};

pub const BASE_SCENE_SIZE: i32 = 104;
pub const MAX_EXTENDED_MAP_CHUNKS: u32 = 5;

pub struct ClientConfig {
    // Scroll-wheel minimap zoom - Rust-only QoL addition, the original client has no mouse wheel.
    pub minimap_scroll_zoom: bool,
    // Scroll-wheel 3D camera zoom - same deal (see Camera::zoom).
    pub world_scroll_zoom: bool,
    // Forces roof culling to always use the player's own plane instead of tracing visibility
    // toward the camera. The original client has no such option.
    pub hide_roofs: bool,
    // Real OnDemandFetcher network streaming (see ondemand.rs). Off by default: with it on, a
    // cache gap costs a network round-trip; with it off, missing data is just left out.
    pub on_demand: bool,
    pub fps_limit: u32,
    pub vsync: bool,
    pub extended_map_chunks: u32,
    pub draw_distance: u32,
    pub gpu: GpuSettings,
}

pub const MAX_FOG_DEPTH: u32 = 100;
pub const MAX_ANISOTROPIC_FILTERING: u32 = 16;
// 0 is "off"; the rest are MSAA sample counts, clamped at runtime to what the adapter reports.
pub const ANTI_ALIASING_MODES: [u32; 5] = [0, 2, 4, 8, 16];

// Rust-only: extended renderer settings, none of which exist in the original client. Every one
// of them defaults to off so an untouched config reproduces the original look exactly; only the
// fog depth and colour carry a default of their own, for when the fog is turned on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GpuSettings {
    pub fog: bool,
    // Distance from the scene edge the fog starts, in tiles.
    pub fog_depth: u32,
    // 0xRRGGBB.
    pub fog_colour: u32,
    pub anti_aliasing: u32,
    // Flat per-vertex lighting on textured faces instead of the original 7-bit lightness ramp,
    // which comes out brighter (RuneLite's "bright textures").
    pub bright_textures: bool,
    // Bilinear instead of nearest texture sampling.
    pub smooth_textures: bool,
    // 0 = off (no mipmaps either), 1 = mipmaps only, >1 = anisotropic filtering.
    pub anisotropic_filtering: u32,
    // Averages the underlay/overlay tile colours across the tiles meeting at each tile corner,
    // so neighbouring floor types fade into each other instead of changing at the tile edge.
    pub ground_blend_underlays: bool,
    pub ground_blend_overlays: bool,
}

impl Default for GpuSettings {
    fn default() -> Self {
        GpuSettings {
            fog: false,
            fog_depth: 20,
            fog_colour: 0xc8c0a9,
            anti_aliasing: 0,
            bright_textures: false,
            smooth_textures: false,
            anisotropic_filtering: 0,
            ground_blend_underlays: false,
            ground_blend_overlays: false,
        }
    }
}

// Split out of GpuSettings because the scene build is the only consumer, and it runs on data
// that has nothing to do with the presenter.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct GroundBlend {
    pub underlays: bool,
    pub overlays: bool,
}

impl GroundBlend {
    pub fn enabled(&self) -> bool {
        self.underlays || self.overlays
    }
}

impl GpuSettings {
    pub fn ground_blend(&self) -> GroundBlend {
        GroundBlend {
            underlays: self.ground_blend_underlays,
            overlays: self.ground_blend_overlays,
        }
    }

    pub fn clamped(mut self) -> Self {
        self.fog_depth = self.fog_depth.min(MAX_FOG_DEPTH);
        self.fog_colour &= 0x00ff_ffff;
        if !ANTI_ALIASING_MODES.contains(&self.anti_aliasing) {
            self.anti_aliasing = 0;
        }
        self.anisotropic_filtering = self.anisotropic_filtering.min(MAX_ANISOTROPIC_FILTERING);
        self
    }
}

pub fn scene_size(chunks: u32) -> i32 {
    BASE_SCENE_SIZE + chunks as i32 * 16
}

pub fn scene_offset(chunks: u32) -> i32 {
    chunks as i32 * 8
}

pub const BASE_DRAW_DISTANCE: i32 = 25;
pub const FAR_CLIP_MARGIN: i32 = 300;
pub const WORLD_ZOOM_MIN: i32 = -500;
pub const WORLD_ZOOM_MAX: i32 = 2000;
pub const VISIBILITY_MAP_ZOOM_LIMIT: i32 = 500;

pub fn draw_distance(chunks: u32) -> i32 {
    BASE_DRAW_DISTANCE + scene_offset(chunks)
}

pub const MAX_DRAW_DISTANCE: i32 = 200;

pub fn max_draw_distance(_chunks: u32) -> i32 {
    MAX_DRAW_DISTANCE
}

pub fn resolve_draw_distance(chunks: u32, configured: u32) -> i32 {
    if configured == 0 {
        draw_distance(chunks)
    } else {
        (configured as i32).min(max_draw_distance(chunks))
    }
}

static ACTIVE_FAR_CLIP: AtomicI32 =
    AtomicI32::new(BASE_DRAW_DISTANCE * 128 + FAR_CLIP_MARGIN);
static ACTIVE_DRAW_DISTANCE: AtomicI32 = AtomicI32::new(BASE_DRAW_DISTANCE * 128);

pub fn set_active_far_clip(draw_distance: i32, zoom: i32) {
    ACTIVE_FAR_CLIP.store(
        draw_distance * 128 + FAR_CLIP_MARGIN + zoom.max(0),
        Ordering::Relaxed,
    );
    ACTIVE_DRAW_DISTANCE.store(draw_distance * 128, Ordering::Relaxed);
}

pub fn active_far_clip() -> i32 {
    ACTIVE_FAR_CLIP.load(Ordering::Relaxed)
}

// The draw distance ring on its own, without the cull margin or the zoom slack that
// active_far_clip adds - the fog has to start inside the geometry that actually gets drawn.
pub fn active_draw_distance() -> i32 {
    ACTIVE_DRAW_DISTANCE.load(Ordering::Relaxed)
}

static ACTIVE_SCENE_SIZE: AtomicI32 = AtomicI32::new(BASE_SCENE_SIZE);
static ACTIVE_SCENE_OFFSET: AtomicI32 = AtomicI32::new(0);

pub fn set_active_scene(chunks: u32) {
    ACTIVE_SCENE_SIZE.store(scene_size(chunks), Ordering::Relaxed);
    ACTIVE_SCENE_OFFSET.store(scene_offset(chunks), Ordering::Relaxed);
    set_active_far_clip(draw_distance(chunks), 0);
}

pub fn active_scene_size() -> i32 {
    ACTIVE_SCENE_SIZE.load(Ordering::Relaxed)
}

pub fn active_scene_offset() -> i32 {
    ACTIVE_SCENE_OFFSET.load(Ordering::Relaxed)
}

impl Default for ClientConfig {
    fn default() -> Self {
        ClientConfig {
            minimap_scroll_zoom: true,
            world_scroll_zoom: true,
            hide_roofs: false,
            on_demand: false,
            fps_limit: 0,
            vsync: false,
            extended_map_chunks: 0,
            draw_distance: 0,
            gpu: GpuSettings::default(),
        }
    }
}

fn parse_bool(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case("true")
}

fn parse_colour(value: &str) -> Option<u32> {
    let value = value.trim();
    let digits = value
        .strip_prefix('#')
        .or_else(|| value.strip_prefix("0x"))
        .or_else(|| value.strip_prefix("0X"))
        .unwrap_or(value);
    u32::from_str_radix(digits, 16)
        .ok()
        .map(|colour| colour & 0x00ff_ffff)
}

impl ClientConfig {
    pub fn load(path: &Path) -> Self {
        let mut config = ClientConfig::default();
        let Ok(contents) = std::fs::read_to_string(path) else {
            return config;
        };
        for line in contents.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "minimap_scroll_zoom" => {
                    config.minimap_scroll_zoom = value.trim().eq_ignore_ascii_case("true")
                }
                "world_scroll_zoom" => {
                    config.world_scroll_zoom = value.trim().eq_ignore_ascii_case("true")
                }
                "hide_roofs" => config.hide_roofs = value.trim().eq_ignore_ascii_case("true"),
                "on_demand" => config.on_demand = value.trim().eq_ignore_ascii_case("true"),
                "fps_limit" => {
                    if let Ok(limit) = value.trim().parse() {
                        config.fps_limit = limit;
                    }
                }
                "vsync" => config.vsync = value.trim().eq_ignore_ascii_case("true"),
                "draw_distance" => {
                    if let Ok(distance) = value.trim().parse::<u32>() {
                        config.draw_distance = distance;
                    }
                }
                "extended_map_chunks" => {
                    if let Ok(chunks) = value.trim().parse::<u32>() {
                        config.extended_map_chunks = chunks.min(MAX_EXTENDED_MAP_CHUNKS);
                    }
                }
                "fog" => config.gpu.fog = parse_bool(value),
                "fog_depth" => {
                    if let Ok(depth) = value.trim().parse::<u32>() {
                        config.gpu.fog_depth = depth;
                    }
                }
                "fog_colour" | "fog_color" => {
                    if let Some(colour) = parse_colour(value) {
                        config.gpu.fog_colour = colour;
                    }
                }
                "anti_aliasing" => {
                    if let Ok(samples) = value.trim().parse::<u32>() {
                        config.gpu.anti_aliasing = samples;
                    }
                }
                "bright_textures" => config.gpu.bright_textures = parse_bool(value),
                "smooth_textures" => config.gpu.smooth_textures = parse_bool(value),
                "anisotropic_filtering" => {
                    if let Ok(level) = value.trim().parse::<u32>() {
                        config.gpu.anisotropic_filtering = level;
                    }
                }
                "ground_blend_underlays" => {
                    config.gpu.ground_blend_underlays = parse_bool(value)
                }
                "ground_blend_overlays" => config.gpu.ground_blend_overlays = parse_bool(value),
                _ => {}
            }
        }
        config.gpu = config.gpu.clamped();
        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_settings_reproduce_the_original_client() {
        assert_eq!(scene_size(0), 104);
        assert_eq!(scene_offset(0), 0);
        assert_eq!(resolve_draw_distance(0, 0), 25);
        assert_eq!(
            draw_distance(0) * 128 + FAR_CLIP_MARGIN,
            3500,
            "far clip must match the original 3500 unit cull"
        );
        set_active_scene(0);
        assert_eq!(active_scene_size(), 104);
        assert_eq!(active_scene_offset(), 0);
        assert_eq!(active_far_clip(), 3500);
    }

    #[test]
    fn extended_renderer_settings_are_all_off_by_default() {
        let gpu = GpuSettings::default();
        assert!(!gpu.fog);
        assert_eq!(gpu.anti_aliasing, 0);
        assert!(!gpu.bright_textures);
        assert!(!gpu.smooth_textures);
        assert_eq!(gpu.anisotropic_filtering, 0);
        assert!(!gpu.ground_blend_underlays);
        assert!(!gpu.ground_blend_overlays);
        assert!(
            !gpu.ground_blend().enabled(),
            "ground blending must not alter the scene unless it is asked for"
        );
    }

    #[test]
    fn out_of_range_settings_are_clamped_rather_than_passed_on() {
        let gpu = GpuSettings {
            fog_depth: 9999,
            fog_colour: 0xff_12_34_56,
            anti_aliasing: 3,
            anisotropic_filtering: 64,
            ..GpuSettings::default()
        }
        .clamped();
        assert_eq!(gpu.fog_depth, MAX_FOG_DEPTH);
        assert_eq!(gpu.fog_colour, 0x12_34_56);
        assert_eq!(gpu.anti_aliasing, 0, "a sample count no mode uses is off");
        assert_eq!(gpu.anisotropic_filtering, MAX_ANISOTROPIC_FILTERING);
    }

    #[test]
    fn extended_renderer_settings_load_from_the_config_file() {
        let path = std::env::temp_dir().join("317_gpu_settings_test.txt");
        std::fs::write(
            &path,
            concat!(
                "fog=true\n",
                "fog_depth=35\n",
                "fog_colour=#3366CC\n",
                "anti_aliasing=4\n",
                "bright_textures=true\n",
                "smooth_textures=true\n",
                "anisotropic_filtering=8\n",
                "ground_blend_underlays=true\n",
                "ground_blend_overlays=true\n",
            ),
        )
        .unwrap();
        let config = ClientConfig::load(&path);
        let _ = std::fs::remove_file(&path);

        assert!(config.gpu.fog);
        assert_eq!(config.gpu.fog_depth, 35);
        assert_eq!(config.gpu.fog_colour, 0x3366cc);
        assert_eq!(config.gpu.anti_aliasing, 4);
        assert!(config.gpu.bright_textures);
        assert!(config.gpu.smooth_textures);
        assert_eq!(config.gpu.anisotropic_filtering, 8);
        assert_eq!(
            config.gpu.ground_blend(),
            GroundBlend {
                underlays: true,
                overlays: true,
            }
        );
    }

    #[test]
    fn extension_scales_the_scene_the_way_the_reference_does() {
        assert_eq!(scene_size(5), 184);
        assert_eq!(scene_offset(5), (184 - 104) / 2);
        assert_eq!(resolve_draw_distance(5, 0), 65);
        assert_eq!(resolve_draw_distance(5, 40), 40);
        assert_eq!(resolve_draw_distance(5, 9999), MAX_DRAW_DISTANCE);
    }
}
