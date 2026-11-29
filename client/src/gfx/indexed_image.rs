use super::drawing_area::DrawingArea;
use crate::cache::Archive;
use crate::cache::buffer::Buffer;

#[derive(Clone)]
pub struct IndexedImage {
    pub pixels: Vec<i8>,
    pub palette: Vec<i32>,
    pub width: i32,
    pub height: i32,
    pub draw_offset_x: i32,
    pub draw_offset_y: i32,
    pub resize_width: i32,
    resize_height: i32,
}

// Whether `buffer` still holds the bytes about to be read out of it. The archives are walked
// past the end on purpose - that is how the client finds out how many images a name has - so
// running out is an answer rather than a fault.
fn holds(buffer: &Buffer, bytes: usize) -> Option<()> {
    (buffer.position + bytes <= buffer.data.len()).then_some(())
}

impl IndexedImage {
    pub fn new(archive: &Archive, name: &str, id: i32) -> Self {
        Self::try_new(archive, name, id)
            .unwrap_or_else(|| panic!("image {name}[{id}] is not in the archive"))
    }

    // The original finds out how many images a name holds by reading one more than there are and
    // letting the exception say so. That answer can't be caught in a browser - wasm has no
    // unwinding, so a panic takes the client with it - hence the checks and an Option.
    pub fn try_new(archive: &Archive, name: &str, id: i32) -> Option<Self> {
        let image_data = archive.decompress_file(&format!("{name}.dat"))?;
        let metadata_data = archive.decompress_file("index.dat")?;
        let mut image_buffer = Buffer::new(&image_data);
        let mut metadata_buffer = Buffer::new(&metadata_data);

        holds(&image_buffer, 2)?;
        metadata_buffer.position = image_buffer.get_unsigned_le_short() as usize;
        holds(&metadata_buffer, 5)?;
        let resize_width = metadata_buffer.get_unsigned_le_short();
        let resize_height = metadata_buffer.get_unsigned_le_short();

        let colour_count = metadata_buffer.get_unsigned_byte();
        let mut palette = vec![0i32; colour_count as usize];
        holds(&metadata_buffer, (colour_count.max(1) as usize - 1) * 3)?;
        for c in 0..colour_count - 1 {
            palette[(c + 1) as usize] = metadata_buffer.get_3_bytes();
        }

        for _ in 0..id {
            holds(&metadata_buffer, 7)?;
            metadata_buffer.position += 2;
            let w = metadata_buffer.get_unsigned_le_short();
            let h = metadata_buffer.get_unsigned_le_short();
            image_buffer.position += (w * h) as usize;
            metadata_buffer.position += 1;
        }

        holds(&metadata_buffer, 7)?;
        let draw_offset_x = metadata_buffer.get_unsigned_byte();
        let draw_offset_y = metadata_buffer.get_unsigned_byte();
        let width = metadata_buffer.get_unsigned_le_short();
        let height = metadata_buffer.get_unsigned_le_short();
        let img_type = metadata_buffer.get_unsigned_byte();
        if width < 0 || height < 0 {
            return None;
        }
        // In usize, because the product of two garbage shorts read past the end of the archive
        // overflows an i32 and would come out as a length no allocator will entertain.
        let pixel_count = width as usize * height as usize;
        holds(&image_buffer, pixel_count)?;
        let mut pixels = vec![0i8; pixel_count];

        if img_type == 0 {
            for i in 0..pixel_count {
                pixels[i] = image_buffer.get();
            }
        } else if img_type == 1 {
            for x in 0..width {
                for y in 0..height {
                    pixels[(x + y * width) as usize] = image_buffer.get();
                }
            }
        }

        Some(IndexedImage {
            pixels,
            palette,
            width,
            height,
            draw_offset_x,
            draw_offset_y,
            resize_width,
            resize_height,
        })
    }

