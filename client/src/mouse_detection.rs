// Java samples on its own thread sleeping 50ms; here it's a plain method the caller invokes.
pub struct MouseDetection {
    pub coords_x: [i32; 500],
    pub coords_y: [i32; 500],
    pub coords_index: usize,
    pub running: bool,
}

impl Default for MouseDetection {
    fn default() -> Self {
        MouseDetection {
            coords_x: [0; 500],
            coords_y: [0; 500],
            coords_index: 0,
            running: true,
        }
    }
}

impl MouseDetection {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sample(&mut self, mouse_x: i32, mouse_y: i32) {
        if self.coords_index < 500 {
            self.coords_x[self.coords_index] = mouse_x;
            self.coords_y[self.coords_index] = mouse_y;
            self.coords_index += 1;
        }
    }
}
