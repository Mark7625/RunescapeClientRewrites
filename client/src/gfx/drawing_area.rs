#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GpuVertex {
    pub pos: [f32; 2],
    pub depth: f32,
    pub hsl: u32,
    pub uv: [f32; 2],
    pub texture_id: i32,
}

pub struct DrawingArea {
    pub pixels: Vec<i32>,
    pub width: i32,
    pub height: i32,
    pub top_y: i32,
    pub bottom_y: i32,
    pub top_x: i32,
    pub bottom_x: i32,
    pub center_x: i32,
    pub viewport_centre_x: i32,
    pub viewport_centre_y: i32,
    pub gpu_triangles: Option<Vec<GpuVertex>>,
}

impl DrawingArea {
    pub fn new(width: i32, height: i32) -> Self {
        let mut fb = DrawingArea {
            pixels: vec![0; (width * height) as usize],
            width,
            height,
            top_y: 0,
            bottom_y: 0,
            top_x: 0,
            bottom_x: 0,
            center_x: 0,
            viewport_centre_x: 0,
            viewport_centre_y: 0,
            gpu_triangles: None,
        };
        fb.default_drawing_area_size();
        fb
    }

    // Rust-only: wraps an existing pixel buffer as a DrawingArea instead of allocating a new one.
    pub fn from_pixels(width: i32, height: i32, pixels: Vec<i32>) -> Self {
        let mut fb = DrawingArea {
            pixels,
            width,
            height,
            top_y: 0,
            bottom_y: 0,
            top_x: 0,
            bottom_x: 0,
            center_x: 0,
            viewport_centre_x: 0,
            viewport_centre_y: 0,
            gpu_triangles: None,
        };
        fb.default_drawing_area_size();
        fb
    }

    pub fn clear(&mut self) {
        for p in self.pixels.iter_mut() {
            *p = 0;
        }
    }

    pub fn default_drawing_area_size(&mut self) {
        self.top_x = 0;
        self.top_y = 0;
        self.bottom_x = self.width;
        self.bottom_y = self.height;
        self.center_x = self.bottom_x - 1;
        self.viewport_centre_x = self.bottom_x / 2;
    }

    pub fn set_drawing_area(&mut self, h: i32, j: i32, w: i32, l: i32) {
        let j = j.max(0);
        let l = l.max(0);
        let w = w.min(self.width);
        let h = h.min(self.height);
        self.top_x = j;
        self.top_y = l;
        self.bottom_x = w;
        self.bottom_y = h;
        self.center_x = self.bottom_x - 1;
        self.viewport_centre_x = self.bottom_x / 2;
        self.viewport_centre_y = self.bottom_y / 2;
    }

    pub fn draw_filled_rectangle_alpha(
        &mut self,
        colour: i32,
        mut y: i32,
        mut width: i32,
        mut height: i32,
        alpha: i32,
        mut x: i32,
    ) {
        if x < self.top_x {
            width -= self.top_x - x;
            x = self.top_x;
        }
        if y < self.top_y {
            height -= self.top_y - y;
            y = self.top_y;
        }
        if x + width > self.bottom_x {
            width = self.bottom_x - x;
        }
        if y + height > self.bottom_y {
            height = self.bottom_y - y;
        }
        let inverse_alpha = 256 - alpha;
        let r = ((colour >> 16) & 0xff) * alpha;
        let g = ((colour >> 8) & 0xff) * alpha;
        let b = (colour & 0xff) * alpha;
        let mut pointer = x + y * self.width;
        for _row in 0..height {
            for _column in -width..0 {
                let existing = self.pixels[pointer as usize];
                if existing & crate::gpu::GPU_VIEWPORT_UNDRAWN != 0 {
                    if colour != 0 {
                        self.pixels[pointer as usize] = colour;
                    }
                } else {
                    let existing_r = ((existing >> 16) & 0xff) * inverse_alpha;
                    let existing_g = ((existing >> 8) & 0xff) * inverse_alpha;
                    let existing_b = (existing & 0xff) * inverse_alpha;
                    self.pixels[pointer as usize] = (((r + existing_r) >> 8) << 16)
                        + (((g + existing_g) >> 8) << 8)
                        + ((b + existing_b) >> 8);
                };
                pointer += 1;
            }
            pointer += self.width - width;
        }
    }

