use crate::definition::{AnimationSequence, SpotAnimation};

#[derive(Default)]
pub struct Entity {
    pub ent_screen_x: i32,
    pub ent_screen_y: i32,
    pub waypoint_x: [i32; 10],
    pub waypoint_y: [i32; 10],
    pub interacting_entity: i32,
    pub steps_delayed: i32,
    pub degrees_to_turn: i32,
    pub run_animation_id: i32,
    pub overhead_text_message: Option<String>,
    pub height: i32,
    pub turn_direction: i32,
    pub stand_animation_id: i32,
    pub stand_turn_animation_id: i32,
    pub chat_colour: i32,
    pub hit_array: [i32; 4],
    pub hit_mark_types: [i32; 4],
    pub hits_loop_cycle: [i32; 4],
    pub queued_animation_id: i32,
    pub queued_animation_frame: i32,
    pub queued_animation_duration: i32,
    pub graphic_id: i32,
    pub current_animation_id: i32,
    pub current_animation_time_remaining: i32,
    pub graphic_end_cycle: i32,
    pub graphic_height: i32,
    pub waypoint_count: i32,
    pub animation: i32,
    pub current_animation_frame: i32,
    pub current_animation_duration: i32,
    pub animation_delay: i32,
    pub current_animation_loop_count: i32,
    pub chat_effect: i32,
    pub loop_cycle_status: i32,
    pub current_health: i32,
    pub max_health: i32,
    pub text_cycle: i32,
    pub last_update_tick: i32,
    pub face_toward_x: i32,
    pub face_toward_y: i32,
    pub boundary_dimension: i32,
    pub dynamic: bool,
    pub steps_remaining: i32,
    pub start_x: i32,
    pub end_x: i32,
    pub start_y: i32,
    pub end_y: i32,
    pub tick_start: i32,
    pub tick_end: i32,
    pub direction: i32,
    pub x: i32,
    pub y: i32,
    pub current_rotation: i32,
    pub waypoint_ran: [bool; 10],
    pub walk_animation_id: i32,
    pub turn_about_animation_id: i32,
    pub turn_right_animation_id: i32,
    pub turn_left_animation_id: i32,
}

impl Entity {
    pub fn new() -> Self {
        Entity {
            interacting_entity: -1,
            degrees_to_turn: 32,
            run_animation_id: -1,
            height: 200,
            stand_animation_id: -1,
            stand_turn_animation_id: -1,
            queued_animation_id: -1,
            graphic_id: -1,
            animation: -1,
            loop_cycle_status: -1000,
            text_cycle: 100,
            boundary_dimension: 1,
            walk_animation_id: -1,
            turn_about_animation_id: -1,
            turn_right_animation_id: -1,
            turn_left_animation_id: -1,
            ..Default::default()
        }
    }

    pub fn move_(
        &mut self,
        run_step: bool,
        direction: i32,
        animation_sequences: &[AnimationSequence],
    ) {
        let mut x = self.waypoint_x[0];
        let mut y = self.waypoint_y[0];
        if direction == 0 {
            x -= 1;
            y += 1;
        }
        if direction == 1 {
            y += 1;
        }
        if direction == 2 {
            x += 1;
            y += 1;
        }
        if direction == 3 {
            x -= 1;
        }
        if direction == 4 {
            x += 1;
        }
        if direction == 5 {
            x -= 1;
            y -= 1;
        }
        if direction == 6 {
            y -= 1;
        }
        if direction == 7 {
            x += 1;
            y -= 1;
        }
        if self.animation != -1 && animation_sequences[self.animation as usize].precedence_walking == 1 {
            self.animation = -1;
        }
        if self.waypoint_count < 9 {
            self.waypoint_count += 1;
        }
        let mut l = self.waypoint_count;
        while l > 0 {
            self.waypoint_x[l as usize] = self.waypoint_x[(l - 1) as usize];
            self.waypoint_y[l as usize] = self.waypoint_y[(l - 1) as usize];
            self.waypoint_ran[l as usize] = self.waypoint_ran[(l - 1) as usize];
            l -= 1;
        }
        self.waypoint_x[0] = x;
        self.waypoint_y[0] = y;
        self.waypoint_ran[0] = run_step;
    }

