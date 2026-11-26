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
    pub fn new(
        x: i32,
        y: i32,
        z: i32,
        draw_height: i32,
        animation_id: i32,
        loop_cycle: i32,
        loop_cycle_offset: i32,
    ) -> Self {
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

    pub fn animation_step(
        &mut self,
        time_passed: i32,
        animations: &[crate::definition::AnimationSequence],
        spot_animations: &[SpotAnimation],
    ) {
        let Some(spot_animation) = spot_animations.get(self.animation_id as usize) else {
            return;
        };
        let Some(animation) = animations.get(spot_animation.animation_id as usize) else {
            return;
        };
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

    // Port of StationaryGraphic.getRotatedModel(). Real recolour/transform/scale/rotate/lighting
    // chain; bottoms out at SpotAnimation::get_model()'s Model::get_model() stub leaf.
    pub fn get_rotated_model(
        &self,
        spot_animations: &[SpotAnimation],
        animations: &[crate::definition::AnimationSequence],
    ) -> Option<Model> {
        let spot_animation = spot_animations.get(self.animation_id as usize)?;
        let model = spot_animation.get_model()?;
        let frame = animations
            .get(spot_animation.animation_id as usize)
            .and_then(|seq| {
                seq.primary_frames
                    .get(self.elapsed_frames as usize)
                    .copied()
            })
            .unwrap_or(-1);
        let mut animated_model = Model::new_transformed(true, frame == -1, false, &model);
        if !self.transformation_completed {
            animated_model.create_bones();
            animated_model.apply_transformation(frame);
            animated_model.triangle_skin = None;
            animated_model.vertex_skin = None;
        }
        if spot_animation.scale_xy != 128 || spot_animation.scale_z != 128 {
            animated_model.scale_t(
                spot_animation.scale_xy,
                spot_animation.scale_xy,
                spot_animation.scale_z,
            );
        }
        match spot_animation.rotation {
            90 => animated_model.rotate_90_degrees(),
            180 => {
                animated_model.rotate_90_degrees();
                animated_model.rotate_90_degrees();
            }
            270 => {
                animated_model.rotate_90_degrees();
                animated_model.rotate_90_degrees();
                animated_model.rotate_90_degrees();
            }
            _ => {}
        }
        animated_model.apply_lighting(
            64 + spot_animation.model_light_falloff,
            850 + spot_animation.model_light_ambient,
            -30,
            -50,
            -30,
            true,
        );
        Some(animated_model)
    }
}
