pub mod effect;
pub mod envelope;
pub mod instrument;
pub mod midi;
pub mod output;
pub mod sound_filter;

pub use effect::EffectTable;
pub use midi::MidiPlayer;
pub use output::AudioOutput;

pub(crate) fn centibels_to_linear_gain(centibels: i32) -> f32 {
    10f32.powf(centibels as f32 / 2000.0)
}
