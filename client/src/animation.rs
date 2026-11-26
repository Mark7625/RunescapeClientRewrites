// Port of Animation.java - the skeletal-animation-frame archive decoder. Its only callers
// (Client.java, Model.java) are both out-of-scope 900+-line classes, so nothing in this port
// drives it yet, but it's ported with full real logic anyway, same as the other
// Model-pipeline-adjacent classes in this port.
//
// Java holds `animations`/`opaque` as class-static fields shared across every Animation
// instance; this port moves them into an explicit `AnimationTable` the (not-yet-existing) caller
// would own, consistent with this port's "shared Java statics become an owning struct/instance
// field" convention used elsewhere (see model.rs, definition/*_index.rs).
//
// Java's `animationSkins` field is a plain shared reference to the one `Skins` instance parsed
// per archive entry, aliased across every Animation decode() produces from it; ported as
// `Rc<Skins>` since Rust has no implicit shared-ownership references.
use std::rc::Rc;

use crate::cache::buffer::Buffer;
use crate::skins::Skins;

pub struct Animation {
    pub display_length: i32,
    pub animation_skins: Rc<Skins>,
    pub frame_count: i32,
    pub opcode_table: Vec<i32>,
    pub transformation_x: Vec<i32>,
    pub transformation_y: Vec<i32>,
    pub transformation_z: Vec<i32>,
}

pub struct AnimationTable {
    animations: Vec<Option<Animation>>,
    opaque: Vec<bool>,
}

impl AnimationTable {
    pub fn init(size: usize) -> Self {
        let mut animations = Vec::with_capacity(size + 1);
        animations.resize_with(size + 1, || None);
        AnimationTable { animations, opaque: vec![true; size + 1] }
    }

    pub fn for_frame_id(&self, frame_id: usize) -> Option<&Animation> {
        self.animations.get(frame_id).and_then(|a| a.as_ref())
    }

    pub fn is_null_frame(frame_id: i32) -> bool {
        frame_id == -1
    }

    pub fn null_loader(&mut self) {
        self.animations.clear();
    }

    pub fn is_opaque(&self, frame_id: usize) -> bool {
        self.opaque[frame_id]
    }

