use crate::cache::buffer::Buffer;
use crate::rand_util::rand_f64;
use super::envelope::Envelope;
use super::sound_filter::SoundFilter;

// Envelope/SoundFilter fields are boxed because Java's Instrument holds object references to
// these, not inline objects - boxing keeps Instrument (and in turn Effect, which holds 10 of
// these) small instead of ballooning to the sum of every envelope inline.
#[derive(Default)]
pub struct Instrument {
    pitch_envelope: Option<Box<Envelope>>,
    volume_envelope: Option<Box<Envelope>>,
    pitch_modulation_envelope: Option<Box<Envelope>>,
    pitch_modulation_amplitude_envelope: Option<Box<Envelope>>,
    volume_modulation_envelope: Option<Box<Envelope>>,
    volume_modulation_amplitude: Option<Box<Envelope>>,
    gating_release_envelope: Option<Box<Envelope>>,
    gating_attack_envelope: Option<Box<Envelope>>,
    oscillation_volume: [i32; 10],
    oscillation_pitch: [i32; 10],
    oscillation_delay: [i32; 10],
    delay_time: i32,
    delay_feedback: i32,
    pub duration: i32,
    pub begin: i32,
    filter: Option<Box<SoundFilter>>,
    filter_envelope: Option<Box<Envelope>>,
}

pub fn initialise() -> (Vec<i32>, Vec<i32>) {
    let mut noise = vec![0i32; 32768];
    for value in noise.iter_mut() {
        *value = if rand_f64() > 0.5 { 1 } else { -1 };
    }

    let mut sine = vec![0i32; 32768];
    for (i, value) in sine.iter_mut().enumerate() {
        *value = ((i as f64 / 5215.1903).sin() * 16384.0) as i32;
    }

    (noise, sine)
}

impl Instrument {
    pub fn decode(&mut self, stream: &mut Buffer) {
        let mut pitch_envelope = Envelope::default();
        pitch_envelope.decode(stream);
        self.pitch_envelope = Some(Box::new(pitch_envelope));

        let mut volume_envelope = Envelope::default();
        volume_envelope.decode(stream);
        self.volume_envelope = Some(Box::new(volume_envelope));

        let mut option = stream.get_unsigned_byte();
        if option != 0 {
            stream.position -= 1;
            let mut pitch_modulation_envelope = Envelope::default();
            pitch_modulation_envelope.decode(stream);
            self.pitch_modulation_envelope = Some(Box::new(pitch_modulation_envelope));
            let mut pitch_modulation_amplitude_envelope = Envelope::default();
            pitch_modulation_amplitude_envelope.decode(stream);
            self.pitch_modulation_amplitude_envelope = Some(Box::new(pitch_modulation_amplitude_envelope));
        }

        option = stream.get_unsigned_byte();
        if option != 0 {
            stream.position -= 1;
            let mut volume_modulation_envelope = Envelope::default();
            volume_modulation_envelope.decode(stream);
            self.volume_modulation_envelope = Some(Box::new(volume_modulation_envelope));
            let mut volume_modulation_amplitude = Envelope::default();
            volume_modulation_amplitude.decode(stream);
            self.volume_modulation_amplitude = Some(Box::new(volume_modulation_amplitude));
        }

        option = stream.get_unsigned_byte();
        if option != 0 {
            stream.position -= 1;
            let mut gating_release_envelope = Envelope::default();
            gating_release_envelope.decode(stream);
            self.gating_release_envelope = Some(Box::new(gating_release_envelope));
            let mut gating_attack_envelope = Envelope::default();
            gating_attack_envelope.decode(stream);
            self.gating_attack_envelope = Some(Box::new(gating_attack_envelope));
        }

        for oscillation_id in 0..10 {
            let volume = stream.get_smart_b();
            if volume == 0 {
                break;
            }
            self.oscillation_volume[oscillation_id] = volume;
            self.oscillation_pitch[oscillation_id] = stream.get_smart_a();
            self.oscillation_delay[oscillation_id] = stream.get_smart_b();
        }

        self.delay_time = stream.get_smart_b();
        self.delay_feedback = stream.get_smart_b();
        self.duration = stream.get_unsigned_le_short();
        self.begin = stream.get_unsigned_le_short();

        let mut filter = SoundFilter::default();
        let mut filter_envelope = Envelope::default();
        filter.decode(stream, &mut filter_envelope);
        self.filter = Some(Box::new(filter));
        self.filter_envelope = Some(Box::new(filter_envelope));
    }
}
