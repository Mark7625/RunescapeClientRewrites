use crate::rand_util::rand_f64;

pub struct FlameColours {
    current_flame_colours: [i32; 256],
    red_flame_colours: [i32; 256],
    green_flame_colours: [i32; 256],
    blue_flame_colours: [i32; 256],

    random1: i32,
    random2: i32,
}

impl FlameColours {
    pub fn new() -> Self {
        let mut red_flame_colours = [0i32; 256];
        for c in 0..64 {
            red_flame_colours[c] = c as i32 * 0x040000;
        }
        for c in 0..64 {
            red_flame_colours[c + 64] = 0xFF0000 + 0x000400 * c as i32;
        }
        for c in 0..64 {
            red_flame_colours[c + 128] = 0xFFFF00 + 0x000004 * c as i32;
        }
        for c in 0..64 {
            red_flame_colours[c + 192] = 0xFFFFFF;
        }

        let mut green_flame_colours = [0i32; 256];
        for c in 0..64 {
            green_flame_colours[c] = c as i32 * 0x000400;
        }
        for c in 0..64 {
            green_flame_colours[c + 64] = 0x00FF00 + 0x000004 * c as i32;
        }
        for c in 0..64 {
            green_flame_colours[c + 128] = 0x00FFFF + 0x040000 * c as i32;
        }
        for c in 0..64 {
            green_flame_colours[c + 192] = 0xFFFFFF;
        }

        let mut blue_flame_colours = [0i32; 256];
        for c in 0..64 {
            blue_flame_colours[c] = c as i32 * 0x000004;
        }
        for c in 0..64 {
            blue_flame_colours[c + 64] = 0x0000FF + 0x040000 * c as i32;
        }
        for c in 0..64 {
            blue_flame_colours[c + 128] = 0xFF00FF + 0x000400 * c as i32;
        }
        for c in 0..64 {
            blue_flame_colours[c + 192] = 0xFFFFFF;
        }

        FlameColours {
            current_flame_colours: [0i32; 256],
            red_flame_colours,
            green_flame_colours,
            blue_flame_colours,
            random1: 0,
            random2: 0,
        }
    }

    pub fn get_current_colour(&self, strength: i32) -> i32 {
        self.current_flame_colours[strength as usize]
    }

    pub fn change_colours(&mut self) {
        self.increment_randoms();
        self.increment_randoms();

        if self.random1 > 0 {
            for strength in 0..256usize {
                self.current_flame_colours[strength] = if self.random1 > 768 {
                    Self::rotate_flame_colour(
                        self.red_flame_colours[strength],
                        self.green_flame_colours[strength],
                        1024 - self.random1,
                    )
                } else if self.random1 > 256 {
                    self.green_flame_colours[strength]
                } else {
                    Self::rotate_flame_colour(
                        self.green_flame_colours[strength],
                        self.red_flame_colours[strength],
                        256 - self.random1,
                    )
                };
            }
        } else if self.random2 > 0 {
            for strength in 0..256usize {
                self.current_flame_colours[strength] = if self.random2 > 768 {
                    Self::rotate_flame_colour(
                        self.red_flame_colours[strength],
                        self.blue_flame_colours[strength],
                        1024 - self.random2,
                    )
                } else if self.random2 > 256 {
                    self.blue_flame_colours[strength]
                } else {
                    Self::rotate_flame_colour(
                        self.blue_flame_colours[strength],
                        self.red_flame_colours[strength],
                        256 - self.random2,
                    )
                };
            }
        } else {
            self.current_flame_colours
                .copy_from_slice(&self.red_flame_colours);
        }
    }

    fn increment_randoms(&mut self) {
        if self.random1 > 0 {
            self.random1 -= 4;
        }
        if self.random2 > 0 {
            self.random2 -= 4;
        }
        if self.random1 == 0 && self.random2 == 0 {
            let rand = (rand_f64() * 2000.0) as i32;
            if rand == 0 {
                self.random1 = 1024;
            }
            if rand == 1 {
                self.random2 = 1024;
            }
        }
    }

    fn rotate_flame_colour(r: i32, g: i32, b: i32) -> i32 {
        let alpha = 256 - b;
        ((r & 0xFF00FF)
            .wrapping_mul(alpha)
            .wrapping_add((g & 0xFF00FF).wrapping_mul(b))
            & 0xFF00FF00u32 as i32)
            .wrapping_add(
                (r & 0x00FF00)
                    .wrapping_mul(alpha)
                    .wrapping_add((g & 0x00FF00).wrapping_mul(b))
                    & 0xFF0000,
            )
            >> 8
    }
}
