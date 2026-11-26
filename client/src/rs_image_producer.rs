// Port of RSImageProducer.java. Wraps a DrawingArea instead of AWT's ImageProducer/ImageConsumer
// push protocol; add_consumer/is_consumer/etc. just track a trivial "has a consumer" flag.
use crate::gfx::DrawingArea;

pub struct RSImageProducer {
    pub drawing_area: DrawingArea,
    has_consumer: bool,
}

impl RSImageProducer {
    pub fn new(width: i32, height: i32) -> Self {
        let mut producer = RSImageProducer {
            drawing_area: DrawingArea::new(width, height),
            has_consumer: false,
        };
        producer.draw_pixels();
        producer.draw_pixels();
        producer.draw_pixels();
        producer.init_drawing_area();
        producer
    }

    pub fn add_consumer(&mut self) {
        self.has_consumer = true;
    }

    pub fn draw_graphics(&mut self, target: &mut DrawingArea, x: i32, y: i32) {
        self.draw_pixels();
        self.drawing_area.blit_onto(target, x, y);
    }

    // Java pushes pixels to the ImageConsumer here; nothing to do, DrawingArea is already live.
    fn draw_pixels(&self) {}

    pub fn image_update(
        &self,
        _image_x: i32,
        _image_y: i32,
        _width: i32,
        _height: i32,
        _info_flags: i32,
    ) -> bool {
        true
    }

    pub fn init_drawing_area(&mut self) {
        self.drawing_area.default_drawing_area_size();
    }

    pub fn is_consumer(&self, has_consumer: bool) -> bool {
        self.has_consumer == has_consumer
    }

    pub fn remove_consumer(&mut self) {
        self.has_consumer = false;
    }

    pub fn request_top_down_left_right_resend(&self) {
        println!("TDLR");
    }

    pub fn start_production(&mut self) {
        self.add_consumer();
    }
}
