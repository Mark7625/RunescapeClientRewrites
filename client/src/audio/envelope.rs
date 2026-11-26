use crate::cache::buffer::Buffer;

#[derive(Default)]
pub struct Envelope {
    phase_count: i32,
    phase_duration: Vec<i32>,
    phase_peak: Vec<i32>,
    pub start: i32,
    pub end: i32,
    pub form: i32,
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
}
