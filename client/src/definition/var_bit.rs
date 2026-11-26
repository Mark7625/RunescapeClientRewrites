use crate::cache::buffer::Buffer;
use crate::cache::Archive;

#[derive(Default)]
pub struct VarBit {
    pub config_id: i32,
    pub least_significant_bit: i32,
    pub most_significant_bit: i32,
}

impl VarBit {
    pub fn load(archive: &Archive) -> Vec<VarBit> {
        let data = archive.decompress_file("varbit.dat").unwrap();
        let mut buffer = Buffer::new(&data);
        let count = buffer.get_unsigned_le_short();

        let mut values = Vec::with_capacity(count as usize);
        for _ in 0..count {
            values.push(VarBit::read(&mut buffer));
        }
        values
    }

    fn read(buffer: &mut Buffer) -> VarBit {
        let mut value = VarBit::default();
        loop {
            let opcode = buffer.get_unsigned_byte();
            match opcode {
                0 => return value,
                1 => {
                    value.config_id = buffer.get_unsigned_le_short();
                    value.least_significant_bit = buffer.get_unsigned_byte();
                    value.most_significant_bit = buffer.get_unsigned_byte();
                }
                10 => {
                    buffer.get_string();
                }
                2 => {}
                3 => {
                    buffer.get_int();
                }
                4 => {
                    buffer.get_int();
                }
                _ => {}
            }
        }
    }
}
