use crate::cache::Archive;
use crate::gfx::{DrawingArea, IndexedImage};

pub struct Rasterizer {
    pub low_memory: bool,
    pub texture_images: Vec<Option<IndexedImage>>,
    texture_palettes: Vec<Option<Vec<i32>>>,
    pub hsl_to_rgb: Vec<i32>,
    texel_array_pool: Option<Vec<Vec<i32>>>,
    texel_cache: Vec<Option<Vec<i32>>>,
    pub line_offsets: Vec<i32>,
    pub centre_x: i32,
    pub centre_y: i32,
    pub loaded_texture_count: i32,
    pub sine: Vec<i32>,
    pub cosine: Vec<i32>,
    // Java's Rasterizer.alpha/restrictEdges - set by the caller (WorldController's
    // renderPlainTile/renderShapedTile) immediately before each drawShadedTriangle call, not
    // ever passed as a parameter.
    pub alpha: i32,
    pub restrict_edges: bool,
    // Java's anIntArray1468 - a 32768/i reciprocal table (index 0 unused) that method375 uses to
    // replace a per-span division with a multiply+shift.
    an_int_array_1468: Vec<i32>,
    average_texture_colour: Vec<i32>,
}

impl Rasterizer {
    pub fn new(low_memory: bool) -> Self {
        let mut texture_images = Vec::with_capacity(50);
        texture_images.resize_with(50, || None);
        let mut texel_cache = Vec::with_capacity(50);
        texel_cache.resize_with(50, || None);

        let mut sine = vec![0i32; 2048];
        let mut cosine = vec![0i32; 2048];
        for (k, (s, c)) in sine.iter_mut().zip(cosine.iter_mut()).enumerate() {
            *s = (65536.0 * (k as f64 * 0.0030679615).sin()) as i32;
            *c = (65536.0 * (k as f64 * 0.0030679615).cos()) as i32;
        }

        let mut an_int_array_1468 = vec![0i32; 512];
        for (i, slot) in an_int_array_1468.iter_mut().enumerate().skip(1) {
            *slot = 32768 / i as i32;
        }

        Rasterizer {
            low_memory,
            texture_images,
            texture_palettes: vec![None; 50],
            hsl_to_rgb: vec![0; 0x10000],
            texel_array_pool: None,
            texel_cache,
            line_offsets: Vec::new(),
            centre_x: 0,
            centre_y: 0,
            loaded_texture_count: 0,
            sine,
            cosine,
            alpha: 0,
            restrict_edges: false,
            an_int_array_1468,
            average_texture_colour: vec![0; 50],
        }
    }

