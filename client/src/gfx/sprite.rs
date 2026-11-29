use super::drawing_area::DrawingArea;
use crate::cache::Archive;
use crate::cache::buffer::Buffer;

pub struct Sprite {
    pub pixels: Vec<i32>,
    pub width: i32,
    pub height: i32,
    offset_x: i32,
    offset_y: i32,
    pub max_width: i32,
    pub max_height: i32,
}

// See IndexedImage's copy: whether the buffer still holds what is about to be read out of it.
fn holds(buffer: &Buffer, bytes: usize) -> Option<()> {
    (buffer.position + bytes <= buffer.data.len()).then_some(())
}

impl Sprite {
    pub fn from_archive(stream_loader: &Archive, target: &str, archive_id: i32) -> Self {
        Self::try_from_archive(stream_loader, target, archive_id)
            .unwrap_or_else(|| panic!("sprite {target}[{archive_id}] is not in the archive"))
    }

    // See IndexedImage::try_new: running off the end of the archive is how the client counts the
    // images a name holds, and in a browser that answer has to come back as a value.
    pub fn try_from_archive(
        stream_loader: &Archive,
        target: &str,
        archive_id: i32,
    ) -> Option<Self> {
        let data = stream_loader.decompress_file(&format!("{target}.dat"))?;
        let index_data = stream_loader.decompress_file("index.dat")?;
        let mut data_stream = Buffer::new(&data);
        let mut index_stream = Buffer::new(&index_data);
        holds(&data_stream, 2)?;
        index_stream.position = data_stream.get_unsigned_le_short() as usize;
        holds(&index_stream, 5)?;
        let max_width = index_stream.get_unsigned_le_short();
        let max_height = index_stream.get_unsigned_le_short();
        let length = index_stream.get_unsigned_byte();
        let mut palette = vec![0i32; length as usize];
        holds(&index_stream, (length.max(1) as usize - 1) * 3)?;
        for p in 0..length - 1 {
            palette[(p + 1) as usize] = index_stream.get_3_bytes();
            if palette[(p + 1) as usize] == 0 {
                palette[(p + 1) as usize] = 1;
            }
        }

        for _ in 0..archive_id {
            holds(&index_stream, 7)?;
            index_stream.position += 2;
            let w = index_stream.get_unsigned_le_short();
            let h = index_stream.get_unsigned_le_short();
            data_stream.position += (w * h) as usize;
            index_stream.position += 1;
        }
        holds(&index_stream, 7)?;

        let offset_x = index_stream.get_unsigned_byte();
        let offset_y = index_stream.get_unsigned_byte();
        let width = index_stream.get_unsigned_le_short();
        let height = index_stream.get_unsigned_le_short();
        let img_type = index_stream.get_unsigned_byte();
        if width < 0 || height < 0 {
            return None;
        }
        // See IndexedImage: in usize, so a garbage size can't overflow into a plausible one.
        let pixel_count = width as usize * height as usize;
        holds(&data_stream, pixel_count)?;
        let mut pixels = vec![0i32; pixel_count];
        if img_type == 0 {
            for p in 0..pixel_count {
                pixels[p] = palette[data_stream.get_unsigned_byte() as usize];
            }
        } else if img_type == 1 {
            for x in 0..width {
                for y in 0..height {
                    pixels[(x + y * width) as usize] =
                        palette[data_stream.get_unsigned_byte() as usize];
                }
            }
        }

        Some(Sprite {
            pixels,
            width,
            height,
            offset_x,
            offset_y,
            max_width,
            max_height,
        })
    }

