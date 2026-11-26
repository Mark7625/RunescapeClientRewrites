use crate::cache::Archive;
use crate::cache::buffer::Buffer;

#[derive(Default)]
pub struct Varp {
    pub type_: i32,
}

impl Varp {
    pub fn load(archive: &Archive) -> Vec<Varp> {
        let data = archive.decompress_file("varp.dat").unwrap();
        let mut buffer = Buffer::new(&data);
        let count = buffer.get_unsigned_le_short();

        let mut values = Vec::with_capacity(count as usize);
        for _ in 0..count {
            values.push(Varp::read(&mut buffer));
        }
        values
    }

    fn read(buffer: &mut Buffer) -> Varp {
        let mut value = Varp::default();
        loop {
            let opcode = buffer.get_unsigned_byte();
            match opcode {
                0 => return value,
                1 => {
                    buffer.get_unsigned_byte();
                }
                2 => {
                    buffer.get_unsigned_byte();
                }
                5 => {
                    value.type_ = buffer.get_unsigned_le_short();
                }
                7 => {
                    buffer.get_int();
                }
                10 => {
                    buffer.get_string();
                }
                12 => {
                    buffer.get_int();
                }
                _ => {}
            }
        }
    }
}
