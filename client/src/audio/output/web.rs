// The browser's answer to the desktop's output device. Same shape, same input: the sound
// effects the client synthesises are 8-bit mono PCM in a wav wrapper, which is handed to Web
// Audio a buffer at a time rather than mixed into a stream the client fills itself.
use std::cell::Cell;

use wasm_bindgen::JsCast;

// What the client's effect synthesis runs at, and the rate the wav header would say.
const SAMPLE_RATE: f32 = 22050.0;
const WAV_HEADER: usize = 44;

pub struct AudioOutput {
    context: web_sys::AudioContext,
    gain: web_sys::GainNode,
    // A page that has never been clicked on is not allowed to make a sound, so the context
    // starts suspended and is resumed at the first attempt to play something - by which point
    // the user has clicked whatever caused it.
    resumed: Cell<bool>,
}

impl AudioOutput {
    pub fn new() -> Option<Self> {
        let context = web_sys::AudioContext::new().ok()?;
        let gain = context.create_gain().ok()?;
        gain.connect_with_audio_node(&context.destination()).ok()?;
        Some(AudioOutput {
            context,
            gain,
            resumed: Cell::new(false),
        })
    }

    pub fn set_volume(&self, gain: f32) {
        self.gain.gain().set_value(gain);
    }

    pub fn play_wav(&self, wav: &[u8]) {
        if wav.len() <= WAV_HEADER {
            return;
        }
        if !self.resumed.replace(true) {
            let _ = self.context.resume();
        }

        let pcm = &wav[WAV_HEADER..];
        let Ok(buffer) = self
            .context
            .create_buffer(1, pcm.len() as u32, SAMPLE_RATE)
        else {
            return;
        };
        // 8-bit pcm is unsigned with silence at 128; Web Audio wants -1 to 1 either side of 0.
        let samples: Vec<f32> = pcm
            .iter()
            .map(|&sample| (sample as f32 - 128.0) / 128.0)
            .collect();
        if buffer.copy_to_channel(&samples, 0).is_err() {
            return;
        }

        let Ok(source) = self.context.create_buffer_source() else {
            return;
        };
        source.set_buffer(Some(&buffer));
        // The node unhooks itself once it has finished, so nothing has to be kept to play it.
        if source
            .connect_with_audio_node(self.gain.unchecked_ref())
            .is_err()
        {
            return;
        }
        let _ = source.start();
    }
}
