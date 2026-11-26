use super::buffer::Buffer;
use super::bzip2;

pub struct Archive {
    output_data: Vec<u8>,
    file_count: i32,
    hashes: Vec<i32>,
    decompressed_sizes: Vec<i32>,
    compressed_sizes: Vec<i32>,
    initial_offsets: Vec<i32>,
    decompressed: bool,
}

impl Archive {
    pub fn new(data: Vec<u8>) -> Self {
        let mut header = Buffer::new(&data);
        let decompressed_length = header.get_3_bytes();
        let compressed_length = header.get_3_bytes();

        let (output_data, decompressed, start_position) =
            if decompressed_length != compressed_length {
                let mut output = vec![0u8; decompressed_length as usize];
                bzip2::decompress(
                    &mut output,
                    decompressed_length,
                    &data,
                    compressed_length,
                    6,
                );
                (output, true, 0)
            } else {
                let position = header.position;
                (data, false, position)
            };

        let mut buffer = Buffer::new(&output_data);
        buffer.position = start_position;
        let file_count = buffer.get_unsigned_le_short();
        let mut hashes = vec![0i32; file_count as usize];
        let mut decompressed_sizes = vec![0i32; file_count as usize];
        let mut compressed_sizes = vec![0i32; file_count as usize];
        let mut initial_offsets = vec![0i32; file_count as usize];
        let mut offset = buffer.position as i32 + file_count * 10;

        for index in 0..file_count as usize {
            hashes[index] = buffer.get_int();
            decompressed_sizes[index] = buffer.get_3_bytes();
            compressed_sizes[index] = buffer.get_3_bytes();
            initial_offsets[index] = offset;
            offset += compressed_sizes[index];
        }

        Archive {
            output_data,
            file_count,
            hashes,
            decompressed_sizes,
            compressed_sizes,
            initial_offsets,
            decompressed,
        }
    }

    pub fn decompress_file(&self, name: &str) -> Option<Vec<u8>> {
        let name = name.to_uppercase();
        let mut hash: i32 = 0;
        for c in name.chars() {
            hash = hash.wrapping_mul(61).wrapping_add(c as i32) - 32;
        }

        for file in 0..self.file_count as usize {
            if self.hashes[file] == hash {
                let mut output = vec![0u8; self.decompressed_sizes[file] as usize];
                if !self.decompressed {
                    bzip2::decompress(
                        &mut output,
                        self.decompressed_sizes[file],
                        &self.output_data,
                        self.compressed_sizes[file],
                        self.initial_offsets[file],
                    );
                } else {
                    let start = self.initial_offsets[file] as usize;
                    let len = self.decompressed_sizes[file] as usize;
                    output.copy_from_slice(&self.output_data[start..start + len]);
                }
                return Some(output);
            }
        }
        None
    }
}
