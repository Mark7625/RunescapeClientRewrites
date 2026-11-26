use crate::cache::buffer::Buffer;
use crate::cache::Archive;
use crate::model::Model;

pub struct GameObjectDefinitionIndex {
    pub stream: Vec<u8>,
    pub stream_offsets: Vec<i32>,
    // lowMemory in Java - whether repeated per-model opcode data is reparsed every occurrence
    // (low memory, re-read each time) or skipped after the first (high memory, cached). Matches
    // the low_memory flag Rasterizer::new() is already called with in boot.rs.
    pub low_memory: bool,
}

impl GameObjectDefinitionIndex {
    pub fn load(archive: &Archive, low_memory: bool) -> Self {
        let stream = archive.decompress_file("loc.dat").unwrap();
        let idx_data = archive.decompress_file("loc.idx").unwrap();
        let mut idx = Buffer::new(&idx_data);
        let object_count = idx.get_unsigned_le_short();

        let mut stream_offsets = vec![0i32; object_count as usize];
        let mut offset = 2;
        for entry in stream_offsets.iter_mut() {
            *entry = offset;
            offset += idx.get_unsigned_le_short();
        }

        GameObjectDefinitionIndex { stream, stream_offsets, low_memory }
    }

    // Port of GameObjectDefinition.getDefinition(). Java reuses 20 scratch instances in a
    // round-robin ring as a tiny cache - skipped since it's a pure allocation optimization with
    // no behavioral effect (every call here just reparses the record fresh).
    pub fn get_definition(&self, id: i32) -> GameObjectDefinition {
        let Some(&offset) = (id >= 0).then(|| id as usize).and_then(|i| self.stream_offsets.get(i)) else {
            return GameObjectDefinition { id, ..Default::default() };
        };

        let mut buffer = Buffer::new(&self.stream);
        buffer.position = offset as usize;
        let mut definition = GameObjectDefinition { id, ..Default::default() };
        definition.load_definition(&mut buffer, self.low_memory);
        definition
    }
}

pub struct GameObjectDefinition {
    pub id: i32,
    pub name: Option<String>,
    pub description: Option<Vec<u8>>,
    model_ids: Option<Vec<i32>>,
    model_types: Option<Vec<i32>>,
    pub size_x: i32,
    pub size_y: i32,
    pub solid: bool,
    pub walkable: bool,
    pub has_actions: bool,
    pub adjust_to_terrain: bool,
    pub delay_shading: bool,
    pub wall: bool,
    pub animation_id: i32,
    pub offset_amplifier: i32,
    pub ambient: i32,
    pub diffuse: i32,
    pub actions: Option<[Option<String>; 5]>,
    pub icon: i32,
    pub map_scene: i32,
    rotated: bool,
    pub casts_shadow: bool,
    pub scale_x: i32,
    pub scale_y: i32,
    pub scale_z: i32,
    pub face: i32,
    pub translate_x: i32,
    pub translate_y: i32,
    pub translate_z: i32,
    pub unknown_attribute: bool,
    unwalkable_solid: bool,
    solid_raw: i32,
    pub var_bit_id: i32,
    pub config_ids: i32,
    pub child_ids: Option<Vec<i32>>,
    modified_model_colours: Option<Vec<i32>>,
    original_model_colours: Option<Vec<i32>>,
}

impl Default for GameObjectDefinition {
    fn default() -> Self {
        GameObjectDefinition {
            id: -1,
            name: None,
            description: None,
            model_ids: None,
            model_types: None,
            size_x: 1,
            size_y: 1,
            solid: true,
            walkable: true,
            has_actions: false,
            adjust_to_terrain: false,
            delay_shading: false,
            wall: false,
            animation_id: -1,
            offset_amplifier: 16,
            ambient: 0,
            diffuse: 0,
            actions: None,
            icon: -1,
            map_scene: -1,
            rotated: false,
            casts_shadow: true,
            scale_x: 128,
            scale_y: 128,
            scale_z: 128,
            face: 0,
            translate_x: 0,
            translate_y: 0,
            translate_z: 0,
            unknown_attribute: false,
            unwalkable_solid: false,
            solid_raw: -1,
            var_bit_id: -1,
            config_ids: -1,
            child_ids: None,
            modified_model_colours: None,
            original_model_colours: None,
        }
    }
}

