use crate::cache::Archive;
use crate::gfx::IndexedImage;

pub struct Rasterizer {
    pub low_memory: bool,
    pub texture_images: Vec<Option<IndexedImage>>,
    texture_palettes: Vec<Option<Vec<i32>>>,
    hsl_to_rgb: Vec<i32>,
    texel_array_pool: Option<Vec<Vec<i32>>>,
    texel_cache: Vec<Option<Vec<i32>>>,
    pub line_offsets: Vec<i32>,
    pub centre_x: i32,
    pub centre_y: i32,
    pub loaded_texture_count: i32,
    pub sine: Vec<i32>,
    pub cosine: Vec<i32>,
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
}
