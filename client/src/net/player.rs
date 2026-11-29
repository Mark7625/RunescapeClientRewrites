use std::cell::RefCell;
use std::ops::{Deref, DerefMut};

use crate::cache::buffer::Buffer;
use crate::client_constants::{APPEARANCE_COLOURS, BEARD_COLOURS};
use crate::collection::Cache;
use crate::definition::{
    AnimationSequence, EntityDefinitionIndex, IdentityKit, ItemDefinitionIndex, SpotAnimation,
    VarBit, item_definition,
};
use crate::model::Model;

use super::entity::Entity;
use super::text_class::{format_name, long_to_name};

#[derive(Default)]
pub struct Player {
    pub entity: Entity,
    pub rights: i32,
    // npcAppearance in Java resolves to a full EntityDefinition reference; here it's just the
    // definition id, since the networking layer doesn't have the definition table.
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
    a_long_1697: i64,
    pub(crate) an_int_1711: i32,
    pub(crate) an_int_1713: i32,
    // Boxed - an inline Model would make every Option<Player> slot in World::players this
    // large even for the vast majority that are empty.
    pub player_model: Option<std::sync::Arc<Model>>,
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
        Player {
            entity: Entity::new(),
            appearance_offset: 0,
            a_long_1697: -1,
            ..Default::default()
        }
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

