use crate::cache::buffer::Buffer;
use super::instrument::{self, Instrument};

pub struct Effect {
    // Boxed for the same reason as Instrument's envelope fields - Java's Effect holds Instrument
    // references, not inline objects.
    instruments: [Option<Box<Instrument>>; 10],
    loop_start: i32,
    loop_end: i32,
}

impl Default for Effect {
    fn default() -> Self {
        Effect { instruments: Default::default(), loop_start: 0, loop_end: 0 }
    }
}

pub struct EffectTable {
    // Boxed because Java's Effect[] array holds references, not inline objects - without
    // boxing, the mostly-empty 5000-slot Vec below would reserve space for every slot instead
    // of just the ~500 that are actually filled in.
    pub effects: Vec<Option<Box<Effect>>>,
    pub effect_delays: Vec<i32>,
    _output: Vec<u8>,
    _noise: Vec<i32>,
    _sine: Vec<i32>,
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

        EffectTable { effects, effect_delays, _output: output, _noise: noise, _sine: sine }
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
}
