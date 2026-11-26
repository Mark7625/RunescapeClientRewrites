use crate::cache::buffer::Buffer;

// Port of Skins.java - per-vertex-group transform-opcode table read from an animation frame
// archive entry's "base" section. Its only consumer is Animation.java (the animation-frame
// archive decoder), which isn't ported (see AGENTS.md/README.md - skeletal-animation pipeline
// internals, no meaning until Model's bone system exists), so this has no caller yet either.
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
