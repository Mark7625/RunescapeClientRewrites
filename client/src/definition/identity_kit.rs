use crate::cache::buffer::Buffer;
use crate::cache::Archive;

pub struct IdentityKit {
    pub part_id: i32,
    model_ids: Option<Vec<i32>>,
    original_model_colours: [i32; 6],
    modified_model_colours: [i32; 6],
    head_model_ids: [i32; 5],
    pub widget_displayed: bool,
}

impl Default for IdentityKit {
    fn default() -> Self {
        IdentityKit {
            part_id: -1,
            model_ids: None,
            original_model_colours: [0; 6],
            modified_model_colours: [0; 6],
            head_model_ids: [-1; 5],
            widget_displayed: false,
        }
    }
}

impl IdentityKit {
    pub fn load(archive: &Archive) -> Vec<IdentityKit> {
        let data = archive.decompress_file("idk.dat").unwrap();
        let mut buffer = Buffer::new(&data);
        let count = buffer.get_unsigned_le_short();

        let mut cache = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let mut value = IdentityKit::default();
            value.load_definition(&mut buffer);
            cache.push(value);
        }
        cache
    }

    fn load_definition(&mut self, stream: &mut Buffer) {
        loop {
            let opcode = stream.get_unsigned_byte();
            match opcode {
                0 => return,
                1 => self.part_id = stream.get_unsigned_byte(),
                2 => {
                    let model_count = stream.get_unsigned_byte();
                    let mut model_ids = vec![0; model_count as usize];
                    for id in model_ids.iter_mut() {
                        *id = stream.get_unsigned_le_short();
                    }
                    self.model_ids = Some(model_ids);
                }
                3 => self.widget_displayed = true,
                o if (40..50).contains(&o) => self.original_model_colours[(o - 40) as usize] = stream.get_unsigned_le_short(),
                o if (50..60).contains(&o) => self.modified_model_colours[(o - 50) as usize] = stream.get_unsigned_le_short(),
                o if (60..70).contains(&o) => self.head_model_ids[(o - 60) as usize] = stream.get_unsigned_le_short(),
                _ => {}
            }
        }
    }
}