    // Port of Animation.method529() - decodes one animation-frame archive entry into every
    // Animation it defines, keyed by id into the shared `animations`/`opaque` tables.
    pub fn decode(&mut self, data: &[u8]) {
        let mut footer_buffer = Buffer::new(data);
        footer_buffer.position = data.len() - 8;
        let attributes_offset = footer_buffer.get_unsigned_le_short() as usize;
        let transformation_offset = footer_buffer.get_unsigned_le_short() as usize;
        let duration_offset = footer_buffer.get_unsigned_le_short() as usize;
        let base_offset = footer_buffer.get_unsigned_le_short() as usize;

        let mut offset = 0usize;
        let mut header_buffer = Buffer::new(data);
        header_buffer.position = offset;

        offset += attributes_offset + 2;
        let mut attribute_buffer = Buffer::new(data);
        attribute_buffer.position = offset;

        offset += transformation_offset;
        let mut transformation_buffer = Buffer::new(data);
        transformation_buffer.position = offset;

        offset += duration_offset;
        let mut duration_buffer = Buffer::new(data);
        duration_buffer.position = offset;

        offset += base_offset;
        let mut base_buffer = Buffer::new(data);
        base_buffer.position = offset;

        let base = Rc::new(Skins::new(&mut base_buffer));
        let count = header_buffer.get_unsigned_le_short();

        // Fixed-size scratch arrays matching Java's own `new int[500]` - a real constant from
        // the original source (max transformations per animation), not a magic number invented
        // here.
        let mut transformation_indices = [0i32; 500];
        let mut transform_x = [0i32; 500];
        let mut transform_y = [0i32; 500];
        let mut transform_z = [0i32; 500];

        for _ in 0..count {
            let id = header_buffer.get_unsigned_le_short() as usize;

            let display_length = duration_buffer.get_unsigned_byte();
            let transformation_count = header_buffer.get_unsigned_byte();
            let mut highest_index: i32 = -1;
            let mut transformation = 0usize;

            for index in 0..transformation_count {
                let attribute = attribute_buffer.get_unsigned_byte();

                if attribute > 0 {
                    if base.opcodes[index as usize] != 0 {
                        let mut next = index - 1;
                        while next > highest_index {
                            if base.opcodes[next as usize] != 0 {
                                next -= 1;
                                continue;
                            }
                            transformation_indices[transformation] = next;
                            transform_x[transformation] = 0;
                            transform_y[transformation] = 0;
                            transform_z[transformation] = 0;
                            transformation += 1;
                            break;
                        }
                    }
                    transformation_indices[transformation] = index;

                    let standard = if base.opcodes[index as usize] == 3 { 128 } else { 0 };

                    transform_x[transformation] = if attribute & 1 != 0 { transformation_buffer.get_smart_a() } else { standard };
                    transform_y[transformation] = if attribute & 2 != 0 { transformation_buffer.get_smart_a() } else { standard };
                    transform_z[transformation] = if attribute & 4 != 0 { transformation_buffer.get_smart_a() } else { standard };

                    highest_index = index;
                    transformation += 1;

                    if base.opcodes[index as usize] == 5 {
                        self.opaque[id] = false;
                    }
                }
            }

            self.animations[id] = Some(Animation {
                display_length,
                animation_skins: Rc::clone(&base),
                frame_count: transformation as i32,
                opcode_table: transformation_indices[..transformation].to_vec(),
                transformation_x: transform_x[..transformation].to_vec(),
                transformation_y: transform_y[..transformation].to_vec(),
                transformation_z: transform_z[..transformation].to_vec(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Buffer's "LE short" getters here actually pack the high byte first (see
    // get_unsigned_le_short); this test builds raw bytes by hand to match that exactly, rather
    // than risk re-deriving the wrong byte order a second time.
    fn be_short(value: u16) -> [u8; 2] {
        [(value >> 8) as u8, value as u8]
    }

    #[test]
    fn decode_builds_one_animation_with_an_opaque_opcode() {
        // One Skins entry: 1 opcode (type 3 == "translate", the type whose standard value is
        // 128 per decode()'s `standard` calculation), no sub-skins.
        let base_bytes: Vec<u8> = vec![1, 3, 0];

        // One attribute byte: bit 0 set (has an explicit transformation X value), transformation
        // count 1.
        let attribute_bytes: Vec<u8> = vec![1];
        // get_smart_a: a byte < 128 decodes as get_unsigned_byte() - 64, so 69 decodes to 5.
        let transformation_bytes: Vec<u8> = vec![69];
        let duration_bytes: Vec<u8> = vec![10];
        // Header: count=1, then (id, transformationCount) per animation.
        let header_bytes: Vec<u8> = vec![0, 1, 0, 0, 1];

        let mut data = Vec::new();
        data.extend_from_slice(&header_bytes);
        data.extend_from_slice(&attribute_bytes);
        data.extend_from_slice(&transformation_bytes);
        data.extend_from_slice(&duration_bytes);
        data.extend_from_slice(&base_bytes);

        // Footer: 4 "LE short" deltas (attributesOffset, transformationOffset, durationOffset,
        // baseOffset) that decode() adds up cumulatively to find each section - each one is the
        // length of the section whose buffer pointer was *just* set, landing the next buffer
        // right after it (attributesOffset additionally has a constant +2 baked into decode()).
        data.extend_from_slice(&be_short(header_bytes.len() as u16 - 2)); // attributesOffset
        data.extend_from_slice(&be_short(attribute_bytes.len() as u16)); // transformationOffset
        data.extend_from_slice(&be_short(transformation_bytes.len() as u16)); // durationOffset
        data.extend_from_slice(&be_short(duration_bytes.len() as u16)); // baseOffset

        let mut table = AnimationTable::init(1);
        table.decode(&data);

        let anim = table.for_frame_id(0).expect("animation 0 should be decoded");
        assert_eq!(anim.display_length, 10);
        assert_eq!(anim.frame_count, 1);
        assert_eq!(anim.transformation_x, vec![5]);
        assert_eq!(anim.transformation_y, vec![128]);
        assert_eq!(anim.transformation_z, vec![128]);
        assert!(table.is_opaque(0));
        assert!(!AnimationTable::is_null_frame(0));
        assert!(AnimationTable::is_null_frame(-1));
    }
}
