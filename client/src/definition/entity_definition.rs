use std::cell::RefCell;

use crate::cache::Archive;
use crate::cache::buffer::Buffer;
use crate::client_constants::bitfield_max_value;
use crate::collection::Cache;
use crate::definition::VarBit;
use crate::model::Model;

pub struct EntityDefinitionIndex {
    pub stream: Vec<u8>,
    pub stream_offsets: Vec<i32>,
    // modelCache in Java - shared across all EntityDefinitions (static field there).
    pub model_cache: RefCell<Cache<Model>>,
}

impl EntityDefinitionIndex {
    pub fn load(archive: &Archive) -> Self {
        let stream = archive.decompress_file("npc.dat").unwrap();
        let idx_data = archive.decompress_file("npc.idx").unwrap();
        let mut idx = Buffer::new(&idx_data);
        let size = idx.get_unsigned_le_short();

        let mut stream_offsets = vec![0i32; size as usize];
        let mut offset = 2;
        for entry in stream_offsets.iter_mut() {
            *entry = offset;
            offset += idx.get_unsigned_le_short();
        }

        EntityDefinitionIndex {
            stream,
            stream_offsets,
            model_cache: RefCell::new(Cache::new(30)),
        }
    }

    // Port of EntityDefinition.getDefinition(). Java reuses 20 scratch instances in a
    // round-robin ring as a tiny cache - skipped since it's a pure allocation optimization with
    // no behavioral effect (every call here just reparses the record fresh).
    pub fn get_definition(&self, id: i32) -> EntityDefinition {
        let Some(&offset) = (id >= 0)
            .then(|| id as usize)
            .and_then(|i| self.stream_offsets.get(i))
        else {
            return EntityDefinition {
                id: id as i64,
                ..Default::default()
            };
        };

        let mut buffer = Buffer::new(&self.stream);
        buffer.position = offset as usize;
        let mut definition = EntityDefinition {
            id: id as i64,
            ..Default::default()
        };
        definition.load_definition(&mut buffer);
        definition
    }
}

pub struct EntityDefinition {
    pub id: i64,
    pub name: Option<String>,
    pub description: Option<Vec<u8>>,
    model_ids: Option<Vec<i32>>,
    head_model_ids: Option<Vec<i32>>,
    modified_model_colours: Option<Vec<i32>>,
    original_model_colours: Option<Vec<i32>>,
    pub boundary_dimension: i8,
    pub stand_animation_id: i32,
    pub walk_animation_id: i32,
    pub turn_about_animation_id: i32,
    pub turn_right_animation_id: i32,
    pub turn_left_animation_id: i32,
    pub actions: Option<[Option<String>; 5]>,
    pub visible_minimap: bool,
    pub combat_level: i32,
    pub scale_xy: i32,
    pub scale_z: i32,
    pub visible: bool,
    pub brightness: i32,
    pub contrast: i32,
    pub head_icon: i32,
    pub degrees_to_turn: i32,
    pub var_bit_id: i32,
    pub setting_id: i32,
    pub children_ids: Option<Vec<i32>>,
    pub clickable: bool,
}

impl Default for EntityDefinition {
    fn default() -> Self {
        EntityDefinition {
            id: -1,
            name: None,
            description: None,
            model_ids: None,
            head_model_ids: None,
            modified_model_colours: None,
            original_model_colours: None,
            boundary_dimension: 1,
            stand_animation_id: -1,
            walk_animation_id: -1,
            turn_about_animation_id: -1,
            turn_right_animation_id: -1,
            turn_left_animation_id: -1,
            actions: None,
            visible_minimap: true,
            combat_level: -1,
            scale_xy: 128,
            scale_z: 128,
            visible: false,
            brightness: 0,
            contrast: 0,
            head_icon: -1,
            degrees_to_turn: 32,
            var_bit_id: -1,
            setting_id: -1,
            children_ids: None,
            clickable: true,
        }
    }
}

