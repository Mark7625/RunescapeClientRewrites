const VALID_CHARACTERS: [char; 37] = [
    '_', 'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r',
    's', 't', 'u', 'v', 'w', 'x', 'y', 'z', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9',
];

pub fn name_to_long(name: &str) -> i64 {
    let mut long_name: i64 = 0;
    for c in name.chars().take(12) {
        long_name = long_name.wrapping_mul(37);
        if c.is_ascii_uppercase() {
            long_name += 1 + (c as i64) - 65;
        } else if c.is_ascii_lowercase() {
            long_name += 1 + (c as i64) - 97;
        } else if c.is_ascii_digit() {
            long_name += 27 + (c as i64) - 48;
        }
    }
    while long_name != 0 && long_name % 37 == 0 {
        long_name /= 37;
    }
    long_name
}

pub fn long_to_name(mut long_name: i64) -> String {
    if long_name <= 0 || long_name >= 0x5b5b57f8a98a5dd1 || long_name % 37 == 0 {
        return "invalid_name".to_string();
    }
    let mut name = ['\0'; 12];
    let mut i = 0usize;
    while long_name != 0 {
        let n = long_name;
        long_name /= 37;
        name[11 - i] = VALID_CHARACTERS[(n - long_name * 37) as usize];
        i += 1;
    }
    name[12 - i..12].iter().collect()
}

pub fn asterisks_for_string(string: &str) -> String {
    "*".repeat(string.chars().count())
}

pub fn decode_dns(address: i32) -> String {
    format!(
        "{}.{}.{}.{}",
        (address >> 24) & 0xff,
        (address >> 16) & 0xff,
        (address >> 8) & 0xff,
        address & 0xff
    )
}

pub fn sprite_name_to_hash(sprite_name: &str) -> i64 {
    let mut hash: i64 = 0;
    for c in sprite_name.to_uppercase().chars() {
        hash = hash.wrapping_mul(61).wrapping_add(c as i64) - 32;
        hash = (hash.wrapping_add(hash >> 56)) & 0xffffffffffffff;
    }
    hash
}

pub fn format_name(name: &str) -> String {
    if name.is_empty() {
        return name.to_string();
    }
    let mut characters: Vec<char> = name.chars().collect();
    for c in 0..characters.len() {
        if characters[c] == '_' {
            characters[c] = ' ';
            if c + 1 < characters.len() && characters[c + 1].is_ascii_lowercase() {
                characters[c + 1] = ((characters[c + 1] as u8) + 65 - 97) as char;
            }
        }
    }
    if characters[0].is_ascii_lowercase() {
        characters[0] = ((characters[0] as u8) + 65 - 97) as char;
    }
    characters.into_iter().collect()
}
