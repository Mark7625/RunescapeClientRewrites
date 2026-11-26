use crate::cache::buffer::Buffer;
use crate::cache::Archive;

pub struct ItemDefinitionIndex {
    pub stream: Vec<u8>,
    pub stream_offsets: Vec<i32>,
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

        ItemDefinitionIndex { stream, stream_offsets }
    }
}

// Stub - the real ItemDefinition.getDefinition()/readValues() parses the full per-item record
// (name, stackable, equip slots, etc.) from stream_offsets[id], and getSprite() renders the
// item's 3D model into an icon via Rasterizer/Model (not ported - see AGENTS.md). Kept as real
// functions with the real signatures so drawInterface's item-name and item-icon lookups stay
// structurally identical to Java.
pub struct ItemDefinition {
    pub name: String,
    pub stackable: bool,
}

pub fn get_definition(_index: &ItemDefinitionIndex, _id: i32) -> Option<ItemDefinition> {
    None
}

pub fn get_sprite(_index: &ItemDefinitionIndex, _item_id: i32, _item_amount: i32, _outline_colour: i32) -> Option<crate::gfx::Sprite> {
    None
}