impl EntityDefinition {
    fn load_definition(&mut self, stream: &mut Buffer) {
        loop {
            let opcode = stream.get_unsigned_byte();
            if opcode == 0 {
                return;
            }
            match opcode {
                1 => {
                    let model_count = stream.get_unsigned_byte();
                    let mut ids = vec![0; model_count as usize];
                    for id in ids.iter_mut() {
                        *id = stream.get_unsigned_le_short();
                    }
                    self.model_ids = Some(ids);
                }
                2 => self.name = Some(stream.get_string()),
                3 => self.description = Some(stream.read_bytes()),
                12 => self.boundary_dimension = stream.get(),
                13 => self.stand_animation_id = stream.get_unsigned_le_short(),
                14 => self.walk_animation_id = stream.get_unsigned_le_short(),
                17 => {
                    self.walk_animation_id = stream.get_unsigned_le_short();
                    self.turn_about_animation_id = stream.get_unsigned_le_short();
                    self.turn_right_animation_id = stream.get_unsigned_le_short();
                    self.turn_left_animation_id = stream.get_unsigned_le_short();
                }
                30..=39 => {
                    let actions = self.actions.get_or_insert_with(Default::default);
                    let text = stream.get_string();
                    actions[(opcode - 30) as usize] = if text.eq_ignore_ascii_case("hidden") {
                        None
                    } else {
                        Some(text)
                    };
                }
                40 => {
                    let colour_count = stream.get_unsigned_byte();
                    let mut modified = vec![0; colour_count as usize];
                    let mut original = vec![0; colour_count as usize];
                    for c in 0..colour_count as usize {
                        modified[c] = stream.get_unsigned_le_short();
                        original[c] = stream.get_unsigned_le_short();
                    }
                    self.modified_model_colours = Some(modified);
                    self.original_model_colours = Some(original);
                }
                60 => {
                    let count = stream.get_unsigned_byte();
                    let mut ids = vec![0; count as usize];
                    for id in ids.iter_mut() {
                        *id = stream.get_unsigned_le_short();
                    }
                    self.head_model_ids = Some(ids);
                }
                90 | 91 | 92 => {
                    stream.get_unsigned_le_short();
                }
                93 => self.visible_minimap = false,
                95 => self.combat_level = stream.get_unsigned_le_short(),
                97 => self.scale_xy = stream.get_unsigned_le_short(),
                98 => self.scale_z = stream.get_unsigned_le_short(),
                99 => self.visible = true,
                100 => self.brightness = stream.get() as i32,
                101 => self.contrast = stream.get() as i32 * 5,
                102 => self.head_icon = stream.get_unsigned_le_short(),
                103 => self.degrees_to_turn = stream.get_unsigned_le_short(),
                106 => {
                    self.var_bit_id = stream.get_unsigned_le_short();
                    if self.var_bit_id == 65535 {
                        self.var_bit_id = -1;
                    }
                    self.setting_id = stream.get_unsigned_le_short();
                    if self.setting_id == 65535 {
                        self.setting_id = -1;
                    }
                    let child_count = stream.get_unsigned_byte();
                    let mut children = vec![0; child_count as usize + 1];
                    for c in children.iter_mut() {
                        *c = stream.get_unsigned_le_short();
                        if *c == 65535 {
                            *c = -1;
                        }
                    }
                    self.children_ids = Some(children);
                }
                107 => self.clickable = false,
                _ => {}
            }
        }
    }

    // Port of EntityDefinition.getChildDefinition(): resolves which variant to show via a
    // VarBit/varp bit-extraction against the live client's interface settings. No live varp
    // tracking is wired up yet (see AGENTS.md), so real callers pass an empty settings slice
    // and get None back, same observable result as the old stub.
    pub fn get_child_definition(
        &self,
        index: &EntityDefinitionIndex,
        var_bits: &[VarBit],
        interface_settings: &[i32],
    ) -> Option<EntityDefinition> {
        let child = if self.var_bit_id != -1 {
            let var_bit = var_bits.get(self.var_bit_id as usize)?;
            let bit =
                bitfield_max_value(var_bit.most_significant_bit - var_bit.least_significant_bit);
            (interface_settings
                .get(var_bit.config_id as usize)
                .copied()
                .unwrap_or(0)
                >> var_bit.least_significant_bit)
                & bit
        } else if self.setting_id != -1 {
            interface_settings
                .get(self.setting_id as usize)
                .copied()
                .unwrap_or(0)
        } else {
            -1
        };
        let children_ids = self.children_ids.as_ref()?;
        if child < 0 || child as usize >= children_ids.len() || children_ids[child as usize] == -1 {
            None
        } else {
            Some(index.get_definition(children_ids[child as usize]))
        }
    }

