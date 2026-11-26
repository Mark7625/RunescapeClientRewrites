use crate::cache::Archive;
use crate::cache::buffer::Buffer;
use crate::model::Model;

pub struct SpotAnimation {
    pub id: i32,
    pub model_id: i32,
    pub animation_id: i32,
    original_model_colours: [i32; 6],
    modified_model_colours: [i32; 6],
    pub scale_xy: i32,
    pub scale_z: i32,
    pub rotation: i32,
    pub model_light_falloff: i32,
    pub model_light_ambient: i32,
}

impl Default for SpotAnimation {
    fn default() -> Self {
        SpotAnimation {
            id: 0,
            model_id: 0,
            animation_id: -1,
            original_model_colours: [0; 6],
            modified_model_colours: [0; 6],
            scale_xy: 128,
            scale_z: 128,
            rotation: 0,
            model_light_falloff: 0,
            model_light_ambient: 0,
        }
    }
}

impl SpotAnimation {
    pub fn load(archive: &Archive) -> Vec<SpotAnimation> {
        let data = archive.decompress_file("spotanim.dat").unwrap();
        let mut buffer = Buffer::new(&data);
        let count = buffer.get_unsigned_le_short();

        let mut cache = Vec::with_capacity(count as usize);
        for anim in 0..count {
            let mut value = SpotAnimation {
                id: anim,
                ..Default::default()
            };
            value.read(&mut buffer);
            cache.push(value);
        }
        cache
    }

    fn read(&mut self, stream: &mut Buffer) {
        loop {
            let opcode = stream.get_unsigned_byte();
            match opcode {
                0 => return,
                1 => self.model_id = stream.get_unsigned_le_short(),
                2 => self.animation_id = stream.get_unsigned_le_short(),
                4 => self.scale_xy = stream.get_unsigned_le_short(),
                5 => self.scale_z = stream.get_unsigned_le_short(),
                6 => self.rotation = stream.get_unsigned_le_short(),
                7 => self.model_light_falloff = stream.get_unsigned_byte(),
                8 => self.model_light_ambient = stream.get_unsigned_byte(),
                o if (40..50).contains(&o) => {
                    self.original_model_colours[(o - 40) as usize] = stream.get_unsigned_le_short()
                }
                o if (50..60).contains(&o) => {
                    self.modified_model_colours[(o - 50) as usize] = stream.get_unsigned_le_short()
                }
                _ => {}
            }
        }
    }

    // Port of SpotAnimation.getModel(). Java also memoizes the result in a shared,
    // all-spot-animations Cache keyed by id - dropped since nothing would ever be cached while
    // Model::get_model always returns None (see collection.rs for the Cache type itself).
    // `original_model_colours[0] != 0` (not `[colour]`) is a literal port of a quirk in the
    // decompiled source - every colour slot is gated on whether the FIRST slot is set, not its
    // own.
    pub fn get_model(&self) -> Option<Model> {
        let mut model = Model::get_model(self.model_id)?;
        for colour in 0..6 {
            if self.original_model_colours[0] != 0 {
                model.recolour(
                    self.original_model_colours[colour],
                    self.modified_model_colours[colour],
                );
            }
        }
        Some(model)
    }
}
