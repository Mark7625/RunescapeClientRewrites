use crate::cache::Archive;
use crate::cache::buffer::Buffer;
use crate::gfx::{DrawingArea, Sprite};
use crate::model::Model;
use crate::rasterizer::Rasterizer;

#[derive(Clone)]
pub struct ItemDefinitionIndex {
    pub stream: Vec<u8>,
    pub stream_offsets: Vec<i32>,
    pub item_count: i32,
    // Not wired to a real server flag yet; keeps Java's own default of "members world".
    pub members_world: bool,
}

impl ItemDefinitionIndex {
    pub fn load(archive: &Archive) -> Self {
        let stream = archive.decompress_file("obj.dat").unwrap();
        let idx_data = archive.decompress_file("obj.idx").unwrap();
        let mut idx = Buffer::new(&idx_data);
        let item_count = idx.get_unsigned_le_short();

        let mut stream_offsets = vec![0i32; item_count as usize];
        let mut offset = 2;
        for entry in stream_offsets.iter_mut() {
            *entry = offset;
            offset += idx.get_unsigned_le_short();
        }

        ItemDefinitionIndex {
            stream,
            stream_offsets,
            item_count,
            members_world: true,
        }
    }

    // Java's 10-slot scratch-instance ring buffer (an allocation optimization) is skipped; every call reparses fresh.
    pub fn get_definition(&self, id: i32) -> ItemDefinition {
        let Some(&offset) = (id >= 0)
            .then(|| id as usize)
            .and_then(|i| self.stream_offsets.get(i))
        else {
            return ItemDefinition {
                id,
                ..Default::default()
            };
        };

        let mut buffer = Buffer::new(&self.stream);
        buffer.position = offset as usize;
        let mut definition = ItemDefinition {
            id,
            ..Default::default()
        };
        definition.read_values(&mut buffer);
        if definition.note_template_id != -1 {
            definition.apply_note_template(self);
        }
        if !self.members_world && definition.members_object {
            definition.name = Some("Members Object".to_string());
            definition.description =
                Some(b"Login to a members' server to use this object.".to_vec());
            definition.ground_actions = None;
            definition.actions = None;
            definition.team_id = 0;
        }
        definition
    }
}

pub struct ItemDefinition {
    pub id: i32,
    pub model_id: i32,
    pub name: Option<String>,
    pub description: Option<Vec<u8>>,
    pub model_zoom: i32,
    pub model_rotation_x: i32,
    pub model_rotation_y: i32,
    pub model_rotation_z: i32,
    pub model_offset_1: i32,
    pub model_offset_2: i32,
    pub stackable: bool,
    pub value: i32,
    pub members_object: bool,
    pub ground_actions: Option<[Option<String>; 5]>,
    pub actions: Option<[Option<String>; 5]>,
    pub male_equip_model_id_primary: i32,
    pub male_equip_model_id_secondary: i32,
    pub male_equip_model_id_emblem: i32,
    pub equip_model_translation_male: i8,
    pub female_equip_model_id_primary: i32,
    pub female_equip_model_id_secondary: i32,
    pub female_equip_model_id_emblem: i32,
    pub equip_model_translation_female: i8,
    pub male_dialogue_model_id: i32,
    pub male_dialogue_hat_model_id: i32,
    pub female_dialogue_model_id: i32,
    pub female_dialogue_hat_model_id: i32,
    pub modified_model_colours: Option<Vec<i32>>,
    pub original_model_colours: Option<Vec<i32>>,
    pub stackable_ids: Option<[i32; 10]>,
    pub stackable_amounts: Option<[i32; 10]>,
    pub note_id: i32,
    pub note_template_id: i32,
    pub model_scale_x: i32,
    pub model_scale_y: i32,
    pub model_scale_z: i32,
    pub light_modifier: i32,
    pub shadow_modifier: i32,
    pub team_id: i32,
}

