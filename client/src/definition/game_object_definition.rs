use std::cell::RefCell;

use crate::cache::Archive;
use crate::cache::buffer::Buffer;
use crate::client_constants::bitfield_max_value;
use crate::collection::Cache;
use crate::definition::VarBit;
use crate::model::Model;

pub struct GameObjectDefinitionIndex {
    pub stream: Vec<u8>,
    pub stream_offsets: Vec<i32>,
    // lowMemory in Java - whether repeated per-model opcode data is reparsed every occurrence
    // (low memory, re-read each time) or skipped after the first (high memory, cached). Matches
    // the low_memory flag Rasterizer::new() is already called with in boot.rs.
    pub low_memory: bool,
    // animatedModelCache/modelCache in Java - shared across all GameObjectDefinitions (static
    // fields there), so they live on the index rather than per-instance. RefCell since
    // get_animated_model() is a logically read-only lookup that happens to populate the cache as
    // a side effect, matching Java's own "get() mutates the LRU" Cache semantics.
    pub animated_model_cache: RefCell<Cache<Model>>,
    pub model_cache: RefCell<Cache<Model>>,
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

        GameObjectDefinitionIndex {
            stream,
            stream_offsets,
            low_memory,
            animated_model_cache: RefCell::new(Cache::new(30)),
            model_cache: RefCell::new(Cache::new(500)),
        }
    }

    // Port of GameObjectDefinition.getDefinition(). Java reuses 20 scratch instances in a
    // round-robin ring as a tiny cache - skipped since it's a pure allocation optimization with
    // no behavioral effect (every call here just reparses the record fresh).
    pub fn get_definition(&self, id: i32) -> GameObjectDefinition {
        let Some(&offset) = (id >= 0)
            .then(|| id as usize)
            .and_then(|i| self.stream_offsets.get(i))
        else {
            return GameObjectDefinition {
                id,
                ..Default::default()
            };
        };

        let mut buffer = Buffer::new(&self.stream);
        buffer.position = offset as usize;
        let mut definition = GameObjectDefinition {
            id,
            ..Default::default()
        };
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
            self.has_actions = self.model_ids.is_some()
                && self.model_types.as_ref().is_none_or(|types| types[0] == 10);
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
                Some(ids) => {
                    model_type != 10 || ids.iter().all(|&id| Model::is_cached(id & 0xffff))
                }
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

    // Port of GameObjectDefinition.getAnimatedModel() - the mirror-hash cache keying, the
    // model-type resolution, the recolour/scale/translate/lighting chain, all real.
    pub fn get_animated_model(
        &self,
        index: &GameObjectDefinitionIndex,
        model_type: i32,
        animation_id: i32,
        face: i32,
    ) -> Option<Model> {
        let hash: i64;
        let mut sub_model: Option<Model>;

        if let Some(model_types) = &self.model_types {
            let model_type_index = model_types.iter().position(|&t| t == model_type)?;
            hash = ((self.id as i64) << 6)
                + ((model_type_index as i64) << 3)
                + face as i64
                + (((animation_id + 1) as i64) << 32);
            if let Some(cached) = index.animated_model_cache.borrow_mut().get(hash) {
                return Some(cached.clone());
            }
            let mut model_id = self.model_ids.as_ref()?[model_type_index];
            let mirror = self.rotated ^ (face > 3);
            if mirror {
                model_id += 0x10000;
            }
            let cached_sub = index.model_cache.borrow_mut().get(model_id as i64).cloned();
            sub_model = match cached_sub {
                Some(m) => Some(m),
                None => {
                    let mut m = Model::get_model(model_id & 0xffff)?;
                    if mirror {
                        m.mirror();
                    }
                    index
                        .model_cache
                        .borrow_mut()
                        .put(model_id as i64, m.clone());
                    Some(m)
                }
            };
        } else {
            if model_type != 10 {
                return None;
            }
            hash = ((self.id as i64) << 6) + face as i64 + (((animation_id + 1) as i64) << 32);
            if let Some(cached) = index.animated_model_cache.borrow_mut().get(hash) {
                return Some(cached.clone());
            }
            let model_ids = self.model_ids.as_ref()?;
            let mirror = self.rotated ^ (face > 3);
            let model_count = model_ids.len();
            let mut models: Vec<Option<Model>> = Vec::new();
            sub_model = None;
            for &base_id in model_ids {
                let mut sub_model_id = base_id;
                if mirror {
                    sub_model_id += 0x10000;
                }
                let cached_sub = index
                    .model_cache
                    .borrow_mut()
                    .get(sub_model_id as i64)
                    .cloned();
                let resolved = match cached_sub {
                    Some(m) => m,
                    None => {
                        let mut m = Model::get_model(sub_model_id & 0xffff)?;
                        if mirror {
                            m.mirror();
                        }
                        index
                            .model_cache
                            .borrow_mut()
                            .put(sub_model_id as i64, m.clone());
                        m
                    }
                };
                sub_model = Some(resolved.clone());
                if model_count > 1 {
                    models.push(Some(resolved));
                }
            }
            if model_count > 1 {
                sub_model = Some(Model::new_merged(&models));
            }
        }

        let scale = self.scale_x != 128 || self.scale_y != 128 || self.scale_z != 128;
        let translate = self.translate_x != 0 || self.translate_y != 0 || self.translate_z != 0;
        let sub_model = sub_model?;
        let mut animated_model = Model::new_transformed(
            self.modified_model_colours.is_none(),
            animation_id == -1,
            face == 0 && animation_id == -1 && !scale && !translate,
            &sub_model,
        );
        if animation_id != -1 {
            animated_model.create_bones();
            animated_model.apply_transformation(animation_id);
            animated_model.triangle_skin = None;
            animated_model.vertex_skin = None;
        }
        let mut remaining_face = face;
        while remaining_face > 0 {
            animated_model.rotate_90_degrees();
            remaining_face -= 1;
        }
        if let (Some(modified), Some(original)) =
            (&self.modified_model_colours, &self.original_model_colours)
        {
            for (&m, &o) in modified.iter().zip(original.iter()) {
                animated_model.recolour(m, o);
            }
        }
        if scale {
            animated_model.scale_t(self.scale_x, self.scale_z, self.scale_y);
        }
        if translate {
            animated_model.translate(self.translate_x, self.translate_y, self.translate_z);
        }
        animated_model.apply_lighting(
            64 + self.ambient,
            768 + self.diffuse * 5,
            -50,
            -10,
            -50,
            !self.delay_shading,
        );
        if self.solid_raw == 1 {
            animated_model.an_int_1654 = animated_model.model_height;
        }
        index
            .animated_model_cache
            .borrow_mut()
            .put(hash, animated_model.clone());
        Some(animated_model)
    }

    // Port of GameObjectDefinition.getModelAt(). Parameter order matches Java's
    // getModelAt(type, face, heightBottomLeft, heightBottomRight, heightTopRight, heightTopLeft,
    // animationId) exactly.
    #[allow(clippy::too_many_arguments)]
    pub fn get_model_at(
        &self,
        index: &GameObjectDefinitionIndex,
        model_type: i32,
        face: i32,
        height_bottom_left: i32,
        height_bottom_right: i32,
        height_top_right: i32,
        height_top_left: i32,
        animation_id: i32,
    ) -> Option<Model> {
        let mut model = self.get_animated_model(index, model_type, animation_id, face)?;
        if self.adjust_to_terrain || self.delay_shading {
            model = Model::new_adjusted(self.adjust_to_terrain, self.delay_shading, &model);
        }
        if self.adjust_to_terrain {
            let average_height =
                (height_bottom_left + height_bottom_right + height_top_right + height_top_left) / 4;
            let vertex_count = model.vertex_count as usize;
            for v in 0..vertex_count
                .min(model.vertices_x.len())
                .min(model.vertices_z.len())
                .min(model.vertices_y.len())
            {
                let x = model.vertices_x[v];
                let z = model.vertices_z[v];
                let south_height = height_bottom_left
                    + ((height_bottom_right - height_bottom_left) * (x + 64)) / 128;
                let north_height =
                    height_top_left + ((height_top_right - height_top_left) * (x + 64)) / 128;
                let height = south_height + ((north_height - south_height) * (z + 64)) / 128;
                model.vertices_y[v] += height - average_height;
            }
            model.normalise();
        }
        Some(model)
    }

    // Port of GameObjectDefinition.getChildDefinition(). Real VarBit/varp bit-extraction logic;
    // the caller currently has no live interface-settings array to pass in (no varp tracking is
    // wired up yet - see AGENTS.md), so every real caller today would pass an empty slice and
    // get None back, same observable result as the old stub.
    pub fn get_child_definition(
        &self,
        index: &GameObjectDefinitionIndex,
        var_bits: &[VarBit],
        interface_settings: &[i32],
    ) -> Option<GameObjectDefinition> {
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
        } else if self.config_ids != -1 {
            interface_settings
                .get(self.config_ids as usize)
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

    // Stub - the real passivelyRequestModels() asks the on-demand network fetcher to prefetch
    // this object's model ids in the background. Only the bulk boot-time on-demand fetch is
    // ported (boot.rs); there's no live post-boot fetcher to hand ids to (see AGENTS.md), so
    // this is a no-op.
    pub fn passively_request_models(&self) {}
}
