use std::collections::HashMap;
use std::sync::Arc;

use crate::cache::Archive;
use crate::cache::buffer::Buffer;
use crate::gfx::Sprite;

fn sprite_name_to_hash(sprite_name: &str) -> i64 {
    let sprite_name = sprite_name.to_uppercase();
    let mut hash: i64 = 0;
    for c in sprite_name.chars() {
        hash = (hash.wrapping_mul(61).wrapping_add(c as i64)) - 32;
        hash = (hash.wrapping_add(hash >> 56)) & 0xffffffffffffff;
    }
    hash
}

enum SpriteSlot {
    Array(usize),
    Default,
    Active,
}

struct SpriteRequest {
    cache_index: usize,
    slot: SpriteSlot,
    key: i64,
    name: String,
    sprite_id: i32,
}

#[derive(Default)]
pub struct RSInterface {
    pub id: i32,
    pub parent_id: i32,
    pub type_: i32,
    pub action_type: i32,
    pub content_type: i32,
    pub width: i32,
    pub height: i32,
    pub alpha: i32,
    pub hovered_popup: i32,
    pub condition_type: Vec<i32>,
    pub condition_value: Vec<i32>,
    pub opcodes: Vec<Vec<i32>>,
    pub scroll_max: i32,
    pub x: i32,
    pub y: i32,
    pub scroll_position: i32,
    pub animation_frame: i32,
    pub animation_duration: i32,
    pub hover_only: bool,
    pub children: Vec<i32>,
    pub child_x: Vec<i32>,
    pub child_y: Vec<i32>,
    pub inventory_item_id: Vec<i32>,
    pub inventory_stack_size: Vec<i32>,
    pub item_swappable: bool,
    pub inventory: bool,
    pub usable_item_interface: bool,
    pub item_deletes_dragged: bool,
    pub inventory_sprite_padding_column: i32,
    pub inventory_sprite_padding_row: i32,
    pub sprites_x: Vec<i32>,
    pub sprites_y: Vec<i32>,
    pub sprites: Vec<Option<Arc<Sprite>>>,
    pub actions: Vec<Option<String>>,
    pub filled: bool,
    pub text_centred: bool,
    pub font: i32,
    pub text_shadowed: bool,
    pub text_default: Option<String>,
    pub text_active: Option<String>,
    pub colour_default: i32,
    pub colour_active: i32,
    pub colour_default_hover: i32,
    pub colour_active_hover: i32,
    pub sprite_default: Option<Arc<Sprite>>,
    pub sprite_active: Option<Arc<Sprite>>,
    pub model_type_default: i32,
    pub model_id_default: i32,
    pub model_type_active: i32,
    pub model_id_active: i32,
    pub animation_id_default: i32,
    pub animation_id_active: i32,
    pub model_zoom: i32,
    pub model_rotation_x: i32,
    pub model_rotation_y: i32,
    pub selected_action_name: Option<String>,
    pub spell_name: Option<String>,
    pub spell_usable_on: i32,
    pub tooltip: Option<String>,
}

impl RSInterface {
    pub fn swap_inventory_items(&mut self, original_slot: usize, new_slot: usize) {
        self.inventory_item_id.swap(original_slot, new_slot);
        self.inventory_stack_size.swap(original_slot, new_slot);
    }

    // `local_player_head_model` stands in for Java's `Client.localPlayer.getHeadModel()` (modelType
    // 3) - the caller resolves it and threads it in.
    #[allow(clippy::too_many_arguments)]
    pub fn get_animated_model(
        &self,
        frame1_id: i32,
        frame2_id: i32,
        active: bool,
        entities: &crate::definition::EntityDefinitionIndex,
        items: &crate::definition::ItemDefinitionIndex,
        local_player_head_model: Option<crate::model::Model>,
        character_preview_model: Option<crate::model::Model>,
        model_cache: &std::cell::RefCell<crate::collection::Cache<crate::model::Model>>,
        var_bits: &[crate::definition::VarBit],
        interface_settings: &[i32],
    ) -> Option<crate::model::Model> {
        let (model_type, model_id) = if active {
            (self.model_type_active, self.model_id_active)
        } else {
            (self.model_type_default, self.model_id_default)
        };
        let model = self.get_model(
            model_type,
            model_id,
            entities,
            items,
            local_player_head_model,
            character_preview_model,
            model_cache,
            var_bits,
            interface_settings,
        )?;
        if frame2_id == -1 && frame1_id == -1 && model.is_lit() {
            return Some(model);
        }
        let mut animated_model = crate::model::Model::new_transformed(
            true,
            frame2_id == -1 && frame1_id == -1,
            false,
            &model,
        );
        if frame2_id != -1 || frame1_id != -1 {
            animated_model.create_bones();
        }
        if frame2_id != -1 {
            animated_model.apply_transformation(frame2_id);
        }
        if frame1_id != -1 {
            animated_model.apply_transformation(frame1_id);
        }
        animated_model.apply_lighting(64, 768, -50, -10, -50, true);
        Some(animated_model)
    }

