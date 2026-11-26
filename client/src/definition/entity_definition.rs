use crate::cache::buffer::Buffer;
use crate::cache::Archive;

pub struct EntityDefinitionIndex {
    pub stream: Vec<u8>,
    pub stream_offsets: Vec<i32>,
}

impl EntityDefinitionIndex {
    pub fn load(archive: &Archive) -> Self {
        let stream = archive.decompress_file("npc.dat").unwrap();
        let idx_data = archive.decompress_file("npc.idx").unwrap();
        let mut idx = Buffer::new(&idx_data);
        let size = idx.get_unsigned_le_short();

        let mut stream_offsets = vec![0i32; size as usize];
        let mut offset = 2;
        for entry in stream_offsets.iter_mut() {
            *entry = offset;
            offset += idx.get_unsigned_le_short();
        }

        EntityDefinitionIndex { stream, stream_offsets }
    }
}
