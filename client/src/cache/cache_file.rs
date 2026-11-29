// Rust-only: what the cache reads out of. On the desktop that is the file the original client
// opens; in the browser there is no file to open, so the same bytes are fetched over HTTP before
// the client starts and read out of memory here. FileCache can't tell the difference.
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::path::Path;

pub enum CacheFile {
    File(std::fs::File),
    Memory(Cursor<Vec<u8>>),
}

impl CacheFile {
    pub fn len(&self) -> Option<u64> {
        match self {
            CacheFile::File(file) => file.metadata().ok().map(|data| data.len()),
            CacheFile::Memory(cursor) => Some(cursor.get_ref().len() as u64),
        }
    }
}

impl Read for CacheFile {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            CacheFile::File(file) => file.read(buffer),
            CacheFile::Memory(cursor) => cursor.read(buffer),
        }
    }
}

impl Write for CacheFile {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        match self {
            CacheFile::File(file) => file.write(buffer),
            // Writes only come from the on-demand fetcher filling in what the cache was missing.
            // In the browser they go no further than this page's memory, which is as far as
            // anything else the web build downloads goes.
            CacheFile::Memory(cursor) => cursor.write(buffer),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            CacheFile::File(file) => file.flush(),
            CacheFile::Memory(cursor) => cursor.flush(),
        }
    }
}

impl Seek for CacheFile {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        match self {
            CacheFile::File(file) => file.seek(position),
            CacheFile::Memory(cursor) => cursor.seek(position),
        }
    }
}

// Opens one of the cache's files for reading, by whichever route this build has to it.
pub fn open(cache_dir: &Path, name: &str) -> Option<CacheFile> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::OpenOptions::new()
            .read(true)
            .open(cache_dir.join(name))
            .ok()
            .map(CacheFile::File)
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::platform::read_cache_file(cache_dir, name).map(|bytes| CacheFile::Memory(Cursor::new(bytes)))
    }
}
