// Port of RSImageProducer.java. Java's real implementation is AWT's ImageProducer/ImageConsumer
// push-model protocol (addConsumer registers a consumer that then receives a sequence of
// setDimensions/setColorModel/setPixels/imageComplete callbacks so a Component can pull pixel
// data through it); winit+softbuffer doesn't use that model at all - this port's DrawingArea
// (gfx/drawing_area.rs) already holds the authoritative pixel buffer directly and gets blitted
// onto another DrawingArea with a plain copy (blit_onto), which is exactly the job
// drawGraphics()+drawPixels()+ImageConsumer.setPixels() do together in Java. RSImageProducer
// wraps a DrawingArea here rather than duplicating its pixel buffer, with every method from the
// real class still present: add_consumer/is_consumer/remove_consumer/start_production track a
// trivial "has a consumer" flag in place of an actual ImageConsumer object (nothing in this port
// ever needs to ask), and draw_pixels()/draw_graphics() route through the same direct blit used
// everywhere else instead of AWT's callback push.
use crate::gfx::DrawingArea;

pub struct RSImageProducer {
    pub drawing_area: DrawingArea,
    has_consumer: bool,
}

impl RSImageProducer {
    pub fn new(width: i32, height: i32) -> Self {
        let mut producer = RSImageProducer { drawing_area: DrawingArea::new(width, height), has_consumer: false };
        producer.draw_pixels();
        producer.draw_pixels();
        producer.draw_pixels();
        producer.init_drawing_area();
        producer
    }

    pub fn add_consumer(&mut self) {
        self.has_consumer = true;
    }

    // Port of drawGraphics(y, Graphics, x) - draw_pixels() then blit this producer's pixels onto
    // `target` at (x, y), same as Java's `g.drawImage(this.image, x, y, this)` pulling through
    // the ImageConsumer it just pushed pixels to.
    pub fn draw_graphics(&mut self, target: &mut DrawingArea, x: i32, y: i32) {
        self.draw_pixels();
        self.drawing_area.blit_onto(target, x, y);
    }

    // Java pushes this producer's pixels to the registered ImageConsumer here
    // (setPixels()+imageComplete()); this port's DrawingArea is already the authoritative pixel
    // buffer consumers would blit from directly, so there's nothing to push - kept as a
    // real-but-empty method for structural fidelity (draw_graphics still calls it, matching
    // Java's own call order).
    fn draw_pixels(&self) {}

    pub fn image_update(&self, _image_x: i32, _image_y: i32, _width: i32, _height: i32, _info_flags: i32) -> bool {
        true
    }

    // Java: DrawingArea.initDrawingArea(height, width, pixels) repoints the *static* shared
    // DrawingArea at this producer's own pixel array. This port's DrawingArea is instance-based
    // (see gfx/drawing_area.rs) - no global to repoint, so this just resets this producer's own
    // clip rect, matching what initDrawingArea's tail call (setDrawingArea) does.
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