    // Unlike Java, types 3/5 skip the model cache here - they're live per-call values.
    fn get_model(
        &self,
        model_type: i32,
        model_id: i32,
        entities: &crate::definition::EntityDefinitionIndex,
        items: &crate::definition::ItemDefinitionIndex,
        local_player_head_model: Option<crate::model::Model>,
        character_preview_model: Option<crate::model::Model>,
        model_cache: &std::cell::RefCell<crate::collection::Cache<crate::model::Model>>,
        var_bits: &[crate::definition::VarBit],
        interface_settings: &[i32],
    ) -> Option<crate::model::Model> {
        if model_type == 3 {
            return local_player_head_model;
        }
        if model_type == 5 {
            return character_preview_model;
        }
        let key = ((model_type as i64) << 16) + model_id as i64;
        if let Some(model) = model_cache.borrow_mut().get(key) {
            return Some(model.clone());
        }
        let model = match model_type {
            1 => crate::model::Model::get_model(model_id),
            2 => entities
                .get_definition(model_id)
                .get_head_model(entities, var_bits, interface_settings),
            4 => crate::definition::item_definition::get_inventory_model(
                items,
                &items.get_definition(model_id),
                50,
            ),
            _ => None,
        }?;
        model_cache.borrow_mut().put(key, model.clone());
        Some(model)
    }
}

