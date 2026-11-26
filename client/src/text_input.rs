// Port of TextInput.java - the 4-bits-per-character chat-text codec (packs the common English
// letters/punctuation into a half-byte each, with a 2-nibble escape for the rest), used to
// compress outgoing public chat text and decompress it back for display.
const VALID_CHARS: [char; 61] = [
    ' ', 'e', 't', 'a', 'o', 'i', 'h', 'n', 's', 'r', 'd', 'l', 'u', 'm', 'w', 'c', 'y', 'f', 'g',
    'p', 'b', 'v', 'k', 'x', 'j', 'q', 'z', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', ' ',
    '!', '?', '.', ',', ':', ';', '(', ')', '-', '&', '*', '\\', '\'', '@', '#', '+', '=',
    '\u{a3}', '$', '%', '"', '[', ']',
];

pub fn process_text(text: &str) -> String {
    let encoded = write_to_stream(text);
    read_from_stream(&encoded)
}

pub fn read_from_stream(encoded: &[u8]) -> String {
    let mut characters = Vec::with_capacity(encoded.len() * 2);
    let mut high_nibble: i32 = -1;
    for &byte in encoded {
        let encoded_letter = byte as i32;
        let mut letter = (encoded_letter >> 4) & 0xf;
        if high_nibble == -1 {
            if letter < 13 {
                characters.push(VALID_CHARS[letter as usize]);
            } else {
                high_nibble = letter;
            }
        } else {
            characters.push(VALID_CHARS[(((high_nibble << 4) + letter) - 195) as usize]);
            high_nibble = -1;
        }
        letter = encoded_letter & 0xf;
        if high_nibble == -1 {
            if letter < 13 {
                characters.push(VALID_CHARS[letter as usize]);
            } else {
                high_nibble = letter;
            }
        } else {
            characters.push(VALID_CHARS[(((high_nibble << 4) + letter) - 195) as usize]);
            high_nibble = -1;
        }
    }

    let mut end_of_sentence = true;
    for character in characters.iter_mut() {
        if end_of_sentence && character.is_ascii_lowercase() {
            *character = character.to_ascii_uppercase();
            end_of_sentence = false;
        }
        if matches!(character, '.' | '!' | '?') {
            end_of_sentence = true;
        }
    }
    characters.into_iter().collect()
}

pub fn write_to_stream(text: &str) -> Vec<u8> {
    let text = text.chars().take(80).collect::<String>().to_lowercase();
    let mut out = Vec::new();
    let mut pending: i32 = -1;
    for character in text.chars() {
        let mut character_code = VALID_CHARS
            .iter()
            .position(|&c| c == character)
            .unwrap_or(0) as i32;
        if character_code > 12 {
            character_code += 195;
        }
        if pending == -1 {
            if character_code < 13 {
                pending = character_code;
            } else {
                out.push(character_code as u8);
            }
        } else if character_code < 13 {
            out.push(((pending << 4) + character_code) as u8);
            pending = -1;
        } else {
            out.push(((pending << 4) + (character_code >> 4)) as u8);
            pending = character_code & 0xf;
        }
    }
    if pending != -1 {
        out.push((pending << 4) as u8);
    }
    out
}