impl GameObjectDefinition {
    // Port of GameObjectDefinition.loadDefinition(). Java writes the opcode-77 branch as a goto
    // out of an inner do-while(opcode != 77) loop that falls through into the outer loop again -
    // restructured here as a single loop+match with the same case doing the same extra reads,
    // which is behaviorally identical without the goto.
    fn load_definition(&mut self, stream: &mut Buffer, low_memory: bool) {
        let mut explicit_actions: i32 = -1;
        loop {
            let opcode = stream.get_unsigned_byte();
            if opcode == 0 {
                break;
            }
            match opcode {
                1 => {
                    let model_count = stream.get_unsigned_byte();
                    if model_count > 0 {
                        if self.model_ids.is_none() || low_memory {
                            let mut types = vec![0; model_count as usize];
                            let mut ids = vec![0; model_count as usize];
                            for m in 0..model_count as usize {
                                ids[m] = stream.get_unsigned_le_short();
                                types[m] = stream.get_unsigned_byte();
                            }
                            self.model_types = Some(types);
                            self.model_ids = Some(ids);
                        } else {
                            stream.position += (model_count * 3) as usize;
                        }
                    }
                }
                2 => self.name = Some(stream.get_string()),
                3 => self.description = Some(stream.read_bytes()),
                5 => {
                    let model_count = stream.get_unsigned_byte();
                    if model_count > 0 {
                        if self.model_ids.is_none() || low_memory {
                            self.model_types = None;
                            let mut ids = vec![0; model_count as usize];
                            for id in ids.iter_mut() {
                                *id = stream.get_unsigned_le_short();
                            }
                            self.model_ids = Some(ids);
                        } else {
                            stream.position += (model_count * 2) as usize;
                        }
                    }
                }
                14 => self.size_x = stream.get_unsigned_byte(),
                15 => self.size_y = stream.get_unsigned_byte(),
                17 => self.solid = false,
                18 => self.walkable = false,
                19 => {
                    explicit_actions = stream.get_unsigned_byte();
                    if explicit_actions == 1 {
                        self.has_actions = true;
                    }
                }
                21 => self.adjust_to_terrain = true,
                22 => self.delay_shading = true,
                23 => self.wall = true,
                24 => {
                    self.animation_id = stream.get_unsigned_le_short();
                    if self.animation_id == 65535 {
                        self.animation_id = -1;
                    }
                }
                28 => self.offset_amplifier = stream.get_unsigned_byte(),
                29 => self.ambient = stream.get() as i32,
                39 => self.diffuse = stream.get() as i32,
                30..=38 => {
                    let actions = self.actions.get_or_insert_with(Default::default);
                    let text = stream.get_string();
                    actions[(opcode - 30) as usize] = if text.eq_ignore_ascii_case("hidden") { None } else { Some(text) };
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
                60 => self.icon = stream.get_unsigned_le_short(),
                62 => self.rotated = true,
                64 => self.casts_shadow = false,
                65 => self.scale_x = stream.get_unsigned_le_short(),
                66 => self.scale_y = stream.get_unsigned_le_short(),
                67 => self.scale_z = stream.get_unsigned_le_short(),
                68 => self.map_scene = stream.get_unsigned_le_short(),
                69 => self.face = stream.get_unsigned_byte(),
                70 => self.translate_x = stream.get_short(),
                71 => self.translate_y = stream.get_short(),
                72 => self.translate_z = stream.get_short(),
                73 => self.unknown_attribute = true,
                74 => self.unwalkable_solid = true,
                75 => self.solid_raw = stream.get_unsigned_byte(),
                77 => {
                    self.var_bit_id = stream.get_unsigned_le_short();
                    if self.var_bit_id == 65535 {
                        self.var_bit_id = -1;
                    }
                    self.config_ids = stream.get_unsigned_le_short();
                    if self.config_ids == 65535 {
                        self.config_ids = -1;
                    }
                    let child_count = stream.get_unsigned_byte();
                    let mut child_ids = vec![0; child_count as usize + 1];
                    for c in child_ids.iter_mut() {
                        *c = stream.get_unsigned_le_short();
                        if *c == 65535 {
                            *c = -1;
                        }
                    }
                    self.child_ids = Some(child_ids);
                }
                _ => {}
            }
        }
        if explicit_actions == -1 {
            self.has_actions = self.model_ids.is_some() && self.model_types.as_ref().is_none_or(|types| types[0] == 10);
            if self.actions.is_some() {
                self.has_actions = true;
            }
        }
        if self.unwalkable_solid {
            self.solid = false;
            self.walkable = false;
        }
        if self.solid_raw == -1 {
            self.solid_raw = if self.solid { 1 } else { 0 };
        }
    }

    pub fn model_cached(&self) -> bool {
        match &self.model_ids {
            None => true,
            Some(ids) => ids.iter().all(|&id| Model::is_cached(id & 0xffff)),
        }
    }

    pub fn model_type_cached(&self, model_type: i32) -> bool {
        match &self.model_types {
            None => match &self.model_ids {
                None => true,
                Some(ids) => model_type != 10 || ids.iter().all(|&id| Model::is_cached(id & 0xffff)),
            },
            Some(types) => {
                let model_ids = self.model_ids.as_ref();
                for (i, &t) in types.iter().enumerate() {
                    if t == model_type {
                        return model_ids.is_none_or(|ids| Model::is_cached(ids[i] & 0xffff));
                    }
                }
                true
            }
        }
    }

    // Stub - the real getAnimatedModel() composites the object's model(s) with its current
    // AnimationSequence frame via the unported Model pipeline (see model.rs), including a hash
    // keyed animated-model Cache (collection.rs). Kept as a real method with the real signature.
    pub fn get_animated_model(&self, _model_type: i32, _animation_id: i32, _face: i32) -> Option<Model> {
        None
    }

    // Stub - the real getModelAt() calls getAnimatedModel() then adjusts vertex heights to the
    // surrounding terrain; always None while get_animated_model is stubbed. Parameter order
    // matches Java's getModelAt(type, face, heightBottomLeft, heightBottomRight, heightTopRight,
    // heightTopLeft, animationId) exactly.
    #[allow(clippy::too_many_arguments)]
    pub fn get_model_at(&self, _model_type: i32, _face: i32, _height_bottom_left: i32, _height_bottom_right: i32, _height_top_right: i32, _height_top_left: i32, _animation_id: i32) -> Option<Model> {
        None
    }

    // Stub - the real getChildDefinition() resolves which variant to show via a VarBit/varp
    // lookup against the live client's interface settings, which this port doesn't track yet
    // (see AGENTS.md).
    pub fn get_child_definition(&self, _index: &GameObjectDefinitionIndex, _var_bits: &[crate::definition::VarBit], _interface_settings: &[i32]) -> Option<GameObjectDefinition> {
        None
    }

    // Stub - the real passivelyRequestModels() asks the on-demand network fetcher to prefetch
    // this object's model ids in the background. Only the bulk boot-time on-demand fetch is
    // ported (boot.rs); there's no live post-boot fetcher to hand ids to (see AGENTS.md), so
    // this is a no-op.
    pub fn passively_request_models(&self) {}
}