        // team is resolved lazily by resolve_team() below - the item-definition table isn't in reach here.
        for body_part in 0..5usize {
            let colour = stream.get_unsigned_byte();
            self.body_part_colour[body_part] =
                if colour as usize >= APPEARANCE_COLOURS[body_part].len() {
                    0
                } else {
                    colour
                };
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
                self.appearance_offset = self
                    .appearance_offset
                    .wrapping_add((self.appearance[slot] - 256) as i64);
            }
        }
        if self.appearance[0] >= 256 {
            self.appearance_offset = self
                .appearance_offset
                .wrapping_add(((self.appearance[0] - 256) >> 4) as i64);
        }
        if self.appearance[1] >= 256 {
            self.appearance_offset = self
                .appearance_offset
                .wrapping_add(((self.appearance[1] - 256) >> 8) as i64);
        }
        for body_part in 0..5usize {
            self.appearance_offset <<= 3;
            self.appearance_offset = self
                .appearance_offset
                .wrapping_add(self.body_part_colour[body_part] as i64);
        }
        self.appearance_offset <<= 1;
        self.appearance_offset = self.appearance_offset.wrapping_add(self.gender as i64);
    }

    pub fn resolve_team(&self, item_definition_index: &ItemDefinitionIndex) -> i32 {
        if self.npc_appearance.is_some() {
            return 0;
        }
        let mut team = 0;
        for &slot in &self.appearance {
            if slot >= 512 && slot - 512 < item_definition_index.item_count {
                let item_team = item_definition_index.get_definition(slot - 512).team_id;
                if item_team != 0 {
                    team = item_team;
                }
            }
        }
        team
    }

    // mru_nodes stands in for Java's static mruNodes cache shared across all Players.
    #[allow(clippy::too_many_arguments)]
    fn get_animated_model(
        &mut self,
        animations: &[AnimationSequence],
        identity_kits: &[IdentityKit],
        items: &ItemDefinitionIndex,
        entities: &EntityDefinitionIndex,
        var_bits: &[VarBit],
        interface_settings: &[i32],
        mru_nodes: &RefCell<Cache<Model>>,
    ) -> Option<Model> {
        if let Some(npc_definition_id) = self.npc_appearance {
            let mut frame_id = -1;
            if self.animation >= 0 && self.animation_delay == 0 {
                frame_id = animations
                    .get(self.animation as usize)
                    .and_then(|a| {
                        a.primary_frames
                            .get(self.current_animation_frame as usize)
                            .copied()
                    })
                    .unwrap_or(-1);
            } else if self.queued_animation_id >= 0 {
                frame_id = animations
                    .get(self.queued_animation_id as usize)
                    .and_then(|a| {
                        a.primary_frames
                            .get(self.queued_animation_frame as usize)
                            .copied()
                    })
                    .unwrap_or(-1);
            }
            return entities.get_definition(npc_definition_id).get_child_model(
                entities,
                -1,
                frame_id,
                None,
                var_bits,
                interface_settings,
            );
        }

        let mut offset = self.appearance_offset;
        let mut k = -1i32;
        let mut i1 = -1i32;
        let mut j1 = -1i32;
        let mut k1 = -1i32;
        if self.animation >= 0 && self.animation_delay == 0 {
            if let Some(animation) = animations.get(self.animation as usize) {
                k = animation
                    .primary_frames
                    .get(self.current_animation_frame as usize)
                    .copied()
                    .unwrap_or(-1);
                if self.queued_animation_id >= 0
                    && self.queued_animation_id != self.stand_animation_id
                {
                    i1 = animations
                        .get(self.queued_animation_id as usize)
                        .and_then(|a| {
                            a.primary_frames
                                .get(self.queued_animation_frame as usize)
                                .copied()
                        })
                        .unwrap_or(-1);
                }
                if animation.player_replacement_shield >= 0 {
                    j1 = animation.player_replacement_shield;
                    offset = offset.wrapping_add((j1 as i64 - self.appearance[5] as i64) << 40);
                }
                if animation.player_replacement_weapon >= 0 {
                    k1 = animation.player_replacement_weapon;
                    offset = offset.wrapping_add((k1 as i64 - self.appearance[3] as i64) << 48);
                }
            }
        } else if self.queued_animation_id >= 0 {
            k = animations
                .get(self.queued_animation_id as usize)
                .and_then(|a| {
                    a.primary_frames
                        .get(self.queued_animation_frame as usize)
                        .copied()
                })
                .unwrap_or(-1);
        }

        let mut model_1 = mru_nodes.borrow_mut().get(offset).cloned();
        if model_1.is_none() {
            let mut flag = false;
            for i2 in 0..12usize {
                let mut k2 = self.appearance[i2];
                if k1 >= 0 && i2 == 3 {
                    k2 = k1;
                }
                if j1 >= 0 && i2 == 5 {
                    k2 = j1;
                }
                if (256..512).contains(&k2)
                    && !identity_kits
                        .get((k2 - 256) as usize)
                        .is_some_and(|kit| kit.body_model_cached())
                {
                    flag = true;
                }
                if k2 >= 512
                    && !item_definition::equip_model_cached(
                        &items.get_definition(k2 - 512),
                        self.gender,
                    )
                {
                    flag = true;
                }
            }
            if flag {
                if self.a_long_1697 != -1 {
                    model_1 = mru_nodes.borrow_mut().get(self.a_long_1697).cloned();
                }
                model_1.as_ref()?;
            }
        }

        let model_1 = match model_1 {
            Some(m) => m,
            None => {
                let mut models: Vec<Option<Model>> = Vec::new();
                for l2 in 0..12usize {
                    let mut i3 = self.appearance[l2];
                    if k1 >= 0 && l2 == 3 {
                        i3 = k1;
                    }
                    if j1 >= 0 && l2 == 5 {
                        i3 = j1;
                    }
                    if (256..512).contains(&i3) {
                        if let Some(m) = identity_kits
                            .get((i3 - 256) as usize)
                            .and_then(|kit| kit.get_body_model())
                        {
                            models.push(Some(m));
                        }
                    }
                    if i3 >= 512 {
                        if let Some(m) = item_definition::get_equipped_model(
                            &items.get_definition(i3 - 512),
                            self.gender,
                        ) {
                            models.push(Some(m));
                        }
                    }
                }
                let mut m = Model::new_merged(&models);
                for part in 0..5usize {
                    if self.body_part_colour[part] != 0 {
                        m.recolour(
                            APPEARANCE_COLOURS[part][0],
                            APPEARANCE_COLOURS[part][self.body_part_colour[part] as usize],
                        );
                        if part == 1 {
                            m.recolour(
                                BEARD_COLOURS[0],
                                BEARD_COLOURS[self.body_part_colour[part] as usize],
                            );
                        }
                    }
                }
                m.create_bones();
                m.apply_lighting(64, 850, -30, -50, -30, true);
                mru_nodes.borrow_mut().put(offset, m.clone());
                self.a_long_1697 = offset;
                m
            }
        };

        if self.prevent_rotation {
            return Some(model_1);
        }
        let mut model_2 = Model::default();
        model_2.replace_with_model(&model_1, k == -1 && i1 == -1);
        if k != -1 && i1 != -1 {
            let flow_control = animations
                .get(self.animation as usize)
                .and_then(|a| a.flow_control.as_deref());
            model_2.mix_animation_frames(flow_control, i1, k);
        } else if k != -1 {
            model_2.apply_transformation(k);
        }
        model_2.calculate_diagonals();
        model_2.triangle_skin = None;
        model_2.vertex_skin = None;
        Some(model_2)
    }

    pub fn get_head_model(
        &self,
        identity_kits: &[IdentityKit],
        items: &ItemDefinitionIndex,
        entities: &EntityDefinitionIndex,
        var_bits: &[VarBit],
        interface_settings: &[i32],
    ) -> Option<Model> {
        if !self.visible {
            return None;
        }
        if let Some(npc_definition_id) = self.npc_appearance {
            return entities.get_definition(npc_definition_id).get_head_model(
                entities,
                var_bits,
                interface_settings,
            );
        }
        for &slot in &self.appearance {
            if (256..512).contains(&slot)
                && !identity_kits
                    .get((slot - 256) as usize)
                    .is_some_and(|kit| kit.head_model_cached())
            {
                return None;
            }
            if slot >= 512
                && !item_definition::is_dialogue_model_cached(
                    &items.get_definition(slot - 512),
                    self.gender,
                )
            {
                return None;
            }
        }
        let mut models: Vec<Option<Model>> = Vec::new();
        for &slot in &self.appearance {
            if (256..512).contains(&slot) {
                if let Some(m) = identity_kits
                    .get((slot - 256) as usize)
                    .and_then(|kit| kit.get_head_model())
                {
                    models.push(Some(m));
                }
            }
            if slot >= 512 {
                if let Some(m) = item_definition::get_dialogue_model(
                    &items.get_definition(slot - 512),
                    self.gender,
                ) {
                    models.push(Some(m));
                }
            }
        }
        let mut model = Model::new_merged(&models);
        for part in 0..5usize {
            if self.body_part_colour[part] != 0 {
                model.recolour(
                    APPEARANCE_COLOURS[part][0],
                    APPEARANCE_COLOURS[part][self.body_part_colour[part] as usize],
                );
                if part == 1 {
                    model.recolour(
                        BEARD_COLOURS[0],
                        BEARD_COLOURS[self.body_part_colour[part] as usize],
                    );
                }
            }
        }
        Some(model)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn get_rotated_model(
        &mut self,
        animations: &[AnimationSequence],
        identity_kits: &[IdentityKit],
        items: &ItemDefinitionIndex,
        entities: &EntityDefinitionIndex,
        spot_animations: &[SpotAnimation],
        var_bits: &[VarBit],
        interface_settings: &[i32],
        mru_nodes: &RefCell<Cache<Model>>,
        tick: i32,
    ) -> Option<Model> {
        if !self.visible {
            return None;
        }
        let mut appearance_model = self.get_animated_model(
            animations,
            identity_kits,
            items,
            entities,
            var_bits,
            interface_settings,
            mru_nodes,
        )?;
        self.height = appearance_model.model_height;
        appearance_model.single_tile = true;
        if self.prevent_rotation {
            return Some(appearance_model);
        }
        if self.graphic_id != -1 && self.current_animation_id != -1 {
            if let Some(animation) = spot_animations.get(self.graphic_id as usize) {
                if let Some(graphic_model) = animation.get_model() {
                    let frame_id = animations
                        .get(animation.animation_id as usize)
                        .and_then(|a| {
                            a.primary_frames
                                .get(self.current_animation_id as usize)
                                .copied()
                        })
                        .unwrap_or(-1);
                    let mut model =
                        Model::new_transformed(true, frame_id == -1, false, &graphic_model);
                    model.translate(0, -self.graphic_height, 0);
                    model.create_bones();
                    model.apply_transformation(frame_id);
                    model.triangle_skin = None;
                    model.vertex_skin = None;
                    if animation.scale_xy != 128 || animation.scale_z != 128 {
                        model.scale_t(animation.scale_xy, animation.scale_xy, animation.scale_z);
                    }
                    model.apply_lighting(
                        64 + animation.model_light_falloff,
                        850 + animation.model_light_ambient,
                        -30,
                        -50,
                        -30,
                        true,
                    );
                    appearance_model = Model::new_combined(&[Some(appearance_model), Some(model)]);
                }
            }
        }
        if self.player_model.is_some() {
            if tick >= self.modified_appearance_end_time {
                self.player_model = None;
            }
            if tick >= self.modified_appearance_start_time
                && tick < self.modified_appearance_end_time
            {
                let translation = (
                    self.an_int_1711 - self.x,
                    self.draw_height - self.draw_height_2,
                    self.an_int_1713 - self.y,
                );
                let turn_direction = self.turn_direction;
                if let Some(model) = &mut self.player_model {
                    let model = std::sync::Arc::make_mut(model);
                    model.translate(translation.0, translation.1, translation.2);
                    match turn_direction {
                        512 => {
                            model.rotate_90_degrees();
                            model.rotate_90_degrees();
                            model.rotate_90_degrees();
                        }
                        1024 => {
                            model.rotate_90_degrees();
                            model.rotate_90_degrees();
                        }
                        1536 => model.rotate_90_degrees(),
                        _ => {}
                    }
                    appearance_model =
                        Model::new_combined(&[Some(appearance_model), Some((*model).clone())]);
                    match turn_direction {
                        512 => model.rotate_90_degrees(),
                        1024 => {
                            model.rotate_90_degrees();
                            model.rotate_90_degrees();
                        }
                        1536 => {
                            model.rotate_90_degrees();
                            model.rotate_90_degrees();
                            model.rotate_90_degrees();
                        }
                        _ => {}
                    }
                }
            }
        }
        appearance_model.single_tile = true;
        Some(appearance_model)
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }
}
