use std::collections::HashMap;
use std::rc::Rc;

use crate::cache::buffer::Buffer;
use crate::cache::Archive;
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

fn get_image(sprite_cache: &mut HashMap<i64, Rc<Sprite>>, sprite_id: i32, archive: &Archive, sprite_name: &str) -> Option<Rc<Sprite>> {
    let sprite_hash = (sprite_name_to_hash(sprite_name) << 8) + sprite_id as i64;
    if let Some(sprite) = sprite_cache.get(&sprite_hash) {
        return Some(sprite.clone());
    }
    let sprite = Rc::new(Sprite::from_archive(archive, sprite_name, sprite_id));
    sprite_cache.insert(sprite_hash, sprite.clone());
    Some(sprite)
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
    pub sprites: Vec<Option<Rc<Sprite>>>,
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
    pub sprite_default: Option<Rc<Sprite>>,
    pub sprite_active: Option<Rc<Sprite>>,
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

pub fn unpack(stream_loader: &Archive, media_archive: Option<&Archive>) -> Vec<RSInterface> {
    let mut sprite_cache: HashMap<i64, Rc<Sprite>> = HashMap::new();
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

        let mut rs_interface = RSInterface { id, parent_id, ..Default::default() };
        rs_interface.type_ = stream.get_unsigned_byte();
        rs_interface.action_type = stream.get_unsigned_byte();
        rs_interface.content_type = stream.get_unsigned_le_short();
        rs_interface.width = stream.get_unsigned_le_short();
        rs_interface.height = stream.get_unsigned_le_short();
        rs_interface.alpha = stream.get_unsigned_byte();
        rs_interface.hovered_popup = stream.get_unsigned_byte();
        if rs_interface.hovered_popup != 0 {
            rs_interface.hovered_popup = ((rs_interface.hovered_popup - 1) << 8) + stream.get_unsigned_byte();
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
                    if let Some(media_archive) = media_archive {
                        if !name.is_empty() {
                            if let Some(comma) = name.rfind(',') {
                                let sprite_id: i32 = name[comma + 1..].parse().unwrap_or(0);
                                rs_interface.sprites[sprite] = get_image(&mut sprite_cache, sprite_id, media_archive, &name[..comma]);
                            }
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
            if let Some(media_archive) = media_archive {
                if !sprite_name.is_empty() {
                    if let Some(comma) = sprite_name.rfind(',') {
                        let sprite_id: i32 = sprite_name[comma + 1..].parse().unwrap_or(0);
                        rs_interface.sprite_default = get_image(&mut sprite_cache, sprite_id, media_archive, &sprite_name[..comma]);
                    }
                }
            }
            let sprite_name = stream.get_string();
            if let Some(media_archive) = media_archive {
                if !sprite_name.is_empty() {
                    if let Some(comma) = sprite_name.rfind(',') {
                        let sprite_id: i32 = sprite_name[comma + 1..].parse().unwrap_or(0);
                        rs_interface.sprite_active = get_image(&mut sprite_cache, sprite_id, media_archive, &sprite_name[..comma]);
                    }
                }
            }
        }
        if rs_interface.type_ == 6 {
            let mut interface_id = stream.get_unsigned_byte();
            if interface_id != 0 {
                rs_interface.model_type_default = 1;
                rs_interface.model_id_default = ((interface_id - 1) << 8) + stream.get_unsigned_byte();
            }
            interface_id = stream.get_unsigned_byte();
            if interface_id != 0 {
                rs_interface.model_type_active = 1;
                rs_interface.model_id_active = ((interface_id - 1) << 8) + stream.get_unsigned_byte();
            }
            interface_id = stream.get_unsigned_byte();
            rs_interface.animation_id_default = if interface_id != 0 { ((interface_id - 1) << 8) + stream.get_unsigned_byte() } else { -1 };
            interface_id = stream.get_unsigned_byte();
            rs_interface.animation_id_active = if interface_id != 0 { ((interface_id - 1) << 8) + stream.get_unsigned_byte() } else { -1 };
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

    cache
}
