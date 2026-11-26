use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::thread;
use std::time::Duration;

pub struct FileCache {
    data_file: File,
    index_file: File,
    store_id: i32,
}

impl FileCache {
    pub fn new(data_file: File, index_file: File, store_id: i32) -> Self {
        FileCache {
            data_file,
            index_file,
            store_id,
        }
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
            if self
                .data_file
                .read_exact(&mut buffer[0..(unread as usize + 8)])
                .is_err()
            {
                return None;
            }

            let decompressed_index = ((buffer[0] as i32) << 8) + buffer[1] as i32;
            let decompressed_part = ((buffer[2] as i32) << 8) + buffer[3] as i32;
            let decompressed_sector =
                ((buffer[4] as i32) << 16) + ((buffer[5] as i32) << 8) + buffer[6] as i32;
            let decompressed_store_id = buffer[7] as i32;

            if decompressed_index != index
                || decompressed_part != part
                || decompressed_store_id != self.store_id
            {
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

    // Port of FileCache.put()/the private put(boolean, int, int, byte[]) it delegates to -
    // writes a cache entry's sector chain, overwriting it in place if it already exists or
    // appending a new chain at the end of the data file otherwise. Only meaningful once
    // something calls it with a real File handle opened for writing - every FileCache this port
    // constructs today (boot.rs) opens its files read-only, since there's no live on-demand
    // fetcher (OnDemandFetcher.java) wired up yet to ever call this.
    pub fn put(&mut self, index: i32, data: &[u8]) -> bool {
        if self.put_inner(true, index, data) {
            return true;
        }
        self.put_inner(false, index, data)
    }

    fn put_inner(&mut self, mut exists: bool, index: i32, data: &[u8]) -> bool {
        let size = data.len() as i32;
        let mut buffer = [0u8; 520];

        let mut sector = if exists {
            seek(&mut self.index_file, (index as i64) * 6);
            if self.index_file.read_exact(&mut buffer[0..6]).is_err() {
                return false;
            }
            let sector = ((buffer[3] as i32) << 16) + ((buffer[4] as i32) << 8) + buffer[5] as i32;
            let Ok(data_len) = self.data_file.metadata().map(|m| m.len() as i64) else {
                return false;
            };
            if sector <= 0 || sector as i64 > data_len / 520 {
                return false;
            }
            sector
        } else {
            let Ok(data_len) = self.data_file.metadata().map(|m| m.len() as i64) else {
                return false;
            };
            let mut sector = ((data_len + 519) / 520) as i32;
            if sector == 0 {
                sector = 1;
            }
            sector
        };

        buffer[0] = (size >> 16) as u8;
        buffer[1] = (size >> 8) as u8;
        buffer[2] = size as u8;
        buffer[3] = (sector >> 16) as u8;
        buffer[4] = (sector >> 8) as u8;
        buffer[5] = sector as u8;
        seek(&mut self.index_file, (index as i64) * 6);
        if self.index_file.write_all(&buffer[0..6]).is_err() {
            return false;
        }

        let mut written = 0i32;
        let mut part = 0i32;
        while written < size {
            let mut decompressed_sector = 0i32;
            if exists {
                seek(&mut self.data_file, (sector as i64) * 520);
                if self.data_file.read_exact(&mut buffer[0..8]).is_ok() {
                    let decompressed_index = ((buffer[0] as i32) << 8) + buffer[1] as i32;
                    let decompressed_part = ((buffer[2] as i32) << 8) + buffer[3] as i32;
                    decompressed_sector =
                        ((buffer[4] as i32) << 16) + ((buffer[5] as i32) << 8) + buffer[6] as i32;
                    let decompressed_store_id = buffer[7] as i32;
                    if decompressed_index != index
                        || decompressed_part != part
                        || decompressed_store_id != self.store_id
                    {
                        return false;
                    }
                    let Ok(data_len) = self.data_file.metadata().map(|m| m.len() as i64) else {
                        return false;
                    };
                    if decompressed_sector < 0 || decompressed_sector as i64 > data_len / 520 {
                        return false;
                    }
                }
            }

            if decompressed_sector == 0 {
                exists = false;
                let Ok(data_len) = self.data_file.metadata().map(|m| m.len() as i64) else {
                    return false;
                };
                decompressed_sector = ((data_len + 519) / 520) as i32;
                if decompressed_sector == 0 {
                    decompressed_sector += 1;
                }
                if decompressed_sector == sector {
                    decompressed_sector += 1;
                }
            }

            if size - written <= 512 {
                decompressed_sector = 0;
            }

            buffer[0] = (index >> 8) as u8;
            buffer[1] = index as u8;
            buffer[2] = (part >> 8) as u8;
            buffer[3] = part as u8;
            buffer[4] = (decompressed_sector >> 16) as u8;
            buffer[5] = (decompressed_sector >> 8) as u8;
            buffer[6] = decompressed_sector as u8;
            buffer[7] = self.store_id as u8;
            seek(&mut self.data_file, (sector as i64) * 520);
            if self.data_file.write_all(&buffer[0..8]).is_err() {
                return false;
            }

            let mut unwritten = size - written;
            if unwritten > 512 {
                unwritten = 512;
            }
            if self
                .data_file
                .write_all(&data[written as usize..(written + unwritten) as usize])
                .is_err()
            {
                return false;
            }
            written += unwritten;
            sector = decompressed_sector;
            part += 1;
        }
        true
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
