use crate::cache::Archive;
use crate::cache::buffer::Buffer;
use crate::rand_util::rand_f64;

pub struct FloorDefinition {
    pub rgb_colour: i32,
    pub texture_id: i32,
    pub occlude: bool,
    pub hue2: i32,
    pub saturation: i32,
    pub lightness: i32,
    pub hue: i32,
    pub hue_divisor: i32,
    pub hsl: i32,
    name: Option<String>,
}

impl Default for FloorDefinition {
    fn default() -> Self {
        FloorDefinition {
            rgb_colour: 0,
            texture_id: -1,
            occlude: true,
            hue2: 0,
            saturation: 0,
            lightness: 0,
            hue: 0,
            hue_divisor: 0,
            hsl: 0,
            name: None,
        }
    }
}

impl FloorDefinition {
    pub fn load(archive: &Archive) -> Vec<FloorDefinition> {
        let data = archive.decompress_file("flo.dat").unwrap();
        let mut buffer = Buffer::new(&data);
        let cache_size = buffer.get_unsigned_le_short();

        let mut cache = Vec::with_capacity(cache_size as usize);
        for _ in 0..cache_size {
            let mut value = FloorDefinition::default();
            value.load_definition(&mut buffer);
            cache.push(value);
        }
        cache
    }

    fn load_definition(&mut self, stream: &mut Buffer) {
        loop {
            let opcode = stream.get_unsigned_byte();
            match opcode {
                0 => return,
                1 => {
                    self.rgb_colour = stream.get_3_bytes();
                    self.rgb_to_hls(self.rgb_colour);
                }
                2 => self.texture_id = stream.get_unsigned_byte(),
                3 => {}
                5 => self.occlude = false,
                6 => self.name = Some(stream.get_string()),
                7 => {
                    let old_hue2 = self.hue2;
                    let old_sat = self.saturation;
                    let old_light = self.lightness;
                    let old_hue = self.hue;
                    let rgb = stream.get_3_bytes();
                    self.rgb_to_hls(rgb);
                    self.hue2 = old_hue2;
                    self.saturation = old_sat;
                    self.lightness = old_light;
                    self.hue = old_hue;
                    self.hue_divisor = old_hue;
                }
                _ => {}
            }
        }
    }

    fn pack_hsl(h: i32, mut s: i32, l: i32) -> i32 {
        if l > 179 {
            s /= 2;
        }
        if l > 192 {
            s /= 2;
        }
        if l > 217 {
            s /= 2;
        }
        if l > 243 {
            s /= 2;
        }
        ((h / 4) << 10) + ((s / 32) << 7) + l / 2
    }

    fn rgb_to_hls(&mut self, rgb: i32) {
        let red = ((rgb >> 16) & 0xff) as f64 / 256.0;
        let green = ((rgb >> 8) & 0xff) as f64 / 256.0;
        let blue = (rgb & 0xff) as f64 / 256.0;
        let min_c = red.min(green).min(blue);
        let max_c = red.max(green).max(blue);
        let mut h = 0.0;
        let mut s = 0.0;
        let l = (min_c + max_c) / 2.0;
        if min_c != max_c {
            if l < 0.5 {
                s = (max_c - min_c) / (max_c + min_c);
            }
            if l >= 0.5 {
                s = (max_c - min_c) / (2.0 - max_c - min_c);
            }
            if red == max_c {
                h = (green - blue) / (max_c - min_c);
            } else if green == max_c {
                h = 2.0 + (blue - red) / (max_c - min_c);
            } else if blue == max_c {
                h = 4.0 + (red - green) / (max_c - min_c);
            }
        }
        h /= 6.0;
        self.hue2 = (h * 256.0) as i32;
        self.saturation = (s * 256.0) as i32;
        self.lightness = (l * 256.0) as i32;
        self.saturation = self.saturation.clamp(0, 255);
        self.lightness = self.lightness.clamp(0, 255);
        self.hue_divisor = if l > 0.5 {
            ((1.0 - l) * s * 512.0) as i32
        } else {
            (l * s * 512.0) as i32
        };
        if self.hue_divisor < 1 {
            self.hue_divisor = 1;
        }
        self.hue = (h * self.hue_divisor as f64) as i32;
        let random_hue = ((self.hue2 + (rand_f64() * 16.0) as i32) - 8).clamp(0, 255);
        let random_saturation = ((self.saturation + (rand_f64() * 48.0) as i32) - 24).clamp(0, 255);
        let random_lightness = ((self.lightness + (rand_f64() * 48.0) as i32) - 24).clamp(0, 255);
        self.hsl = Self::pack_hsl(random_hue, random_saturation, random_lightness);
    }
}
