// OS audio-output sink, replacing Java's signlink.wavesave() native wave-file player.
//
// The browser has no device to open and no audio thread to fill, so the web build hands each
// effect to Web Audio instead of mixing a stream of its own. Everything that drives it is the
// same on both.
#[cfg(not(target_arch = "wasm32"))]
mod desktop;
#[cfg(not(target_arch = "wasm32"))]
pub use desktop::AudioOutput;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::AudioOutput;