pub fn unpack(stream_loader: &Archive, media_archive: Option<&Archive>) -> Vec<RSInterface> {
    let mut sprite_requests: Vec<SpriteRequest> = Vec::new();
    let data = stream_loader.decompress_file("data").unwrap();
    let mut stream = Buffer::new(&data);
    let mut parent_id: i32 = -1;
    let interface_count = stream.get_unsigned_le_short();
    let mut cache: Vec<RSInterface> = Vec::with_capacity(interface_count as usize);
    cache.resize_with(interface_count as usize, RSInterface::default);

    while stream.position < data.len() {
        let mut id = stream.get_unsigned_le_short();
        if id == 65535 {
            parent_id = stream.get_unsigned_le_short();
            id = stream.get_unsigned_le_short();
        }

        let mut rs_interface = RSInterface {
            id,
            parent_id,
            ..Default::default()
        };
        rs_interface.type_ = stream.get_unsigned_byte();
        rs_interface.action_type = stream.get_unsigned_byte();
        rs_interface.content_type = stream.get_unsigned_le_short();
        rs_interface.width = stream.get_unsigned_le_short();
        rs_interface.height = stream.get_unsigned_le_short();
        rs_interface.alpha = stream.get_unsigned_byte();
        rs_interface.hovered_popup = stream.get_unsigned_byte();
        if rs_interface.hovered_popup != 0 {
            rs_interface.hovered_popup =
                ((rs_interface.hovered_popup - 1) << 8) + stream.get_unsigned_byte();
        } else {
            rs_interface.hovered_popup = -1;
        }

        let condition_count = stream.get_unsigned_byte();
        if condition_count > 0 {
            rs_interface.condition_type = vec![0; condition_count as usize];
            rs_interface.condition_value = vec![0; condition_count as usize];
            for c in 0..condition_count as usize {
                rs_interface.condition_type[c] = stream.get_unsigned_byte();
                rs_interface.condition_value[c] = stream.get_unsigned_le_short();
            }
        }

        let opcode_count = stream.get_unsigned_byte();
        if opcode_count > 0 {
            rs_interface.opcodes = Vec::with_capacity(opcode_count as usize);
            for _ in 0..opcode_count {
                let sub_opcode_count = stream.get_unsigned_le_short();
                let mut sub = vec![0; sub_opcode_count as usize];
                for value in sub.iter_mut() {
                    *value = stream.get_unsigned_le_short();
                }
                rs_interface.opcodes.push(sub);
            }
        }

        if rs_interface.type_ == 0 {
            rs_interface.scroll_max = stream.get_unsigned_le_short();
            rs_interface.hover_only = stream.get_unsigned_byte() == 1;
            let child_count = stream.get_unsigned_le_short();
            rs_interface.children = vec![0; child_count as usize];
            rs_interface.child_x = vec![0; child_count as usize];
            rs_interface.child_y = vec![0; child_count as usize];
            for child in 0..child_count as usize {
                rs_interface.children[child] = stream.get_unsigned_le_short();
                rs_interface.child_x[child] = stream.get_short();
                rs_interface.child_y[child] = stream.get_short();
            }
        }
        if rs_interface.type_ == 1 {
            stream.get_unsigned_le_short();
            stream.get_unsigned_byte();
        }
        if rs_interface.type_ == 2 {
            let size = (rs_interface.width * rs_interface.height) as usize;
            rs_interface.inventory_item_id = vec![0; size];
            rs_interface.inventory_stack_size = vec![0; size];
            rs_interface.item_swappable = stream.get_unsigned_byte() == 1;
            rs_interface.inventory = stream.get_unsigned_byte() == 1;
            rs_interface.usable_item_interface = stream.get_unsigned_byte() == 1;
            rs_interface.item_deletes_dragged = stream.get_unsigned_byte() == 1;
            rs_interface.inventory_sprite_padding_column = stream.get_unsigned_byte();
            rs_interface.inventory_sprite_padding_row = stream.get_unsigned_byte();
            rs_interface.sprites_x = vec![0; 20];
            rs_interface.sprites_y = vec![0; 20];
            rs_interface.sprites = (0..20).map(|_| None).collect();
            for sprite in 0..20usize {
                let sprite_exists = stream.get_unsigned_byte();
                if sprite_exists == 1 {
                    rs_interface.sprites_x[sprite] = stream.get_short();
                    rs_interface.sprites_y[sprite] = stream.get_short();
                    let name = stream.get_string();
                    if media_archive.is_some() && !name.is_empty() {
                        if let Some(comma) = name.rfind(',') {
                            let sprite_id: i32 = name[comma + 1..].parse().unwrap_or(0);
                            let sprite_name = &name[..comma];
                            let key = (sprite_name_to_hash(sprite_name) << 8) + sprite_id as i64;
                            sprite_requests.push(SpriteRequest {
                                cache_index: id as usize,
                                slot: SpriteSlot::Array(sprite),
                                key,
                                name: sprite_name.to_string(),
                                sprite_id,
                            });
                        }
                    }
                }
            }

            rs_interface.actions = (0..5)
                .map(|_| {
                    let action = stream.get_string();
                    if action.is_empty() {
                        None
                    } else {
                        Some(action)
                    }
                })
                .collect();
        }
        if rs_interface.type_ == 3 {
            rs_interface.filled = stream.get_unsigned_byte() == 1;
        }
        if rs_interface.type_ == 4 || rs_interface.type_ == 1 {
            rs_interface.text_centred = stream.get_unsigned_byte() == 1;
            rs_interface.font = stream.get_unsigned_byte();
            rs_interface.text_shadowed = stream.get_unsigned_byte() == 1;
        }
        if rs_interface.type_ == 4 {
            rs_interface.text_default = Some(stream.get_string());
            rs_interface.text_active = Some(stream.get_string());
        }
        if rs_interface.type_ == 1 || rs_interface.type_ == 3 || rs_interface.type_ == 4 {
            rs_interface.colour_default = stream.get_int();
        }
        if rs_interface.type_ == 3 || rs_interface.type_ == 4 {
            rs_interface.colour_active = stream.get_int();
            rs_interface.colour_default_hover = stream.get_int();
            rs_interface.colour_active_hover = stream.get_int();
        }
        if rs_interface.type_ == 5 {
            let sprite_name = stream.get_string();
            if media_archive.is_some() && !sprite_name.is_empty() {
                if let Some(comma) = sprite_name.rfind(',') {
                    let sprite_id: i32 = sprite_name[comma + 1..].parse().unwrap_or(0);
                    let name = &sprite_name[..comma];
                    let key = (sprite_name_to_hash(name) << 8) + sprite_id as i64;
                    sprite_requests.push(SpriteRequest {
                        cache_index: id as usize,
                        slot: SpriteSlot::Default,
                        key,
                        name: name.to_string(),
                        sprite_id,
                    });
                }
            }
            let sprite_name = stream.get_string();
            if media_archive.is_some() && !sprite_name.is_empty() {
                if let Some(comma) = sprite_name.rfind(',') {
                    let sprite_id: i32 = sprite_name[comma + 1..].parse().unwrap_or(0);
                    let name = &sprite_name[..comma];
                    let key = (sprite_name_to_hash(name) << 8) + sprite_id as i64;
                    sprite_requests.push(SpriteRequest {
                        cache_index: id as usize,
                        slot: SpriteSlot::Active,
                        key,
                        name: name.to_string(),
                        sprite_id,
                    });
                }
            }
        }
        if rs_interface.type_ == 6 {
            let mut interface_id = stream.get_unsigned_byte();
            if interface_id != 0 {
                rs_interface.model_type_default = 1;
                rs_interface.model_id_default =
                    ((interface_id - 1) << 8) + stream.get_unsigned_byte();
            }
            interface_id = stream.get_unsigned_byte();
            if interface_id != 0 {
                rs_interface.model_type_active = 1;
                rs_interface.model_id_active =
                    ((interface_id - 1) << 8) + stream.get_unsigned_byte();
            }
            interface_id = stream.get_unsigned_byte();
            rs_interface.animation_id_default = if interface_id != 0 {
                ((interface_id - 1) << 8) + stream.get_unsigned_byte()
            } else {
                -1
            };
            interface_id = stream.get_unsigned_byte();
            rs_interface.animation_id_active = if interface_id != 0 {
                ((interface_id - 1) << 8) + stream.get_unsigned_byte()
            } else {
                -1
            };
            rs_interface.model_zoom = stream.get_unsigned_le_short();
            rs_interface.model_rotation_x = stream.get_unsigned_le_short();
            rs_interface.model_rotation_y = stream.get_unsigned_le_short();
        }
        if rs_interface.type_ == 7 {
            let size = (rs_interface.width * rs_interface.height) as usize;
            rs_interface.inventory_item_id = vec![0; size];
            rs_interface.inventory_stack_size = vec![0; size];
            rs_interface.text_centred = stream.get_unsigned_byte() == 1;
            rs_interface.font = stream.get_unsigned_byte();
            rs_interface.text_shadowed = stream.get_unsigned_byte() == 1;
            rs_interface.colour_default = stream.get_int();
            rs_interface.inventory_sprite_padding_column = stream.get_short();
            rs_interface.inventory_sprite_padding_row = stream.get_short();
            rs_interface.inventory = stream.get_unsigned_byte() == 1;
            rs_interface.actions = (0..5)
                .map(|_| {
                    let action = stream.get_string();
                    if action.is_empty() {
                        None
                    } else {
                        Some(action)
                    }
                })
                .collect();
        }
        if rs_interface.action_type == 2 || rs_interface.type_ == 2 {
            rs_interface.selected_action_name = Some(stream.get_string());
            rs_interface.spell_name = Some(stream.get_string());
            rs_interface.spell_usable_on = stream.get_unsigned_le_short();
        }
        if rs_interface.type_ == 8 {
            rs_interface.text_default = Some(stream.get_string());
        }
        if matches!(rs_interface.action_type, 1 | 4 | 5 | 6) {
            let mut tooltip = stream.get_string();
            if tooltip.is_empty() {
                tooltip = match rs_interface.action_type {
                    1 => "Ok".to_string(),
                    4 | 5 => "Select".to_string(),
                    6 => "Continue".to_string(),
                    _ => tooltip,
                };
            }
            rs_interface.tooltip = Some(tooltip);
        }

        let index = id as usize;
        if index < cache.len() {
            cache[index] = rs_interface;
        }
    }

    if let Some(media_archive) = media_archive {
        resolve_sprites(&mut cache, media_archive, sprite_requests);
    }

    cache
}

