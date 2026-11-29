use super::drawing_area::DrawingArea;
use crate::cache::Archive;
use crate::cache::buffer::Buffer;
use crate::rand_util::JavaRandom;

pub struct GameFont {
    glyph_pixels: Vec<Vec<i8>>,
    glyph_width: Vec<i32>,
    glyph_height: Vec<i32>,
    horizontal_kerning: Vec<i32>,
    vertical_kerning: Vec<i32>,
    glyph_display_width: Vec<i32>,
    pub font_height: i32,
    strikethrough: bool,
    random: JavaRandom,
}

impl GameFont {
    pub fn new(name: &str, archive: &Archive, monospace: bool) -> Self {
        let glyph_data_bytes = archive.decompress_file(&format!("{name}.dat")).unwrap();
        let glyph_information_bytes = archive.decompress_file("index.dat").unwrap();
        let glyph_data = Buffer::new(&glyph_data_bytes);
        let mut glyph_information = Buffer::new(&glyph_information_bytes);

        let mut glyph_data = glyph_data;
        glyph_information.position = glyph_data.get_unsigned_le_short() as usize + 4;

        let start_position = glyph_information.get_unsigned_byte();
        if start_position > 0 {
            glyph_information.position += 3 * (start_position - 1) as usize;
        }

        let mut glyph_pixels: Vec<Vec<i8>> = vec![Vec::new(); 256];
        let mut glyph_width = vec![0i32; 256];
        let mut glyph_height = vec![0i32; 256];
        let mut horizontal_kerning = vec![0i32; 256];
        let mut vertical_kerning = vec![0i32; 256];
        let mut glyph_display_width = vec![0i32; 256];
        let mut font_height = 0i32;

        for g in 0..256usize {
            horizontal_kerning[g] = glyph_information.get_unsigned_byte();
            vertical_kerning[g] = glyph_information.get_unsigned_byte();
            let width = glyph_information.get_unsigned_le_short();
            let height = glyph_information.get_unsigned_le_short();
            glyph_width[g] = width;
            glyph_height[g] = height;

            let rectangular = glyph_information.get_unsigned_byte();
            let area = (width * height) as usize;
            let mut pixels = vec![0i8; area];

            if rectangular == 0 {
                for p in 0..area {
                    pixels[p] = glyph_data.get();
                }
            } else if rectangular == 1 {
                for w in 0..width {
                    for h in 0..height {
                        pixels[(w + h * width) as usize] = glyph_data.get();
                    }
                }
            }
            glyph_pixels[g] = pixels;

            if height > font_height && g < 128 {
                font_height = height;
            }

            horizontal_kerning[g] = 1;
            glyph_display_width[g] = width + 2;

            let mut active_pixels = 0i32;
            for h in (height / 7)..height {
                active_pixels += glyph_pixels[g][(h * width) as usize] as i32;
            }
            if active_pixels <= height / 7 {
                glyph_display_width[g] -= 1;
                horizontal_kerning[g] = 0;
            }

            active_pixels = 0;
            for h in (height / 7)..height {
                active_pixels += glyph_pixels[g][((width - 1) + h * width) as usize] as i32;
            }
            if active_pixels <= height / 7 {
                glyph_display_width[g] -= 1;
            }
        }

        if monospace {
            glyph_display_width[32] = glyph_display_width[73];
        } else {
            glyph_display_width[32] = glyph_display_width[105];
        }

        GameFont {
            glyph_pixels,
            glyph_width,
            glyph_height,
            horizontal_kerning,
            vertical_kerning,
            glyph_display_width,
            font_height,
            strikethrough: false,
            random: JavaRandom::new(0),
        }
    }

    fn render(
        input: &[i8],
        mut input_position: i32,
        input_width: i32,
        output: &mut [i32],
        mut output_position: i32,
        output_width: i32,
        width: i32,
        height: i32,
        colour: i32,
    ) {
        let block_count = -(width >> 2);
        let width = -(width & 3);

        for _row in -height..0 {
            for _col in block_count..0 {
                for _ in 0..4 {
                    if input[input_position as usize] != 0 {
                        output[output_position as usize] = colour;
                    }
                    input_position += 1;
                    output_position += 1;
                }
            }
            for _i in width..0 {
                if input[input_position as usize] != 0 {
                    output[output_position as usize] = colour;
                }
                input_position += 1;
                output_position += 1;
            }
            output_position += output_width;
            input_position += input_width;
        }
    }

