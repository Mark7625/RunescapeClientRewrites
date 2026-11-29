// Rust-only: settings for client-side additions not part of the original 317 client, so they
// can be switched back to original behavior instead of being a silent, permanent deviation.
use std::path::Path;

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
                _ => {}
            }
        }
        config
    }
}