    // Java only catches the decode failure and prints a message; this also resets to a degenerate 0x0 sprite.
    pub fn from_jpeg(bytes: &[u8]) -> Self {
        let Ok(img) = image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg) else {
            println!("Error converting jpg");
            return Sprite {
                pixels: Vec::new(),
                width: 0,
                height: 0,
                offset_x: 0,
                offset_y: 0,
                max_width: 0,
                max_height: 0,
            };
        };
        let img = img.to_rgb8();
        let width = img.width() as i32;
        let height = img.height() as i32;
        let mut pixels = vec![0i32; (width * height) as usize];
        for (i, p) in img.pixels().enumerate() {
            pixels[i] = ((p[0] as i32) << 16) + ((p[1] as i32) << 8) + p[2] as i32;
        }
        Sprite {
            pixels,
            width,
            height,
            offset_x: 0,
            offset_y: 0,
            max_width: width,
            max_height: height,
        }
    }

    pub fn blank(width: i32, height: i32) -> Self {
        Sprite {
            pixels: vec![0i32; (width * height) as usize],
            width,
            height,
            offset_x: 0,
            offset_y: 0,
            max_width: width,
            max_height: height,
        }
    }

    pub fn adjust_rgb(&mut self, adjustment_r: i32, adjustment_g: i32, adjustment_b: i32) {
        for pixel in self.pixels.iter_mut() {
            let original_colour = *pixel;
            if original_colour != 0 {
                let mut red = (original_colour >> 16) & 0xff;
                red += adjustment_r;
                red = red.clamp(1, 255);
                let mut green = (original_colour >> 8) & 0xff;
                green += adjustment_g;
                green = green.clamp(1, 255);
                let mut blue = original_colour & 0xff;
                blue += adjustment_b;
                blue = blue.clamp(1, 255);
                *pixel = (red << 16) + (green << 8) + blue;
            }
        }
    }

    fn block_copy(
        destination: &mut [i32],
        source: &[i32],
        mut destination_pointer: i32,
        mut source_pointer: i32,
        copy_length: i32,
        k: i32,
        source_block_length: i32,
        destination_block_length: i32,
    ) {
        let block_count = -(copy_length >> 2);
        let copy_length = -(copy_length & 3);
        for _i2 in -k..0 {
            for _ptr in block_count..0 {
                for _ in 0..4 {
                    destination[destination_pointer as usize] = source[source_pointer as usize];
                    destination_pointer += 1;
                    source_pointer += 1;
                }
            }
            for _ptr in copy_length..0 {
                destination[destination_pointer as usize] = source[source_pointer as usize];
                destination_pointer += 1;
                source_pointer += 1;
            }
            destination_pointer += destination_block_length;
            source_pointer += source_block_length;
        }
    }

    fn block_copy_alpha(
        destination: &mut [i32],
        source: &[i32],
        mut source_pointer: i32,
        block_count: i32,
        source_block_length: i32,
        i1: i32,
        destination_block_length: i32,
        alpha: i32,
        mut destination_pointer: i32,
    ) {
        let destination_alpha = 256 - alpha;
        for _k2 in -i1..0 {
            for _ptr in -block_count..0 {
                let source_value = source[source_pointer as usize];
                source_pointer += 1;
                if source_value != 0 {
                    let destination_value = destination[destination_pointer as usize];
                    destination[destination_pointer as usize] =
                        if destination_value & crate::gpu::GPU_VIEWPORT_UNDRAWN != 0 {
                            source_value
                        } else {
                            ((source_value & 0xff00ff).wrapping_mul(alpha).wrapping_add(
                                (destination_value & 0xff00ff).wrapping_mul(destination_alpha),
                            ) & 0xff00ff00u32 as i32)
                                .wrapping_add(
                                    (source_value & 0xff00).wrapping_mul(alpha).wrapping_add(
                                        (destination_value & 0xff00)
                                            .wrapping_mul(destination_alpha),
                                    ) & 0xff0000,
                                )
                                >> 8
                        };
                    destination_pointer += 1;
                } else {
                    destination_pointer += 1;
                }
            }
            destination_pointer += destination_block_length;
            source_pointer += source_block_length;
        }
    }

    fn block_copy_transparent(
        destination: &mut [i32],
        source: &[i32],
        mut source_pointer: i32,
        mut destination_pointer: i32,
        copy_length: i32,
        i1: i32,
        destination_block_length: i32,
        source_block_length: i32,
    ) {
        let block_count = -(copy_length >> 2);
        let copy_length = -(copy_length & 3);
        for _i2 in -i1..0 {
            for _ptr in block_count..0 {
                for _ in 0..4 {
                    let value = source[source_pointer as usize];
                    source_pointer += 1;
                    if value != 0 {
                        destination[destination_pointer as usize] = value;
                    }
                    destination_pointer += 1;
                }
            }
            for _ptr in copy_length..0 {
                let value = source[source_pointer as usize];
                source_pointer += 1;
                if value != 0 {
                    destination[destination_pointer as usize] = value;
                }
                destination_pointer += 1;
            }
            destination_pointer += destination_block_length;
            source_pointer += source_block_length;
        }
    }

    pub fn draw_image(&self, drawing_area: &mut DrawingArea, x: i32, y: i32) {
        let mut x = x + self.offset_x;
        let mut y = y + self.offset_y;
        let mut destination_offset = x + y * drawing_area.width;
        let mut source_offset = 0;
        let mut row_count = self.height;
        let mut column_count = self.width;
        let mut line_destination_offset = drawing_area.width - column_count;
        let mut line_source_offset = 0;
        if y < drawing_area.top_y {
            let clip_height = drawing_area.top_y - y;
            row_count -= clip_height;
            y = drawing_area.top_y;
            source_offset += clip_height * column_count;
            destination_offset += clip_height * drawing_area.width;
        }
        if y + row_count > drawing_area.bottom_y {
            row_count -= (y + row_count) - drawing_area.bottom_y;
        }
        if x < drawing_area.top_x {
            let clip_width = drawing_area.top_x - x;
            column_count -= clip_width;
            x = drawing_area.top_x;
            source_offset += clip_width;
            destination_offset += clip_width;
            line_source_offset += clip_width;
            line_destination_offset += clip_width;
        }
        if x + column_count > drawing_area.bottom_x {
            let clip_width = (x + column_count) - drawing_area.bottom_x;
            column_count -= clip_width;
            line_source_offset += clip_width;
            line_destination_offset += clip_width;
        }
        if !(column_count <= 0 || row_count <= 0) {
            Self::block_copy_transparent(
                &mut drawing_area.pixels,
                &self.pixels,
                source_offset,
                destination_offset,
                column_count,
                row_count,
                line_destination_offset,
                line_source_offset,
            );
        }
    }

    pub fn draw_image_alpha(&self, drawing_area: &mut DrawingArea, i: i32, j: i32) {
        let alpha = 128;
        let mut i = i + self.offset_x;
        let mut j = j + self.offset_y;
        let mut i1 = i + j * drawing_area.width;
        let mut j1 = 0;
        let mut k1 = self.height;
        let mut l1 = self.width;
        let mut i2 = drawing_area.width - l1;
        let mut j2 = 0;
        if j < drawing_area.top_y {
            let k2 = drawing_area.top_y - j;
            k1 -= k2;
            j = drawing_area.top_y;
            j1 += k2 * l1;
            i1 += k2 * drawing_area.width;
        }
        if j + k1 > drawing_area.bottom_y {
            k1 -= (j + k1) - drawing_area.bottom_y;
        }
        if i < drawing_area.top_x {
            let l2 = drawing_area.top_x - i;
            l1 -= l2;
            i = drawing_area.top_x;
            j1 += l2;
            i1 += l2;
            j2 += l2;
            i2 += l2;
        }
        if i + l1 > drawing_area.bottom_x {
            let i3 = (i + l1) - drawing_area.bottom_x;
            l1 -= i3;
            j2 += i3;
            i2 += i3;
        }
        if !(l1 <= 0 || k1 <= 0) {
            Self::block_copy_alpha(
                &mut drawing_area.pixels,
                &self.pixels,
                j1,
                l1,
                j2,
                k1,
                i2,
                alpha,
                i1,
            );
        }
    }

    pub fn draw_inverse(&self, drawing_area: &mut DrawingArea, i: i32, j: i32) {
        let mut i = i + self.offset_x;
        let mut j = j + self.offset_y;
        let mut l = i + j * drawing_area.width;
        let mut i1 = 0;
        let mut j1 = self.height;
        let mut k1 = self.width;
        let mut l1 = drawing_area.width - k1;
        let mut i2 = 0;
        if j < drawing_area.top_y {
            let j2 = drawing_area.top_y - j;
            j1 -= j2;
            j = drawing_area.top_y;
            i1 += j2 * k1;
            l += j2 * drawing_area.width;
        }
        if j + j1 > drawing_area.bottom_y {
            j1 -= (j + j1) - drawing_area.bottom_y;
        }
        if i < drawing_area.top_x {
            let k2 = drawing_area.top_x - i;
            k1 -= k2;
            i = drawing_area.top_x;
            i1 += k2;
            l += k2;
            i2 += k2;
            l1 += k2;
        }
        if i + k1 > drawing_area.bottom_x {
            let l2 = (i + k1) - drawing_area.bottom_x;
            k1 -= l2;
            i2 += l2;
            l1 += l2;
        }
        if !(k1 <= 0 || j1 <= 0) {
            Self::block_copy(
                &mut drawing_area.pixels,
                &self.pixels,
                l,
                i1,
                k1,
                j1,
                i2,
                l1,
            );
        }
    }

    pub fn draw_masked(
        &self,
        background: &super::indexed_image::IndexedImage,
        drawing_area: &mut DrawingArea,
        x: i32,
        y: i32,
    ) {
        let mut y = y + self.offset_x;
        let mut x = x + self.offset_y;
        let mut k = y + x * drawing_area.width;
        let mut l = 0;
        let mut i1 = self.height;
        let mut j1 = self.width;
        let mut k1 = drawing_area.width - j1;
        let mut l1 = 0;
        if x < drawing_area.top_y {
            let i2 = drawing_area.top_y - x;
            i1 -= i2;
            x = drawing_area.top_y;
            l += i2 * j1;
            k += i2 * drawing_area.width;
        }
        if x + i1 > drawing_area.bottom_y {
            i1 -= (x + i1) - drawing_area.bottom_y;
        }
        if y < drawing_area.top_x {
            let j2 = drawing_area.top_x - y;
            j1 -= j2;
            y = drawing_area.top_x;
            l += j2;
            k += j2;
            l1 += j2;
            k1 += j2;
        }
        if y + j1 > drawing_area.bottom_x {
            let k2 = (y + j1) - drawing_area.bottom_x;
            j1 -= k2;
            l1 += k2;
            k1 += k2;
        }
        if j1 > 0 && i1 > 0 {
            Self::draw_masked_inner(
                &self.pixels,
                j1,
                &background.pixels,
                i1,
                &mut drawing_area.pixels,
                k,
                k1,
                l,
                l1,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_masked_inner(
        source: &[i32],
        width: i32,
        mask: &[i8],
        row_count: i32,
        destination: &mut [i32],
        mut dest_pointer: i32,
        dest_row_skip: i32,
        mut source_pointer: i32,
        source_row_skip: i32,
    ) {
        let block_count = -(width >> 2);
        let remainder = -(width & 3);
        for _row in -row_count..0 {
            for _block in block_count..0 {
                for _ in 0..4 {
                    let value = source[source_pointer as usize];
                    source_pointer += 1;
                    if value != 0 && mask[dest_pointer as usize] == 0 {
                        destination[dest_pointer as usize] = value;
                    }
                    dest_pointer += 1;
                }
            }
            for _ in remainder..0 {
                let value = source[source_pointer as usize];
                source_pointer += 1;
                if value != 0 && mask[dest_pointer as usize] == 0 {
                    destination[dest_pointer as usize] = value;
                }
                dest_pointer += 1;
            }
            dest_pointer += dest_row_skip;
            source_pointer += source_row_skip;
        }
    }

    // Java's decompile turned these into consts; they were originally parameters.
    pub fn rotate_simple(&self, drawing_area: &mut DrawingArea, x: i32, y: i32, rotation: f64) {
        const CENTRE_Y: i32 = 15;
        const WIDTH: i32 = 20;
        const CENTRE_X: i32 = 15;
        const HINGE_SIZE: i32 = 256;
        const HEIGHT: i32 = 20;
        let negative_centre_x = -WIDTH / 2;
        let negative_centre_y = -HEIGHT / 2;
        let mut sine = (rotation.sin() * 65536.0) as i32;
        let mut cosine = (rotation.cos() * 65536.0) as i32;
        sine = (sine * HINGE_SIZE) >> 8;
        cosine = (cosine * HINGE_SIZE) >> 8;
        let mut row_x = (CENTRE_X << 16) + (negative_centre_y * sine + negative_centre_x * cosine);
        let mut row_y = (CENTRE_Y << 16) + (negative_centre_y * cosine - negative_centre_x * sine);
        let mut dest_row_start = x + y * drawing_area.width;
        // Java wraps this in a try/catch that swallows exceptions; bounds-checked get()/get_mut() stand in for that here.
        for _row in 0..HEIGHT {
            let mut dest_pointer = dest_row_start;
            let mut px = row_x;
            let mut py = row_y;
            for _col in -WIDTH..0 {
                let src_index = (px >> 16) + (py >> 16) * self.width;
                if let Some(&pixel) = self.pixels.get(src_index as usize) {
                    if pixel != 0 {
                        if let Some(dst) = drawing_area.pixels.get_mut(dest_pointer as usize) {
                            *dst = pixel;
                        }
                    }
                }
                dest_pointer += 1;
                px += cosine;
                py -= sine;
            }
            row_x += sine;
            row_y += cosine;
            dest_row_start += drawing_area.width;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rotate(
        &self,
        drawing_area: &mut DrawingArea,
        height: i32,
        rotation: i32,
        width_map: &[i32],
        hinge_size: i32,
        ai1: &[i32],
        centre_y: i32,
        mut y: i32,
        x: i32,
        width: i32,
        centre_x: i32,
    ) {
        // Java wraps this in a try/catch that swallows exceptions; bounds-checked gets() stand in for that here.
        let negative_centre_x = -width / 2;
        let negative_centre_y = -height / 2;
        let mut offset_y = ((rotation as f64 / 326.11).sin() * 65536.0) as i32;
        let mut offset_x = ((rotation as f64 / 326.11).cos() * 65536.0) as i32;
        offset_y = (offset_y.wrapping_mul(hinge_size)) >> 8;
        offset_x = (offset_x.wrapping_mul(hinge_size)) >> 8;
        let mut j3 = (centre_x << 16).wrapping_add(
            negative_centre_y
                .wrapping_mul(offset_y)
                .wrapping_add(negative_centre_x.wrapping_mul(offset_x)),
        );
        let mut k3 = (centre_y << 16).wrapping_add(
            negative_centre_y
                .wrapping_mul(offset_x)
                .wrapping_sub(negative_centre_x.wrapping_mul(offset_y)),
        );
        let mut l3 = x.wrapping_add(y.wrapping_mul(drawing_area.width));
        y = 0;
        while y < height {
            let i4 = ai1[y as usize];
            let mut j4 = l3.wrapping_add(i4);
            let mut k4 = j3.wrapping_add(offset_x.wrapping_mul(i4));
            let mut l4 = k3.wrapping_sub(offset_y.wrapping_mul(i4));
            let mut dx = -width_map[y as usize];
            while dx < 0 {
                let src_index = (k4 >> 16).wrapping_add((l4 >> 16).wrapping_mul(self.width));
                if let (Some(dst), Some(&src)) = (
                    drawing_area.pixels.get_mut(j4 as usize),
                    self.pixels.get(src_index as usize),
                ) {
                    *dst = src;
                }
                j4 = j4.wrapping_add(1);
                k4 = k4.wrapping_add(offset_x);
                l4 = l4.wrapping_sub(offset_y);
                dx += 1;
            }

            j3 = j3.wrapping_add(offset_y);
            k3 = k3.wrapping_add(offset_x);
            l3 = l3.wrapping_add(drawing_area.width);
            y += 1;
        }
    }

    pub fn flipped_horizontally(&self) -> Sprite {
        let mut new_pixels = vec![0i32; (self.width * self.height) as usize];
        let mut i = 0usize;
        for y in 0..self.height {
            for x in (0..self.width).rev() {
                new_pixels[i] = self.pixels[(x + y * self.width) as usize];
                i += 1;
            }
        }
        Sprite {
            pixels: new_pixels,
            width: self.width,
            height: self.height,
            offset_x: self.offset_x,
            offset_y: self.offset_y,
            max_width: self.max_width,
            max_height: self.max_height,
        }
    }

    pub fn trim(&mut self) {
        let mut target_pixels = vec![0i32; (self.max_width * self.max_height) as usize];
        for y in 0..self.height {
            let src_start = (y * self.width) as usize;
            let dst_start = (y + self.offset_y * self.max_width + self.offset_x) as usize;
            target_pixels[dst_start..dst_start + self.width as usize]
                .copy_from_slice(&self.pixels[src_start..src_start + self.width as usize]);
        }
        self.pixels = target_pixels;
        self.width = self.max_width;
        self.height = self.max_height;
        self.offset_x = 0;
        self.offset_y = 0;
    }
}