    pub fn reset_path(&mut self) {
        self.waypoint_count = 0;
        self.steps_remaining = 0;
    }

    pub fn set_pos(
        &mut self,
        x: i32,
        y: i32,
        teleported: bool,
        animation_sequences: &[AnimationSequence],
    ) {
        if self.animation != -1 && animation_sequences[self.animation as usize].precedence_walking == 1 {
            self.animation = -1;
        }
        if !teleported {
            let distance_x = x - self.waypoint_x[0];
            let distance_y = y - self.waypoint_y[0];
            if (-8..=8).contains(&distance_x) && (-8..=8).contains(&distance_y) {
                if self.waypoint_count < 9 {
                    self.waypoint_count += 1;
                }
                let mut waypoint = self.waypoint_count;
                while waypoint > 0 {
                    self.waypoint_x[waypoint as usize] = self.waypoint_x[(waypoint - 1) as usize];
                    self.waypoint_y[waypoint as usize] = self.waypoint_y[(waypoint - 1) as usize];
                    self.waypoint_ran[waypoint as usize] =
                        self.waypoint_ran[(waypoint - 1) as usize];
                    waypoint -= 1;
                }
                self.waypoint_x[0] = x;
                self.waypoint_y[0] = y;
                self.waypoint_ran[0] = false;
                return;
            }
        }
        self.waypoint_count = 0;
        self.steps_remaining = 0;
        self.steps_delayed = 0;
        self.waypoint_x[0] = x;
        self.waypoint_y[0] = y;
        self.x = self.waypoint_x[0] * 128 + self.boundary_dimension * 64;
        self.y = self.waypoint_y[0] * 128 + self.boundary_dimension * 64;
    }

    pub fn update_hit_data(&mut self, hit_type: i32, damage: i32, current_time: i32) {
        for hit in 0..4usize {
            if self.hits_loop_cycle[hit] <= current_time {
                self.hit_array[hit] = damage;
                self.hit_mark_types[hit] = hit_type;
                self.hits_loop_cycle[hit] = current_time + 70;
                return;
            }
        }
    }

    pub fn process_movement(
        &mut self,
        tick: i32,
        is_local_player: bool,
        animation_sequences: &[AnimationSequence],
    ) {
        if self.x < 128 || self.y < 128 || self.x >= 13184 || self.y >= 13184 {
            self.animation = -1;
            self.graphic_id = -1;
            self.tick_start = 0;
            self.tick_end = 0;
            self.x = self.waypoint_x[0] * 128 + self.boundary_dimension * 64;
            self.y = self.waypoint_y[0] * 128 + self.boundary_dimension * 64;
            self.reset_path();
        }
        if is_local_player && (self.x < 1536 || self.y < 1536 || self.x >= 11776 || self.y >= 11776)
        {
            self.animation = -1;
            self.graphic_id = -1;
            self.tick_start = 0;
            self.tick_end = 0;
            self.x = self.waypoint_x[0] * 128 + self.boundary_dimension * 64;
            self.y = self.waypoint_y[0] * 128 + self.boundary_dimension * 64;
            self.reset_path();
        }
        if self.tick_start > tick {
            self.update_position_tick(tick);
        } else if self.tick_end >= tick {
            self.update_facing_direction(tick, animation_sequences);
        } else {
            self.process_walking_step(animation_sequences);
        }
    }