impl Default for ItemDefinition {
    fn default() -> Self {
        ItemDefinition {
            id: -1,
            model_id: 0,
            name: None,
            description: None,
            model_zoom: 2000,
            model_rotation_x: 0,
            model_rotation_y: 0,
            model_rotation_z: 0,
            model_offset_1: 0,
            model_offset_2: 0,
            stackable: false,
            value: 1,
            members_object: false,
            ground_actions: None,
            actions: None,
            male_equip_model_id_primary: -1,
            male_equip_model_id_secondary: -1,
            male_equip_model_id_emblem: -1,
            equip_model_translation_male: 0,
            female_equip_model_id_primary: -1,
            female_equip_model_id_secondary: -1,
            female_equip_model_id_emblem: -1,
            equip_model_translation_female: 0,
            male_dialogue_model_id: -1,
            male_dialogue_hat_model_id: -1,
            female_dialogue_model_id: -1,
            female_dialogue_hat_model_id: -1,
            modified_model_colours: None,
            original_model_colours: None,
            stackable_ids: None,
            stackable_amounts: None,
            note_id: -1,
            note_template_id: -1,
            model_scale_x: 128,
            model_scale_y: 128,
            model_scale_z: 128,
            light_modifier: 0,
            shadow_modifier: 0,
            team_id: 0,
        }
    }
}

