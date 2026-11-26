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

    pub fn move_(&mut self, run_step: bool, direction: i32) {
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
        // Java also clears `animation` here if AnimationSequence.animations[animation]'s
        // precedenceWalking is set - skipped since resolving that requires the definition
        // table, which the networking layer doesn't otherwise depend on (see AGENTS.md: this
        // is a deliberate simplification, not required for reading the protocol correctly).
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

    pub fn set_pos(&mut self, x: i32, y: i32, teleported: bool) {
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
                    self.waypoint_ran[waypoint as usize] = self.waypoint_ran[(waypoint - 1) as usize];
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
}
