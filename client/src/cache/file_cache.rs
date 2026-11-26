use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::thread;
use std::time::Duration;

pub struct FileCache {
    data_file: File,
    index_file: File,
    store_id: i32,
}

impl FileCache {
    pub fn new(data_file: File, index_file: File, store_id: i32) -> Self {
        FileCache { data_file, index_file, store_id }
    }

    pub fn decompress(&mut self, index: i32) -> Option<Vec<u8>> {
        let mut buffer = [0u8; 520];

        seek(&mut self.index_file, (index as i64) * 6);
        if self.index_file.read_exact(&mut buffer[0..6]).is_err() {
            return None;
        }

        let size = ((buffer[0] as i32) << 16) + ((buffer[1] as i32) << 8) + buffer[2] as i32;
        let mut sector = ((buffer[3] as i32) << 16) + ((buffer[4] as i32) << 8) + buffer[5] as i32;

        if size < 0 || size > 0x7a120 {
            return None;
        }

        let data_len = self.data_file.metadata().ok()?.len() as i64;
        if sector <= 0 || sector as i64 > data_len / 520 {
            return None;
        }

        let mut decompressed = vec![0u8; size as usize];
        let mut read = 0i32;
        let mut part = 0i32;
        while read < size {
            if sector == 0 {
                return None;
            }
            seek(&mut self.data_file, (sector as i64) * 520);
            let mut unread = size - read;
            if unread > 512 {
                unread = 512;
            }
            if self.data_file.read_exact(&mut buffer[0..(unread as usize + 8)]).is_err() {
                return None;
            }

            let decompressed_index = ((buffer[0] as i32) << 8) + buffer[1] as i32;
            let decompressed_part = ((buffer[2] as i32) << 8) + buffer[3] as i32;
            let decompressed_sector =
                ((buffer[4] as i32) << 16) + ((buffer[5] as i32) << 8) + buffer[6] as i32;
            let decompressed_store_id = buffer[7] as i32;

            if decompressed_index != index || decompressed_part != part || decompressed_store_id != self.store_id {
                return None;
            }

            let data_len = self.data_file.metadata().ok()?.len() as i64;
            if decompressed_sector < 0 || decompressed_sector as i64 > data_len / 520 {
                return None;
            }

            for i in 0..unread {
                decompressed[read as usize] = buffer[(i + 8) as usize];
                read += 1;
            }

            sector = decompressed_sector;
            part += 1;
        }

        Some(decompressed)
    }
}

fn seek(file: &mut File, mut position: i64) {
    if position < 0 || position > 0x3c00000 {
        println!("Badseek - pos:{}", position);
        position = 0x3c00000;
        thread::sleep(Duration::from_millis(1000));
    }
    let _ = file.seek(SeekFrom::Start(position as u64));
}