    pub fn unpack_textures(&mut self, archive: &Archive) {
        let low_memory = self.low_memory;
        let results = crate::util::with_silent_panics(|| {
            crate::util::parallel_for(50, |i| {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let mut image = IndexedImage::new(archive, &i.to_string(), 0);
                    if low_memory && image.resize_width == 128 {
                        image.resize_to_half();
                    } else {
                        image.resize();
                    }
                    image
                }))
                .ok()
            })
        });

        self.loaded_texture_count = 0;
        for (i, image) in results.into_iter().enumerate() {
            if let Some(image) = image {
                self.loaded_texture_count += 1;
                self.texture_images[i] = Some(image);
            }
        }
    }

    fn adjust_brightness(rgb: i32, intensity: f64) -> i32 {
        let r = ((rgb >> 16) & 0xff) as f64 / 256.0;
        let g = ((rgb >> 8) & 0xff) as f64 / 256.0;
        let b = (rgb & 0xff) as f64 / 256.0;
        let r = r.powf(intensity);
        let g = g.powf(intensity);
        let b = b.powf(intensity);
        let byte_r = (r * 256.0) as i32;
        let byte_g = (g * 256.0) as i32;
        let byte_b = (b * 256.0) as i32;
        (byte_r << 16) + (byte_g << 8) + byte_b
    }

    pub fn calculate_palette(&mut self, mut brightness: f64) {
        brightness += crate::rand_util::rand_f64() * 0.03 - 0.015;
        let mut hsl = 0usize;
        for k in 0..512 {
            let d1 = (k / 8) as f64 / 64.0 + 0.0078125;
            let d2 = (k & 7) as f64 / 8.0 + 0.0625;
            for k1 in 0..128 {
                let d3 = k1 as f64 / 128.0;
                let (mut r, mut g, mut b) = (d3, d3, d3);
                if d2 != 0.0 {
                    let d7 = if d3 < 0.5 { d3 * (1.0 + d2) } else { (d3 + d2) - d3 * d2 };
                    let d8 = 2.0 * d3 - d7;
                    let mut d9 = d1 + 0.33333333333333331;
                    if d9 > 1.0 {
                        d9 -= 1.0;
                    }
                    let mut d11 = d1 - 0.33333333333333331;
                    if d11 < 0.0 {
                        d11 += 1.0;
                    }
                    r = if 6.0 * d9 < 1.0 {
                        d8 + (d7 - d8) * 6.0 * d9
                    } else if 2.0 * d9 < 1.0 {
                        d7
                    } else if 3.0 * d9 < 2.0 {
                        d8 + (d7 - d8) * (0.66666666666666663 - d9) * 6.0
                    } else {
                        d8
                    };
                    g = if 6.0 * d1 < 1.0 {
                        d8 + (d7 - d8) * 6.0 * d1
                    } else if 2.0 * d1 < 1.0 {
                        d7
                    } else if 3.0 * d1 < 2.0 {
                        d8 + (d7 - d8) * (0.66666666666666663 - d1) * 6.0
                    } else {
                        d8
                    };
                    b = if 6.0 * d11 < 1.0 {
                        d8 + (d7 - d8) * 6.0 * d11
                    } else if 2.0 * d11 < 1.0 {
                        d7
                    } else if 3.0 * d11 < 2.0 {
                        d8 + (d7 - d8) * (0.66666666666666663 - d11) * 6.0
                    } else {
                        d8
                    };
                }
                let byte_r = (r * 256.0) as i32;
                let byte_g = (g * 256.0) as i32;
                let byte_b = (b * 256.0) as i32;
                let mut rgb = (byte_r << 16) + (byte_g << 8) + byte_b;
                rgb = Self::adjust_brightness(rgb, brightness);
                if rgb == 0 {
                    rgb = 1;
                }
                self.hsl_to_rgb[hsl] = rgb;
                hsl += 1;
            }
        }

        for texture_id in 0..50usize {
            if let Some(image) = &self.texture_images[texture_id] {
                let mut palette = vec![0i32; image.palette.len()];
                for (colour, value) in palette.iter_mut().enumerate() {
                    *value = Self::adjust_brightness(image.palette[colour], brightness);
                    if (*value & 0xf8f8ff) == 0 && colour != 0 {
                        *value = 1;
                    }
                }
                self.texture_palettes[texture_id] = Some(palette);
            }
        }

        for texture_id in 0..50 {
            self.reset_texture(texture_id);
        }
    }

    fn reset_texture(&mut self, texture_id: usize) {
        if self.texel_cache[texture_id].is_none() {
            return;
        }
        if let Some(pool) = &mut self.texel_array_pool {
            if let Some(texels) = self.texel_cache[texture_id].take() {
                pool.push(texels);
            }
        }
    }

    pub fn reset_textures(&mut self) {
        if self.texel_array_pool.is_none() {
            let texel_size = if self.low_memory { 16384 } else { 0x10000 };
            self.texel_array_pool = Some((0..20).map(|_| vec![0i32; texel_size]).collect());
            self.texel_cache = vec![None; 50];
        }
    }

    pub fn set_bounds(&mut self, width: i32, height: i32) {
        self.line_offsets = (0..height).map(|y| width * y).collect();
        self.centre_x = width / 2;
        self.centre_y = height / 2;
    }

    pub fn get_average_texture_colour(&mut self, texture_id: usize) -> i32 {
        if self.average_texture_colour[texture_id] != 0 {
            return self.average_texture_colour[texture_id];
        }
        let mut red = 0;
        let mut green = 0;
        let mut blue = 0;
        let palette = self.texture_palettes[texture_id].as_ref().unwrap();
        let colour_count = palette.len() as i32;
        for &colour in palette {
            red += (colour >> 16) & 0xff;
            green += (colour >> 8) & 0xff;
            blue += colour & 0xff;
        }
        let mut rgb = ((red / colour_count) << 16) + ((green / colour_count) << 8) + blue / colour_count;
        rgb = Self::adjust_brightness(rgb, 1.4);
        if rgb == 0 {
            rgb = 1;
        }
        self.average_texture_colour[texture_id] = rgb;
        rgb
    }

    // Port of Rasterizer.drawShadedTriangle() - a sorted-scanline gouraud triangle fill. `z_a`/
    // `z_b`/`z_c` are packed-HSL colour values (not depth), one per vertex, interpolated per
    // scanline exactly like x. Kept close to Java's own variable names (j2/k2/l2/i3/j3/k3,
    // x_a/x_b/x_c, ...) rather than renamed, since this is dense fixed-point edge-walking code
    // where a transcription slip would silently corrupt pixels rather than panic.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_shaded_triangle(
        &self,
        drawing_area: &mut DrawingArea,
        mut y_a: i32,
        mut y_b: i32,
        mut y_c: i32,
        mut x_a: i32,
        mut x_b: i32,
        mut x_c: i32,
        mut z_a: i32,
        mut z_b: i32,
        mut z_c: i32,
    ) {
        let mut j2 = 0;
        let mut k2 = 0;
        if y_b != y_a {
            j2 = ((x_b - x_a) << 16) / (y_b - y_a);
            k2 = ((z_b - z_a) << 15) / (y_b - y_a);
        }
        let mut l2 = 0;
        let mut i3 = 0;
        if y_c != y_b {
            l2 = ((x_c - x_b) << 16) / (y_c - y_b);
            i3 = ((z_c - z_b) << 15) / (y_c - y_b);
        }
        let mut j3 = 0;
        let mut k3 = 0;
        if y_c != y_a {
            j3 = ((x_a - x_c) << 16) / (y_a - y_c);
            k3 = ((z_a - z_c) << 15) / (y_a - y_c);
        }
        let bottom_y = drawing_area.bottom_y;
        let width = drawing_area.width;

        if y_a <= y_b && y_a <= y_c {
            if y_a >= bottom_y {
                return;
            }
            if y_b > bottom_y {
                y_b = bottom_y;
            }
            if y_c > bottom_y {
                y_c = bottom_y;
            }
            if y_b < y_c {
                x_a <<= 16;
                x_c = x_a;
                z_a <<= 15;
                z_c = z_a;
                if y_a < 0 {
                    x_c -= j3 * y_a;
                    x_a -= j2 * y_a;
                    z_c -= k3 * y_a;
                    z_a -= k2 * y_a;
                    y_a = 0;
                }
                x_b <<= 16;
                z_b <<= 15;
                if y_b < 0 {
                    x_b -= l2 * y_b;
                    z_b -= i3 * y_b;
                    y_b = 0;
                }
                if (y_a != y_b && j3 < j2) || (y_a == y_b && j3 > l2) {
                    y_c -= y_b;
                    y_b -= y_a;
                    let mut row = self.line_offsets[y_a as usize];
                    for _ in 0..y_b {
                        self.fill_shaded_span(drawing_area, row, x_c >> 16, x_a >> 16, z_c >> 7, z_a >> 7);
                        x_c += j3;
                        x_a += j2;
                        z_c += k3;
                        z_a += k2;
                        row += width;
                    }
                    for _ in 0..y_c {
                        self.fill_shaded_span(drawing_area, row, x_c >> 16, x_b >> 16, z_c >> 7, z_b >> 7);
                        x_c += j3;
                        x_b += l2;
                        z_c += k3;
                        z_b += i3;
                        row += width;
                    }
                    return;
                }
                y_c -= y_b;
                y_b -= y_a;
                let mut row = self.line_offsets[y_a as usize];
                for _ in 0..y_b {
                    self.fill_shaded_span(drawing_area, row, x_a >> 16, x_c >> 16, z_a >> 7, z_c >> 7);
                    x_c += j3;
                    x_a += j2;
                    z_c += k3;
                    z_a += k2;
                    row += width;
                }
                for _ in 0..y_c {
                    self.fill_shaded_span(drawing_area, row, x_b >> 16, x_c >> 16, z_b >> 7, z_c >> 7);
                    x_c += j3;
                    x_b += l2;
                    z_c += k3;
                    z_b += i3;
                    row += width;
                }
                return;
            }
            x_a <<= 16;
            x_b = x_a;
            z_a <<= 15;
            z_b = z_a;
            if y_a < 0 {
                x_b -= j3 * y_a;
                x_a -= j2 * y_a;
                z_b -= k3 * y_a;
                z_a -= k2 * y_a;
                y_a = 0;
            }
            x_c <<= 16;
            z_c <<= 15;
            if y_c < 0 {
                x_c -= l2 * y_c;
                z_c -= i3 * y_c;
                y_c = 0;
            }
            if (y_a != y_c && j3 < j2) || (y_a == y_c && l2 > j2) {
                y_b -= y_c;
                y_c -= y_a;
                let mut row = self.line_offsets[y_a as usize];
                for _ in 0..y_c {
                    self.fill_shaded_span(drawing_area, row, x_b >> 16, x_a >> 16, z_b >> 7, z_a >> 7);
                    x_b += j3;
                    x_a += j2;
                    z_b += k3;
                    z_a += k2;
                    row += width;
                }
                for _ in 0..y_b {
                    self.fill_shaded_span(drawing_area, row, x_c >> 16, x_a >> 16, z_c >> 7, z_a >> 7);
                    x_c += l2;
                    x_a += j2;
                    z_c += i3;
                    z_a += k2;
                    row += width;
                }
                return;
            }
            y_b -= y_c;
            y_c -= y_a;
            let mut row = self.line_offsets[y_a as usize];
            for _ in 0..y_c {
                self.fill_shaded_span(drawing_area, row, x_a >> 16, x_b >> 16, z_a >> 7, z_b >> 7);
                x_b += j3;
                x_a += j2;
                z_b += k3;
                z_a += k2;
                row += width;
            }
            for _ in 0..y_b {
                self.fill_shaded_span(drawing_area, row, x_a >> 16, x_c >> 16, z_a >> 7, z_c >> 7);
                x_c += l2;
                x_a += j2;
                z_c += i3;
                z_a += k2;
                row += width;
            }
            return;
        }
        if y_b <= y_c {
            if y_b >= bottom_y {
                return;
            }
            if y_c > bottom_y {
                y_c = bottom_y;
            }
            if y_a > bottom_y {
                y_a = bottom_y;
            }
            if y_c < y_a {
                x_b <<= 16;
                x_a = x_b;
                z_b <<= 15;
                z_a = z_b;
                if y_b < 0 {
                    x_a -= j2 * y_b;
                    x_b -= l2 * y_b;
                    z_a -= k2 * y_b;
                    z_b -= i3 * y_b;
                    y_b = 0;
                }
                x_c <<= 16;
                z_c <<= 15;
                if y_c < 0 {
                    x_c -= j3 * y_c;
                    z_c -= k3 * y_c;
                    y_c = 0;
                }
                if (y_b != y_c && j2 < l2) || (y_b == y_c && j2 > j3) {
                    y_a -= y_c;
                    y_c -= y_b;
                    let mut row = self.line_offsets[y_b as usize];
                    for _ in 0..y_c {
                        self.fill_shaded_span(drawing_area, row, x_a >> 16, x_b >> 16, z_a >> 7, z_b >> 7);
                        x_a += j2;
                        x_b += l2;
                        z_a += k2;
                        z_b += i3;
                        row += width;
                    }
                    for _ in 0..y_a {
                        self.fill_shaded_span(drawing_area, row, x_a >> 16, x_c >> 16, z_a >> 7, z_c >> 7);
                        x_a += j2;
                        x_c += j3;
                        z_a += k2;
                        z_c += k3;
                        row += width;
                    }
                    return;
                }
                y_a -= y_c;
                y_c -= y_b;
                let mut row = self.line_offsets[y_b as usize];
                for _ in 0..y_c {
                    self.fill_shaded_span(drawing_area, row, x_b >> 16, x_a >> 16, z_b >> 7, z_a >> 7);
                    x_a += j2;
                    x_b += l2;
                    z_a += k2;
                    z_b += i3;
                    row += width;
                }
                for _ in 0..y_a {
                    self.fill_shaded_span(drawing_area, row, x_c >> 16, x_a >> 16, z_c >> 7, z_a >> 7);
                    x_a += j2;
                    x_c += j3;
                    z_a += k2;
                    z_c += k3;
                    row += width;
                }
                return;
            }
            x_b <<= 16;
            x_c = x_b;
            z_b <<= 15;
            z_c = z_b;
            if y_b < 0 {
                x_c -= j2 * y_b;
                x_b -= l2 * y_b;
                z_c -= k2 * y_b;
                z_b -= i3 * y_b;
                y_b = 0;
            }
            x_a <<= 16;
            z_a <<= 15;
            if y_a < 0 {
                x_a -= j3 * y_a;
                z_a -= k3 * y_a;
                y_a = 0;
            }
            if j2 < l2 {
                y_c -= y_a;
                y_a -= y_b;
                let mut row = self.line_offsets[y_b as usize];
                for _ in 0..y_a {
                    self.fill_shaded_span(drawing_area, row, x_c >> 16, x_b >> 16, z_c >> 7, z_b >> 7);
                    x_c += j2;
                    x_b += l2;
                    z_c += k2;
                    z_b += i3;
                    row += width;
                }
                for _ in 0..y_c {
                    self.fill_shaded_span(drawing_area, row, x_a >> 16, x_b >> 16, z_a >> 7, z_b >> 7);
                    x_a += j3;
                    x_b += l2;
                    z_a += k3;
                    z_b += i3;
                    row += width;
                }
                return;
            }
            y_c -= y_a;
            y_a -= y_b;
            let mut row = self.line_offsets[y_b as usize];
            for _ in 0..y_a {
                self.fill_shaded_span(drawing_area, row, x_b >> 16, x_c >> 16, z_b >> 7, z_c >> 7);
                x_c += j2;
                x_b += l2;
                z_c += k2;
                z_b += i3;
                row += width;
            }
            for _ in 0..y_c {
                self.fill_shaded_span(drawing_area, row, x_b >> 16, x_a >> 16, z_b >> 7, z_a >> 7);
                x_a += j3;
                x_b += l2;
                z_a += k3;
                z_b += i3;
                row += width;
            }
            return;
        }
        if y_c >= bottom_y {
            return;
        }
        if y_a > bottom_y {
            y_a = bottom_y;
        }
        if y_b > bottom_y {
            y_b = bottom_y;
        }
        if y_a < y_b {
            x_c <<= 16;
            x_b = x_c;
            z_c <<= 15;
            z_b = z_c;
            if y_c < 0 {
                x_b -= l2 * y_c;
                x_c -= j3 * y_c;
                z_b -= i3 * y_c;
                z_c -= k3 * y_c;
                y_c = 0;
            }
            x_a <<= 16;
            z_a <<= 15;
            if y_a < 0 {
                x_a -= j2 * y_a;
                z_a -= k2 * y_a;
                y_a = 0;
            }
            if l2 < j3 {
                y_b -= y_a;
                y_a -= y_c;
                let mut row = self.line_offsets[y_c as usize];
                for _ in 0..y_a {
                    self.fill_shaded_span(drawing_area, row, x_b >> 16, x_c >> 16, z_b >> 7, z_c >> 7);
                    x_b += l2;
                    x_c += j3;
                    z_b += i3;
                    z_c += k3;
                    row += width;
                }
                for _ in 0..y_b {
                    self.fill_shaded_span(drawing_area, row, x_b >> 16, x_a >> 16, z_b >> 7, z_a >> 7);
                    x_b += l2;
                    x_a += j2;
                    z_b += i3;
                    z_a += k2;
                    row += width;
                }
                return;
            }
            y_b -= y_a;
            y_a -= y_c;
            let mut row = self.line_offsets[y_c as usize];
            for _ in 0..y_a {
                self.fill_shaded_span(drawing_area, row, x_c >> 16, x_b >> 16, z_c >> 7, z_b >> 7);
                x_b += l2;
                x_c += j3;
                z_b += i3;
                z_c += k3;
                row += width;
            }
            for _ in 0..y_b {
                self.fill_shaded_span(drawing_area, row, x_a >> 16, x_b >> 16, z_a >> 7, z_b >> 7);
                x_b += l2;
                x_a += j2;
                z_b += i3;
                z_a += k2;
                row += width;
            }
            return;
        }
        x_c <<= 16;
        x_a = x_c;
        z_c <<= 15;
        z_a = z_c;
        if y_c < 0 {
            x_a -= l2 * y_c;
            x_c -= j3 * y_c;
            z_a -= i3 * y_c;
            z_c -= k3 * y_c;
            y_c = 0;
        }
        x_b <<= 16;
        z_b <<= 15;
        if y_b < 0 {
            x_b -= j2 * y_b;
            z_b -= k2 * y_b;
            y_b = 0;
        }
        if l2 < j3 {
            y_a -= y_b;
            y_b -= y_c;
            let mut row = self.line_offsets[y_c as usize];
            for _ in 0..y_b {
                self.fill_shaded_span(drawing_area, row, x_a >> 16, x_c >> 16, z_a >> 7, z_c >> 7);
                x_a += l2;
                x_c += j3;
                z_a += i3;
                z_c += k3;
                row += width;
            }
            for _ in 0..y_a {
                self.fill_shaded_span(drawing_area, row, x_b >> 16, x_c >> 16, z_b >> 7, z_c >> 7);
                x_b += j2;
                x_c += j3;
                z_b += k2;
                z_c += k3;
                row += width;
            }
            return;
        }
        y_a -= y_b;
        y_b -= y_c;
        let mut row = self.line_offsets[y_c as usize];
        for _ in 0..y_b {
            self.fill_shaded_span(drawing_area, row, x_c >> 16, x_a >> 16, z_c >> 7, z_a >> 7);
            x_a += l2;
            x_c += j3;
            z_a += i3;
            z_c += k3;
            row += width;
        }
        for _ in 0..y_a {
            self.fill_shaded_span(drawing_area, row, x_c >> 16, x_b >> 16, z_c >> 7, z_b >> 7);
            x_b += j2;
            x_c += j3;
            z_b += k2;
            z_c += k3;
            row += width;
        }
    }

    // Port of Rasterizer.method375() - the per-scanline span filler drawShadedTriangle calls.
    // Java gates this on a `textured` static flag, but that flag is initialised `true` and never
    // reassigned anywhere in the whole client (confirmed - it's not a parameter, just a
    // permanently-true switch left over from development), so the `!textured` branch is
    // unreachable dead code in Java itself; only the always-taken branch is ported here.
    fn fill_shaded_span(&self, drawing_area: &mut DrawingArea, row: i32, mut l: i32, mut i1: i32, mut j1: i32, k1: i32) {
        let mut pointer;
        let mut l1: i32;
        let count: i32;
        if self.restrict_edges {
            l1 = if i1 - l > 3 { (k1 - j1) / (i1 - l) } else { 0 };
            if i1 > drawing_area.center_x {
                i1 = drawing_area.center_x;
            }
            if l < 0 {
                j1 -= l * l1;
                l = 0;
            }
            if l >= i1 {
                return;
            }
            pointer = row + l;
            count = (i1 - l) >> 2;
            l1 <<= 2;
        } else {
            if l >= i1 {
                return;
            }
            pointer = row + l;
            count = (i1 - l) >> 2;
            l1 = if count > 0 { (k1 - j1) * self.an_int_array_1468[count as usize] >> 15 } else { 0 };
        }

        if self.alpha == 0 {
            for _ in 0..count {
                let colour = self.hsl_to_rgb[(j1 >> 8) as usize];
                j1 += l1;
                drawing_area.pixels[pointer as usize] = colour;
                drawing_area.pixels[pointer as usize + 1] = colour;
                drawing_area.pixels[pointer as usize + 2] = colour;
                drawing_area.pixels[pointer as usize + 3] = colour;
                pointer += 4;
            }
            let remainder = (i1 - l) & 3;
            if remainder > 0 {
                let colour = self.hsl_to_rgb[(j1 >> 8) as usize];
                for _ in 0..remainder {
                    drawing_area.pixels[pointer as usize] = colour;
                    pointer += 1;
                }
            }
        } else {
            let j2 = self.alpha;
            let l2 = 256 - self.alpha;
            for _ in 0..count {
                let mut colour = self.hsl_to_rgb[(j1 >> 8) as usize];
                j1 += l1;
                colour = (((colour & 0xff00ff) * l2 >> 8) & 0xff00ff) + (((colour & 0xff00) * l2 >> 8) & 0xff00);
                for _ in 0..4 {
                    let existing = drawing_area.pixels[pointer as usize];
                    drawing_area.pixels[pointer as usize] =
                        colour + (((existing & 0xff00ff) * j2 >> 8) & 0xff00ff) + (((existing & 0xff00) * j2 >> 8) & 0xff00);
                    pointer += 1;
                }
            }
            let remainder = (i1 - l) & 3;
            if remainder > 0 {
                let mut colour = self.hsl_to_rgb[(j1 >> 8) as usize];
                colour = (((colour & 0xff00ff) * l2 >> 8) & 0xff00ff) + (((colour & 0xff00) * l2 >> 8) & 0xff00);
                for _ in 0..remainder {
                    let existing = drawing_area.pixels[pointer as usize];
                    drawing_area.pixels[pointer as usize] =
                        colour + (((existing & 0xff00ff) * j2 >> 8) & 0xff00ff) + (((existing & 0xff00) * j2 >> 8) & 0xff00);
                    pointer += 1;
                }
            }
        }
    }
}
