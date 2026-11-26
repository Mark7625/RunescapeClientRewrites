use std::ops::{Deref, DerefMut};

use crate::cache::buffer::Buffer;

use super::entity::Entity;
use super::text_class::{format_name, long_to_name};

#[derive(Default)]
pub struct Player {
    pub entity: Entity,
    pub rights: i32,
    // npcAppearance in Java resolves to a full EntityDefinition reference; resolving that needs
    // the definition table the networking layer doesn't otherwise depend on, so this is just the
    // definition id (see AGENTS.md - deliberate simplification, not required to read the wire
    // protocol correctly).
    pub npc_appearance: Option<i32>,
    pub prevent_rotation: bool,
    pub body_part_colour: [i32; 5],
    pub team: i32,
    pub gender: i32,
    pub name: Option<String>,
    pub combat_level: i32,
    pub head_icon: i32,
    pub modified_appearance_start_time: i32,
    pub modified_appearance_end_time: i32,
    pub draw_height_2: i32,
    pub visible: bool,
    pub draw_height: i32,
    pub appearance: [i32; 12],
    pub appearance_offset: i64,
    pub local_x: i32,
    pub local_y: i32,
    pub player_tile_height: i32,
    pub player_tile_width: i32,
    pub skill: i32,
}

impl Deref for Player {
    type Target = Entity;
    fn deref(&self) -> &Entity {
        &self.entity
    }
}

impl DerefMut for Player {
    fn deref_mut(&mut self) -> &mut Entity {
        &mut self.entity
    }
}

impl Player {
    pub fn new() -> Self {
        Player { entity: Entity::new(), appearance_offset: 0, ..Default::default() }
    }

    pub fn update_player_appearance(&mut self, stream: &mut Buffer) {
        stream.position = 0;
        self.gender = stream.get_unsigned_byte();
        self.head_icon = stream.get_unsigned_byte();
        self.npc_appearance = None;
        self.team = 0;
        for slot in 0..12usize {
            let item_id1 = stream.get_unsigned_byte();
            if item_id1 == 0 {
                self.appearance[slot] = 0;
                continue;
            }
            let item_id2 = stream.get_unsigned_byte();
            self.appearance[slot] = (item_id1 << 8) + item_id2;
            if slot == 0 && self.appearance[0] == 65535 {
                self.npc_appearance = Some(stream.get_unsigned_le_short());
                break;
            }
        }

        // Java clamps each colour to Client.APPEARANCE_COLOURS[bodyPart].length and derives
        // `team` from ItemDefinition.getDefinition(...).teamId for equipped items - both need
        // tables outside what the networking layer loads, so are skipped here (see the
        // npc_appearance comment above).
        for body_part in 0..5usize {
            self.body_part_colour[body_part] = stream.get_unsigned_byte();
        }

        self.stand_animation_id = stream.get_unsigned_le_short();
        if self.stand_animation_id == 65535 {
            self.stand_animation_id = -1;
        }
        self.stand_turn_animation_id = stream.get_unsigned_le_short();
        if self.stand_turn_animation_id == 65535 {
            self.stand_turn_animation_id = -1;
        }
        self.walk_animation_id = stream.get_unsigned_le_short();
        if self.walk_animation_id == 65535 {
            self.walk_animation_id = -1;
        }
        self.turn_about_animation_id = stream.get_unsigned_le_short();
        if self.turn_about_animation_id == 65535 {
            self.turn_about_animation_id = -1;
        }
        self.turn_right_animation_id = stream.get_unsigned_le_short();
        if self.turn_right_animation_id == 65535 {
            self.turn_right_animation_id = -1;
        }
        self.turn_left_animation_id = stream.get_unsigned_le_short();
        if self.turn_left_animation_id == 65535 {
            self.turn_left_animation_id = -1;
        }
        self.run_animation_id = stream.get_unsigned_le_short();
        if self.run_animation_id == 65535 {
            self.run_animation_id = -1;
        }
        self.name = Some(format_name(&long_to_name(stream.get_long())));
        self.combat_level = stream.get_unsigned_byte();
        self.skill = stream.get_unsigned_le_short();
        self.visible = true;
        self.appearance_offset = 0;
        for slot in 0..12usize {
            self.appearance_offset <<= 4;
            if self.appearance[slot] >= 256 {
                self.appearance_offset = self.appearance_offset.wrapping_add((self.appearance[slot] - 256) as i64);
            }
        }
        if self.appearance[0] >= 256 {
            self.appearance_offset = self.appearance_offset.wrapping_add(((self.appearance[0] - 256) >> 4) as i64);
        }
        if self.appearance[1] >= 256 {
            self.appearance_offset = self.appearance_offset.wrapping_add(((self.appearance[1] - 256) >> 8) as i64);
        }
        for body_part in 0..5usize {
            self.appearance_offset <<= 3;
            self.appearance_offset = self.appearance_offset.wrapping_add(self.body_part_colour[body_part] as i64);
        }
        self.appearance_offset <<= 1;
        self.appearance_offset = self.appearance_offset.wrapping_add(self.gender as i64);
    }
}
