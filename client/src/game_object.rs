use crate::definition::{AnimationSequence, GameObjectDefinitionIndex};
use crate::model::Model;

// Port of GameObject.java - a placed world-object instance (as opposed to
// definition::GameObjectDefinition, the shared per-id config record), tracking its own current
// animation frame.
#[derive(Clone)]
pub struct GameObject {
    object_id: i32,
    type_: i32,
    orientation: i32,
    vertex_height_bottom_left: i32,
    vertex_height_bottom_right: i32,
    vertex_height_top_right: i32,
    vertex_height_top_left: i32,
    animation_id: i32,
    frame: i32,
    next_frame_time: i32,
    var_bit_id: i32,
    config_id: i32,
    child_ids: Option<Vec<i32>>,
}

impl GameObject {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        index: &GameObjectDefinitionIndex,
        object_id: i32,
        orientation: i32,
        type_: i32,
        vertex_height_bottom_right: i32,
        vertex_height_top_right: i32,
        vertex_height_bottom_left: i32,
        vertex_height_top_left: i32,
        animation_id: i32,
        animating: bool,
        current_tick: i32,
        animations: &[AnimationSequence],
    ) -> Self {
        let mut frame = 0;
        let mut next_frame_time = current_tick;
        if animation_id != -1 {
            if let Some(animation) = animations.get(animation_id as usize) {
                if animating && animation.frame_step != -1 {
                    frame = (crate::rand_util::rand_f64() * animation.frame_count as f64) as i32;
                    next_frame_time -= (crate::rand_util::rand_f64()
                        * animation.get_frame_length(frame) as f64)
                        as i32;
                }
            }
        }
        let definition = index.get_definition(object_id);
        GameObject {
            object_id,
            type_,
            orientation,
            vertex_height_bottom_left,
            vertex_height_bottom_right,
            vertex_height_top_right,
            vertex_height_top_left,
            animation_id,
            frame,
            next_frame_time,
            var_bit_id: definition.var_bit_id,
            config_id: definition.config_ids,
            child_ids: definition.child_ids,
        }
    }

    // Port of GameObject.getChildDefinition(): same VarBit/varp bit-extraction as
    // GameObjectDefinition::get_child_definition, but against this instance's own cached
    // var_bit_id/config_id/child_ids (copied from the definition at construction time) rather
    // than re-fetching the definition. No live interface-settings array is wired up yet (see
    // AGENTS.md), so real callers pass an empty slice and get None, same as the old stub.
    fn get_child_definition(
        &self,
        index: &GameObjectDefinitionIndex,
        var_bits: &[crate::definition::VarBit],
        interface_settings: &[i32],
    ) -> Option<crate::definition::GameObjectDefinition> {
        let child = if self.var_bit_id != -1 {
            let var_bit = var_bits.get(self.var_bit_id as usize)?;
            let bit = crate::client_constants::bitfield_max_value(
                var_bit.most_significant_bit - var_bit.least_significant_bit,
            );
            (interface_settings
                .get(var_bit.config_id as usize)
                .copied()
                .unwrap_or(0)
                >> var_bit.least_significant_bit)
                & bit
        } else if self.config_id != -1 {
            interface_settings
                .get(self.config_id as usize)
                .copied()
                .unwrap_or(0)
        } else {
            -1
        };
        let child_ids = self.child_ids.as_ref()?;
        if child < 0 || child as usize >= child_ids.len() || child_ids[child as usize] == -1 {
            None
        } else {
            Some(index.get_definition(child_ids[child as usize]))
        }
    }

    // Port of GameObject.getRotatedModel()'s animation-frame-advance half (real); the actual
    // model lookup/compositing bottoms out at GameObjectDefinition::get_model_at, which is
    // stubbed (needs the unported Model pipeline - see model.rs). Returns the resolved
    // animation-frame id (or -1) the real implementation would hand to get_model_at.
    pub fn step_animation(&mut self, current_tick: i32, animations: &[AnimationSequence]) -> i32 {
        let Some(animation) = (self.animation_id != -1)
            .then(|| animations.get(self.animation_id as usize))
            .flatten()
        else {
            return -1;
        };
        let mut step = current_tick - self.next_frame_time;
        if step > 100 && animation.frame_step > 0 {
            step = 100;
        }
        let mut animation_ended = false;
        while step > animation.get_frame_length(self.frame) {
            step -= animation.get_frame_length(self.frame);
            self.frame += 1;
            if self.frame < animation.frame_count {
                continue;
            }
            self.frame -= animation.frame_step;
            if self.frame >= 0 && self.frame < animation.frame_count {
                continue;
            }
            animation_ended = true;
            break;
        }
        self.next_frame_time = current_tick - step;
        if animation_ended {
            self.animation_id = -1;
            return -1;
        }
        animation.primary_frames[self.frame as usize]
    }

    pub fn get_rotated_model(
        &self,
        index: &GameObjectDefinitionIndex,
        animation_id: i32,
    ) -> Option<Model> {
        let definition = if self.child_ids.is_some() {
            self.get_child_definition(index, &[], &[])?
        } else {
            index.get_definition(self.object_id)
        };
        definition.get_model_at(
            index,
            self.type_,
            self.orientation,
            self.vertex_height_bottom_left,
            self.vertex_height_bottom_right,
            self.vertex_height_top_right,
            self.vertex_height_top_left,
            animation_id,
        )
    }
}

// Port of GameObjectSpawnRequest.java - a deferred object spawn/respawn scheduled by the scene
// (not wired up to a real scene yet - see AGENTS.md's WorldController scope note).
pub struct GameObjectSpawnRequest {
    pub id: i32,
    pub id2: i32,
    pub face: i32,
    pub face2: i32,
    pub type_: i32,
    pub type2: i32,
    pub object_type: i32,
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub delay_until_spawn: i32,
    pub delay_until_respawn: i32,
}

impl Default for GameObjectSpawnRequest {
    fn default() -> Self {
        GameObjectSpawnRequest {
            id: 0,
            id2: 0,
            face: 0,
            face2: 0,
            type_: 0,
            type2: 0,
            object_type: 0,
            x: 0,
            y: 0,
            z: 0,
            delay_until_spawn: 0,
            delay_until_respawn: -1,
        }
    }
}