// Sprite decoding is deferred here and run across threads, deduplicated by hash+id key.
fn resolve_sprites(
    cache: &mut [RSInterface],
    media_archive: &Archive,
    requests: Vec<SpriteRequest>,
) {
    let mut unique: HashMap<i64, (String, i32)> = HashMap::new();
    for request in &requests {
        unique
            .entry(request.key)
            .or_insert_with(|| (request.name.clone(), request.sprite_id));
    }
    let unique_jobs: Vec<(i64, String, i32)> = unique
        .into_iter()
        .map(|(key, (name, sprite_id))| (key, name, sprite_id))
        .collect();

    let resolved = crate::util::parallel_for(unique_jobs.len(), |i| {
        let (key, name, sprite_id) = &unique_jobs[i];
        (
            *key,
            Arc::new(Sprite::from_archive(media_archive, name, *sprite_id)),
        )
    });
    let sprite_cache: HashMap<i64, Arc<Sprite>> = resolved.into_iter().collect();

    for request in requests {
        let Some(sprite) = sprite_cache.get(&request.key) else {
            continue;
        };
        let Some(interface) = cache.get_mut(request.cache_index) else {
            continue;
        };
        match request.slot {
            SpriteSlot::Array(i) => {
                if i < interface.sprites.len() {
                    interface.sprites[i] = Some(sprite.clone());
                }
            }
            SpriteSlot::Default => interface.sprite_default = Some(sprite.clone()),
            SpriteSlot::Active => interface.sprite_active = Some(sprite.clone()),
        }
    }
}
