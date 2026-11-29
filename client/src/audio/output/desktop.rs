// OS audio-output sink, replacing Java's signlink.wavesave() native wave-file player.
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

struct ActiveSound {
    samples: Vec<i16>,
    position: usize,
}

pub struct AudioOutput {
    // Must stay alive for the stream to keep running - cpal stops playback when it drops.
    _stream: Option<cpal::Stream>,
    active: Arc<Mutex<Vec<ActiveSound>>>,
    device_sample_rate: u32,
    // Stored as f32 bits since there's no stable AtomicF32.
    volume_bits: Arc<AtomicU32>,
}

impl Drop for AudioOutput {
    fn drop(&mut self) {
        // cpal's WASAPI Stream can panic on drop if its worker thread already died (e.g. a
        // device hiccup) - that would otherwise abort the whole process via panic-in-drop.
        if let Some(stream) = self._stream.take() {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(stream)));
        }
    }
}

impl AudioOutput {
    pub fn new() -> Option<Self> {
        let host = cpal::default_host();
        let device = host.default_output_device()?;
        let config = device.default_output_config().ok()?;
        let sample_format = config.sample_format();
        let stream_config: cpal::StreamConfig = config.into();
        let channels = stream_config.channels as usize;
        let device_sample_rate = stream_config.sample_rate.0;

        let active: Arc<Mutex<Vec<ActiveSound>>> = Arc::new(Mutex::new(Vec::new()));
        let volume_bits = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        let err_fn = |err| eprintln!("[audio] output stream error: {err}");

        let stream = match sample_format {
            cpal::SampleFormat::F32 => {
                let active = active.clone();
                let volume_bits = volume_bits.clone();
                device.build_output_stream(
                    &stream_config,
                    move |data: &mut [f32], _| {
                        fill(&active, &volume_bits, channels, data, |s| s)
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::I16 => {
                let active = active.clone();
                let volume_bits = volume_bits.clone();
                device.build_output_stream(
                    &stream_config,
                    move |data: &mut [i16], _| {
                        fill(&active, &volume_bits, channels, data, |s| {
                            (s * i16::MAX as f32) as i16
                        })
                    },
                    err_fn,
                    None,
                )
            }
            cpal::SampleFormat::U16 => {
                let active = active.clone();
                let volume_bits = volume_bits.clone();
                device.build_output_stream(
                    &stream_config,
                    move |data: &mut [u16], _| {
                        fill(&active, &volume_bits, channels, data, |s| {
                            ((s * i16::MAX as f32) as i32 + 32768) as u16
                        })
                    },
                    err_fn,
                    None,
                )
            }
            other => {
                eprintln!("[audio] unsupported output sample format: {other:?}");
                return None;
            }
        }
        .ok()?;

        stream.play().ok()?;

        Some(AudioOutput {
            _stream: Some(stream),
            active,
            device_sample_rate,
            volume_bits,
        })
    }

    pub fn set_volume(&self, gain: f32) {
        self.volume_bits.store(gain.to_bits(), Ordering::Relaxed);
    }

    pub fn play_wav(&self, wav: &[u8]) {
        if wav.len() <= 44 {
            return;
        }
        let samples = resample_8bit_pcm(&wav[44..], 22050, self.device_sample_rate);
        if let Ok(mut active) = self.active.lock() {
            active.push(ActiveSound { samples, position: 0 });
        }
    }
}

fn resample_8bit_pcm(pcm: &[u8], src_rate: u32, dst_rate: u32) -> Vec<i16> {
    if pcm.is_empty() || dst_rate == 0 {
        return Vec::new();
    }
    let dst_len = (pcm.len() as u64 * dst_rate as u64 / src_rate as u64) as usize;
    let mut out = Vec::with_capacity(dst_len);
    for i in 0..dst_len {
        let src_pos = (i as u64 * src_rate as u64 / dst_rate as u64) as usize;
        let unsigned = pcm[src_pos.min(pcm.len() - 1)];
        out.push((unsigned as i16 - 128) * 256);
    }
    out
}

fn mix_sample(active: &mut Vec<ActiveSound>) -> f32 {
    let mut sum = 0.0f32;
    active.retain_mut(|sound| {
        if sound.position >= sound.samples.len() {
            return false;
        }
        sum += sound.samples[sound.position] as f32 / 32768.0;
        sound.position += 1;
        true
    });
    sum.clamp(-1.0, 1.0)
}

fn fill<T: Copy>(
    active: &Arc<Mutex<Vec<ActiveSound>>>,
    volume_bits: &AtomicU32,
    channels: usize,
    data: &mut [T],
    convert: impl Fn(f32) -> T,
) {
    let Ok(mut active) = active.lock() else {
        return;
    };
    let gain = f32::from_bits(volume_bits.load(Ordering::Relaxed));
    for frame in data.chunks_mut(channels.max(1)) {
        let sample = convert((mix_sample(&mut active) * gain).clamp(-1.0, 1.0));
        for slot in frame {
            *slot = sample;
        }
    }
}