    pub fn append_animation(
        &mut self,
        tick: i32,
        animation_sequences: &[AnimationSequence],
        spot_animations: &[SpotAnimation],
    ) {
        self.dynamic = false;
        if self.queued_animation_id != -1 {
            let animation = &animation_sequences[self.queued_animation_id as usize];
            self.queued_animation_duration += 1;
            if self.queued_animation_frame < animation.frame_count
                && self.queued_animation_duration
                    > animation.get_frame_length(self.queued_animation_frame)
            {
                self.queued_animation_duration = 0;
                self.queued_animation_frame += 1;
            }
            if self.queued_animation_frame >= animation.frame_count {
                self.queued_animation_duration = 0;
                self.queued_animation_frame = 0;
            }
        }
        if self.graphic_id != -1 && tick >= self.graphic_end_cycle {
            if self.current_animation_id < 0 {
                self.current_animation_id = 0;
            }
            let animation = &animation_sequences
                [spot_animations[self.graphic_id as usize].animation_id as usize];
            self.current_animation_time_remaining += 1;
            while self.current_animation_id < animation.frame_count
                && self.current_animation_time_remaining
                    > animation.get_frame_length(self.current_animation_id)
            {
                self.current_animation_time_remaining -=
                    animation.get_frame_length(self.current_animation_id);
                self.current_animation_id += 1;
            }
            if self.current_animation_id >= animation.frame_count {
                self.graphic_id = -1;
            }
        }
        if self.animation != -1 && self.animation_delay <= 1 {
            let animation = &animation_sequences[self.animation as usize];
            if animation.precedence_animating == 1
                && self.steps_remaining > 0
                && self.tick_start <= tick
                && self.tick_end < tick
            {
                self.animation_delay = 1;
                return;
            }
        }
        if self.animation != -1 && self.animation_delay == 0 {
            let animation = &animation_sequences[self.animation as usize];
            self.current_animation_duration += 1;
            while self.current_animation_frame < animation.frame_count
                && self.current_animation_duration
                    > animation.get_frame_length(self.current_animation_frame)
            {
                self.current_animation_duration -=
                    animation.get_frame_length(self.current_animation_frame);
                self.current_animation_frame += 1;
            }
            if self.current_animation_frame >= animation.frame_count {
                self.current_animation_frame -= animation.frame_step;
                self.current_animation_loop_count += 1;
                if self.current_animation_loop_count >= animation.maximum_loops {
                    self.animation = -1;
                }
                if self.current_animation_frame < 0
                    || self.current_animation_frame >= animation.frame_count
                {
                    self.animation = -1;
                }
            }
            self.dynamic = animation.dynamic;
        }
        if self.animation_delay > 0 {
            self.animation_delay -= 1;
        }
    }

