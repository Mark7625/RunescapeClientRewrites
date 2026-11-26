use crate::definition::SpotAnimation;
use crate::model::Model;

// Port of StationaryGraphic.java - a spot-animation (graphic) instance played at a fixed world
// tile, as opposed to definition::SpotAnimation which is the shared per-id config record.
pub struct StationaryGraphic {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub draw_height: i32,
    pub loop_cycle: i32,
    pub transformation_completed: bool,
    animation_id: i32,
    elapsed_frames: i32,
    duration: i32,
}

impl StationaryGraphic {
    pub fn new(x: i32, y: i32, z: i32, draw_height: i32, animation_id: i32, loop_cycle: i32, loop_cycle_offset: i32) -> Self {
        StationaryGraphic {
            x,
            y,
            z,
            draw_height,
            loop_cycle: loop_cycle + loop_cycle_offset,
            transformation_completed: false,
            animation_id,
            elapsed_frames: 0,
            duration: 0,
        }
    }

    pub fn animation_step(&mut self, time_passed: i32, animations: &[crate::definition::AnimationSequence], spot_animations: &[SpotAnimation]) {
        let Some(spot_animation) = spot_animations.get(self.animation_id as usize) else { return };
        let Some(animation) = animations.get(spot_animation.animation_id as usize) else { return };
        self.duration += time_passed;
        while self.duration > animation.get_frame_length(self.elapsed_frames) {
            self.duration -= animation.get_frame_length(self.elapsed_frames) + 1;
            self.elapsed_frames += 1;
            if self.elapsed_frames >= animation.frame_count {
                self.elapsed_frames = 0;
                self.transformation_completed = true;
            }
        }
    }

    // Stub - the real getRotatedModel() composites the spot animation's model with the current
    // animation frame via the unported Model pipeline (see model.rs and SpotAnimation::get_model).
    pub fn get_rotated_model(&self) -> Option<Model> {
        None
    }
}
