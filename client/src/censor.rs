use crate::cache::Archive;
use crate::cache::buffer::Buffer;

pub struct CensorData {
    pub fragments: Vec<i32>,
    pub bads: Vec<Vec<char>>,
    pub bad_combinations: Vec<Option<Vec<[u8; 2]>>>,
    pub domains: Vec<Vec<char>>,
    pub tlds: Vec<Vec<char>>,
    pub tld_types: Vec<i32>,
}

impl CensorData {
    pub fn load(archive: &Archive) -> Self {
        let fragmentsenc = archive.decompress_file("fragmentsenc.txt").unwrap();
        let badenc = archive.decompress_file("badenc.txt").unwrap();
        let domainenc = archive.decompress_file("domainenc.txt").unwrap();
        let tldlist = archive.decompress_file("tldlist.txt").unwrap();

        let mut badenc_buf = Buffer::new(&badenc);
        let (bads, bad_combinations) = load_bad_enc(&mut badenc_buf);

        let mut domainenc_buf = Buffer::new(&domainenc);
        let domains = load_domain_enc(&mut domainenc_buf);

        let mut fragmentsenc_buf = Buffer::new(&fragmentsenc);
        let fragments = load_fragments_enc(&mut fragmentsenc_buf);

        let mut tldlist_buf = Buffer::new(&tldlist);
        let (tlds, tld_types) = load_tld_list(&mut tldlist_buf);

        CensorData {
            fragments,
            bads,
            bad_combinations,
            domains,
            tlds,
            tld_types,
        }
    }
}

fn load_tld_list(buffer: &mut Buffer) -> (Vec<Vec<char>>, Vec<i32>) {
    let length = buffer.get_int();
    let mut tlds = Vec::with_capacity(length as usize);
    let mut tld_types = vec![0i32; length as usize];

    for tld_type in tld_types.iter_mut() {
        *tld_type = buffer.get_unsigned_byte();
        let len = buffer.get_unsigned_byte();
        let string: Vec<char> = (0..len)
            .map(|_| buffer.get_unsigned_byte() as u8 as char)
            .collect();
        tlds.push(string);
    }
    (tlds, tld_types)
}

fn load_bad_enc(buffer: &mut Buffer) -> (Vec<Vec<char>>, Vec<Option<Vec<[u8; 2]>>>) {
    let length = buffer.get_int();
    let mut bads = Vec::with_capacity(length as usize);
    let mut bad_combinations = Vec::with_capacity(length as usize);

    for _ in 0..length {
        let len = buffer.get_unsigned_byte();
        let chars: Vec<char> = (0..len)
            .map(|_| buffer.get_unsigned_byte() as u8 as char)
            .collect();
        bads.push(chars);

        let combo_len = buffer.get_unsigned_byte();
        let mut combo = Vec::with_capacity(combo_len as usize);
        for _ in 0..combo_len {
            let a = buffer.get_unsigned_byte() as u8;
            let b = buffer.get_unsigned_byte() as u8;
            combo.push([a, b]);
        }
        bad_combinations.push(if combo.is_empty() { None } else { Some(combo) });
    }
    (bads, bad_combinations)
}

fn load_domain_enc(buffer: &mut Buffer) -> Vec<Vec<char>> {
    let length = buffer.get_int();
    let mut domains = Vec::with_capacity(length as usize);
    for _ in 0..length {
        let len = buffer.get_unsigned_byte();
        let string: Vec<char> = (0..len)
            .map(|_| buffer.get_unsigned_byte() as u8 as char)
            .collect();
        domains.push(string);
    }
    domains
}

fn load_fragments_enc(buffer: &mut Buffer) -> Vec<i32> {
    let count = buffer.get_int();
    let mut fragments = vec![0i32; count as usize];
    for fragment in fragments.iter_mut() {
        *fragment = buffer.get_unsigned_short();
    }
    fragments
}
