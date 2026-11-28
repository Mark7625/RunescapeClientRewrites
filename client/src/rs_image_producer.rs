// Wraps a DrawingArea instead of AWT's ImageProducer/ImageConsumer plumbing, which this port
// has no windowing toolkit underneath to need.
use crate::gfx::DrawingArea;

pub struct RSImageProducer {
    pixels: Vec<i32>,
    width: i32,
    height: i32,
}

impl RSImageProducer {
    pub fn new(width: i32, height: i32) -> Self {
        RSImageProducer {
            pixels: vec![0; (width * height) as usize],
            width,
            height,
        }
    }

    // Takes the pixels out for the duration of drawing; give them back via finish_drawing_area.
    pub fn init_drawing_area(&mut self) -> DrawingArea {
        DrawingArea::from_pixels(self.width, self.height, std::mem::take(&mut self.pixels))
    }

    pub fn finish_drawing_area(&mut self, drawing_area: DrawingArea) {
        self.pixels = drawing_area.pixels;
    }

    pub fn draw_graphics(&self, target: &mut DrawingArea, x: i32, y: i32) {
        for row in 0..self.height {
            let ty = y + row;
            if ty < 0 || ty >= target.height {
                continue;
            }
            let dst_row = ty * target.width;
            let src_row = row * self.width;
            for col in 0..self.width {
                let tx = x + col;
                if tx < 0 || tx >= target.width {
                    continue;
                }
                target.pixels[(dst_row + tx) as usize] = self.pixels[(src_row + col) as usize];
            }
        }
    }
}
