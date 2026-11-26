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

    pub fn draw_filled_rectangle(&mut self, mut x: i32, mut y: i32, mut width: i32, mut height: i32, colour: i32) {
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

    pub fn draw_unfilled_rectangle(&mut self, i: i32, j: i32, k: i32, l: i32, i1: i32) {
        self.draw_horizontal_line(i1, i, j, l);
        self.draw_horizontal_line(i1 + k - 1, i, j, l);
        self.draw_vertical_line(i, i1, k, l);
        self.draw_vertical_line(i + j - 1, i1, k, l);
    }
}
