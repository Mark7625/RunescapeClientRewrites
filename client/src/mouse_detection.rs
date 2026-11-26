// Port of MouseDetection.java - samples the mouse position into a 500-slot ring buffer,
// presumably for anti-cheat telemetry sent to the server (no packet in this port sends it
// anywhere - see AGENTS.md/README.md). Java runs this on its own thread in a loop that sleeps
// 50ms between samples; ported as a plain method a caller invokes on its own cadence instead of
// spawning a dedicated thread, since nothing drives a timer for it yet.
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

    // Port of MouseDetection.run()'s single sampling step (the body of its while(running) loop,
    // minus the Thread.sleep(50) between samples).
    pub fn sample(&mut self, mouse_x: i32, mouse_y: i32) {
        if self.coords_index < 500 {
            self.coords_x[self.coords_index] = mouse_x;
            self.coords_y[self.coords_index] = mouse_y;
            self.coords_index += 1;
        }
    }
}
