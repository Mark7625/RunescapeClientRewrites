use super::envelope::Envelope;
use crate::cache::buffer::Buffer;

// Java keeps `coefficient`/`invUnity` (and their float-precision `_coefficient`/`_invUnity`
// scratch versions) as *static* fields shared across every SoundFilter instance - Instrument.java
// calls one instrument's filter.compute() then immediately reads the results back through
// `SoundFilter.coefficient`/`SoundFilter.invUnity` by class, not through that instrument's own
// filter object. Since nothing in this port plays audio concurrently (no synthesis loop is wired
// up yet - see README.md), these are instance fields here instead of Rust statics; behaviorally
// identical for the same single-filter-computed-then-immediately-read-back usage pattern.
pub struct SoundFilter {
    pub pair_count: [i32; 2],
    pair_phase: [[[i32; 4]; 2]; 2],
    pair_magnitude: [[[i32; 4]; 2]; 2],
    unity: [i32; 2],
    coefficient_f: [[f32; 8]; 2],
    pub coefficient: [[i32; 8]; 2],
    inv_unity_f: f32,
    pub inv_unity: i32,
}

impl Default for SoundFilter {
    fn default() -> Self {
        SoundFilter {
            pair_count: [0; 2],
            pair_phase: [[[0; 4]; 2]; 2],
            pair_magnitude: [[[0; 4]; 2]; 2],
            unity: [0; 2],
            coefficient_f: [[0.0; 8]; 2],
            coefficient: [[0; 8]; 2],
            inv_unity_f: 0.0,
            inv_unity: 0,
        }
    }
}

impl SoundFilter {
    fn adapt_magnitude(&self, direction: usize, i: usize, f: f32) -> f32 {
        let mut alpha = self.pair_magnitude[direction][0][i] as f32
            + f * (self.pair_magnitude[direction][1][i] - self.pair_magnitude[direction][0][i])
                as f32;
        alpha *= 0.001525879;
        1.0 - 10f32.powf(-alpha / 20.0)
    }

    fn adapt_phase(&self, f: f32, i: usize, direction: usize) -> f32 {
        let mut alpha = self.pair_phase[direction][0][i] as f32
            + f * (self.pair_phase[direction][1][i] - self.pair_phase[direction][0][i]) as f32;
        alpha *= 0.0001220703;
        self.normalise(alpha)
    }

    // dir: 0 -> feedforward, 1 -> feedback
    pub fn compute(&mut self, direction: usize, f: f32) -> i32 {
        if direction == 0 {
            let mut f1 = self.unity[0] as f32 + (self.unity[1] - self.unity[0]) as f32 * f;
            f1 *= 0.003051758;
            self.inv_unity_f = 0.1_f32.powf(f1 / 20.0);
            self.inv_unity = (self.inv_unity_f * 65536.0) as i32;
        }
        if self.pair_count[direction] == 0 {
            return 0;
        }
        let mag = self.adapt_magnitude(direction, 0, f);
        self.coefficient_f[direction][0] = -2.0 * mag * self.adapt_phase(f, 0, direction).cos();
        self.coefficient_f[direction][1] = mag * mag;
        for pair in 1..self.pair_count[direction] as usize {
            let mag = self.adapt_magnitude(direction, pair, f);
            let phase = -2.0 * mag * self.adapt_phase(f, pair, direction).cos();
            let coeff = mag * mag;
            self.coefficient_f[direction][pair * 2 + 1] =
                self.coefficient_f[direction][pair * 2 - 1] * coeff;
            self.coefficient_f[direction][pair * 2] = self.coefficient_f[direction][pair * 2 - 1]
                * phase
                + self.coefficient_f[direction][pair * 2 - 2] * coeff;
            for j1 in (2..=pair * 2 - 1).rev() {
                self.coefficient_f[direction][j1] += self.coefficient_f[direction][j1 - 1] * phase
                    + self.coefficient_f[direction][j1 - 2] * coeff;
            }
            self.coefficient_f[direction][1] += self.coefficient_f[direction][0] * phase + coeff;
            self.coefficient_f[direction][0] += phase;
        }

        if direction == 0 {
            for pair in 0..self.pair_count[0] as usize * 2 {
                self.coefficient_f[0][pair] *= self.inv_unity_f;
            }
        }
        for pair in 0..self.pair_count[direction] as usize * 2 {
            self.coefficient[direction][pair] =
                (self.coefficient_f[direction][pair] * 65536.0) as i32;
        }

        self.pair_count[direction] * 2
    }

    // Java's `3.141593F` literal is deliberately truncated, not the real value of pi - kept
    // exact rather than swapped for std::f32::consts::PI, which would be a real (if tiny)
    // behavioral change.
    #[allow(clippy::approx_constant)]
    fn normalise(&self, alpha: f32) -> f32 {
        let f = 32.7032 * 2f32.powf(alpha);
        (f * 3.141593) / 11025.0
    }

    pub fn decode(&mut self, stream: &mut Buffer, envelope: &mut Envelope) {
        let count = stream.get_unsigned_byte();
        self.pair_count[0] = count >> 4;
        self.pair_count[1] = count & 0xf;
        if count != 0 {
            self.unity[0] = stream.get_unsigned_le_short();
            self.unity[1] = stream.get_unsigned_le_short();
            let migrated = stream.get_unsigned_byte();
            for direction in 0..2 {
                for pair in 0..self.pair_count[direction] as usize {
                    self.pair_phase[direction][0][pair] = stream.get_unsigned_le_short();
                    self.pair_magnitude[direction][0][pair] = stream.get_unsigned_le_short();
                }
            }

            for direction in 0..2 {
                for pair in 0..self.pair_count[direction] as usize {
                    if (migrated & (1 << (direction * 4) << pair)) != 0 {
                        self.pair_phase[direction][1][pair] = stream.get_unsigned_le_short();
                        self.pair_magnitude[direction][1][pair] = stream.get_unsigned_le_short();
                    } else {
                        self.pair_phase[direction][1][pair] = self.pair_phase[direction][0][pair];
                        self.pair_magnitude[direction][1][pair] =
                            self.pair_magnitude[direction][0][pair];
                    }
                }
            }

            if migrated != 0 || self.unity[1] != self.unity[0] {
                envelope.decode_shape(stream);
            }
        } else {
            self.unity[0] = 0;
            self.unity[1] = 0;
        }
    }
}
