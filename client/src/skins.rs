use crate::cache::buffer::Buffer;

pub struct Skins {
    pub opcodes: Vec<i32>,
    pub skin_list: Vec<Vec<i32>>,
}

impl Skins {
    pub fn new(buffer: &mut Buffer) -> Self {
        let count = buffer.get_unsigned_byte();
        let mut opcodes = vec![0; count as usize];
        for opcode in opcodes.iter_mut() {
            *opcode = buffer.get_unsigned_byte();
        }

        let mut skin_list = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let sub_skin_amount = buffer.get_unsigned_byte();
            let mut skins = vec![0; sub_skin_amount as usize];
            for skin in skins.iter_mut() {
                *skin = buffer.get_unsigned_byte();
            }
            skin_list.push(skins);
        }

        Skins { opcodes, skin_list }
    }
}
