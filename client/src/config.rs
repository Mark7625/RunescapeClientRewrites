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

pub fn set_active_far_clip(draw_distance: i32, zoom: i32) {
    ACTIVE_FAR_CLIP.store(
        draw_distance * 128 + FAR_CLIP_MARGIN + zoom.max(0),
        Ordering::Relaxed,
    );
}

pub fn active_far_clip() -> i32 {
    ACTIVE_FAR_CLIP.load(Ordering::Relaxed)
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
        }
    }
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
                _ => {}
            }
        }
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
    fn extension_scales_the_scene_the_way_the_reference_does() {
        assert_eq!(scene_size(5), 184);
        assert_eq!(scene_offset(5), (184 - 104) / 2);
        assert_eq!(resolve_draw_distance(5, 0), 65);
        assert_eq!(resolve_draw_distance(5, 40), 40);
        assert_eq!(resolve_draw_distance(5, 9999), MAX_DRAW_DISTANCE);
    }
}
