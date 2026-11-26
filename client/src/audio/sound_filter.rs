use crate::cache::buffer::Buffer;
use super::envelope::Envelope;

pub struct SoundFilter {
    pub pair_count: [i32; 2],
    pair_phase: [[[i32; 4]; 2]; 2],
    pair_magnitude: [[[i32; 4]; 2]; 2],
    unity: [i32; 2],
}

impl Default for SoundFilter {
    fn default() -> Self {
        SoundFilter { pair_count: [0; 2], pair_phase: [[[0; 4]; 2]; 2], pair_magnitude: [[[0; 4]; 2]; 2], unity: [0; 2] }
    }
}

impl SoundFilter {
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
                        self.pair_magnitude[direction][1][pair] = self.pair_magnitude[direction][0][pair];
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