    // Port of EntityDefinition.getChildModel(). Model.aModel_1621 (Java's shared scratch-Model
    // work buffer, reused across calls purely to avoid allocating) is just a fresh Model here -
    // Rust doesn't need the reuse trick, and the fields it's built from are always the stub
    // defaults anyway. The `?` after the single-model case (Model::get_model returning None even
    // though Model::is_cached claimed true) safely short-circuits to None instead of replicating
    // the NPE Java's own unchecked array access would hit there.
    pub fn get_child_model(
        &self,
        index: &EntityDefinitionIndex,
        frame_id_2: i32,
        frame_id_1: i32,
        frames_from_2: Option<&[i32]>,
        var_bits: &[VarBit],
        interface_settings: &[i32],
    ) -> Option<Model> {
        if self.children_ids.is_some() {
            let child_definition =
                self.get_child_definition(index, var_bits, interface_settings)?;
            return child_definition.get_child_model(
                index,
                frame_id_2,
                frame_id_1,
                frames_from_2,
                var_bits,
                interface_settings,
            );
        }
        let cached = index.model_cache.borrow_mut().get(self.id).cloned();
        let model = match cached {
            Some(m) => m,
            None => {
                let model_ids = self.model_ids.as_ref()?;
                if !model_ids.iter().all(|&id| Model::is_cached(id)) {
                    return None;
                }
                let child_models: Vec<Option<Model>> =
                    model_ids.iter().map(|&id| Model::get_model(id)).collect();
                let mut model = if child_models.len() == 1 {
                    child_models.into_iter().next().unwrap()?
                } else {
                    Model::new_merged(&child_models)
                };
                if let (Some(modified), Some(original)) =
                    (&self.modified_model_colours, &self.original_model_colours)
                {
                    for (&m, &o) in modified.iter().zip(original.iter()) {
                        model.recolour(m, o);
                    }
                }
                model.create_bones();
                model.apply_lighting(
                    64 + self.brightness,
                    850 + self.contrast,
                    -30,
                    -50,
                    -30,
                    true,
                );
                index.model_cache.borrow_mut().put(self.id, model.clone());
                model
            }
        };
        let mut child_model = Model::default();
        child_model.replace_with_model(&model, frame_id_1 == -1 && frame_id_2 == -1);
        if frame_id_1 != -1 && frame_id_2 != -1 {
            child_model.mix_animation_frames(frames_from_2, frame_id_2, frame_id_1);
        } else if frame_id_1 != -1 {
            child_model.apply_transformation(frame_id_1);
        }
        if self.scale_xy != 128 || self.scale_z != 128 {
            child_model.scale_t(self.scale_xy, self.scale_xy, self.scale_z);
        }
        child_model.calculate_diagonals();
        child_model.triangle_skin = None;
        child_model.vertex_skin = None;
        if self.boundary_dimension == 1 {
            child_model.single_tile = true;
        }
        Some(child_model)
    }

    // Port of EntityDefinition.getHeadModel(), including the children_ids recursion (through the
    // now-real get_child_definition) and the real multi-model merge via Model::new_merged.
    pub fn get_head_model(
        &self,
        index: &EntityDefinitionIndex,
        var_bits: &[VarBit],
        interface_settings: &[i32],
    ) -> Option<Model> {
        if self.children_ids.is_some() {
            let child_definition =
                self.get_child_definition(index, var_bits, interface_settings)?;
            return child_definition.get_head_model(index, var_bits, interface_settings);
        }
        let ids = self.head_model_ids.as_ref()?;
        if !ids.iter().all(|&id| Model::is_cached(id)) {
            return None;
        }
        let head_models: Vec<Option<Model>> = ids.iter().map(|&id| Model::get_model(id)).collect();
        let mut head_model = if head_models.len() == 1 {
            head_models.into_iter().next().unwrap()?
        } else {
            Model::new_merged(&head_models)
        };
        if let (Some(modified), Some(original)) =
            (&self.modified_model_colours, &self.original_model_colours)
        {
            for (&m, &o) in modified.iter().zip(original.iter()) {
                head_model.recolour(m, o);
            }
        }
        Some(head_model)
    }
}
