// Rust-only: a small settings file for client-side additions that aren't part of the original
// 317 client (see README's disclaimer), so they can be switched back to original behavior
// instead of being a silent, permanent deviation. Hand-rolled key=value parsing rather than
// pulling in a config crate - there's only a couple of settings to read.
use std::path::Path;

pub struct ClientConfig {
    // Scroll-wheel minimap zoom: the original 317 client has no mouse-wheel input at all, so
    // this is purely a Rust-side QoL addition - disable it here to match original behavior.
    pub minimap_scroll_zoom: bool,
    // Scroll-wheel 3D camera zoom (over the game viewport, not the minimap) - same deal, a
    // Rust-only addition (see Camera::zoom).
    pub world_scroll_zoom: bool,
}

impl Default for ClientConfig {
    fn default() -> Self {
        ClientConfig {
            minimap_scroll_zoom: true,
            world_scroll_zoom: true,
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
                _ => {}
            }
        }
        config
    }
}
