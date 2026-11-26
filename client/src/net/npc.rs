use std::ops::{Deref, DerefMut};

use crate::definition::{
    AnimationSequence, EntityDefinition, EntityDefinitionIndex, SpotAnimation, VarBit,
};
use crate::model::Model;

use super::entity::Entity;

#[derive(Default)]
pub struct Npc {
    pub entity: Entity,
    // Like Player::npc_appearance, this is the definition id rather than a resolved
    // EntityDefinition reference (see player.rs for why).
    pub npc_definition: Option<i32>,
}

impl Deref for Npc {
    type Target = Entity;
    fn deref(&self) -> &Entity {
        &self.entity
    }
}

impl DerefMut for Npc {
    fn deref_mut(&mut self) -> &mut Entity {
        &mut self.entity
    }
}

impl Npc {
    pub fn new() -> Self {
        Npc {
            entity: Entity::new(),
            npc_definition: None,
        }
    }

    // Port of NPC.java (root package, the renderable wrapper around an npcDefinition - distinct
    // from this net::Npc, which only holds the wire-parsed position/appearance state Java's NPC
    // class extends via Entity). Real frame/model resolution; bottoms out at
    // EntityDefinition::get_child_model()'s own stub leaves.
    fn get_child_model(
        &self,
        definition: &EntityDefinition,
        entities: &EntityDefinitionIndex,
        animations: &[AnimationSequence],
        var_bits: &[VarBit],
        interface_settings: &[i32],
    ) -> Option<Model> {
        if self.animation >= 0 && self.animation_delay == 0 {
            let animation = animations.get(self.animation as usize)?;
            let frame_id_2 = *animation
                .primary_frames
                .get(self.current_animation_frame as usize)?;
            let mut frame_id_1 = -1;
            if self.queued_animation_id >= 0 && self.queued_animation_id != self.stand_animation_id
            {
                frame_id_1 = animations
                    .get(self.queued_animation_id as usize)
                    .and_then(|a| {
                        a.primary_frames
                            .get(self.queued_animation_frame as usize)
                            .copied()
                    })
                    .unwrap_or(-1);
            }
            definition.get_child_model(
                entities,
                frame_id_2,
                frame_id_1,
                animation.flow_control.as_deref(),
                var_bits,
                interface_settings,
            )
        } else {
            let mut frame_id_2 = -1;
            if self.queued_animation_id >= 0 {
                frame_id_2 = animations
                    .get(self.queued_animation_id as usize)
                    .and_then(|a| {
                        a.primary_frames
                            .get(self.queued_animation_frame as usize)
                            .copied()
                    })
                    .unwrap_or(-1);
            }
            definition.get_child_model(entities, frame_id_2, -1, None, var_bits, interface_settings)
        }
    }

    pub fn get_rotated_model(
        &mut self,
        entities: &EntityDefinitionIndex,
        animations: &[AnimationSequence],
        spot_animations: &[SpotAnimation],
        var_bits: &[VarBit],
        interface_settings: &[i32],
    ) -> Option<Model> {
        let definition = entities.get_definition(self.npc_definition?);
        let mut rotated_model = self.get_child_model(
            &definition,
            entities,
            animations,
            var_bits,
            interface_settings,
        )?;
        self.height = rotated_model.model_height;
        if self.graphic_id != -1 && self.current_animation_id != -1 {
            if let Some(spot_animation) = spot_animations.get(self.graphic_id as usize) {
                if let Some(animation_model) = spot_animation.get_model() {
                    let frame_id = animations
                        .get(spot_animation.animation_id as usize)
                        .and_then(|a| {
                            a.primary_frames
                                .get(self.current_animation_id as usize)
                                .copied()
                        })
                        .unwrap_or(-1);
                    let mut animated_model =
                        Model::new_transformed(true, frame_id == -1, false, &animation_model);
                    animated_model.translate(0, -self.graphic_height, 0);
                    animated_model.create_bones();
                    animated_model.apply_transformation(frame_id);
                    animated_model.triangle_skin = None;
                    animated_model.vertex_skin = None;
                    if spot_animation.scale_xy != 128 || spot_animation.scale_z != 128 {
                        animated_model.scale_t(
                            spot_animation.scale_xy,
                            spot_animation.scale_xy,
                            spot_animation.scale_z,
                        );
                    }
                    animated_model.apply_lighting(
                        64 + spot_animation.model_light_falloff,
                        850 + spot_animation.model_light_ambient,
                        -30,
                        -50,
                        -30,
                        true,
                    );
                    rotated_model =
                        Model::new_combined(&[Some(rotated_model), Some(animated_model)]);
                }
            }
        }
        if definition.boundary_dimension == 1 {
            rotated_model.single_tile = true;
        }
        Some(rotated_model)
    }

    pub fn is_visible(&self) -> bool {
        self.npc_definition.is_some()
    }
}