    fn draw_glyph(
        &self,
        drawing_area: &mut DrawingArea,
        glyph_pixels: &[i8],
        mut x: i32,
        mut y: i32,
        mut width: i32,
        mut height: i32,
        colour: i32,
    ) {
        let mut output_position = x + y * drawing_area.width;
        let mut output_width = drawing_area.width - width;
        let mut input_width = 0;
        let mut input_position = 0;

        if y < drawing_area.top_y {
            let size = drawing_area.top_y - y;
            height -= size;
            y = drawing_area.top_y;
            input_position += size * width;
            output_position += size * drawing_area.width;
        }
        if y + height >= drawing_area.bottom_y {
            height -= (y + height) - drawing_area.bottom_y + 1;
        }

        if x < drawing_area.top_x {
            let size = drawing_area.top_x - x;
            width -= size;
            x = drawing_area.top_x;
            input_position += size;
            output_position += size;
            input_width += size;
            output_width += size;
        }
        if x + width >= drawing_area.bottom_x {
            let size = (x + width) - drawing_area.bottom_x + 1;
            width -= size;
            input_width += size;
            output_width += size;
        }

        if width > 0 && height > 0 {
            Self::render(
                glyph_pixels,
                input_position,
                input_width,
                &mut drawing_area.pixels,
                output_position,
                output_width,
                width,
                height,
                colour,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_alpha(
        input: &[i8],
        mut input_position: i32,
        input_width: i32,
        output: &mut [i32],
        mut output_position: i32,
        output_width: i32,
        width: i32,
        height: i32,
        raw_colour: i32,
        alpha: i32,
    ) {
        let colour = (((raw_colour & 0xff00ff).wrapping_mul(alpha) & 0xff00ff00u32 as i32)
            .wrapping_add((raw_colour & 0xff00).wrapping_mul(alpha) & 0xff0000))
            >> 8;
        let inverse_alpha = 256 - alpha;

        for _row in -height..0 {
            for _col in -width..0 {
                if input[input_position as usize] != 0 {
                    let output_colour = output[output_position as usize];
                    if output_colour & crate::gpu::GPU_VIEWPORT_UNDRAWN != 0 {
                        if raw_colour != 0 {
                            output[output_position as usize] = raw_colour;
                        }
                    } else {
                        output[output_position as usize] = ((((output_colour & 0xff00ff)
                            .wrapping_mul(inverse_alpha)
                            & 0xff00ff00u32 as i32)
                            .wrapping_add(
                                (output_colour & 0xff00).wrapping_mul(inverse_alpha) & 0xff0000,
                            ))
                            >> 8)
                            .wrapping_add(colour);
                    }
                }
                input_position += 1;
                output_position += 1;
            }
            output_position += output_width;
            input_position += input_width;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_glyph_alpha(
        &self,
        drawing_area: &mut DrawingArea,
        glyph_pixels: &[i8],
        mut x: i32,
        mut y: i32,
        mut width: i32,
        mut height: i32,
        colour: i32,
        alpha: i32,
    ) {
        let mut output_position = x + y * drawing_area.width;
        let mut output_width = drawing_area.width - width;
        let mut input_width = 0;
        let mut input_position = 0;

        if y < drawing_area.top_y {
            let size = drawing_area.top_y - y;
            height -= size;
            y = drawing_area.top_y;
            input_position += size * width;
            output_position += size * drawing_area.width;
        }
        if y + height >= drawing_area.bottom_y {
            height -= (y + height) - drawing_area.bottom_y + 1;
        }

        if x < drawing_area.top_x {
            let size = drawing_area.top_x - x;
            width -= size;
            x = drawing_area.top_x;
            input_position += size;
            output_position += size;
            input_width += size;
            output_width += size;
        }
        if x + width >= drawing_area.bottom_x {
            let size = (x + width) - drawing_area.bottom_x + 1;
            width -= size;
            input_width += size;
            output_width += size;
        }

        if width > 0 && height > 0 {
            Self::render_alpha(
                glyph_pixels,
                input_position,
                input_width,
                &mut drawing_area.pixels,
                output_position,
                output_width,
                width,
                height,
                colour,
                alpha,
            );
        }
    }

    pub fn draw_text_with_potential_shadow(
        &mut self,
        drawing_area: &mut DrawingArea,
        text: &str,
        x: i32,
        mut y: i32,
        mut current_colour: i32,
        shadowed: bool,
    ) {
        self.strikethrough = false;
        let original_x = x;
        let mut x = x;

        y -= self.font_height;

        let bytes = text.as_bytes();
        let mut c = 0usize;
        while c < bytes.len() {
            if bytes[c] == b'@' && c + 4 < bytes.len() && bytes[c + 4] == b'@' {
                let name = std::str::from_utf8(&bytes[c + 1..c + 4]).unwrap_or("");
                let colour = self.handle_embedded_effect(name);
                if colour != -1 {
                    current_colour = colour;
                }
                c += 4;
            } else {
                let character = bytes[c] as usize;
                if bytes[c] != b' ' {
                    if shadowed {
                        self.draw_glyph(
                            drawing_area,
                            &self.glyph_pixels[character].clone(),
                            x + self.horizontal_kerning[character] + 1,
                            y + self.vertical_kerning[character] + 1,
                            self.glyph_width[character],
                            self.glyph_height[character],
                            0,
                        );
                    }
                    self.draw_glyph(
                        drawing_area,
                        &self.glyph_pixels[character].clone(),
                        x + self.horizontal_kerning[character],
                        y + self.vertical_kerning[character],
                        self.glyph_width[character],
                        self.glyph_height[character],
                        current_colour,
                    );
                }
                x += self.glyph_display_width[character];
            }
            c += 1;
        }

        if self.strikethrough {
            drawing_area.draw_horizontal_line(
                y + (self.font_height as f64 * 0.7) as i32,
                original_x,
                x - original_x,
                0x800000,
            );
        }
    }

    pub fn draw_centred_text_with_potential_shadow(
        &mut self,
        drawing_area: &mut DrawingArea,
        text: &str,
        x: i32,
        y: i32,
        colour: i32,
        shadow: bool,
    ) {
        let width = self.get_text_displayed_width(text);
        self.draw_text_with_potential_shadow(drawing_area, text, x - width / 2, y, colour, shadow);
    }

    pub fn draw_text(
        &mut self,
        drawing_area: &mut DrawingArea,
        text: &str,
        x: i32,
        mut y: i32,
        colour: i32,
    ) {
        y -= self.font_height;
        let mut x = x;
        for &byte in text.as_bytes() {
            let character = byte as usize;
            if byte != b' ' {
                self.draw_glyph(
                    drawing_area,
                    &self.glyph_pixels[character].clone(),
                    x + self.horizontal_kerning[character],
                    y + self.vertical_kerning[character],
                    self.glyph_width[character],
                    self.glyph_height[character],
                    colour,
                );
            }
            x += self.glyph_display_width[character];
        }
    }

    pub fn draw_centred_text(
        &mut self,
        drawing_area: &mut DrawingArea,
        text: &str,
        x: i32,
        y: i32,
        colour: i32,
    ) {
        let width = self.get_text_width(text);
        self.draw_text(drawing_area, text, x - width / 2, y, colour);
    }

    pub fn draw_text_left(
        &mut self,
        drawing_area: &mut DrawingArea,
        text: &str,
        x: i32,
        y: i32,
        colour: i32,
    ) {
        let width = self.get_text_width(text);
        self.draw_text(drawing_area, text, x - width, y, colour);
    }

    // The "flicker" chat effect.
    pub fn draw_alpha_text_with_shadow(
        &mut self,
        drawing_area: &mut DrawingArea,
        text: &str,
        x: i32,
        mut y: i32,
        mut current_colour: i32,
        seed: i32,
    ) {
        self.random.set_seed(seed as i64);
        let alpha = 192 + (self.random.next_int() & 0x1f);
        y -= self.font_height;
        let mut x = x;

        let bytes = text.as_bytes();
        let mut c = 0usize;
        while c < bytes.len() {
            if bytes[c] == b'@' && c + 4 < bytes.len() && bytes[c + 4] == b'@' {
                let name = std::str::from_utf8(&bytes[c + 1..c + 4]).unwrap_or("");
                let colour = self.handle_embedded_effect(name);
                if colour != -1 {
                    current_colour = colour;
                }
                c += 4;
            } else {
                let character = bytes[c] as usize;
                if bytes[c] != b' ' {
                    self.draw_glyph_alpha(
                        drawing_area,
                        &self.glyph_pixels[character].clone(),
                        x + self.horizontal_kerning[character] + 1,
                        y + self.vertical_kerning[character] + 1,
                        self.glyph_width[character],
                        self.glyph_height[character],
                        0,
                        192,
                    );
                    self.draw_glyph_alpha(
                        drawing_area,
                        &self.glyph_pixels[character].clone(),
                        x + self.horizontal_kerning[character],
                        y + self.vertical_kerning[character],
                        self.glyph_width[character],
                        self.glyph_height[character],
                        current_colour,
                        alpha,
                    );
                }
                x += self.glyph_display_width[character];
                if self.random.next_int() & 3 == 0 {
                    x += 1;
                }
            }
            c += 1;
        }
    }

    // The "wave" chat effect.
    pub fn draw_vertical_sine_wave_text(
        &mut self,
        drawing_area: &mut DrawingArea,
        text: &str,
        x: i32,
        mut y: i32,
        colour: i32,
        tick: i32,
    ) {
        let width = self.get_text_width(text);
        let mut x = x - width / 2;
        y -= self.font_height;
        for (c, &byte) in text.as_bytes().iter().enumerate() {
            let character = byte as usize;
            if byte != b' ' {
                let offset = ((c as f64 / 2.0 + tick as f64 / 5.0).sin() * 5.0) as i32;
                self.draw_glyph(
                    drawing_area,
                    &self.glyph_pixels[character].clone(),
                    x + self.horizontal_kerning[character],
                    y + self.vertical_kerning[character] + offset,
                    self.glyph_width[character],
                    self.glyph_height[character],
                    colour,
                );
            }
            x += self.glyph_display_width[character];
        }
    }

    // The "shake" chat effect.
    pub fn draw_shaking_text(
        &mut self,
        drawing_area: &mut DrawingArea,
        text: &str,
        x: i32,
        mut y: i32,
        colour: i32,
        elapsed: i32,
        tick: i32,
    ) {
        let amplitude = (7.0 - elapsed as f64 / 8.0).max(0.0);
        let width = self.get_text_width(text);
        let mut x = x - width / 2;
        y -= self.font_height;
        for (c, &byte) in text.as_bytes().iter().enumerate() {
            let character = byte as usize;
            if byte != b' ' {
                let offset = ((c as f64 / 1.5 + tick as f64).sin() * amplitude) as i32;
                self.draw_glyph(
                    drawing_area,
                    &self.glyph_pixels[character].clone(),
                    x + self.horizontal_kerning[character],
                    y + self.vertical_kerning[character] + offset,
                    self.glyph_width[character],
                    self.glyph_height[character],
                    colour,
                );
            }
            x += self.glyph_display_width[character];
        }
    }

    // The "wave2" chat effect.
    pub fn draw_vertical_horizontal_sine_wave_text(
        &mut self,
        drawing_area: &mut DrawingArea,
        text: &str,
        x: i32,
        mut y: i32,
        colour: i32,
        tick: i32,
    ) {
        let width = self.get_text_width(text);
        let mut x = x - width / 2;
        y -= self.font_height;
        for (c, &byte) in text.as_bytes().iter().enumerate() {
            let character = byte as usize;
            if byte != b' ' {
                let x_offset = ((c as f64 / 5.0 + tick as f64 / 5.0).sin() * 5.0) as i32;
                let y_offset = ((c as f64 / 3.0 + tick as f64 / 5.0).sin() * 5.0) as i32;
                self.draw_glyph(
                    drawing_area,
                    &self.glyph_pixels[character].clone(),
                    x + self.horizontal_kerning[character] + x_offset,
                    y + self.vertical_kerning[character] + y_offset,
                    self.glyph_width[character],
                    self.glyph_height[character],
                    colour,
                );
            }
            x += self.glyph_display_width[character];
        }
    }

    fn handle_embedded_effect(&mut self, name: &str) -> i32 {
        match name {
            "red" => 0xff0000,
            "gre" => 65280,
            "blu" => 255,
            "yel" => 0xffff00,
            "cya" => 65535,
            "mag" => 0xff00ff,
            "whi" => 0xffffff,
            "bla" => 0,
            "lre" => 0xff9040,
            "dre" => 0x800000,
            "dbl" => 128,
            "or1" => 0xffb000,
            "or2" => 0xff7000,
            "or3" => 0xff3000,
            "gr1" => 0xc0ff00,
            "gr2" => 0x80ff00,
            "gr3" => 0x40ff00,
            "str" => {
                self.strikethrough = true;
                -1
            }
            "end" => {
                self.strikethrough = false;
                -1
            }
            _ => -1,
        }
    }

    pub fn get_text_displayed_width(&self, text: &str) -> i32 {
        let mut width = 0;
        let bytes = text.as_bytes();
        let mut c = 0usize;
        while c < bytes.len() {
            if bytes[c] == b'@' && c + 4 < bytes.len() && bytes[c + 4] == b'@' {
                c += 4;
            } else {
                width += self.glyph_display_width[bytes[c] as usize];
            }
            c += 1;
        }
        width
    }

    pub fn get_text_width(&self, text: &str) -> i32 {
        let mut width = 0;
        for &byte in text.as_bytes() {
            width += self.glyph_display_width[byte as usize];
        }
        width
    }
}
