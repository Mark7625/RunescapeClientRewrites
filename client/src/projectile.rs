use crate::definition::SpotAnimation;
use crate::model::Model;

// Port of Projectile.java - a thrown/fired projectile (arrow, spell, etc.) tracked from launch
// to impact.
pub struct Projectile {
    pub start_slope: i32,
    pub end_z: i32,
    pub delay: i32,
    pub end_cycle: i32,
    pub start_distance: i32,
    pub plane: i32,
    start_x: i32,
    start_y: i32,
    start_z: i32,
    pub target_id: i32,
    animation_id: i32,
    animation_frame: i32,
    duration: i32,
    pub rotation_y: i32,
    rotation_x: i32,

    moving: bool,
    speed_vector_x: f64,
    speed_vector_y: f64,
    speed_vector_z: f64,
    speed_scalar: f64,
    offset_z: f64,
    pub current_x: f64,
    pub current_y: f64,
    pub current_z: f64,
}

impl Projectile {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        start_slope: i32,
        end_z: i32,
        delay: i32,
        end_cycle: i32,
        start_distance: i32,
        plane: i32,
        start_z: i32,
        start_y: i32,
        start_x: i32,
        target_id: i32,
        animation_id: i32,
    ) -> Self {
        Projectile {
            start_slope,
            end_z,
            delay,
            end_cycle,
            start_distance,
            plane,
            start_x,
            start_y,
            start_z,
            target_id,
            animation_id,
            animation_frame: 0,
            duration: 0,
            rotation_y: 0,
            rotation_x: 0,
            moving: false,
            speed_vector_x: 0.0,
            speed_vector_y: 0.0,
            speed_vector_z: 0.0,
            speed_scalar: 0.0,
            offset_z: 0.0,
            current_x: 0.0,
            current_y: 0.0,
            current_z: 0.0,
        }
    }

    pub fn move_(
        &mut self,
        time: i32,
        animations: &[crate::definition::AnimationSequence],
        spot_animations: &[SpotAnimation],
    ) {
        self.moving = true;
        let time_f = time as f64;
        self.current_x += self.speed_vector_x * time_f;
        self.current_y += self.speed_vector_y * time_f;
        self.current_z += self.speed_vector_z * time_f + 0.5 * self.offset_z * time_f * time_f;
        self.speed_vector_z += self.offset_z * time_f;
        self.rotation_y =
            ((self.speed_vector_x.atan2(self.speed_vector_y) * 325.949) as i32 + 1024) & 0x7ff;
        self.rotation_x = ((self.speed_vector_z.atan2(self.speed_scalar) * 325.949) as i32) & 0x7ff;

        let Some(spot_animation) = spot_animations.get(self.animation_id as usize) else {
            return;
        };
        let Some(animation) = animations.get(spot_animation.animation_id as usize) else {
            return;
        };
        self.duration += time;
        while self.duration > animation.get_frame_length(self.animation_frame) {
            self.duration -= animation.get_frame_length(self.animation_frame) + 1;
            self.animation_frame += 1;
            if self.animation_frame >= animation.frame_count {
                self.animation_frame = 0;
            }
        }
    }

    pub fn track_target(
        &mut self,
        current_cycle: i32,
        target_y: i32,
        target_z: i32,
        target_x: i32,
    ) {
        if !self.moving {
            let distance_x = (target_x - self.start_x) as f64;
            let distance_y = (target_y - self.start_y) as f64;
            let distance_scalar = (distance_x * distance_x + distance_y * distance_y).sqrt();
            self.current_x =
                self.start_x as f64 + (distance_x * self.start_distance as f64) / distance_scalar;
            self.current_y =
                self.start_y as f64 + (distance_y * self.start_distance as f64) / distance_scalar;
            self.current_z = self.start_z as f64;
        }
        let cycles_remaining = (self.end_cycle + 1 - current_cycle) as f64;
        self.speed_vector_x = (target_x as f64 - self.current_x) / cycles_remaining;
        self.speed_vector_y = (target_y as f64 - self.current_y) / cycles_remaining;
        self.speed_scalar = (self.speed_vector_x * self.speed_vector_x
            + self.speed_vector_y * self.speed_vector_y)
            .sqrt();
        if !self.moving {
            self.speed_vector_z =
                -self.speed_scalar * (self.start_slope as f64 * 0.024_543_69).tan();
        }
        self.offset_z = (2.0
            * (target_z as f64 - self.current_z - self.speed_vector_z * cycles_remaining))
            / (cycles_remaining * cycles_remaining);
    }

    // Port of Projectile.getRotatedModel(). Real recolour/transform/scale/rotateX/lighting
    // chain; bottoms out at SpotAnimation::get_model()'s Model::get_model() stub leaf.
    pub fn get_rotated_model(
        &self,
        spot_animations: &[SpotAnimation],
        animations: &[crate::definition::AnimationSequence],
    ) -> Option<Model> {
        let spot_animation = spot_animations.get(self.animation_id as usize)?;
        let model = spot_animation.get_model()?;
        let frame_id = animations
            .get(spot_animation.animation_id as usize)
            .and_then(|seq| {
                seq.primary_frames
                    .get(self.animation_frame as usize)
                    .copied()
            })
            .unwrap_or(-1);
        let mut rotated_model = Model::new_transformed(true, frame_id == -1, false, &model);
        if frame_id != -1 {
            rotated_model.create_bones();
            rotated_model.apply_transformation(frame_id);
            rotated_model.triangle_skin = None;
            rotated_model.vertex_skin = None;
        }
        if spot_animation.scale_xy != 128 || spot_animation.scale_z != 128 {
            rotated_model.scale_t(
                spot_animation.scale_xy,
                spot_animation.scale_xy,
                spot_animation.scale_z,
            );
        }
        rotated_model.rotate_x(self.rotation_x);
        rotated_model.apply_lighting(
            64 + spot_animation.model_light_falloff,
            850 + spot_animation.model_light_ambient,
            -30,
            -50,
            -30,
            true,
        );
        Some(rotated_model)
    }
}
