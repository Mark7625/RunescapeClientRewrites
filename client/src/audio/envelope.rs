use crate::cache::buffer::Buffer;

#[derive(Default)]
pub struct Envelope {
    phase_count: i32,
    phase_duration: Vec<i32>,
    phase_peak: Vec<i32>,
    pub start: i32,
    pub end: i32,
    pub form: i32,
    critical: i32,
    phase_id: i32,
    step: i32,
    amplitude: i32,
    ticks: i32,
}

impl Envelope {
    pub fn decode(&mut self, stream: &mut Buffer) {
        self.form = stream.get_unsigned_byte();
        self.start = stream.get_int();
        self.end = stream.get_int();
        self.decode_shape(stream);
    }

    pub fn decode_shape(&mut self, stream: &mut Buffer) {
        self.phase_count = stream.get_unsigned_byte();
        self.phase_duration = vec![0; self.phase_count as usize];
        self.phase_peak = vec![0; self.phase_count as usize];
        for p in 0..self.phase_count as usize {
            self.phase_duration[p] = stream.get_unsigned_le_short();
            self.phase_peak[p] = stream.get_unsigned_le_short();
        }
    }

    pub fn reset_values(&mut self) {
        self.critical = 0;
        self.phase_id = 0;
        self.step = 0;
        self.amplitude = 0;
        self.ticks = 0;
    }

    // A zero-phase envelope (phase_count == 0) would index its own empty phase_peak/
    // phase_duration arrays here and crash in Java too (ArrayIndexOutOfBoundsException) - rather
    // than replicate that crash, this degrades to silence, consistent with this port's general
    // "don't panic on bad/edge-case data" convention (see e.g. World's packet handlers).
    pub fn step(&mut self, period: i32) -> i32 {
        if self.phase_count == 0 {
            return 0;
        }
        if self.ticks >= self.critical {
            self.amplitude = self.phase_peak[self.phase_id as usize] << 15;
            self.phase_id += 1;
            if self.phase_id >= self.phase_count {
                self.phase_id = self.phase_count - 1;
            }
            self.critical = ((self.phase_duration[self.phase_id as usize] as f64 / 65536.0)
                * period as f64) as i32;
            if self.critical > self.ticks {
                self.step = ((self.phase_peak[self.phase_id as usize] << 15) - self.amplitude)
                    / (self.critical - self.ticks);
            }
        }
        self.amplitude += self.step;
        self.ticks += 1;
        (self.amplitude - self.step) >> 15
    }
}