    pub fn draw_filled_rectangle(
        &mut self,
        mut x: i32,
        mut y: i32,
        mut width: i32,
        mut height: i32,
        colour: i32,
    ) {
        if x < self.top_x {
            width -= self.top_x - x;
            x = self.top_x;
        }
        if y < self.top_y {
            height -= self.top_y - y;
            y = self.top_y;
        }
        if x + width > self.bottom_x {
            width = self.bottom_x - x;
        }
        if y + height > self.bottom_y {
            height = self.bottom_y - y;
        }
        let increment = self.width - width;
        let mut pointer = x + y * self.width;
        for _row in -height..0 {
            for _column in -width..0 {
                self.pixels[pointer as usize] = colour;
                pointer += 1;
            }
            pointer += increment;
        }
    }

    pub fn draw_filled_circle(&mut self, x: i32, y: i32, radius: i32, colour: i32) {
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy <= radius * radius {
                    self.draw_horizontal_line(dx + x, dy + y, 1, colour);
                }
            }
        }
    }

    pub fn draw_filled_circle_alpha(
        &mut self,
        x: i32,
        y: i32,
        radius: i32,
        colour: i32,
        alpha: i32,
    ) {
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dy * dy <= radius * radius {
                    self.draw_horizontal_line_alpha(dx + x, dy + y, 1, colour, alpha);
                }
            }
        }
    }

    fn draw_horizontal_line_alpha(
        &mut self,
        x: i32,
        mut y: i32,
        mut width: i32,
        colour: i32,
        alpha: i32,
    ) {
        if x < self.top_y || x >= self.bottom_y {
            return;
        }
        if y < self.top_x {
            width -= self.top_x - y;
            y = self.top_x;
        }
        if y + width > self.bottom_x {
            width = self.bottom_x - y;
        }
        let inverse_alpha = 256 - alpha;
        let r = ((colour >> 16) & 0xff) * alpha;
        let g = ((colour >> 8) & 0xff) * alpha;
        let b = (colour & 0xff) * alpha;
        let pointer = y + x * self.width;
        for column in 0..width {
            let existing = self.pixels[(pointer + column) as usize];
            if existing & crate::gpu::GPU_VIEWPORT_UNDRAWN != 0 {
                if colour != 0 {
                    self.pixels[(pointer + column) as usize] = colour;
                }
            } else {
                let existing_r = ((existing >> 16) & 0xff) * inverse_alpha;
                let existing_g = ((existing >> 8) & 0xff) * inverse_alpha;
                let existing_b = (existing & 0xff) * inverse_alpha;
                self.pixels[(pointer + column) as usize] = (((r + existing_r) >> 8) << 16)
                    + (((g + existing_g) >> 8) << 8)
                    + ((b + existing_b) >> 8);
            }
        }
    }

    pub fn draw_horizontal_line(&mut self, x: i32, mut y: i32, mut width: i32, colour: i32) {
        if x < self.top_y || x >= self.bottom_y {
            return;
        }
        if y < self.top_x {
            width -= self.top_x - y;
            y = self.top_x;
        }
        if y + width > self.bottom_x {
            width = self.bottom_x - y;
        }
        let pointer = y + x * self.width;
        for column in 0..width {
            self.pixels[(pointer + column) as usize] = colour;
        }
    }

    pub fn draw_vertical_line(&mut self, x: i32, mut y: i32, mut height: i32, colour: i32) {
        if x < self.top_x || x >= self.bottom_x {
            return;
        }
        if y < self.top_y {
            height -= self.top_y - y;
            y = self.top_y;
        }
        if y + height > self.bottom_y {
            height = self.bottom_y - y;
        }
        let pointer = x + y * self.width;
        for row in 0..height {
            self.pixels[(pointer + row * self.width) as usize] = colour;
        }
    }

    pub fn blit_onto(&self, target: &mut DrawingArea, dest_x: i32, dest_y: i32) {
        for y in 0..self.height {
            let ty = dest_y + y;
            if ty < 0 || ty >= target.height {
                continue;
            }
            let src_start = (y * self.width) as usize;
            let dst_start = (ty * target.width + dest_x) as usize;
            let copy_width = self.width.min(target.width - dest_x).max(0) as usize;
            if dest_x < 0 || copy_width == 0 {
                continue;
            }
            target.pixels[dst_start..dst_start + copy_width]
                .copy_from_slice(&self.pixels[src_start..src_start + copy_width]);
        }
    }

    pub fn draw_unfilled_rectangle(&mut self, i: i32, j: i32, k: i32, l: i32, i1: i32) {
        self.draw_horizontal_line(i1, i, j, l);
        self.draw_horizontal_line(i1 + k - 1, i, j, l);
        self.draw_vertical_line(i, i1, k, l);
        self.draw_vertical_line(i + j - 1, i1, k, l);
    }

    pub fn draw_unfilled_rectangle_alpha(
        &mut self,
        i: i32,
        j: i32,
        k: i32,
        l: i32,
        i1: i32,
        j1: i32,
    ) {
        self.draw_horizontal_border_segment_alpha(l, i1, i, k, j1);
        self.draw_horizontal_border_segment_alpha(l, i1, i + j - 1, k, j1);
        if j >= 3 {
            self.draw_vertical_border_segment_alpha(l, j1, k, i + 1, j - 2);
            self.draw_vertical_border_segment_alpha(l, j1 + i1 - 1, k, i + 1, j - 2);
        }
    }

    fn draw_horizontal_border_segment_alpha(
        &mut self,
        colour: i32,
        mut width: i32,
        y: i32,
        alpha: i32,
        mut x: i32,
    ) {
        if y < self.top_y || y >= self.bottom_y {
            return;
        }
        if x < self.top_x {
            width -= self.top_x - x;
            x = self.top_x;
        }
        if x + width > self.bottom_x {
            width = self.bottom_x - x;
        }
        let inverse_alpha = 256 - alpha;
        let r = ((colour >> 16) & 0xff) * alpha;
        let g = ((colour >> 8) & 0xff) * alpha;
        let b = (colour & 0xff) * alpha;
        let mut pointer = x + y * self.width;
        for _ in 0..width {
            let existing = self.pixels[pointer as usize];
            if existing & crate::gpu::GPU_VIEWPORT_UNDRAWN != 0 {
                if colour != 0 {
                    self.pixels[pointer as usize] = colour;
                }
            } else {
                let existing_r = ((existing >> 16) & 0xff) * inverse_alpha;
                let existing_g = ((existing >> 8) & 0xff) * inverse_alpha;
                let existing_b = (existing & 0xff) * inverse_alpha;
                self.pixels[pointer as usize] = (((r + existing_r) >> 8) << 16)
                    + (((g + existing_g) >> 8) << 8)
                    + ((b + existing_b) >> 8);
            }
            pointer += 1;
        }
    }

    fn draw_vertical_border_segment_alpha(
        &mut self,
        colour: i32,
        x: i32,
        alpha: i32,
        mut y: i32,
        mut height: i32,
    ) {
        if x < self.top_x || x >= self.bottom_x {
            return;
        }
        if y < self.top_y {
            height -= self.top_y - y;
            y = self.top_y;
        }
        if y + height > self.bottom_y {
            height = self.bottom_y - y;
        }
        let inverse_alpha = 256 - alpha;
        let r = ((colour >> 16) & 0xff) * alpha;
        let g = ((colour >> 8) & 0xff) * alpha;
        let b = (colour & 0xff) * alpha;
        let mut pointer = x + y * self.width;
        for _ in 0..height {
            let existing = self.pixels[pointer as usize];
            if existing & crate::gpu::GPU_VIEWPORT_UNDRAWN != 0 {
                if colour != 0 {
                    self.pixels[pointer as usize] = colour;
                }
            } else {
                let existing_r = ((existing >> 16) & 0xff) * inverse_alpha;
                let existing_g = ((existing >> 8) & 0xff) * inverse_alpha;
                let existing_b = (existing & 0xff) * inverse_alpha;
                self.pixels[pointer as usize] = (((r + existing_r) >> 8) << 16)
                    + (((g + existing_g) >> 8) << 8)
                    + ((b + existing_b) >> 8);
            }
            pointer += self.width;
        }
    }
}

#[cfg(test)]
mod gpu_vertex_layout_test {
    use super::GpuVertex;

    #[test]
    fn layout_matches_the_declared_vertex_attributes() {
        assert_eq!(std::mem::size_of::<GpuVertex>(), 28);
        let vertex = GpuVertex {
            pos: [0.0; 2],
            depth: 0.0,
            hsl: 0,
            uv: [0.0; 2],
            texture_id: 0,
        };
        let base = &vertex as *const _ as usize;
        assert_eq!(&vertex.pos as *const _ as usize - base, 0);
        assert_eq!(&vertex.depth as *const _ as usize - base, 8);
        assert_eq!(&vertex.hsl as *const _ as usize - base, 12);
        assert_eq!(&vertex.uv as *const _ as usize - base, 16);
        assert_eq!(&vertex.texture_id as *const _ as usize - base, 24);
    }
}