    fn process_walking_step(&mut self, animation_sequences: &[AnimationSequence]) {
        self.queued_animation_id = self.stand_animation_id;
        if self.waypoint_count == 0 {
            self.steps_delayed = 0;
            return;
        }
        if self.animation != -1 && self.animation_delay == 0 {
            let animation = &animation_sequences[self.animation as usize];
            if self.steps_remaining > 0 && animation.precedence_animating == 0 {
                self.steps_delayed += 1;
                return;
            }
            if self.steps_remaining <= 0 && animation.precedence_walking == 0 {
                self.steps_delayed += 1;
                return;
            }
        }
        let x1 = self.x;
        let y1 = self.y;
        let x2 = self.waypoint_x[(self.waypoint_count - 1) as usize] * 128
            + self.boundary_dimension * 64;
        let y2 = self.waypoint_y[(self.waypoint_count - 1) as usize] * 128
            + self.boundary_dimension * 64;
        if x2 - x1 > 256 || x2 - x1 < -256 || y2 - y1 > 256 || y2 - y1 < -256 {
            self.x = x2;
            self.y = y2;
            return;
        }
        if x1 < x2 {
            if y1 < y2 {
                self.turn_direction = 1280;
            } else if y1 > y2 {
                self.turn_direction = 1792;
            } else {
                self.turn_direction = 1536;
            }
        } else if x1 > x2 {
            if y1 < y2 {
                self.turn_direction = 768;
            } else if y1 > y2 {
                self.turn_direction = 256;
            } else {
                self.turn_direction = 512;
            }
        } else if y1 < y2 {
            self.turn_direction = 1024;
        } else {
            self.turn_direction = 0;
        }
        let mut rotation_difference = (self.turn_direction - self.current_rotation) & 0x7ff;
        if rotation_difference > 1024 {
            rotation_difference -= 2048;
        }
        let mut anim = self.turn_about_animation_id;
        if (-256..=256).contains(&rotation_difference) {
            anim = self.walk_animation_id;
        } else if (256..768).contains(&rotation_difference) {
            anim = self.turn_left_animation_id;
        } else if (-768..=-256).contains(&rotation_difference) {
            anim = self.turn_right_animation_id;
        }
        if anim == -1 {
            anim = self.walk_animation_id;
        }
        self.queued_animation_id = anim;
        let mut k1 = 4;
        if self.current_rotation != self.turn_direction
            && self.interacting_entity == -1
            && self.degrees_to_turn != 0
        {
            k1 = 2;
        }
        if self.waypoint_count > 2 {
            k1 = 6;
        }
        if self.waypoint_count > 3 {
            k1 = 8;
        }
        if self.steps_delayed > 0 && self.waypoint_count > 1 {
            k1 = 8;
            self.steps_delayed -= 1;
        }
        if self.waypoint_ran[(self.waypoint_count - 1) as usize] {
            k1 <<= 1;
        }
        if k1 >= 8
            && self.queued_animation_id == self.walk_animation_id
            && self.run_animation_id != -1
        {
            self.queued_animation_id = self.run_animation_id;
        }
        if x1 < x2 {
            self.x += k1;
            if self.x > x2 {
                self.x = x2;
            }
        } else if x1 > x2 {
            self.x -= k1;
            if self.x < x2 {
                self.x = x2;
            }
        }
        if y1 < y2 {
            self.y += k1;
            if self.y > y2 {
                self.y = y2;
            }
        } else if y1 > y2 {
            self.y -= k1;
            if self.y < y2 {
                self.y = y2;
            }
        }
        if self.x == x2 && self.y == y2 {
            self.waypoint_count -= 1;
            if self.steps_remaining > 0 {
                self.steps_remaining -= 1;
            }
        }
    }

    fn update_facing_direction(&mut self, tick: i32, animation_sequences: &[AnimationSequence]) {
        if self.tick_end == tick
            || self.animation == -1
            || self.animation_delay != 0
            || self.current_animation_duration + 1
                > animation_sequences[self.animation as usize]
                    .get_frame_length(self.current_animation_frame)
        {
            let duration = self.tick_end - self.tick_start;
            let time_passed = tick - self.tick_start;
            let difference_start_x = self.start_x * 128 + self.boundary_dimension * 64;
            let difference_start_y = self.start_y * 128 + self.boundary_dimension * 64;
            let difference_end_x = self.end_x * 128 + self.boundary_dimension * 64;
            let difference_end_y = self.end_y * 128 + self.boundary_dimension * 64;
            self.x = (difference_start_x * (duration - time_passed)
                + difference_end_x * time_passed)
                / duration;
            self.y = (difference_start_y * (duration - time_passed)
                + difference_end_y * time_passed)
                / duration;
        }
        self.steps_delayed = 0;
        if self.direction == 0 {
            self.turn_direction = 1024;
        }
        if self.direction == 1 {
            self.turn_direction = 1536;
        }
        if self.direction == 2 {
            self.turn_direction = 0;
        }
        if self.direction == 3 {
            self.turn_direction = 512;
        }
        self.current_rotation = self.turn_direction;
    }

    fn update_position_tick(&mut self, tick: i32) {
        let time_passed = self.tick_start - tick;
        let difference_x = self.start_x * 128 + self.boundary_dimension * 64;
        let difference_y = self.start_y * 128 + self.boundary_dimension * 64;
        self.x += (difference_x - self.x) / time_passed;
        self.y += (difference_y - self.y) / time_passed;
        self.steps_delayed = 0;
        if self.direction == 0 {
            self.turn_direction = 1024;
        }
        if self.direction == 1 {
            self.turn_direction = 1536;
        }
        if self.direction == 2 {
            self.turn_direction = 0;
        }
        if self.direction == 3 {
            self.turn_direction = 512;
        }
    }
}
