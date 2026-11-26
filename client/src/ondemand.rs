use crate::cache::buffer::Buffer;
use crate::cache::Archive;

pub struct OnDemandInfo {
    pub versions: Vec<Vec<i32>>,
    // The crc tables are only needed for OnDemandFetcher's live-fetch CRC validation
    // (crcMatches()) - not used by anything in this port yet (see its own file comment for why),
    // but parsed here anyway since they're genuinely just more "load stuff" out of the same
    // version-list archive.
    pub crcs: Vec<Vec<i32>>,
    pub model_indices: Vec<u8>,
    pub map_square_ids: Vec<i32>,
    pub terrain_map_indices: Vec<i32>,
    pub object_map_indices: Vec<i32>,
    // whether this mapsquare should be preloaded (OnDemandFetcher.preloadMapSquares()) - not
    // consumed by anything yet (no live on-demand fetcher - see that file's own comment), but
    // kept rather than silently discarding the byte it's read from.
    pub should_preload_map: Vec<i32>,
    pub anim_count: usize,
    pub music_priorities: Vec<i32>,
}

impl OnDemandInfo {
    pub fn parse(archive_versions: &Archive) -> Self {
        let version_names = ["model_version", "anim_version", "midi_version", "map_version"];
        let mut versions = Vec::with_capacity(4);
        for name in version_names {
            let bytes = archive_versions.decompress_file(name).unwrap();
            let count = bytes.len() / 2;
            let mut buffer = Buffer::new(&bytes);
            let mut values = vec![0i32; count];
            for value in values.iter_mut() {
                *value = buffer.get_unsigned_le_short();
            }
            versions.push(values);
        }

        let crc_names = ["model_crc", "anim_crc", "midi_crc", "map_crc"];
        let mut crcs = Vec::with_capacity(4);
        for name in crc_names {
            let bytes = archive_versions.decompress_file(name).unwrap();
            let count = bytes.len() / 4;
            let mut buffer = Buffer::new(&bytes);
            let mut values = vec![0i32; count];
            for value in values.iter_mut() {
                *value = buffer.get_int();
            }
            crcs.push(values);
        }

        let model_index = archive_versions.decompress_file("model_index").unwrap();
        let model_count = versions[0].len();
        let mut model_indices = vec![0u8; model_count];
        for (i, slot) in model_indices.iter_mut().enumerate() {
            *slot = if i < model_index.len() { model_index[i] } else { 0 };
        }

        let map_index = archive_versions.decompress_file("map_index").unwrap();
        let map_count = map_index.len() / 7;
        let mut buffer = Buffer::new(&map_index);
        let mut map_square_ids = vec![0i32; map_count];
        let mut terrain_map_indices = vec![0i32; map_count];
        let mut object_map_indices = vec![0i32; map_count];
        let mut should_preload_map = vec![0i32; map_count];
        for i in 0..map_count {
            map_square_ids[i] = buffer.get_unsigned_le_short();
            terrain_map_indices[i] = buffer.get_unsigned_le_short();
            object_map_indices[i] = buffer.get_unsigned_le_short();
            should_preload_map[i] = buffer.get_unsigned_byte();
        }

        let anim_index = archive_versions.decompress_file("anim_index").unwrap();
        let anim_count = anim_index.len() / 2;

        let midi_index = archive_versions.decompress_file("midi_index").unwrap();
        let music_priorities = midi_index.iter().map(|&b| b as i32).collect();

        OnDemandInfo { versions, crcs, model_indices, map_square_ids, terrain_map_indices, object_map_indices, should_preload_map, anim_count, music_priorities }
    }

    pub fn model_count(&self) -> usize {
        self.versions[0].len()
    }

    pub fn get_model_id(&self, i: usize) -> i32 {
        self.model_indices[i] as i32
    }

    pub fn get_map_id(&self, map_type: i32, map_x: i32, map_y: i32) -> i32 {
        let coordinates = (map_x << 8) + map_y;
        for i in 0..self.map_square_ids.len() {
            if self.map_square_ids[i] == coordinates {
                return if map_type == 0 { self.terrain_map_indices[i] } else { self.object_map_indices[i] };
            }
        }
        -1
    }

    // Port of OnDemandFetcher.midiIdEqualsOne().
    pub fn midi_id_equals_one(&self, i: usize) -> bool {
        self.music_priorities[i] == 1
    }

    // Port of OnDemandFetcher.method564() - true if mapsquare id `i` is referenced by any
    // mapsquare's object-map file index.
    pub fn object_map_contains(&self, i: i32) -> bool {
        self.object_map_indices.contains(&i)
    }
}
