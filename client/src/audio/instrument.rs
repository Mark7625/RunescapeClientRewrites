use super::envelope::Envelope;
use super::sound_filter::SoundFilter;
use crate::cache::buffer::Buffer;
use crate::rand_util::rand_f64;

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
    fn evaluate_wave(amplitude: i32, phase: i32, table: i32, noise: &[i32], sine: &[i32]) -> i32 {
        match table {
            1 => {
                if (phase & 0x7fff) < 16384 {
                    amplitude
                } else {
                    -amplitude
                }
            }
            2 => (sine[(phase & 0x7fff) as usize] * amplitude) >> 14,
            3 => (((phase & 0x7fff) * amplitude) >> 14) - amplitude,
            4 => noise[((phase / 2607) & 0x7fff) as usize] * amplitude,
            _ => 0,
        }
    }

    // Port of Instrument.synthesise(). Java's `output`/`phases`/`delays`/`volumeStep`/
    // `pitchStep`/`pitchBaseStep` scratch buffers are `private static` (shared across every
    // Instrument, computed then immediately consumed by the one caller before any other
    // Instrument's synthesise() could run) - call-local Vecs/arrays here instead, which is
    // behaviorally identical for that same sequential usage pattern (see the equivalent note on
    // SoundFilter's coefficient/invUnity fields).
    pub fn synthesise(&mut self, steps: i32, j: i32, noise: &[i32], sine: &[i32]) -> Vec<i32> {
        let mut output = vec![0i32; steps as usize];
        if j < 10 {
            return output;
        }
        let d = steps as f64 / (j as f64 + 0.0);
        let pitch_envelope = self.pitch_envelope.as_mut().unwrap();
        pitch_envelope.reset_values();
        let volume_envelope = self.volume_envelope.as_mut().unwrap();
        volume_envelope.reset_values();

        let mut pitch_modulation_step = 0i32;
        let mut pitch_modulation_base_step = 0i32;
        let mut pitch_modulation_phase = 0i32;
        if let Some(pitch_modulation_envelope) = &mut self.pitch_modulation_envelope {
            pitch_modulation_envelope.reset_values();
            self.pitch_modulation_amplitude_envelope
                .as_mut()
                .unwrap()
                .reset_values();
            pitch_modulation_step = (((pitch_modulation_envelope.end
                - pitch_modulation_envelope.start) as f64
                * 32.768)
                / d) as i32;
            pitch_modulation_base_step =
                ((pitch_modulation_envelope.start as f64 * 32.768) / d) as i32;
        }
        let mut volume_modulation_step = 0i32;
        let mut volume_modulation_base_step = 0i32;
        let mut volume_modulation_phase = 0i32;
        if let Some(volume_modulation_envelope) = &mut self.volume_modulation_envelope {
            volume_modulation_envelope.reset_values();
            self.volume_modulation_amplitude
                .as_mut()
                .unwrap()
                .reset_values();
            volume_modulation_step = (((volume_modulation_envelope.end
                - volume_modulation_envelope.start) as f64
                * 32.768)
                / d) as i32;
            volume_modulation_base_step =
                ((volume_modulation_envelope.start as f64 * 32.768) / d) as i32;
        }

        let mut phases = [0i32; 5];
        let mut delays = [0i32; 5];
        let mut volume_step = [0i32; 5];
        let mut pitch_step = [0i32; 5];
        let mut pitch_base_step = [0i32; 5];
        let pitch_envelope = self.pitch_envelope.as_ref().unwrap();
        for id in 0..5usize {
            if self.oscillation_volume[id] != 0 {
                phases[id] = 0;
                delays[id] = (self.oscillation_delay[id] as f64 * d) as i32;
                volume_step[id] = (self.oscillation_volume[id] << 14) / 100;
                pitch_step[id] = (((pitch_envelope.end - pitch_envelope.start) as f64
                    * 32.768
                    * 1.0057929410678534_f64.powi(self.oscillation_pitch[id]))
                    / d) as i32;
                pitch_base_step[id] = ((pitch_envelope.start as f64 * 32.768) / d) as i32;
            }
        }

        let pitch_envelope_form;
        {
            let pitch_envelope = self.pitch_envelope.as_mut().unwrap();
            pitch_envelope_form = pitch_envelope.form;
        }
        let pitch_modulation_form = self.pitch_modulation_envelope.as_ref().map(|e| e.form);
        let volume_modulation_form = self.volume_modulation_envelope.as_ref().map(|e| e.form);

        for offset in 0..steps {
            let mut pitch_change = self.pitch_envelope.as_mut().unwrap().step(steps);
            let mut volume_change = self.volume_envelope.as_mut().unwrap().step(steps);
            if let Some(form) = pitch_modulation_form {
                let modulation = self.pitch_modulation_envelope.as_mut().unwrap().step(steps);
                let modulation_amplitude = self
                    .pitch_modulation_amplitude_envelope
                    .as_mut()
                    .unwrap()
                    .step(steps);
                pitch_change += Self::evaluate_wave(
                    modulation_amplitude,
                    pitch_modulation_phase,
                    form,
                    noise,
                    sine,
                ) >> 1;
                pitch_modulation_phase +=
                    ((modulation * pitch_modulation_step) >> 16) + pitch_modulation_base_step;
            }
            if let Some(form) = volume_modulation_form {
                let modulation = self
                    .volume_modulation_envelope
                    .as_mut()
                    .unwrap()
                    .step(steps);
                let modulation_amplitude = self
                    .volume_modulation_amplitude
                    .as_mut()
                    .unwrap()
                    .step(steps);
                volume_change = (volume_change
                    * ((Self::evaluate_wave(
                        modulation_amplitude,
                        volume_modulation_phase,
                        form,
                        noise,
                        sine,
                    ) >> 1)
                        + 32768))
                    >> 15;
                volume_modulation_phase +=
                    ((modulation * volume_modulation_step) >> 16) + volume_modulation_base_step;
            }
            for id in 0..5usize {
                if self.oscillation_volume[id] != 0 {
                    let position = offset + delays[id];
                    if position < steps {
                        output[position as usize] += Self::evaluate_wave(
                            (volume_change * volume_step[id]) >> 15,
                            phases[id],
                            pitch_envelope_form,
                            noise,
                            sine,
                        );
                        phases[id] += ((pitch_change * pitch_step[id]) >> 16) + pitch_base_step[id];
                    }
                }
            }
        }

        if self.gating_release_envelope.is_some() {
            self.gating_release_envelope
                .as_mut()
                .unwrap()
                .reset_values();
            self.gating_attack_envelope.as_mut().unwrap().reset_values();
            let mut counter = 0i32;
            let mut muted = true;
            for position in 0..steps as usize {
                let step_on = self.gating_release_envelope.as_mut().unwrap().step(steps);
                let step_off = self.gating_attack_envelope.as_mut().unwrap().step(steps);
                let release = self.gating_release_envelope.as_ref().unwrap();
                let threshold = if muted {
                    release.start + (((release.end - release.start) * step_on) >> 8)
                } else {
                    release.start + (((release.end - release.start) * step_off) >> 8)
                };
                counter += 256;
                if counter >= threshold {
                    counter = 0;
                    muted = !muted;
                }
                if muted {
                    output[position] = 0;
                }
            }
        }

        if self.delay_time > 0 && self.delay_feedback > 0 {
            let delay = (self.delay_time as f64 * d) as i32;
            for position in delay..steps {
                output[position as usize] +=
                    (output[(position - delay) as usize] * self.delay_feedback) / 100;
            }
        }

        let filter = self.filter.as_mut().unwrap();
        if filter.pair_count[0] > 0 || filter.pair_count[1] > 0 {
            let filter_envelope = self.filter_envelope.as_mut().unwrap();
            filter_envelope.reset_values();
            let mut t = filter_envelope.step(steps + 1);
            let mut big_m = filter.compute(0, t as f32 / 65536.0);
            let mut big_n = filter.compute(1, t as f32 / 65536.0);
            if steps >= big_m + big_n {
                let mut n: i32 = 0;
                let mut delay = big_n;
                if delay > steps - big_m {
                    delay = steps - big_m;
                }
                while n < delay {
                    let mut y = (output[(n + big_m) as usize] as i64 * filter.inv_unity as i64
                        >> 16) as i32;
                    for k8 in 0..big_m {
                        y += (output[(n + big_m - 1 - k8) as usize] as i64
                            * filter.coefficient[0][k8 as usize] as i64
                            >> 16) as i32;
                    }
                    for j9 in 0..n {
                        y -= (output[(n - 1 - j9) as usize] as i64
                            * filter.coefficient[1][j9 as usize] as i64
                            >> 16) as i32;
                    }
                    output[n as usize] = y;
                    t = filter_envelope.step(steps + 1);
                    n += 1;
                }

                let step_block = 128;
                let mut delay = step_block;
                loop {
                    if delay > steps - big_m {
                        delay = steps - big_m;
                    }
                    while n < delay {
                        let mut y = (output[(n + big_m) as usize] as i64 * filter.inv_unity as i64
                            >> 16) as i32;
                        for position in 0..big_m {
                            y += (output[(n + big_m - 1 - position) as usize] as i64
                                * filter.coefficient[0][position as usize] as i64
                                >> 16) as i32;
                        }
                        for position in 0..big_n {
                            y -= (output[(n - 1 - position) as usize] as i64
                                * filter.coefficient[1][position as usize] as i64
                                >> 16) as i32;
                        }
                        output[n as usize] = y;
                        t = filter_envelope.step(steps + 1);
                        n += 1;
                    }
                    if n >= steps - big_m {
                        break;
                    }
                    big_m = filter.compute(0, t as f32 / 65536.0);
                    big_n = filter.compute(1, t as f32 / 65536.0);
                    delay += step_block;
                }
                while n < steps {
                    let mut y = 0i32;
                    for position in (n + big_m - steps)..big_m {
                        y += (output[(n + big_m - 1 - position) as usize] as i64
                            * filter.coefficient[0][position as usize] as i64
                            >> 16) as i32;
                    }
                    for position in 0..big_n {
                        y -= (output[(n - 1 - position) as usize] as i64
                            * filter.coefficient[1][position as usize] as i64
                            >> 16) as i32;
                    }
                    output[n as usize] = y;
                    n += 1;
                }
            }
        }

        for value in output.iter_mut().take(steps as usize) {
            if *value < -32768 {
                *value = -32768;
            }
            if *value > 32767 {
                *value = 32767;
            }
        }

        output
    }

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
            self.pitch_modulation_amplitude_envelope =
                Some(Box::new(pitch_modulation_amplitude_envelope));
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
