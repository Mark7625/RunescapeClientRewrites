use crate::cache::Archive;
use crate::gfx::{DrawingArea, IndexedImage};

#[cfg(test)]
mod triangle_fill_test {
    use super::*;

    // Self-contained (no cache dependency): two triangles sharing a diagonal should tile a
    // rectangle exactly, with no gaps or double-painted seams, the same way terrain's shaded
    // quads already rely on drawShadedTriangle's edge-tie-breaking to do.
    #[test]
    fn draw_flat_triangle_tiles_a_rectangle_with_no_gaps() {
        let mut rasterizer = Rasterizer::new(true);
        let (width, height) = (16, 16);
        let mut drawing_area = DrawingArea::new(width, height);
        rasterizer.set_bounds(width, height);
        let colour = 0x123456;

        rasterizer.draw_flat_triangle(&mut drawing_area, 0, 0, height, 0, width, width, colour);
        rasterizer.draw_flat_triangle(&mut drawing_area, 0, height, height, 0, width, 0, colour);

        for (i, &pixel) in drawing_area.pixels.iter().enumerate() {
            assert_eq!(
                pixel,
                colour,
                "pixel {i} not painted (x={}, y={})",
                i as i32 % width,
                i as i32 / width
            );
        }
    }

    // Ignored by default since it needs a real cache (e.g. `cache/`) with texture data - run
    // with `cargo test -- --ignored`. Exercises the real decode path (ensure_texture_loaded's
    // getTexturePixels port) and draw_textured_triangle/method379 against real texture bytes.
    // Checks the painted output has as many distinct colours as the source texture has distinct
    // raw palette indices - not just "didn't panic", but that per-pixel UV sampling genuinely
    // varies across the triangle instead of degenerating to one fixed texel (which is what a
    // vertex placed at the texture-space origin, (u,v)=(0,0), causes here - the cross-product
    // terms in drawTexturedTriangle's plane-equation setup multiply by that vertex's own (u,v),
    // zeroing out - so the chosen coefficients below deliberately keep every vertex off-origin).
    #[test]
    #[ignore]
    fn draws_a_real_textured_triangle_without_panicking() {
        use crate::cache::FileCache;
        use std::collections::HashSet;
        use std::fs::OpenOptions;

        let cache_dir = std::path::Path::new("cache");
        let data_file = OpenOptions::new()
            .read(true)
            .open(cache_dir.join("main_file_cache.dat"))
            .unwrap();
        let index_file = OpenOptions::new()
            .read(true)
            .open(cache_dir.join("main_file_cache.idx0"))
            .unwrap();
        let mut config_cache = FileCache::new(data_file, index_file, 1);
        let textures_data = config_cache
            .decompress(6)
            .expect("textures archive (index 6) missing from idx0");
        let archive_textures = Archive::new(textures_data);

        let mut rasterizer = Rasterizer::new(true);
        rasterizer.unpack_textures(&archive_textures);
        rasterizer.calculate_palette(0.8);
        rasterizer.reset_textures();
        assert!(
            rasterizer.loaded_texture_count > 0,
            "expected at least one texture to unpack"
        );

        let texture_id = (0..50)
            .find(|&t| rasterizer.texture_images[t].is_some())
            .expect("no texture loaded");
        rasterizer.ensure_texture_loaded(texture_id);
        let source_distinct_indices = rasterizer.texture_images[texture_id]
            .as_ref()
            .unwrap()
            .pixels
            .iter()
            .collect::<HashSet<_>>()
            .len();

        let (width, height) = (32, 32);
        let mut drawing_area = DrawingArea::new(width, height);
        rasterizer.set_bounds(width, height);
        // Vertex A at (u,v)=(2000,3000), B at (600000,100000), C at (200000,700000) - all three
        // off the texture-space origin (see the comment above) - with a constant depth (65536)
        // across all three vertices, i.e. a fronto-parallel (non-perspective-distorted) triangle.
        rasterizer.draw_textured_triangle(
            &mut drawing_area,
            0,
            0,
            height,
            0,
            width,
            0,
            256,
            256,
            256,
            2000,
            600_000,
            200_000,
            3000,
            100_000,
            700_000,
            65536,
            65536,
            65536,
            texture_id,
        );

        let painted: HashSet<i32> = drawing_area
            .pixels
            .iter()
            .copied()
            .filter(|&p| p != 0)
            .collect();
        assert!(
            !painted.is_empty(),
            "expected draw_textured_triangle to paint at least one pixel"
        );
        assert_eq!(
            painted.len(),
            source_distinct_indices,
            "expected one rendered colour per distinct source texel - UV sampling may have degenerated to a fixed texel"
        );
    }
}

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
    // Java's anIntArray1469 (aliased by Model as modelIntArray4) - a 0x10000/j reciprocal table
    // (index 0 unused) used by Model's near-plane clip subdivision (method485) to interpolate a
    // clipped vertex's screen position/colour between the two vertices it sits between.
    pub an_int_array_1469: Vec<i32>,
    average_texture_colour: Vec<i32>,
    // Java's transparent[]/textureLastUsed[]/textureGetCount - texel-cache bookkeeping for
    // getTexturePixels()'s LRU eviction and the opaque/transparent fast path drawTexturedTriangle
    // picks between.
    transparent: Vec<bool>,
    texture_last_used: Vec<i32>,
    texture_get_count: i32,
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

        let mut an_int_array_1469 = vec![0i32; 2048];
        for (j, slot) in an_int_array_1469.iter_mut().enumerate().skip(1) {
            *slot = 0x10000 / j as i32;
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
            an_int_array_1469,
            average_texture_colour: vec![0; 50],
            transparent: vec![false; 50],
            texture_last_used: vec![0; 50],
            texture_get_count: 0,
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
                    let d7 = if d3 < 0.5 {
                        d3 * (1.0 + d2)
                    } else {
                        (d3 + d2) - d3 * d2
                    };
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
        let mut rgb =
            ((red / colour_count) << 16) + ((green / colour_count) << 8) + blue / colour_count;
        rgb = Self::adjust_brightness(rgb, 1.4);
        if rgb == 0 {
            rgb = 1;
        }
        self.average_texture_colour[texture_id] = rgb;
        rgb
    }

    // Port of Rasterizer.drawFlatTriangle() - `colour` is an already-resolved RGB colour (not an
    // HSL index like drawShadedTriangle's), matching method377's direct read of it with no
    // HSL_TO_RGB lookup.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_flat_triangle(
        &self,
        drawing_area: &mut DrawingArea,
        mut y_a: i32,
        mut y_b: i32,
        mut y_c: i32,
        mut x_a: i32,
        mut x_b: i32,
        mut x_c: i32,
        colour: i32,
    ) {
        let mut slope_ab = 0;
        if y_b != y_a {
            slope_ab = ((x_b - x_a) << 16) / (y_b - y_a);
        }
        let mut slope_bc = 0;
        if y_c != y_b {
            slope_bc = ((x_c - x_b) << 16) / (y_c - y_b);
        }
        let mut slope_ca = 0;
        if y_c != y_a {
            slope_ca = ((x_a - x_c) << 16) / (y_a - y_c);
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
                x_c = x_a << 16;
                x_a = x_c;
                if y_a < 0 {
                    x_c -= slope_ca * y_a;
                    x_a -= slope_ab * y_a;
                    y_a = 0;
                }
                x_b <<= 16;
                if y_b < 0 {
                    x_b -= slope_bc * y_b;
                    y_b = 0;
                }
                if (y_a != y_b && slope_ca < slope_ab) || (y_a == y_b && slope_ca > slope_bc) {
                    y_c -= y_b;
                    y_b -= y_a;
                    let mut row = self.line_offsets[y_a as usize];
                    for _ in 0..y_b {
                        self.fill_flat_span(drawing_area, row, colour, x_c >> 16, x_a >> 16);
                        x_c += slope_ca;
                        x_a += slope_ab;
                        row += width;
                    }
                    for _ in 0..y_c {
                        self.fill_flat_span(drawing_area, row, colour, x_c >> 16, x_b >> 16);
                        x_c += slope_ca;
                        x_b += slope_bc;
                        row += width;
                    }
                    return;
                }
                y_c -= y_b;
                y_b -= y_a;
                let mut row = self.line_offsets[y_a as usize];
                for _ in 0..y_b {
                    self.fill_flat_span(drawing_area, row, colour, x_a >> 16, x_c >> 16);
                    x_c += slope_ca;
                    x_a += slope_ab;
                    row += width;
                }
                for _ in 0..y_c {
                    self.fill_flat_span(drawing_area, row, colour, x_b >> 16, x_c >> 16);
                    x_c += slope_ca;
                    x_b += slope_bc;
                    row += width;
                }
                return;
            }
            x_b = x_a << 16;
            x_a = x_b;
            if y_a < 0 {
                x_b -= slope_ca * y_a;
                x_a -= slope_ab * y_a;
                y_a = 0;
            }
            x_c <<= 16;
            if y_c < 0 {
                x_c -= slope_bc * y_c;
                y_c = 0;
            }
            if (y_a != y_c && slope_ca < slope_ab) || (y_a == y_c && slope_bc > slope_ab) {
                y_b -= y_c;
                y_c -= y_a;
                let mut row = self.line_offsets[y_a as usize];
                for _ in 0..y_c {
                    self.fill_flat_span(drawing_area, row, colour, x_b >> 16, x_a >> 16);
                    x_b += slope_ca;
                    x_a += slope_ab;
                    row += width;
                }
                for _ in 0..y_b {
                    self.fill_flat_span(drawing_area, row, colour, x_c >> 16, x_a >> 16);
                    x_c += slope_bc;
                    x_a += slope_ab;
                    row += width;
                }
                return;
            }
            y_b -= y_c;
            y_c -= y_a;
            let mut row = self.line_offsets[y_a as usize];
            for _ in 0..y_c {
                self.fill_flat_span(drawing_area, row, colour, x_a >> 16, x_b >> 16);
                x_b += slope_ca;
                x_a += slope_ab;
                row += width;
            }
            for _ in 0..y_b {
                self.fill_flat_span(drawing_area, row, colour, x_a >> 16, x_c >> 16);
                x_c += slope_bc;
                x_a += slope_ab;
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
                x_a = x_b << 16;
                x_b = x_a;
                if y_b < 0 {
                    x_a -= slope_ab * y_b;
                    x_b -= slope_bc * y_b;
                    y_b = 0;
                }
                x_c <<= 16;
                if y_c < 0 {
                    x_c -= slope_ca * y_c;
                    y_c = 0;
                }
                if (y_b != y_c && slope_ab < slope_bc) || (y_b == y_c && slope_ab > slope_ca) {
                    y_a -= y_c;
                    y_c -= y_b;
                    let mut row = self.line_offsets[y_b as usize];
                    for _ in 0..y_c {
                        self.fill_flat_span(drawing_area, row, colour, x_a >> 16, x_b >> 16);
                        x_a += slope_ab;
                        x_b += slope_bc;
                        row += width;
                    }
                    for _ in 0..y_a {
                        self.fill_flat_span(drawing_area, row, colour, x_a >> 16, x_c >> 16);
                        x_a += slope_ab;
                        x_c += slope_ca;
                        row += width;
                    }
                    return;
                }
                y_a -= y_c;
                y_c -= y_b;
                let mut row = self.line_offsets[y_b as usize];
                for _ in 0..y_c {
                    self.fill_flat_span(drawing_area, row, colour, x_b >> 16, x_a >> 16);
                    x_a += slope_ab;
                    x_b += slope_bc;
                    row += width;
                }
                for _ in 0..y_a {
                    self.fill_flat_span(drawing_area, row, colour, x_c >> 16, x_a >> 16);
                    x_a += slope_ab;
                    x_c += slope_ca;
                    row += width;
                }
                return;
            }
            x_c = x_b << 16;
            x_b = x_c;
            if y_b < 0 {
                x_c -= slope_ab * y_b;
                x_b -= slope_bc * y_b;
                y_b = 0;
            }
            x_a <<= 16;
            if y_a < 0 {
                x_a -= slope_ca * y_a;
                y_a = 0;
            }
            if slope_ab < slope_bc {
                y_c -= y_a;
                y_a -= y_b;
                let mut row = self.line_offsets[y_b as usize];
                for _ in 0..y_a {
                    self.fill_flat_span(drawing_area, row, colour, x_c >> 16, x_b >> 16);
                    x_c += slope_ab;
                    x_b += slope_bc;
                    row += width;
                }
                for _ in 0..y_c {
                    self.fill_flat_span(drawing_area, row, colour, x_a >> 16, x_b >> 16);
                    x_a += slope_ca;
                    x_b += slope_bc;
                    row += width;
                }
                return;
            }
            y_c -= y_a;
            y_a -= y_b;
            let mut row = self.line_offsets[y_b as usize];
            for _ in 0..y_a {
                self.fill_flat_span(drawing_area, row, colour, x_b >> 16, x_c >> 16);
                x_c += slope_ab;
                x_b += slope_bc;
                row += width;
            }
            for _ in 0..y_c {
                self.fill_flat_span(drawing_area, row, colour, x_b >> 16, x_a >> 16);
                x_a += slope_ca;
                x_b += slope_bc;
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
            x_b = x_c << 16;
            x_c = x_b;
            if y_c < 0 {
                x_b -= slope_bc * y_c;
                x_c -= slope_ca * y_c;
                y_c = 0;
            }
            x_a <<= 16;
            if y_a < 0 {
                x_a -= slope_ab * y_a;
                y_a = 0;
            }
            if slope_bc < slope_ca {
                y_b -= y_a;
                y_a -= y_c;
                let mut row = self.line_offsets[y_c as usize];
                for _ in 0..y_a {
                    self.fill_flat_span(drawing_area, row, colour, x_b >> 16, x_c >> 16);
                    x_b += slope_bc;
                    x_c += slope_ca;
                    row += width;
                }
                for _ in 0..y_b {
                    self.fill_flat_span(drawing_area, row, colour, x_b >> 16, x_a >> 16);
                    x_b += slope_bc;
                    x_a += slope_ab;
                    row += width;
                }
                return;
            }
            y_b -= y_a;
            y_a -= y_c;
            let mut row = self.line_offsets[y_c as usize];
            for _ in 0..y_a {
                self.fill_flat_span(drawing_area, row, colour, x_c >> 16, x_b >> 16);
                x_b += slope_bc;
                x_c += slope_ca;
                row += width;
            }
            for _ in 0..y_b {
                self.fill_flat_span(drawing_area, row, colour, x_a >> 16, x_b >> 16);
                x_b += slope_bc;
                x_a += slope_ab;
                row += width;
            }
            return;
        }
        x_a = x_c << 16;
        x_c = x_a;
        if y_c < 0 {
            x_a -= slope_bc * y_c;
            x_c -= slope_ca * y_c;
            y_c = 0;
        }
        x_b <<= 16;
        if y_b < 0 {
            x_b -= slope_ab * y_b;
            y_b = 0;
        }
        if slope_bc < slope_ca {
            y_a -= y_b;
            y_b -= y_c;
            let mut row = self.line_offsets[y_c as usize];
            for _ in 0..y_b {
                self.fill_flat_span(drawing_area, row, colour, x_a >> 16, x_c >> 16);
                x_a += slope_bc;
                x_c += slope_ca;
                row += width;
            }
            for _ in 0..y_a {
                self.fill_flat_span(drawing_area, row, colour, x_b >> 16, x_c >> 16);
                x_b += slope_ab;
                x_c += slope_ca;
                row += width;
            }
            return;
        }
        y_a -= y_b;
        y_b -= y_c;
        let mut row = self.line_offsets[y_c as usize];
        for _ in 0..y_b {
            self.fill_flat_span(drawing_area, row, colour, x_c >> 16, x_a >> 16);
            x_a += slope_bc;
            x_c += slope_ca;
            row += width;
        }
        for _ in 0..y_a {
            self.fill_flat_span(drawing_area, row, colour, x_c >> 16, x_b >> 16);
            x_b += slope_ab;
            x_c += slope_ca;
            row += width;
        }
    }

    // Port of Rasterizer.method377() - the flat-colour span fill drawFlatTriangle uses (no HSL
    // lookup, no per-pixel colour interpolation - `colour` is already final RGB).
    fn fill_flat_span(
        &self,
        drawing_area: &mut DrawingArea,
        row: i32,
        colour: i32,
        mut l: i32,
        mut i1: i32,
    ) {
        if self.restrict_edges {
            if i1 > drawing_area.center_x {
                i1 = drawing_area.center_x;
            }
            if l < 0 {
                l = 0;
            }
        }
        // Rust-only safety net: Java's unchecked array write would silently corrupt adjacent
        // memory if l/i1 ever end up outside the buffer's own row bounds - e.g. a type-6 interface
        // widget's renderSingle has no near-plane clip (matches Java - see its own doc comment),
        // so an extreme model_zoom/rotation can still blow a vertex's projected x arbitrarily far
        // out even with restrict_edges already applied above. Rust can't silently corrupt, so
        // clamp to the row's real bounds instead of panicking; a strict no-op whenever
        // restrict_edges already bounded things correctly.
        l = l.clamp(0, drawing_area.width);
        i1 = i1.clamp(0, drawing_area.width);
        if l >= i1 {
            return;
        }
        // Rust-only safety net, same reasoning as the l/i1 clamp above but for `row`: an extreme
        // projected y (same unclipped-near-plane scenario) can walk `row` itself past the
        // buffer's bounds well before l/i1 would ever catch it, since row accumulates by `width`
        // once per scanline independently of l/i1. Java would silently corrupt memory here; skip
        // the scanline instead of panicking.
        if row < 0 || row + i1 > drawing_area.pixels.len() as i32 {
            return;
        }
        let mut pointer = row + l;
        let count = (i1 - l) >> 2;

        if self.alpha == 0 {
            for _ in 0..count {
                drawing_area.pixels[pointer as usize] = colour;
                drawing_area.pixels[pointer as usize + 1] = colour;
                drawing_area.pixels[pointer as usize + 2] = colour;
                drawing_area.pixels[pointer as usize + 3] = colour;
                pointer += 4;
            }
            let remainder = (i1 - l) & 3;
            for _ in 0..remainder {
                drawing_area.pixels[pointer as usize] = colour;
                pointer += 1;
            }
            return;
        }

        let alpha = self.alpha;
        let inverse_alpha = 256 - self.alpha;
        let blended = (((colour & 0xff00ff) * inverse_alpha >> 8) & 0xff00ff)
            + (((colour & 0xff00) * inverse_alpha >> 8) & 0xff00);
        for _ in 0..count {
            for _ in 0..4 {
                let existing = drawing_area.pixels[pointer as usize];
                drawing_area.pixels[pointer as usize] = blended
                    + (((existing & 0xff00ff) * alpha >> 8) & 0xff00ff)
                    + (((existing & 0xff00) * alpha >> 8) & 0xff00);
                pointer += 1;
            }
        }
        let remainder = (i1 - l) & 3;
        for _ in 0..remainder {
            let existing = drawing_area.pixels[pointer as usize];
            drawing_area.pixels[pointer as usize] = blended
                + (((existing & 0xff00ff) * alpha >> 8) & 0xff00ff)
                + (((existing & 0xff00) * alpha >> 8) & 0xff00);
            pointer += 1;
        }
    }

    // Port of Rasterizer.getTexturePixels()'s cache-ensure half - must be called before
    // draw_textured_triangle() for the same texture_id, since that takes &self (it only reads
    // the texel cache/transparent flag this populates - see its own doc comment for why the
    // split exists). Java returns the array directly since it doesn't need to prove to a borrow
    // checker that nothing else is holding `self` mutably at the same time.
    pub fn ensure_texture_loaded(&mut self, texture_id: usize) {
        self.texture_last_used[texture_id] = self.texture_get_count;
        self.texture_get_count += 1;
        if self.texel_cache[texture_id].is_some() {
            return;
        }
        let mut texels = match self.texel_array_pool.as_mut().and_then(|pool| pool.pop()) {
            Some(texels) => texels,
            None => {
                let mut last_used = 0;
                let mut target: Option<usize> = None;
                for t in 0..self.loaded_texture_count as usize {
                    if self.texel_cache[t].is_some()
                        && (self.texture_last_used[t] < last_used || target.is_none())
                    {
                        last_used = self.texture_last_used[t];
                        target = Some(t);
                    }
                }
                self.texel_cache[target.unwrap()].take().unwrap()
            }
        };

        let background = self.texture_images[texture_id].as_ref().unwrap();
        let texture_palette = self.texture_palettes[texture_id].as_ref().unwrap();
        let mut transparent = false;
        if self.low_memory {
            for texel_pointer in 0..4096usize {
                let texel = texture_palette[background.pixels[texel_pointer] as usize] & 0xf8f8ff;
                texels[texel_pointer] = texel;
                if texel == 0 {
                    transparent = true;
                }
                texels[4096 + texel_pointer] =
                    texel.wrapping_sub(((texel as u32) >> 3) as i32) & 0xf8f8ff;
                texels[8192 + texel_pointer] =
                    texel.wrapping_sub(((texel as u32) >> 2) as i32) & 0xf8f8ff;
                texels[12288 + texel_pointer] = texel
                    .wrapping_sub((((texel as u32) >> 2) + ((texel as u32) >> 3)) as i32)
                    & 0xf8f8ff;
            }
        } else {
            if background.width == 64 {
                for y in 0..128usize {
                    for x in 0..128usize {
                        texels[x + (y << 7)] =
                            texture_palette[background.pixels[(x >> 1) + ((y >> 1) << 6)] as usize];
                    }
                }
            } else {
                for texel_pointer in 0..16384usize {
                    texels[texel_pointer] =
                        texture_palette[background.pixels[texel_pointer] as usize];
                }
            }
            for texel_pointer in 0..16384usize {
                texels[texel_pointer] &= 0xf8f8ff;
                let texel = texels[texel_pointer];
                if texel == 0 {
                    transparent = true;
                }
                texels[16384 + texel_pointer] =
                    texel.wrapping_sub(((texel as u32) >> 3) as i32) & 0xf8f8ff;
                texels[32768 + texel_pointer] =
                    texel.wrapping_sub(((texel as u32) >> 2) as i32) & 0xf8f8ff;
                texels[49152 + texel_pointer] = texel
                    .wrapping_sub((((texel as u32) >> 2) + ((texel as u32) >> 3)) as i32)
                    & 0xf8f8ff;
            }
        }
        self.transparent[texture_id] = transparent;
        self.texel_cache[texture_id] = Some(texels);
    }

    // Port of Rasterizer.drawTexturedTriangle() - z_a/z_b/z_c here are perspective-correct depth
    // (1/w), not colour (unlike drawShadedTriangle's z_a/z_b/z_c). `opaque` is Java's static
    // `opaque` field, set once per call from `!transparent[texture_id]` - passed as a plain
    // argument here instead of mutated self state, same reasoning as the ensure/draw split above.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_textured_triangle(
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
        j2: i32,
        mut k2: i32,
        mut l2: i32,
        i3: i32,
        mut j3: i32,
        mut k3: i32,
        l3: i32,
        mut i4: i32,
        mut j4: i32,
        texture_id: usize,
    ) {
        let texture = self.texel_cache[texture_id].as_ref().unwrap();
        let opaque = !self.transparent[texture_id];
        k2 = j2 - k2;
        j3 = i3 - j3;
        i4 = l3 - i4;
        l2 -= j2;
        k3 -= i3;
        j4 -= l3;
        let mut l4 = (l2 * i3 - k3 * j2) << 14;
        let i5 = (k3 * l3 - j4 * i3) << 8;
        let j5 = (j4 * j2 - l2 * l3) << 5;
        let mut k5 = (k2 * i3 - j3 * j2) << 14;
        let l5 = (j3 * l3 - i4 * i3) << 8;
        let i6 = (i4 * j2 - k2 * l3) << 5;
        let mut j6 = (j3 * l2 - k2 * k3) << 14;
        let k6 = (i4 * k3 - j3 * j4) << 8;
        let l6 = (k2 * j4 - i4 * l2) << 5;

        let mut i7 = 0;
        let mut j7 = 0;
        if y_b != y_a {
            i7 = ((x_b - x_a) << 16) / (y_b - y_a);
            j7 = ((z_b - z_a) << 16) / (y_b - y_a);
        }
        let mut k7 = 0;
        let mut l7 = 0;
        if y_c != y_b {
            k7 = ((x_c - x_b) << 16) / (y_c - y_b);
            l7 = ((z_c - z_b) << 16) / (y_c - y_b);
        }
        let mut i8 = 0;
        let mut j8 = 0;
        if y_c != y_a {
            i8 = ((x_a - x_c) << 16) / (y_a - y_c);
            j8 = ((z_a - z_c) << 16) / (y_a - y_c);
        }

        let bottom_y = drawing_area.bottom_y;
        let width = drawing_area.width;
        let centre_y = self.centre_y;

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
                x_c = x_a << 16;
                x_a = x_c;
                z_c = z_a << 16;
                z_a = z_c;
                if y_a < 0 {
                    x_c -= i8 * y_a;
                    x_a -= i7 * y_a;
                    z_c -= j8 * y_a;
                    z_a -= j7 * y_a;
                    y_a = 0;
                }
                x_b <<= 16;
                z_b <<= 16;
                if y_b < 0 {
                    x_b -= k7 * y_b;
                    z_b -= l7 * y_b;
                    y_b = 0;
                }
                let k8 = y_a - centre_y;
                l4 += j5 * k8;
                k5 += i6 * k8;
                j6 += l6 * k8;
                if (y_a != y_b && i8 < i7) || (y_a == y_b && i8 > k7) {
                    y_c -= y_b;
                    y_b -= y_a;
                    let mut row = self.line_offsets[y_a as usize];
                    for _ in 0..y_b {
                        self.draw_textured_span(
                            drawing_area,
                            texture,
                            row,
                            x_c >> 16,
                            x_a >> 16,
                            z_c >> 8,
                            z_a >> 8,
                            l4,
                            k5,
                            j6,
                            i5,
                            l5,
                            k6,
                            opaque,
                        );
                        x_c += i8;
                        x_a += i7;
                        z_c += j8;
                        z_a += j7;
                        row += width;
                        l4 += j5;
                        k5 += i6;
                        j6 += l6;
                    }
                    for _ in 0..y_c {
                        self.draw_textured_span(
                            drawing_area,
                            texture,
                            row,
                            x_c >> 16,
                            x_b >> 16,
                            z_c >> 8,
                            z_b >> 8,
                            l4,
                            k5,
                            j6,
                            i5,
                            l5,
                            k6,
                            opaque,
                        );
                        x_c += i8;
                        x_b += k7;
                        z_c += j8;
                        z_b += l7;
                        row += width;
                        l4 += j5;
                        k5 += i6;
                        j6 += l6;
                    }
                    return;
                }
                y_c -= y_b;
                y_b -= y_a;
                let mut row = self.line_offsets[y_a as usize];
                for _ in 0..y_b {
                    self.draw_textured_span(
                        drawing_area,
                        texture,
                        row,
                        x_a >> 16,
                        x_c >> 16,
                        z_a >> 8,
                        z_c >> 8,
                        l4,
                        k5,
                        j6,
                        i5,
                        l5,
                        k6,
                        opaque,
                    );
                    x_c += i8;
                    x_a += i7;
                    z_c += j8;
                    z_a += j7;
                    row += width;
                    l4 += j5;
                    k5 += i6;
                    j6 += l6;
                }
                for _ in 0..y_c {
                    self.draw_textured_span(
                        drawing_area,
                        texture,
                        row,
                        x_b >> 16,
                        x_c >> 16,
                        z_b >> 8,
                        z_c >> 8,
                        l4,
                        k5,
                        j6,
                        i5,
                        l5,
                        k6,
                        opaque,
                    );
                    x_c += i8;
                    x_b += k7;
                    z_c += j8;
                    z_b += l7;
                    row += width;
                    l4 += j5;
                    k5 += i6;
                    j6 += l6;
                }
                return;
            }
            x_b = x_a << 16;
            x_a = x_b;
            z_b = z_a << 16;
            z_a = z_b;
            if y_a < 0 {
                x_b -= i8 * y_a;
                x_a -= i7 * y_a;
                z_b -= j8 * y_a;
                z_a -= j7 * y_a;
                y_a = 0;
            }
            x_c <<= 16;
            z_c <<= 16;
            if y_c < 0 {
                x_c -= k7 * y_c;
                z_c -= l7 * y_c;
                y_c = 0;
            }
            let l8 = y_a - centre_y;
            l4 += j5 * l8;
            k5 += i6 * l8;
            j6 += l6 * l8;
            if (y_a != y_c && i8 < i7) || (y_a == y_c && k7 > i7) {
                y_b -= y_c;
                y_c -= y_a;
                let mut row = self.line_offsets[y_a as usize];
                for _ in 0..y_c {
                    self.draw_textured_span(
                        drawing_area,
                        texture,
                        row,
                        x_b >> 16,
                        x_a >> 16,
                        z_b >> 8,
                        z_a >> 8,
                        l4,
                        k5,
                        j6,
                        i5,
                        l5,
                        k6,
                        opaque,
                    );
                    x_b += i8;
                    x_a += i7;
                    z_b += j8;
                    z_a += j7;
                    row += width;
                    l4 += j5;
                    k5 += i6;
                    j6 += l6;
                }
                for _ in 0..y_b {
                    self.draw_textured_span(
                        drawing_area,
                        texture,
                        row,
                        x_c >> 16,
                        x_a >> 16,
                        z_c >> 8,
                        z_a >> 8,
                        l4,
                        k5,
                        j6,
                        i5,
                        l5,
                        k6,
                        opaque,
                    );
                    x_c += k7;
                    x_a += i7;
                    z_c += l7;
                    z_a += j7;
                    row += width;
                    l4 += j5;
                    k5 += i6;
                    j6 += l6;
                }
                return;
            }
            y_b -= y_c;
            y_c -= y_a;
            let mut row = self.line_offsets[y_a as usize];
            for _ in 0..y_c {
                self.draw_textured_span(
                    drawing_area,
                    texture,
                    row,
                    x_a >> 16,
                    x_b >> 16,
                    z_a >> 8,
                    z_b >> 8,
                    l4,
                    k5,
                    j6,
                    i5,
                    l5,
                    k6,
                    opaque,
                );
                x_b += i8;
                x_a += i7;
                z_b += j8;
                z_a += j7;
                row += width;
                l4 += j5;
                k5 += i6;
                j6 += l6;
            }
            for _ in 0..y_b {
                self.draw_textured_span(
                    drawing_area,
                    texture,
                    row,
                    x_a >> 16,
                    x_c >> 16,
                    z_a >> 8,
                    z_c >> 8,
                    l4,
                    k5,
                    j6,
                    i5,
                    l5,
                    k6,
                    opaque,
                );
                x_c += k7;
                x_a += i7;
                z_c += l7;
                z_a += j7;
                row += width;
                l4 += j5;
                k5 += i6;
                j6 += l6;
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
                x_a = x_b << 16;
                x_b = x_a;
                z_a = z_b << 16;
                z_b = z_a;
                if y_b < 0 {
                    x_a -= i7 * y_b;
                    x_b -= k7 * y_b;
                    z_a -= j7 * y_b;
                    z_b -= l7 * y_b;
                    y_b = 0;
                }
                x_c <<= 16;
                z_c <<= 16;
                if y_c < 0 {
                    x_c -= i8 * y_c;
                    z_c -= j8 * y_c;
                    y_c = 0;
                }
                let i9 = y_b - centre_y;
                l4 += j5 * i9;
                k5 += i6 * i9;
                j6 += l6 * i9;
                if (y_b != y_c && i7 < k7) || (y_b == y_c && i7 > i8) {
                    y_a -= y_c;
                    y_c -= y_b;
                    let mut row = self.line_offsets[y_b as usize];
                    for _ in 0..y_c {
                        self.draw_textured_span(
                            drawing_area,
                            texture,
                            row,
                            x_a >> 16,
                            x_b >> 16,
                            z_a >> 8,
                            z_b >> 8,
                            l4,
                            k5,
                            j6,
                            i5,
                            l5,
                            k6,
                            opaque,
                        );
                        x_a += i7;
                        x_b += k7;
                        z_a += j7;
                        z_b += l7;
                        row += width;
                        l4 += j5;
                        k5 += i6;
                        j6 += l6;
                    }
                    for _ in 0..y_a {
                        self.draw_textured_span(
                            drawing_area,
                            texture,
                            row,
                            x_a >> 16,
                            x_c >> 16,
                            z_a >> 8,
                            z_c >> 8,
                            l4,
                            k5,
                            j6,
                            i5,
                            l5,
                            k6,
                            opaque,
                        );
                        x_a += i7;
                        x_c += i8;
                        z_a += j7;
                        z_c += j8;
                        row += width;
                        l4 += j5;
                        k5 += i6;
                        j6 += l6;
                    }
                    return;
                }
                y_a -= y_c;
                y_c -= y_b;
                let mut row = self.line_offsets[y_b as usize];
                for _ in 0..y_c {
                    self.draw_textured_span(
                        drawing_area,
                        texture,
                        row,
                        x_b >> 16,
                        x_a >> 16,
                        z_b >> 8,
                        z_a >> 8,
                        l4,
                        k5,
                        j6,
                        i5,
                        l5,
                        k6,
                        opaque,
                    );
                    x_a += i7;
                    x_b += k7;
                    z_a += j7;
                    z_b += l7;
                    row += width;
                    l4 += j5;
                    k5 += i6;
                    j6 += l6;
                }
                for _ in 0..y_a {
                    self.draw_textured_span(
                        drawing_area,
                        texture,
                        row,
                        x_c >> 16,
                        x_a >> 16,
                        z_c >> 8,
                        z_a >> 8,
                        l4,
                        k5,
                        j6,
                        i5,
                        l5,
                        k6,
                        opaque,
                    );
                    x_a += i7;
                    x_c += i8;
                    z_a += j7;
                    z_c += j8;
                    row += width;
                    l4 += j5;
                    k5 += i6;
                    j6 += l6;
                }
                return;
            }
            x_c = x_b << 16;
            x_b = x_c;
            z_c = z_b << 16;
            z_b = z_c;
            if y_b < 0 {
                x_c -= i7 * y_b;
                x_b -= k7 * y_b;
                z_c -= j7 * y_b;
                z_b -= l7 * y_b;
                y_b = 0;
            }
            x_a <<= 16;
            z_a <<= 16;
            if y_a < 0 {
                x_a -= i8 * y_a;
                z_a -= j8 * y_a;
                y_a = 0;
            }
            let j9 = y_b - centre_y;
            l4 += j5 * j9;
            k5 += i6 * j9;
            j6 += l6 * j9;
            if i7 < k7 {
                y_c -= y_a;
                y_a -= y_b;
                let mut row = self.line_offsets[y_b as usize];
                for _ in 0..y_a {
                    self.draw_textured_span(
                        drawing_area,
                        texture,
                        row,
                        x_c >> 16,
                        x_b >> 16,
                        z_c >> 8,
                        z_b >> 8,
                        l4,
                        k5,
                        j6,
                        i5,
                        l5,
                        k6,
                        opaque,
                    );
                    x_c += i7;
                    x_b += k7;
                    z_c += j7;
                    z_b += l7;
                    row += width;
                    l4 += j5;
                    k5 += i6;
                    j6 += l6;
                }
                for _ in 0..y_c {
                    self.draw_textured_span(
                        drawing_area,
                        texture,
                        row,
                        x_a >> 16,
                        x_b >> 16,
                        z_a >> 8,
                        z_b >> 8,
                        l4,
                        k5,
                        j6,
                        i5,
                        l5,
                        k6,
                        opaque,
                    );
                    x_a += i8;
                    x_b += k7;
                    z_a += j8;
                    z_b += l7;
                    row += width;
                    l4 += j5;
                    k5 += i6;
                    j6 += l6;
                }
                return;
            }
            y_c -= y_a;
            y_a -= y_b;
            let mut row = self.line_offsets[y_b as usize];
            for _ in 0..y_a {
                self.draw_textured_span(
                    drawing_area,
                    texture,
                    row,
                    x_b >> 16,
                    x_c >> 16,
                    z_b >> 8,
                    z_c >> 8,
                    l4,
                    k5,
                    j6,
                    i5,
                    l5,
                    k6,
                    opaque,
                );
                x_c += i7;
                x_b += k7;
                z_c += j7;
                z_b += l7;
                row += width;
                l4 += j5;
                k5 += i6;
                j6 += l6;
            }
            for _ in 0..y_c {
                self.draw_textured_span(
                    drawing_area,
                    texture,
                    row,
                    x_b >> 16,
                    x_a >> 16,
                    z_b >> 8,
                    z_a >> 8,
                    l4,
                    k5,
                    j6,
                    i5,
                    l5,
                    k6,
                    opaque,
                );
                x_a += i8;
                x_b += k7;
                z_a += j8;
                z_b += l7;
                row += width;
                l4 += j5;
                k5 += i6;
                j6 += l6;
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
            x_b = x_c << 16;
            x_c = x_b;
            z_b = z_c << 16;
            z_c = z_b;
            if y_c < 0 {
                x_b -= k7 * y_c;
                x_c -= i8 * y_c;
                z_b -= l7 * y_c;
                z_c -= j8 * y_c;
                y_c = 0;
            }
            x_a <<= 16;
            z_a <<= 16;
            if y_a < 0 {
                x_a -= i7 * y_a;
                z_a -= j7 * y_a;
                y_a = 0;
            }
            let k9 = y_c - centre_y;
            l4 += j5 * k9;
            k5 += i6 * k9;
            j6 += l6 * k9;
            if k7 < i8 {
                y_b -= y_a;
                y_a -= y_c;
                let mut row = self.line_offsets[y_c as usize];
                for _ in 0..y_a {
                    self.draw_textured_span(
                        drawing_area,
                        texture,
                        row,
                        x_b >> 16,
                        x_c >> 16,
                        z_b >> 8,
                        z_c >> 8,
                        l4,
                        k5,
                        j6,
                        i5,
                        l5,
                        k6,
                        opaque,
                    );
                    x_b += k7;
                    x_c += i8;
                    z_b += l7;
                    z_c += j8;
                    row += width;
                    l4 += j5;
                    k5 += i6;
                    j6 += l6;
                }
                for _ in 0..y_b {
                    self.draw_textured_span(
                        drawing_area,
                        texture,
                        row,
                        x_b >> 16,
                        x_a >> 16,
                        z_b >> 8,
                        z_a >> 8,
                        l4,
                        k5,
                        j6,
                        i5,
                        l5,
                        k6,
                        opaque,
                    );
                    x_b += k7;
                    x_a += i7;
                    z_b += l7;
                    z_a += j7;
                    row += width;
                    l4 += j5;
                    k5 += i6;
                    j6 += l6;
                }
                return;
            }
            y_b -= y_a;
            y_a -= y_c;
            let mut row = self.line_offsets[y_c as usize];
            for _ in 0..y_a {
                self.draw_textured_span(
                    drawing_area,
                    texture,
                    row,
                    x_c >> 16,
                    x_b >> 16,
                    z_c >> 8,
                    z_b >> 8,
                    l4,
                    k5,
                    j6,
                    i5,
                    l5,
                    k6,
                    opaque,
                );
                x_b += k7;
                x_c += i8;
                z_b += l7;
                z_c += j8;
                row += width;
                l4 += j5;
                k5 += i6;
                j6 += l6;
            }
            for _ in 0..y_b {
                self.draw_textured_span(
                    drawing_area,
                    texture,
                    row,
                    x_a >> 16,
                    x_b >> 16,
                    z_a >> 8,
                    z_b >> 8,
                    l4,
                    k5,
                    j6,
                    i5,
                    l5,
                    k6,
                    opaque,
                );
                x_b += k7;
                x_a += i7;
                z_b += l7;
                z_a += j7;
                row += width;
                l4 += j5;
                k5 += i6;
                j6 += l6;
            }
            return;
        }
        x_a = x_c << 16;
        z_a = z_c << 16;
        x_c = x_a;
        z_c = z_a;
        if y_c < 0 {
            x_a -= k7 * y_c;
            x_c -= i8 * y_c;
            z_a -= l7 * y_c;
            z_c -= j8 * y_c;
            y_c = 0;
        }
        x_b <<= 16;
        z_b <<= 16;
        if y_b < 0 {
            x_b -= i7 * y_b;
            z_b -= j7 * y_b;
            y_b = 0;
        }
        let l9 = y_c - centre_y;
        l4 += j5 * l9;
        k5 += i6 * l9;
        j6 += l6 * l9;
        if k7 < i8 {
            y_a -= y_b;
            y_b -= y_c;
            let mut row = self.line_offsets[y_c as usize];
            for _ in 0..y_b {
                self.draw_textured_span(
                    drawing_area,
                    texture,
                    row,
                    x_a >> 16,
                    x_c >> 16,
                    z_a >> 8,
                    z_c >> 8,
                    l4,
                    k5,
                    j6,
                    i5,
                    l5,
                    k6,
                    opaque,
                );
                x_a += k7;
                x_c += i8;
                z_a += l7;
                z_c += j8;
                row += width;
                l4 += j5;
                k5 += i6;
                j6 += l6;
            }
            for _ in 0..y_a {
                self.draw_textured_span(
                    drawing_area,
                    texture,
                    row,
                    x_b >> 16,
                    x_c >> 16,
                    z_b >> 8,
                    z_c >> 8,
                    l4,
                    k5,
                    j6,
                    i5,
                    l5,
                    k6,
                    opaque,
                );
                x_b += i7;
                x_c += i8;
                z_b += j7;
                z_c += j8;
                row += width;
                l4 += j5;
                k5 += i6;
                j6 += l6;
            }
            return;
        }
        y_a -= y_b;
        y_b -= y_c;
        let mut row = self.line_offsets[y_c as usize];
        for _ in 0..y_b {
            self.draw_textured_span(
                drawing_area,
                texture,
                row,
                x_c >> 16,
                x_a >> 16,
                z_c >> 8,
                z_a >> 8,
                l4,
                k5,
                j6,
                i5,
                l5,
                k6,
                opaque,
            );
            x_a += k7;
            x_c += i8;
            z_a += l7;
            z_c += j8;
            row += width;
            l4 += j5;
            k5 += i6;
            j6 += l6;
        }
        for _ in 0..y_a {
            self.draw_textured_span(
                drawing_area,
                texture,
                row,
                x_c >> 16,
                x_b >> 16,
                z_c >> 8,
                z_b >> 8,
                l4,
                k5,
                j6,
                i5,
                l5,
                k6,
                opaque,
            );
            x_b += i7;
            x_c += i8;
            z_b += j7;
            z_c += j8;
            row += width;
            l4 += j5;
            k5 += i6;
            j6 += l6;
        }
    }

    // Port of Rasterizer.method379() - the perspective-correct textured span fill. j1/k1 here are
    // the span's start/end depth (1/w, not colour); l1/i2/j2 are the per-row mutable UV-stepping
    // state the caller (draw_textured_triangle) threads through and re-derives for the next row
    // itself - this method never writes them back. k2/l2/i3 are the constant per-triangle affine
    // coefficients.
    #[allow(clippy::too_many_arguments)]
    fn draw_textured_span(
        &self,
        drawing_area: &mut DrawingArea,
        texture: &[i32],
        row: i32,
        mut l: i32,
        mut i1: i32,
        mut j1: i32,
        k1: i32,
        l1: i32,
        i2: i32,
        j2: i32,
        k2: i32,
        l2: i32,
        i3: i32,
        opaque: bool,
    ) {
        if l >= i1 {
            return;
        }
        let j3;
        let k3;
        if self.restrict_edges {
            let j3_unshifted = (k1 - j1) / (i1 - l);
            if i1 > self.centre_x {
                i1 = self.centre_x;
            }
            if l < 0 {
                j1 -= l * j3_unshifted;
                l = 0;
            }
            if l >= i1 {
                return;
            }
            k3 = (i1 - l) >> 3;
            j3 = j3_unshifted << 12;
            j1 <<= 9;
        } else {
            if i1 - l > 7 {
                k3 = (i1 - l) >> 3;
                j3 = ((k1 - j1) * self.an_int_array_1468[k3 as usize]) >> 6;
            } else {
                k3 = 0;
                j3 = 0;
            }
            j1 <<= 9;
        }
        let _ = k3;
        self.draw_textured_span_inner(
            drawing_area,
            texture,
            row,
            l,
            i1,
            j1,
            j3,
            l1,
            i2,
            j2,
            k2,
            l2,
            i3,
            opaque,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_textured_span_inner(
        &self,
        drawing_area: &mut DrawingArea,
        texture: &[i32],
        row: i32,
        l: i32,
        i1: i32,
        mut j1: i32,
        j3: i32,
        mut l1: i32,
        mut i2: i32,
        mut j2: i32,
        k2: i32,
        l2: i32,
        i3: i32,
        opaque: bool,
    ) {
        // Rust-only safety net - see fill_flat_span's own comment. Unlike the flat/shaded fills,
        // this textured path never clamps l/i1 to drawing_area.width at all, so an extreme
        // projected coordinate (same unclipped-near-plane scenario) can walk `row + l`/`row + i1`
        // straight out of the pixel buffer's bounds. Skip the span rather than crash.
        if row + l < 0 || row + i1 > drawing_area.pixels.len() as i32 {
            return;
        }
        let mut k = row + l;
        let mut k3 = (i1 - l) >> 3;
        let mut i = 0;
        let mut j = 0;

        if self.low_memory {
            let mut i4 = 0;
            let mut k4 = 0;
            let k6 = l - self.centre_x;
            l1 += (k2 >> 3) * k6;
            i2 += (l2 >> 3) * k6;
            j2 += (i3 >> 3) * k6;
            let mut i5 = j2 >> 12;
            if i5 != 0 {
                i = l1 / i5;
                j = i2 / i5;
                if i < 0 {
                    i = 0;
                } else if i > 4032 {
                    i = 4032;
                }
            }
            l1 += k2;
            i2 += l2;
            j2 += i3;
            i5 = j2 >> 12;
            if i5 != 0 {
                i4 = l1 / i5;
                k4 = i2 / i5;
                if i4 < 7 {
                    i4 = 7;
                } else if i4 > 4032 {
                    i4 = 4032;
                }
            }
            let mut i7 = (i4 - i) >> 3;
            let mut k7 = (k4 - j) >> 3;
            i += (j1 & 0x600000) >> 3;
            let mut i8 = j1 >> 23;
            if opaque {
                while k3 > 0 {
                    k3 -= 1;
                    for _ in 0..7 {
                        drawing_area.pixels[k as usize] =
                            ((texture[((j & 0xfc0) + (i >> 6)) as usize] as u32) >> i8) as i32;
                        k += 1;
                        i += i7;
                        j += k7;
                    }
                    drawing_area.pixels[k as usize] =
                        ((texture[((j & 0xfc0) + (i >> 6)) as usize] as u32) >> i8) as i32;
                    k += 1;
                    i = i4;
                    j = k4;
                    l1 += k2;
                    i2 += l2;
                    j2 += i3;
                    let j5 = j2 >> 12;
                    if j5 != 0 {
                        i4 = l1 / j5;
                        k4 = i2 / j5;
                        if i4 < 7 {
                            i4 = 7;
                        } else if i4 > 4032 {
                            i4 = 4032;
                        }
                    }
                    i7 = (i4 - i) >> 3;
                    k7 = (k4 - j) >> 3;
                    j1 += j3;
                    i += (j1 & 0x600000) >> 3;
                    i8 = j1 >> 23;
                }
                let mut remainder = (i1 - l) & 7;
                while remainder > 0 {
                    remainder -= 1;
                    drawing_area.pixels[k as usize] =
                        ((texture[((j & 0xfc0) + (i >> 6)) as usize] as u32) >> i8) as i32;
                    k += 1;
                    i += i7;
                    j += k7;
                }
                return;
            }
            while k3 > 0 {
                k3 -= 1;
                for _ in 0..8 {
                    let texel = ((texture[((j & 0xfc0) + (i >> 6)) as usize] as u32) >> i8) as i32;
                    if texel != 0 {
                        drawing_area.pixels[k as usize] = texel;
                    }
                    k += 1;
                    i += i7;
                    j += k7;
                }
                i = i4;
                j = k4;
                l1 += k2;
                i2 += l2;
                j2 += i3;
                let k5 = j2 >> 12;
                if k5 != 0 {
                    i4 = l1 / k5;
                    k4 = i2 / k5;
                    if i4 < 7 {
                        i4 = 7;
                    } else if i4 > 4032 {
                        i4 = 4032;
                    }
                }
                i7 = (i4 - i) >> 3;
                k7 = (k4 - j) >> 3;
                j1 += j3;
                i += (j1 & 0x600000) >> 3;
                i8 = j1 >> 23;
            }
            let mut remainder = (i1 - l) & 7;
            while remainder > 0 {
                remainder -= 1;
                let texel = ((texture[((j & 0xfc0) + (i >> 6)) as usize] as u32) >> i8) as i32;
                if texel != 0 {
                    drawing_area.pixels[k as usize] = texel;
                }
                k += 1;
                i += i7;
                j += k7;
            }
            return;
        }

        let mut j4 = 0;
        let mut l4 = 0;
        let l6 = l - self.centre_x;
        l1 += (k2 >> 3) * l6;
        i2 += (l2 >> 3) * l6;
        j2 += (i3 >> 3) * l6;
        let mut l5 = j2 >> 14;
        if l5 != 0 {
            i = l1 / l5;
            j = i2 / l5;
            if i < 0 {
                i = 0;
            } else if i > 16256 {
                i = 16256;
            }
        }
        l1 += k2;
        i2 += l2;
        j2 += i3;
        l5 = j2 >> 14;
        if l5 != 0 {
            j4 = l1 / l5;
            l4 = i2 / l5;
            if j4 < 7 {
                j4 = 7;
            } else if j4 > 16256 {
                j4 = 16256;
            }
        }
        let mut j7 = (j4 - i) >> 3;
        let mut l7 = (l4 - j) >> 3;
        i += j1 & 0x600000;
        let mut j8 = j1 >> 23;
        if opaque {
            while k3 > 0 {
                k3 -= 1;
                for _ in 0..7 {
                    drawing_area.pixels[k as usize] =
                        ((texture[((j & 0x3f80) + (i >> 7)) as usize] as u32) >> j8) as i32;
                    k += 1;
                    i += j7;
                    j += l7;
                }
                drawing_area.pixels[k as usize] =
                    ((texture[((j & 0x3f80) + (i >> 7)) as usize] as u32) >> j8) as i32;
                k += 1;
                i = j4;
                j = l4;
                l1 += k2;
                i2 += l2;
                j2 += i3;
                let i6 = j2 >> 14;
                if i6 != 0 {
                    j4 = l1 / i6;
                    l4 = i2 / i6;
                    if j4 < 7 {
                        j4 = 7;
                    } else if j4 > 16256 {
                        j4 = 16256;
                    }
                }
                j7 = (j4 - i) >> 3;
                l7 = (l4 - j) >> 3;
                j1 += j3;
                i += j1 & 0x600000;
                j8 = j1 >> 23;
            }
            let mut remainder = (i1 - l) & 7;
            while remainder > 0 {
                remainder -= 1;
                drawing_area.pixels[k as usize] =
                    ((texture[((j & 0x3f80) + (i >> 7)) as usize] as u32) >> j8) as i32;
                k += 1;
                i += j7;
                j += l7;
            }
            return;
        }
        while k3 > 0 {
            k3 -= 1;
            for _ in 0..8 {
                let texel = ((texture[((j & 0x3f80) + (i >> 7)) as usize] as u32) >> j8) as i32;
                if texel != 0 {
                    drawing_area.pixels[k as usize] = texel;
                }
                k += 1;
                i += j7;
                j += l7;
            }
            i = j4;
            j = l4;
            l1 += k2;
            i2 += l2;
            j2 += i3;
            let j6 = j2 >> 14;
            if j6 != 0 {
                j4 = l1 / j6;
                l4 = i2 / j6;
                if j4 < 7 {
                    j4 = 7;
                } else if j4 > 16256 {
                    j4 = 16256;
                }
            }
            j7 = (j4 - i) >> 3;
            l7 = (l4 - j) >> 3;
            j1 += j3;
            i += j1 & 0x600000;
            j8 = j1 >> 23;
        }
        let mut remainder = (i1 - l) & 7;
        while remainder > 0 {
            remainder -= 1;
            let texel = ((texture[((j & 0x3f80) + (i >> 7)) as usize] as u32) >> j8) as i32;
            if texel != 0 {
                drawing_area.pixels[k as usize] = texel;
            }
            k += 1;
            i += j7;
            j += l7;
        }
    }

    // Port of Rasterizer.drawShadedTriangle() - z_a/z_b/z_c are packed-HSL colours, not depth.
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
                        self.fill_shaded_span(
                            drawing_area,
                            row,
                            x_c >> 16,
                            x_a >> 16,
                            z_c >> 7,
                            z_a >> 7,
                        );
                        x_c += j3;
                        x_a += j2;
                        z_c += k3;
                        z_a += k2;
                        row += width;
                    }
                    for _ in 0..y_c {
                        self.fill_shaded_span(
                            drawing_area,
                            row,
                            x_c >> 16,
                            x_b >> 16,
                            z_c >> 7,
                            z_b >> 7,
                        );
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
                    self.fill_shaded_span(
                        drawing_area,
                        row,
                        x_a >> 16,
                        x_c >> 16,
                        z_a >> 7,
                        z_c >> 7,
                    );
                    x_c += j3;
                    x_a += j2;
                    z_c += k3;
                    z_a += k2;
                    row += width;
                }
                for _ in 0..y_c {
                    self.fill_shaded_span(
                        drawing_area,
                        row,
                        x_b >> 16,
                        x_c >> 16,
                        z_b >> 7,
                        z_c >> 7,
                    );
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
                    self.fill_shaded_span(
                        drawing_area,
                        row,
                        x_b >> 16,
                        x_a >> 16,
                        z_b >> 7,
                        z_a >> 7,
                    );
                    x_b += j3;
                    x_a += j2;
                    z_b += k3;
                    z_a += k2;
                    row += width;
                }
                for _ in 0..y_b {
                    self.fill_shaded_span(
                        drawing_area,
                        row,
                        x_c >> 16,
                        x_a >> 16,
                        z_c >> 7,
                        z_a >> 7,
                    );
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
                        self.fill_shaded_span(
                            drawing_area,
                            row,
                            x_a >> 16,
                            x_b >> 16,
                            z_a >> 7,
                            z_b >> 7,
                        );
                        x_a += j2;
                        x_b += l2;
                        z_a += k2;
                        z_b += i3;
                        row += width;
                    }
                    for _ in 0..y_a {
                        self.fill_shaded_span(
                            drawing_area,
                            row,
                            x_a >> 16,
                            x_c >> 16,
                            z_a >> 7,
                            z_c >> 7,
                        );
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
                    self.fill_shaded_span(
                        drawing_area,
                        row,
                        x_b >> 16,
                        x_a >> 16,
                        z_b >> 7,
                        z_a >> 7,
                    );
                    x_a += j2;
                    x_b += l2;
                    z_a += k2;
                    z_b += i3;
                    row += width;
                }
                for _ in 0..y_a {
                    self.fill_shaded_span(
                        drawing_area,
                        row,
                        x_c >> 16,
                        x_a >> 16,
                        z_c >> 7,
                        z_a >> 7,
                    );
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
                    self.fill_shaded_span(
                        drawing_area,
                        row,
                        x_c >> 16,
                        x_b >> 16,
                        z_c >> 7,
                        z_b >> 7,
                    );
                    x_c += j2;
                    x_b += l2;
                    z_c += k2;
                    z_b += i3;
                    row += width;
                }
                for _ in 0..y_c {
                    self.fill_shaded_span(
                        drawing_area,
                        row,
                        x_a >> 16,
                        x_b >> 16,
                        z_a >> 7,
                        z_b >> 7,
                    );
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
                    self.fill_shaded_span(
                        drawing_area,
                        row,
                        x_b >> 16,
                        x_c >> 16,
                        z_b >> 7,
                        z_c >> 7,
                    );
                    x_b += l2;
                    x_c += j3;
                    z_b += i3;
                    z_c += k3;
                    row += width;
                }
                for _ in 0..y_b {
                    self.fill_shaded_span(
                        drawing_area,
                        row,
                        x_b >> 16,
                        x_a >> 16,
                        z_b >> 7,
                        z_a >> 7,
                    );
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

    // Port of Rasterizer.method375() - Java's `textured` flag is always true, so only that
    // branch is ported (the `!textured` branch is dead code in Java itself).
    fn fill_shaded_span(
        &self,
        drawing_area: &mut DrawingArea,
        row: i32,
        mut l: i32,
        mut i1: i32,
        mut j1: i32,
        k1: i32,
    ) {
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
            // Rust-only safety net - see fill_flat_span's own comment on why l/i1 can still end up
            // outside the buffer's row bounds even after the restrict_edges clamp above.
            let clamped_i1 = i1.clamp(0, drawing_area.width);
            let clamped_l = l.clamp(0, drawing_area.width);
            if clamped_l != l {
                j1 -= (clamped_l - l) * l1;
            }
            l = clamped_l;
            i1 = clamped_i1;
            if l >= i1 {
                return;
            }
            // Rust-only safety net - see fill_flat_span's own comment on why `row` itself (not
            // just l/i1) needs checking against the buffer's real bounds.
            if row < 0 || row + i1 > drawing_area.pixels.len() as i32 {
                return;
            }
            pointer = row + l;
            count = (i1 - l) >> 2;
            l1 <<= 2;
        } else {
            l = l.clamp(0, drawing_area.width);
            i1 = i1.clamp(0, drawing_area.width);
            if l >= i1 {
                return;
            }
            if row < 0 || row + i1 > drawing_area.pixels.len() as i32 {
                return;
            }
            pointer = row + l;
            count = (i1 - l) >> 2;
            l1 = if count > 0 {
                (k1 - j1) * self.an_int_array_1468[count as usize] >> 15
            } else {
                0
            };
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
                colour = (((colour & 0xff00ff) * l2 >> 8) & 0xff00ff)
                    + (((colour & 0xff00) * l2 >> 8) & 0xff00);
                for _ in 0..4 {
                    let existing = drawing_area.pixels[pointer as usize];
                    drawing_area.pixels[pointer as usize] = colour
                        + (((existing & 0xff00ff) * j2 >> 8) & 0xff00ff)
                        + (((existing & 0xff00) * j2 >> 8) & 0xff00);
                    pointer += 1;
                }
            }
            let remainder = (i1 - l) & 3;
            if remainder > 0 {
                let mut colour = self.hsl_to_rgb[(j1 >> 8) as usize];
                colour = (((colour & 0xff00ff) * l2 >> 8) & 0xff00ff)
                    + (((colour & 0xff00) * l2 >> 8) & 0xff00);
                for _ in 0..remainder {
                    let existing = drawing_area.pixels[pointer as usize];
                    drawing_area.pixels[pointer as usize] = colour
                        + (((existing & 0xff00ff) * j2 >> 8) & 0xff00ff)
                        + (((existing & 0xff00) * j2 >> 8) & 0xff00);
                    pointer += 1;
                }
            }
        }
    }
}