impl ItemDefinition {
    fn read_values(&mut self, stream: &mut Buffer) {
        loop {
            let opcode = stream.get_unsigned_byte();
            match opcode {
                0 => return,
                1 => self.model_id = stream.get_unsigned_le_short(),
                2 => self.name = Some(stream.get_string()),
                3 => self.description = Some(stream.read_bytes()),
                4 => self.model_zoom = stream.get_unsigned_le_short(),
                5 => self.model_rotation_x = stream.get_unsigned_le_short(),
                6 => self.model_rotation_y = stream.get_unsigned_le_short(),
                7 => {
                    self.model_offset_1 = stream.get_unsigned_le_short();
                    if self.model_offset_1 > 32767 {
                        self.model_offset_1 -= 0x10000;
                    }
                }
                8 => {
                    self.model_offset_2 = stream.get_unsigned_le_short();
                    if self.model_offset_2 > 32767 {
                        self.model_offset_2 -= 0x10000;
                    }
                }
                10 => {
                    stream.get_unsigned_le_short();
                }
                11 => self.stackable = true,
                12 => self.value = stream.get_int(),
                16 => self.members_object = true,
                23 => {
                    self.male_equip_model_id_primary = stream.get_unsigned_le_short();
                    self.equip_model_translation_male = stream.get();
                }
                24 => self.male_equip_model_id_secondary = stream.get_unsigned_le_short(),
                25 => {
                    self.female_equip_model_id_primary = stream.get_unsigned_le_short();
                    self.equip_model_translation_female = stream.get();
                }
                26 => self.female_equip_model_id_secondary = stream.get_unsigned_le_short(),
                30..=34 => {
                    let actions = self.ground_actions.get_or_insert_with(Default::default);
                    let text = stream.get_string();
                    actions[(opcode - 30) as usize] = if text.eq_ignore_ascii_case("hidden") {
                        None
                    } else {
                        Some(text)
                    };
                }
                35..=39 => {
                    let actions = self.actions.get_or_insert_with(Default::default);
                    actions[(opcode - 35) as usize] = Some(stream.get_string());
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
                78 => self.male_equip_model_id_emblem = stream.get_unsigned_le_short(),
                79 => self.female_equip_model_id_emblem = stream.get_unsigned_le_short(),
                90 => self.male_dialogue_model_id = stream.get_unsigned_le_short(),
                91 => self.female_dialogue_model_id = stream.get_unsigned_le_short(),
                92 => self.male_dialogue_hat_model_id = stream.get_unsigned_le_short(),
                93 => self.female_dialogue_hat_model_id = stream.get_unsigned_le_short(),
                95 => self.model_rotation_z = stream.get_unsigned_le_short(),
                97 => self.note_id = stream.get_unsigned_le_short(),
                98 => self.note_template_id = stream.get_unsigned_le_short(),
                100..=109 => {
                    let ids = self.stackable_ids.get_or_insert([0; 10]);
                    let amounts = self.stackable_amounts.get_or_insert([0; 10]);
                    ids[(opcode - 100) as usize] = stream.get_unsigned_le_short();
                    amounts[(opcode - 100) as usize] = stream.get_unsigned_le_short();
                }
                110 => self.model_scale_x = stream.get_unsigned_le_short(),
                111 => self.model_scale_y = stream.get_unsigned_le_short(),
                112 => self.model_scale_z = stream.get_unsigned_le_short(),
                113 => self.light_modifier = stream.get() as i32,
                114 => self.shadow_modifier = stream.get() as i32 * 5,
                115 => self.team_id = stream.get_unsigned_byte(),
                _ => {}
            }
        }
    }

    fn apply_note_template(&mut self, index: &ItemDefinitionIndex) {
        let template = index.get_definition(self.note_template_id);
        self.model_id = template.model_id;
        self.model_zoom = template.model_zoom;
        self.model_rotation_x = template.model_rotation_x;
        self.model_rotation_y = template.model_rotation_y;
        self.model_rotation_z = template.model_rotation_z;
        self.model_offset_1 = template.model_offset_1;
        self.model_offset_2 = template.model_offset_2;
        self.modified_model_colours = template.modified_model_colours;
        self.original_model_colours = template.original_model_colours;

        let note_definition = index.get_definition(self.note_id);
        let prefix = match note_definition
            .name
            .as_deref()
            .and_then(|n| n.chars().next())
        {
            Some('A' | 'E' | 'I' | 'O' | 'U') => "an",
            _ => "a",
        };
        self.members_object = note_definition.members_object;
        self.value = note_definition.value;
        let note_name = note_definition.name.clone().unwrap_or_default();
        self.description =
            Some(format!("Swap this note at any bank for {prefix} {note_name}.").into_bytes());
        self.name = note_definition.name;
        self.stackable = true;
    }
}

pub fn get_sprite(
    index: &ItemDefinitionIndex,
    rasterizer: &mut Rasterizer,
    item_id: i32,
    mut item_amount: i32,
    outline_colour: i32,
) -> Option<Sprite> {
    let mut definition = index.get_definition(item_id);
    if definition.stackable_ids.is_none() {
        item_amount = -1;
    }
    if item_amount > 1 {
        let mut stacked_id = -1;
        if let (Some(ids), Some(amounts)) =
            (&definition.stackable_ids, &definition.stackable_amounts)
        {
            for i in 0..10 {
                if item_amount >= amounts[i] && amounts[i] != 0 {
                    stacked_id = ids[i];
                }
            }
        }
        if stacked_id != -1 {
            definition = index.get_definition(stacked_id);
        }
    }
    let model = get_amount_model(index, &definition, 1)?;
    let note_sprite = if definition.note_template_id != -1 {
        Some(get_sprite(index, rasterizer, definition.note_id, 10, -1)?)
    } else {
        None
    };

    let mut item_sprite = Sprite::blank(32, 32);
    let mut drawing_area = DrawingArea::from_pixels(32, 32, std::mem::take(&mut item_sprite.pixels));
    drawing_area.draw_filled_rectangle(0, 0, 32, 32, 0);
    rasterizer.set_default_bounds(&drawing_area);
    let mut zoom = definition.model_zoom;
    if outline_colour == -1 {
        zoom = (zoom as f64 * 1.5) as i32;
    }
    if outline_colour > 0 {
        zoom = (zoom as f64 * 1.04) as i32;
    }
    let sine_offset = (rasterizer.sine[definition.model_rotation_x as usize] * zoom) >> 16;
    let cosine_offset = (rasterizer.cosine[definition.model_rotation_x as usize] * zoom) >> 16;
    rasterizer.textured = false;
    model.render_single(
        rasterizer,
        &mut drawing_area,
        definition.model_rotation_y,
        definition.model_rotation_z,
        definition.model_rotation_x,
        definition.model_offset_1,
        sine_offset + model.model_height / 2 + definition.model_offset_2,
        cosine_offset + definition.model_offset_2,
    );
    rasterizer.textured = true;

    let pixels = &mut drawing_area.pixels;
    for x in (0..32i32).rev() {
        for y in (0..32i32).rev() {
            let idx = (x + y * 32) as usize;
            if pixels[idx] == 0
                && ((x > 0 && pixels[idx - 1] > 1)
                    || (y > 0 && pixels[idx - 32] > 1)
                    || (x < 31 && pixels[idx + 1] > 1)
                    || (y < 31 && pixels[idx + 32] > 1))
            {
                pixels[idx] = 1;
            }
        }
    }
    if outline_colour > 0 {
        for x in (0..32i32).rev() {
            for y in (0..32i32).rev() {
                let idx = (x + y * 32) as usize;
                if pixels[idx] == 0
                    && ((x > 0 && pixels[idx - 1] == 1)
                        || (y > 0 && pixels[idx - 32] == 1)
                        || (x < 31 && pixels[idx + 1] == 1)
                        || (y < 31 && pixels[idx + 32] == 1))
                {
                    pixels[idx] = outline_colour;
                }
            }
        }
    } else if outline_colour == 0 {
        for x in (0..32i32).rev() {
            for y in (0..32i32).rev() {
                let idx = (x + y * 32) as usize;
                if pixels[idx] == 0 && x > 0 && y > 0 && pixels[idx - 1 - 32] > 0 {
                    pixels[idx] = 0x302020;
                }
            }
        }
    }

    if let Some(mut note_sprite) = note_sprite {
        let (saved_width, saved_height) = (note_sprite.max_width, note_sprite.max_height);
        note_sprite.max_width = 32;
        note_sprite.max_height = 32;
        note_sprite.draw_image(&mut drawing_area, 0, 0);
        note_sprite.max_width = saved_width;
        note_sprite.max_height = saved_height;
    }

    item_sprite.pixels = drawing_area.pixels;
    item_sprite.max_width = if definition.stackable { 33 } else { 32 };
    item_sprite.max_height = item_amount;
    Some(item_sprite)
}

pub fn get_amount_model(
    index: &ItemDefinitionIndex,
    def: &ItemDefinition,
    amount: i32,
) -> Option<Model> {
    if let (Some(ids), Some(amounts)) = (&def.stackable_ids, &def.stackable_amounts) {
        if amount > 1 {
            let mut stackable_id = -1;
            for i in 0..10 {
                if amount >= amounts[i] && amounts[i] != 0 {
                    stackable_id = ids[i];
                }
            }
            if stackable_id != -1 {
                return get_amount_model(index, &index.get_definition(stackable_id), 1);
            }
        }
    }
    let mut model = Model::get_model(def.model_id)?;
    if def.model_scale_x != 128 || def.model_scale_y != 128 || def.model_scale_z != 128 {
        model.scale_t(def.model_scale_x, def.model_scale_z, def.model_scale_y);
    }
    if let (Some(modified), Some(original)) =
        (&def.modified_model_colours, &def.original_model_colours)
    {
        for (&m, &o) in modified.iter().zip(original.iter()) {
            model.recolour(m, o);
        }
    }
    model.apply_lighting(
        64 + def.light_modifier,
        768 + def.shadow_modifier,
        -50,
        -10,
        -50,
        true,
    );
    model.single_tile = true;
    Some(model)
}

pub fn get_inventory_model(
    index: &ItemDefinitionIndex,
    def: &ItemDefinition,
    amount: i32,
) -> Option<Model> {
    if let (Some(ids), Some(amounts)) = (&def.stackable_ids, &def.stackable_amounts) {
        if amount > 1 {
            let mut stackable_id = -1;
            for i in 0..10 {
                if amount >= amounts[i] && amounts[i] != 0 {
                    stackable_id = ids[i];
                }
            }
            if stackable_id != -1 {
                return get_inventory_model(index, &index.get_definition(stackable_id), 1);
            }
        }
    }
    let mut model = Model::get_model(def.model_id)?;
    if let (Some(modified), Some(original)) =
        (&def.modified_model_colours, &def.original_model_colours)
    {
        for (&m, &o) in modified.iter().zip(original.iter()) {
            model.recolour(m, o);
        }
    }
    Some(model)
}

pub fn get_equipped_model(def: &ItemDefinition, gender: i32) -> Option<Model> {
    let (equip_primary, equip_secondary, equip_emblem) = if gender == 1 {
        (
            def.female_equip_model_id_primary,
            def.female_equip_model_id_secondary,
            def.female_equip_model_id_emblem,
        )
    } else {
        (
            def.male_equip_model_id_primary,
            def.male_equip_model_id_secondary,
            def.male_equip_model_id_emblem,
        )
    };
    if equip_primary == -1 {
        return None;
    }
    let primary = Model::get_model(equip_primary)?;
    let mut model = if equip_secondary == -1 {
        primary
    } else if equip_emblem == -1 {
        Model::new_merged(&[Some(primary), Model::get_model(equip_secondary)])
    } else {
        Model::new_merged(&[
            Some(primary),
            Model::get_model(equip_secondary),
            Model::get_model(equip_emblem),
        ])
    };
    if gender == 0 && def.equip_model_translation_male != 0 {
        model.translate(0, def.equip_model_translation_male as i32, 0);
    }
    if gender == 1 && def.equip_model_translation_female != 0 {
        model.translate(0, def.equip_model_translation_female as i32, 0);
    }
    if let (Some(modified), Some(original)) =
        (&def.modified_model_colours, &def.original_model_colours)
    {
        for (&m, &o) in modified.iter().zip(original.iter()) {
            model.recolour(m, o);
        }
    }
    Some(model)
}

pub fn get_dialogue_model(def: &ItemDefinition, gender: i32) -> Option<Model> {
    let (dialogue_model_id, dialogue_hat_model_id) = if gender == 1 {
        (
            def.female_dialogue_model_id,
            def.female_dialogue_hat_model_id,
        )
    } else {
        (def.male_dialogue_model_id, def.male_dialogue_hat_model_id)
    };
    if dialogue_model_id == -1 {
        return None;
    }
    let primary = Model::get_model(dialogue_model_id)?;
    let mut model = if dialogue_hat_model_id == -1 {
        primary
    } else {
        Model::new_merged(&[Some(primary), Model::get_model(dialogue_hat_model_id)])
    };
    if let (Some(modified), Some(original)) =
        (&def.modified_model_colours, &def.original_model_colours)
    {
        for (&m, &o) in modified.iter().zip(original.iter()) {
            model.recolour(m, o);
        }
    }
    Some(model)
}

pub fn equip_model_cached(def: &ItemDefinition, gender: i32) -> bool {
    let (primary, secondary, emblem) = if gender == 1 {
        (
            def.female_equip_model_id_primary,
            def.female_equip_model_id_secondary,
            def.female_equip_model_id_emblem,
        )
    } else {
        (
            def.male_equip_model_id_primary,
            def.male_equip_model_id_secondary,
            def.male_equip_model_id_emblem,
        )
    };
    if primary == -1 {
        return true;
    }
    Model::is_cached(primary)
        && (secondary == -1 || Model::is_cached(secondary))
        && (emblem == -1 || Model::is_cached(emblem))
}

pub fn is_dialogue_model_cached(def: &ItemDefinition, gender: i32) -> bool {
    let (model_id, hat_id) = if gender == 1 {
        (
            def.female_dialogue_model_id,
            def.female_dialogue_hat_model_id,
        )
    } else {
        (def.male_dialogue_model_id, def.male_dialogue_hat_model_id)
    };
    if model_id == -1 {
        return true;
    }
    Model::is_cached(model_id) && (hat_id == -1 || Model::is_cached(hat_id))
}
