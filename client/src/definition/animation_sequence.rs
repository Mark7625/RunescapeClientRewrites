use crate::cache::Archive;
use crate::cache::buffer::Buffer;

#[derive(Clone)]
pub struct AnimationSequence {
    pub frame_count: i32,
    pub primary_frames: Vec<i32>,
    pub secondary_frames: Vec<i32>,
    frame_lengths: Vec<i32>,
    pub frame_step: i32,
    pub flow_control: Option<Vec<i32>>,
    pub dynamic: bool,
    pub priority: i32,
    pub player_replacement_shield: i32,
    pub player_replacement_weapon: i32,
    pub maximum_loops: i32,
    pub precedence_animating: i32,
    pub precedence_walking: i32,
    pub replay_mode: i32,
}

impl Default for AnimationSequence {
    fn default() -> Self {
        AnimationSequence {
            frame_count: 0,
            primary_frames: Vec::new(),
            secondary_frames: Vec::new(),
            frame_lengths: Vec::new(),
            frame_step: -1,
            flow_control: None,
            dynamic: false,
            priority: 5,
            player_replacement_shield: -1,
            player_replacement_weapon: -1,
            maximum_loops: 99,
            precedence_animating: -1,
            precedence_walking: -1,
            replay_mode: 2,
        }
    }
}

impl AnimationSequence {
    // Unlike Java, doesn't memoize the looked-up length back into frame_lengths (would need &mut self).
    pub fn get_frame_length(&self, frame: i32) -> i32 {
        let mut frame_length = self.frame_lengths[frame as usize];
        if frame_length == 0 {
            if let Some(animation) =
                crate::model::animation_for_frame_id(self.primary_frames[frame as usize])
            {
                frame_length = animation.display_length;
            }
        }
        if frame_length == 0 { 1 } else { frame_length }
    }

    pub fn unpack_config(archive: &Archive) -> Vec<AnimationSequence> {
        let data = archive.decompress_file("seq.dat").unwrap();
        let mut buffer = Buffer::new(&data);
        let length = buffer.get_unsigned_le_short();

        let mut animations = Vec::with_capacity(length as usize);
        for _ in 0..length {
            animations.push(AnimationSequence::read_values(&mut buffer));
        }
        animations
    }

    fn read_values(buffer: &mut Buffer) -> AnimationSequence {
        let mut value = AnimationSequence::default();
        loop {
            let opcode = buffer.get_unsigned_byte();
            if opcode == 0 {
                break;
            }
            match opcode {
                1 => {
                    value.frame_count = buffer.get_unsigned_byte();
                    value.primary_frames = vec![0; value.frame_count as usize];
                    value.secondary_frames = vec![0; value.frame_count as usize];
                    value.frame_lengths = vec![0; value.frame_count as usize];
                    for frame in 0..value.frame_count as usize {
                        value.primary_frames[frame] = buffer.get_unsigned_le_short();
                        value.secondary_frames[frame] = buffer.get_unsigned_le_short();
                        if value.secondary_frames[frame] == 65535 {
                            value.secondary_frames[frame] = -1;
                        }
                        value.frame_lengths[frame] = buffer.get_unsigned_le_short();
                    }
                }
                2 => value.frame_step = buffer.get_unsigned_le_short(),
                3 => {
                    let flow_count = buffer.get_unsigned_byte();
                    let mut flow_control = vec![0; flow_count as usize + 1];
                    for flow in flow_control.iter_mut().take(flow_count as usize) {
                        *flow = buffer.get_unsigned_byte();
                    }
                    flow_control[flow_count as usize] = 0x98967f;
                    value.flow_control = Some(flow_control);
                }
                4 => value.dynamic = true,
                5 => value.priority = buffer.get_unsigned_byte(),
                6 => value.player_replacement_shield = buffer.get_unsigned_le_short(),
                7 => value.player_replacement_weapon = buffer.get_unsigned_le_short(),
                8 => value.maximum_loops = buffer.get_unsigned_byte(),
                9 => value.precedence_animating = buffer.get_unsigned_byte(),
                10 => value.precedence_walking = buffer.get_unsigned_byte(),
                11 => value.replay_mode = buffer.get_unsigned_byte(),
                12 => {
                    buffer.get_int();
                }
                _ => {}
            }
        }
        if value.frame_count == 0 {
            value.frame_count = 1;
            value.primary_frames = vec![-1];
            value.secondary_frames = vec![-1];
            value.frame_lengths = vec![-1];
        }
        if value.precedence_animating == -1 {
            value.precedence_animating = if value.flow_control.is_some() { 2 } else { 0 };
        }
        if value.precedence_walking == -1 {
            if value.flow_control.is_some() {
                value.precedence_walking = 2;
                return value;
            }
            value.precedence_walking = 0;
        }
        value
    }
}