    pub fn draw(&self, fb: &mut DrawingArea, x: i32, y: i32) {
        let x = x + self.draw_offset_x;
        let y = y + self.draw_offset_y;
        let mut l = x + y * fb.width;
        let mut i1: i32 = 0;
        let mut height = self.height;
        let mut width = self.width;
        let mut l1 = fb.width - width;
        let mut i2: i32 = 0;
        let mut y = y;
        let mut x = x;
        if y < fb.top_y {
            let j2 = fb.top_y - y;
            height -= j2;
            y = fb.top_y;
            i1 += j2 * width;
            l += j2 * fb.width;
        }
        if y + height > fb.bottom_y {
            height -= (y + height) - fb.bottom_y;
        }
        if x < fb.top_x {
            let k2 = fb.top_x - x;
            width -= k2;
            x = fb.top_x;
            i1 += k2;
            l += k2;
            i2 += k2;
            l1 += k2;
        }
        if x + width > fb.bottom_x {
            let l2 = (x + width) - fb.bottom_x;
            width -= l2;
            i2 += l2;
            l1 += l2;
        }
        if !(width <= 0 || height <= 0) {
            self.draw_inner(fb, height, l1, l, width, i1, i2);
        }
    }

    fn draw_inner(
        &self,
        fb: &mut DrawingArea,
        i: i32,
        j: i32,
        mut k: i32,
        l: i32,
        mut i1: i32,
        j1: i32,
    ) {
        let k1 = -(l >> 2);
        let l = -(l & 3);
        for _l1 in -i..0 {
            for _i2 in k1..0 {
                for _ in 0..4 {
                    let pixel = self.pixels[i1 as usize];
                    i1 += 1;
                    if pixel != 0 {
                        fb.pixels[k as usize] = self.palette[pixel as u8 as usize];
                    }
                    k += 1;
                }
            }
            for _j2 in l..0 {
                let pixel = self.pixels[i1 as usize];
                i1 += 1;
                if pixel != 0 {
                    fb.pixels[k as usize] = self.palette[pixel as u8 as usize];
                }
                k += 1;
            }
            k += j;
            i1 += j1;
        }
    }

    pub fn resize(&mut self) {
        if self.width == self.resize_width && self.height == self.resize_height {
            return;
        }

        let mut new_pixels = vec![0i8; (self.resize_width * self.resize_height) as usize];
        let mut i = 0usize;
        for y in 0..self.height {
            for x in 0..self.width {
                let idx = x + self.draw_offset_x + (y + self.draw_offset_y) * self.resize_width;
                new_pixels[idx as usize] = self.pixels[i];
                i += 1;
            }
        }

        self.pixels = new_pixels;
        self.width = self.resize_width;
        self.height = self.resize_height;
        self.draw_offset_x = 0;
        self.draw_offset_y = 0;
    }

    pub fn resize_to_half(&mut self) {
        self.resize_width /= 2;
        self.resize_height /= 2;

        let mut new_pixels = vec![0i8; (self.resize_width * self.resize_height) as usize];
        let mut i = 0usize;
        for x in 0..self.height {
            for y in 0..self.width {
                let idx = ((y + self.draw_offset_x) >> 1)
                    + ((x + self.draw_offset_y) >> 1) * self.resize_width;
                new_pixels[idx as usize] = self.pixels[i];
                i += 1;
            }
        }

        self.pixels = new_pixels;
        self.width = self.resize_width;
        self.height = self.resize_height;
        self.draw_offset_x = 0;
        self.draw_offset_y = 0;
    }

    pub fn flip_horizontally(&mut self) {
        let mut new_pixels = vec![0i8; (self.width * self.height) as usize];
        let mut i = 0usize;
        for y in 0..self.height {
            for x in (0..self.width).rev() {
                new_pixels[i] = self.pixels[(x + y * self.width) as usize];
                i += 1;
            }
        }
        self.pixels = new_pixels;
        self.draw_offset_x = self.resize_width - self.width - self.draw_offset_x;
    }

    pub fn flip_vertically(&mut self) {
        let mut new_pixels = vec![0i8; (self.width * self.height) as usize];
        let mut i = 0usize;
        for y in (0..self.height).rev() {
            for x in 0..self.width {
                new_pixels[i] = self.pixels[(x + y * self.width) as usize];
                i += 1;
            }
        }
        self.pixels = new_pixels;
        self.draw_offset_y = self.resize_height - self.height - self.draw_offset_y;
    }

    pub fn mix_palette(&mut self, red: i32, green: i32, blue: i32) {
        for c in self.palette.iter_mut() {
            let mut r = (*c >> 16) & 0xff;
            r += red;
            r = r.clamp(0, 255);
            let mut g = (*c >> 8) & 0xff;
            g += green;
            g = g.clamp(0, 255);
            let mut b = *c & 0xff;
            b += blue;
            b = b.clamp(0, 255);
            *c = (r << 16) + (g << 8) + b;
        }
    }
}
