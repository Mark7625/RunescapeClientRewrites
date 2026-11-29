// Rust-only: the handful of things the desktop gets from the operating system and the web build
// has to get from the browser instead. Everything else in the client is the same code on both.
//
// Kept deliberately thin. If something can be written once and compile for either target, it
// belongs where it already is, not here.
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
pub use desktop::*;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::*;

// Stands in for println!, which on the web writes to a stream nothing is reading.
#[macro_export]
macro_rules! client_log {
    ($($arg:tt)*) => {
        $crate::platform::log(&format!($($arg)*))
    };
}
