use super::instrument::{self, Instrument};
use crate::cache::buffer::Buffer;

pub struct Effect {
    // Boxed for the same reason as Instrument's envelope fields - Java's Effect holds Instrument
    // references, not inline objects.
    instruments: [Option<Box<Instrument>>; 10],
    loop_start: i32,
    loop_end: i32,
}

impl Default for Effect {
    fn default() -> Self {
        Effect {
            instruments: Default::default(),
            loop_start: 0,
            loop_end: 0,
        }
    }
}

pub struct EffectTable {
    // Boxed because Java's Effect[] array holds references, not inline objects - without
    // boxing, the mostly-empty 5000-slot Vec below would reserve space for every slot instead
    // of just the ~500 that are actually filled in.
    pub effects: Vec<Option<Box<Effect>>>,
    pub effect_delays: Vec<i32>,
    // Java's `_output`/`output` are a single shared static byte buffer + Buffer wrapper, reused
    // by every Effect.encode() call rather than allocated per-call - same instance-vs-static
    // tradeoff noted on SoundFilter/Instrument's scratch fields.
    output: Vec<u8>,
    noise: Vec<i32>,
    sine: Vec<i32>,
}

impl EffectTable {
    pub fn load(stream_data: &[u8]) -> Self {
        let (noise, sine) = instrument::initialise();
        let output = vec![0u8; 0x6baa8];

        let mut effects: Vec<Option<Box<Effect>>> = Vec::with_capacity(5000);
        effects.resize_with(5000, || None);
        let mut effect_delays = vec![0i32; 5000];

        let mut stream = Buffer::new(stream_data);
        loop {
            let effect_id = stream.get_unsigned_le_short();
            if effect_id == 65535 {
                break;
            }
            let mut effect = Box::new(Effect::default());
            effect.decode(&mut stream);
            effect_delays[effect_id as usize] = effect.get_delay();
            effects[effect_id as usize] = Some(effect);
        }

        EffectTable {
            effects,
            effect_delays,
            output,
            noise,
            sine,
        }
    }

    // Port of Effect.data(int, int) - encodes effect `id` as a playable WAV, looped `loops`
    // times, into the shared output buffer, returning the used slice.
    pub fn data(&mut self, loops: i32, id: usize) -> Option<&[u8]> {
        let effect = self.effects.get_mut(id)?.as_mut()?;
        let len = effect.encode(loops, &mut self.output, &self.noise, &self.sine);
        Some(&self.output[0..len])
    }
}

impl Effect {
    fn decode(&mut self, stream: &mut Buffer) {
        for instrument in self.instruments.iter_mut() {
            let active = stream.get_unsigned_byte();
            if active != 0 {
                stream.position -= 1;
                let mut value = Box::new(Instrument::default());
                value.decode(stream);
                *instrument = Some(value);
            }
        }
        self.loop_start = stream.get_unsigned_le_short();
        self.loop_end = stream.get_unsigned_le_short();
    }

    fn get_delay(&mut self) -> i32 {
        let mut delay = 0x98967f;
        for instrument in self.instruments.iter().flatten() {
            if instrument.begin / 20 < delay {
                delay = instrument.begin / 20;
            }
        }

        if self.loop_start < self.loop_end && self.loop_start / 20 < delay {
            delay = self.loop_start / 20;
        }
        if delay == 0x98967f || delay == 0 {
            return 0;
        }
        for instrument in self.instruments.iter_mut().flatten() {
            instrument.begin -= delay * 20;
        }

        if self.loop_start < self.loop_end {
            self.loop_start -= delay * 20;
            self.loop_end -= delay * 20;
        }
        delay
    }

    // Port of Effect.encode(). Writes a 44-byte WAV header directly into `output` (no Buffer
    // abstraction needed - this project's Buffer type is read-only, see cache/buffer.rs), then
    // the PCM samples mix() already wrote starting at byte 44. Returns the total used length
    // (44 + size), matching Java's returned Buffer's usable range.
    fn encode(&mut self, loops: i32, output: &mut [u8], noise: &[i32], sine: &[i32]) -> usize {
        let size = self.mix(loops, output, noise, sine);
        output[0..4].copy_from_slice(&0x5249_4646u32.to_be_bytes());
        output[4..8].copy_from_slice(&(36 + size as u32).to_le_bytes());
        output[8..12].copy_from_slice(&0x5741_5645u32.to_be_bytes());
        output[12..16].copy_from_slice(&0x666d_7420u32.to_be_bytes());
        output[16..20].copy_from_slice(&16u32.to_le_bytes());
        output[20..22].copy_from_slice(&1u16.to_le_bytes());
        output[22..24].copy_from_slice(&1u16.to_le_bytes());
        output[24..28].copy_from_slice(&22050u32.to_le_bytes());
        output[28..32].copy_from_slice(&22050u32.to_le_bytes());
        output[32..34].copy_from_slice(&1u16.to_le_bytes());
        output[34..36].copy_from_slice(&8u16.to_le_bytes());
        output[36..40].copy_from_slice(&0x6461_7461u32.to_be_bytes());
        output[40..44].copy_from_slice(&(size as u32).to_le_bytes());
        44 + size as usize
    }

    // Port of Effect.mix(). `_output` is indexed with signed-byte semantics in Java
    // (`byte[] _output`); ported as `u8` here with the same bit pattern via `as u8`/wrapping
    // arithmetic, since WAV's 8-bit PCM format is unsigned-with-a-128-bias anyway (Java's -128
    // starting fill is byte 0x80, the silence level for 8-bit unsigned PCM).
    fn mix(&mut self, mut loop_count: i32, output: &mut [u8], noise: &[i32], sine: &[i32]) -> i32 {
        let mut duration = 0;
        for instrument in self.instruments.iter().flatten() {
            if instrument.duration + instrument.begin > duration {
                duration = instrument.duration + instrument.begin;
            }
        }
        if duration == 0 {
            return 0;
        }

        let step_count = (22050 * duration) / 1000;
        let mut loop_start = (22050 * self.loop_start) / 1000;
        let mut loop_end = (22050 * self.loop_end) / 1000;
        if loop_start < 0
            || loop_start > step_count
            || loop_end < 0
            || loop_end > step_count
            || loop_start >= loop_end
        {
            loop_count = 0;
        }
        let mut length = step_count + (loop_end - loop_start) * (loop_count - 1);
        for offset in 44..length + 44 {
            output[offset as usize] = 0x80;
        }

        for instrument in self.instruments.iter_mut().flatten() {
            let instrument_duration = (instrument.duration * 22050) / 1000;
            let offset = (instrument.begin * 22050) / 1000;
            let samples =
                instrument.synthesise(instrument_duration, instrument.duration, noise, sine);
            for (sample, &value) in samples
                .iter()
                .enumerate()
                .take(instrument_duration as usize)
            {
                let index = (sample as i32 + offset + 44) as usize;
                output[index] = output[index].wrapping_add((value >> 8) as u8);
            }
        }

        if loop_count > 1 {
            loop_start += 44;
            loop_end += 44;
            let step_count = step_count + 44;
            length += 44;
            let offset = length - step_count;
            if step_count - loop_end >= 0 {
                output.copy_within(
                    loop_end as usize..step_count as usize,
                    (loop_end + offset) as usize,
                );
            }
            for loop_index in 1..loop_count {
                let shift = (loop_end - loop_start) * loop_index;
                output.copy_within(
                    loop_start as usize..loop_end as usize,
                    (loop_start + shift) as usize,
                );
            }
            length -= 44;
        }
        length
    }
}
