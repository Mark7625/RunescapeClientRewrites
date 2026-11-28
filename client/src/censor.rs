use crate::cache::Archive;
use crate::cache::buffer::Buffer;

#[derive(Clone)]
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

// Based on https://www.rune-server.ee/runescape-development/rs2-client/snippets/578391-censor-java.html
const WHITELISTED_WORDS: [&str; 10] = [
    "cook", "cook's", "cooks", "seeks", "sheet", "woop", "woops", "faq", "noob", "noobs",
];
const SPELLED_AT_SYMBOL: [char; 3] = ['(', 'a', ')'];
const SPELLED_DOT: [char; 3] = ['d', 'o', 't'];
const SPELLED_SLASH: [char; 5] = ['s', 'l', 'a', 's', 'h'];

pub fn censor(data: &CensorData, text: &str) -> String {
    let mut raw: Vec<char> = text.chars().collect();
    trim_whitespaces(&mut raw);
    let trimmed: String = raw.iter().collect::<String>().trim().to_string();
    let trimmed_chars: Vec<char> = trimmed.chars().collect();

    let mut chars: Vec<char> = trimmed.to_lowercase().chars().collect();
    filter_tlds(data, &mut chars);
    filter_bad_words(data, &mut chars);
    filter_domains(data, &mut chars);
    filter_num_fragments(&mut chars);

    let lowercase: Vec<char> = trimmed.to_lowercase().chars().collect();
    for word in WHITELISTED_WORDS {
        let wchars: Vec<char> = word.chars().collect();
        let mut index: i64 = -1;
        while let Some(found) = index_of(&lowercase, &wchars, (index + 1) as usize) {
            chars[found..found + wchars.len()].copy_from_slice(&wchars);
            index = found as i64;
        }
    }

    replace_uppercases(&trimmed_chars, &mut chars);
    format_uppercases(&mut chars);
    chars.iter().collect::<String>().trim().to_string()
}

fn index_of(haystack: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || from > haystack.len() || needle.len() > haystack.len() - from {
        return None;
    }
    (from..=haystack.len() - needle.len()).find(|&i| haystack[i..i + needle.len()] == *needle)
}

fn trim_whitespaces(chars: &mut [char]) {
    let mut off = 0usize;
    for n in 0..chars.len() {
        let replacement = if is_valid(chars[n]) { chars[n] } else { ' ' };
        chars[off] = replacement;
        if off == 0 || chars[off] != ' ' || chars[off - 1] != ' ' {
            off += 1;
        }
    }
    for n in off..chars.len() {
        chars[n] = ' ';
    }
}

fn is_valid(c: char) -> bool {
    (c >= ' ' && (c as u32) <= 127) || c == '\n' || c == '\t' || c == '\u{A3}' || c == '\u{20AC}'
}

fn replace_uppercases(from: &[char], to: &mut [char]) {
    for i in 0..from.len() {
        if to[i] != '*' && is_uppercase_alpha(from[i]) {
            to[i] = from[i];
        }
    }
}

fn format_uppercases(chars: &mut [char]) {
    let mut flag = true;
    for c in chars.iter_mut() {
        if is_alpha(*c) {
            if flag {
                if is_lowercase_alpha(*c) {
                    flag = false;
                }
            } else if is_uppercase_alpha(*c) {
                *c = ((*c as u8 - b'A') + b'a') as char;
            }
        } else {
            flag = true;
        }
    }
}

fn is_alpha(c: char) -> bool {
    c.is_ascii_alphabetic()
}

fn is_numeral(c: char) -> bool {
    c.is_ascii_digit()
}

fn is_lowercase_alpha(c: char) -> bool {
    c.is_ascii_lowercase()
}

fn is_uppercase_alpha(c: char) -> bool {
    c.is_ascii_uppercase()
}

fn is_symbol(c: char) -> bool {
    !is_alpha(c) && !is_numeral(c)
}

fn is_not_lowercase_alpha(c: char) -> bool {
    if !('a'..='z').contains(&c) {
        return true;
    }
    matches!(c, 'v' | 'x' | 'j' | 'q' | 'z')
}

fn filter_bad_words(data: &CensorData, chars: &mut [char]) {
    for _ in 0..2 {
        for n in (0..data.bads.len()).rev() {
            filter_fragment(data, chars, &data.bads[n], data.bad_combinations[n].as_deref());
        }
    }
}

fn filter_domains(data: &CensorData, chars: &mut [char]) {
    let mut filtered_ats = chars.to_vec();
    filter_fragment(data, &mut filtered_ats, &SPELLED_AT_SYMBOL, None);
    let mut filtered_dots = chars.to_vec();
    filter_fragment(data, &mut filtered_dots, &SPELLED_DOT, None);

    for i in (0..data.domains.len()).rev() {
        filter_domain(chars, &data.domains[i], &filtered_dots, &filtered_ats);
    }
}

fn filter_domain(chars: &mut [char], domain: &[char], filtered_dots: &[char], filtered_ats: &[char]) {
    if domain.len() > chars.len() {
        return;
    }
    let mut start = 0usize;
    while start <= chars.len() - domain.len() {
        let mut end = start;
        let mut off = 0usize;
        let mut stride = 1usize;
        while end < chars.len() {
            let b = chars[end];
            let c = if end + 1 < chars.len() { chars[end + 1] } else { '\0' };
            if off < domain.len() {
                let char_len = get_emulated_domain_char_len(domain[off], b, c);
                if char_len > 0 {
                    end += char_len as usize;
                    off += 1;
                    continue;
                }
            }
            if off == 0 {
                break;
            }
            let char_len2 = get_emulated_domain_char_len(domain[off - 1], b, c);
            if char_len2 > 0 {
                end += char_len2 as usize;
                if off == 1 {
                    stride += 1;
                }
                continue;
            }
            if off >= domain.len() || !is_symbol(b) {
                break;
            }
            end += 1;
        }

        if off >= domain.len() {
            let status0 = get_domain_at_filter_status(start, chars, filtered_ats);
            let status1 = get_domain_dot_filter_status(end - 1, chars, filtered_dots);
            if status0 > 2 || status1 > 2 {
                for c in chars.iter_mut().take(end).skip(start) {
                    *c = '*';
                }
            }
        }
        start += stride;
    }
}

fn get_domain_at_filter_status(end: usize, a: &[char], b: &[char]) -> i32 {
    if end == 0 {
        return 2;
    }
    for i in (0..end).rev() {
        if !is_symbol(a[i]) {
            break;
        }
        if a[i] == '@' {
            return 3;
        }
    }
    let mut asterisk_count = 0;
    for i in (0..end).rev() {
        if !is_symbol(b[i]) {
            break;
        }
        if b[i] == '*' {
            asterisk_count += 1;
        }
    }
    if asterisk_count >= 3 {
        return 4;
    }
    if !is_symbol(a[end - 1]) { 0 } else { 1 }
}

fn get_domain_dot_filter_status(start: usize, a: &[char], b: &[char]) -> i32 {
    if start + 1 == a.len() {
        return 2;
    }
    for i in (start + 1)..a.len() {
        if !is_symbol(a[i]) {
            break;
        }
        if a[i] == '.' || a[i] == ',' {
            return 3;
        }
    }
    let mut asterisk_count = 0;
    for i in (start + 1)..a.len() {
        if !is_symbol(b[i]) {
            break;
        }
        if b[i] == '*' {
            asterisk_count += 1;
        }
    }
    if asterisk_count >= 3 {
        return 4;
    }
    if !is_symbol(a[start + 1]) { 0 } else { 1 }
}

fn filter_tlds(data: &CensorData, chars: &mut [char]) {
    let mut filtered_dot = chars.to_vec();
    filter_fragment(data, &mut filtered_dot, &SPELLED_DOT, None);
    let mut filtered_slash = chars.to_vec();
    filter_fragment(data, &mut filtered_slash, &SPELLED_SLASH, None);

    for n in 0..data.tlds.len() {
        filter_tld(
            chars,
            &data.tlds[n],
            data.tld_types[n],
            &filtered_dot,
            &filtered_slash,
        );
    }
}

fn filter_tld(chars: &mut [char], tld: &[char], type_: i32, filtered_dot: &[char], filtered_slash: &[char]) {
    if tld.len() > chars.len() {
        return;
    }
    let mut start = 0usize;
    while start <= chars.len() - tld.len() {
        let mut end = start;
        let mut off = 0usize;
        let mut stride = 1usize;
        while end < chars.len() {
            let b = chars[end];
            let c = if end + 1 < chars.len() { chars[end + 1] } else { '\0' };
            if off < tld.len() {
                let char_len = get_emulated_domain_char_len(tld[off], b, c);
                if char_len > 0 {
                    end += char_len as usize;
                    off += 1;
                    continue;
                }
            }
            if off == 0 {
                break;
            }
            let char_len2 = get_emulated_domain_char_len(tld[off - 1], b, c);
            if char_len2 > 0 {
                end += char_len2 as usize;
                if off == 1 {
                    stride += 1;
                }
                continue;
            }
            if off >= tld.len() || !is_symbol(b) {
                break;
            }
            end += 1;
        }

        if off >= tld.len() {
            let mut bad = false;
            let status0 = get_tld_dot_filter_status(chars, start, filtered_dot);
            let status1 = get_tld_slash_filter_status(chars, end - 1, filtered_slash);

            if type_ == 1 && status0 > 0 && status1 > 0 {
                bad = true;
            }
            if type_ == 2 && ((status0 > 2 && status1 > 0) || (status0 > 0 && status1 > 2)) {
                bad = true;
            }
            if type_ == 3 && status0 > 0 && status1 > 2 {
                bad = true;
            }

            if bad {
                let mut first = start;
                let mut last = end - 1;

                if status0 > 2 {
                    if status0 == 4 {
                        let mut find_start = false;
                        for i in (0..first).rev() {
                            if find_start {
                                if filtered_dot[i] != '*' {
                                    break;
                                }
                                first = i;
                            } else if filtered_dot[i] == '*' {
                                first = i;
                                find_start = true;
                            }
                        }
                    }
                    let mut find_start = false;
                    for i in (0..first).rev() {
                        if find_start {
                            if is_symbol(chars[i]) {
                                break;
                            }
                            first = i;
                        } else if !is_symbol(chars[i]) {
                            find_start = true;
                            first = i;
                        }
                    }
                }

                if status1 > 2 {
                    if status1 == 4 {
                        let mut find_last = false;
                        for i in (last + 1)..chars.len() {
                            if find_last {
                                if filtered_slash[i] != '*' {
                                    break;
                                }
                                last = i;
                            } else if filtered_slash[i] == '*' {
                                last = i;
                                find_last = true;
                            }
                        }
                    }
                    let mut find_last = false;
                    for i in (last + 1)..chars.len() {
                        if find_last {
                            if is_symbol(chars[i]) {
                                break;
                            }
                            last = i;
                        } else if !is_symbol(chars[i]) {
                            find_last = true;
                            last = i;
                        }
                    }
                }

                for c in chars.iter_mut().take(last + 1).skip(first) {
                    *c = '*';
                }
            }
        }
        start += stride;
    }
}

fn get_tld_dot_filter_status(chars: &[char], start: usize, filtered_dot: &[char]) -> i32 {
    if start == 0 {
        return 2;
    }
    for i in (0..start).rev() {
        if !is_symbol(chars[i]) {
            break;
        }
        if chars[i] == ',' || chars[i] == '.' {
            return 3;
        }
    }
    let mut asterisk_count = 0;
    for i in (0..start).rev() {
        if !is_symbol(filtered_dot[i]) {
            break;
        }
        if filtered_dot[i] == '*' {
            asterisk_count += 1;
        }
    }
    if asterisk_count >= 3 {
        return 4;
    }
    if !is_symbol(chars[start - 1]) { 0 } else { 1 }
}

fn get_tld_slash_filter_status(chars: &[char], end: usize, filtered_slash: &[char]) -> i32 {
    if end + 1 == chars.len() {
        return 2;
    }
    for j in (end + 1)..chars.len() {
        if !is_symbol(chars[j]) {
            break;
        }
        if chars[j] == '\\' || chars[j] == '/' {
            return 3;
        }
    }
    let mut asterisks = 0;
    for l in (end + 1)..chars.len() {
        if !is_symbol(filtered_slash[l]) {
            break;
        }
        if filtered_slash[l] == '*' {
            asterisks += 1;
        }
    }
    if asterisks >= 5 {
        return 4;
    }
    if !is_symbol(chars[end + 1]) { 0 } else { 1 }
}

fn filter_fragment(data: &CensorData, chars: &mut [char], fragment: &[char], bad_combinations: Option<&[[u8; 2]]>) {
    if fragment.len() > chars.len() {
        return;
    }
    let mut start = 0usize;
    while start <= chars.len() - fragment.len() {
        let mut end = start;
        let mut frag_off = 0usize;
        let mut iterations = 0i32;
        let mut stride = 1usize;

        let mut is_symbol_flag = false;
        let mut is_emulated = false;
        let mut is_numeral_flag = false;

        while end < chars.len() && (!is_emulated || !is_numeral_flag) {
            let b = chars[end];
            let c = if end + 1 < chars.len() { chars[end + 1] } else { '\0' };

            if frag_off < fragment.len() {
                let char_len = get_emulated_bad_char_len(fragment[frag_off], b, c);
                if char_len > 0 {
                    if char_len == 1 && is_numeral(b) {
                        is_emulated = true;
                    }
                    if char_len == 2 && (is_numeral(b) || is_numeral(c)) {
                        is_emulated = true;
                    }
                    end += char_len as usize;
                    frag_off += 1;
                    continue;
                }
            }

            if frag_off == 0 {
                break;
            }

            let char_len2 = get_emulated_bad_char_len(fragment[frag_off - 1], b, c);
            if char_len2 > 0 {
                end += char_len2 as usize;
                if frag_off == 1 {
                    stride += 1;
                }
                continue;
            }

            if frag_off >= fragment.len() || !is_not_lowercase_alpha(b) {
                break;
            }

            if is_symbol(b) && b != '\'' {
                is_symbol_flag = true;
            }
            if is_numeral(b) {
                is_numeral_flag = true;
            }
            end += 1;

            iterations += 1;
            if (iterations * 100) / (end - start) as i32 > 90 {
                break;
            }
        }

        if frag_off >= fragment.len() && (!is_emulated || !is_numeral_flag) {
            let mut bad = true;

            if !is_symbol_flag {
                let a = if start >= 1 { chars[start - 1] } else { ' ' };
                let b = if end < chars.len() { chars[end] } else { ' ' };
                if let Some(combos) = bad_combinations {
                    if combo_matches(get_index(a), get_index(b), combos) {
                        bad = false;
                    }
                }
            } else {
                let bad_current = start == 0 || (is_symbol(chars[start - 1]) && chars[start - 1] != '\'');
                let bad_next = end >= chars.len() || (is_symbol(chars[end]) && chars[end] != '\'');

                if !bad_current || !bad_next {
                    let mut good = false;
                    let mut cur: i64 = if bad_current { start as i64 } else { start as i64 - 2 };

                    while !good && cur < end as i64 {
                        if cur >= 0 && (!is_symbol(chars[cur as usize]) || chars[cur as usize] == '\'') {
                            let mut frag = ['\0'; 3];
                            let mut off = 0usize;
                            while off < 3 {
                                let idx = cur as usize + off;
                                if idx >= chars.len() || (is_symbol(chars[idx]) && chars[idx] != '\'') {
                                    break;
                                }
                                frag[off] = chars[idx];
                                off += 1;
                            }
                            let mut valid = off != 0;
                            if off < 3 {
                                let prev = cur - 1;
                                if prev >= 0 && (!is_symbol(chars[prev as usize]) || chars[prev as usize] == '\'') {
                                    valid = false;
                                }
                            }
                            if valid && !is_bad_fragment(data, &frag) {
                                good = true;
                            }
                        }
                        cur += 1;
                    }
                    if !good {
                        bad = false;
                    }
                }
            }

            if bad {
                let mut numeral_count = 0i32;
                let mut alpha_count = 0i32;
                let mut alpha_index: i64 = -1;
                for n in start..end {
                    if is_numeral(chars[n]) {
                        numeral_count += 1;
                    } else if is_alpha(chars[n]) {
                        alpha_count += 1;
                        alpha_index = n as i64;
                    }
                }
                if alpha_index > -1 {
                    numeral_count -= (end as i64 - 1 - alpha_index) as i32;
                }
                if numeral_count <= alpha_count {
                    for c in chars.iter_mut().take(end).skip(start) {
                        *c = '*';
                    }
                } else {
                    stride = 1;
                }
            }
        }
        start += stride;
    }
}

fn combo_matches(a: u8, b: u8, combos: &[[u8; 2]]) -> bool {
    let first_idx = 0usize;
    if combos[first_idx][0] == a && combos[first_idx][1] == b {
        return true;
    }
    let last_idx = combos.len() - 1;
    if combos[last_idx][0] == a && combos[last_idx][1] == b {
        return true;
    }
    let mut first = first_idx;
    let mut last = last_idx;
    loop {
        let middle = (first + last) / 2;
        if combos[middle][0] == a && combos[middle][1] == b {
            return true;
        }
        if a < combos[middle][0] || (a == combos[middle][0] && b < combos[middle][1]) {
            last = middle;
        } else {
            first = middle;
        }
        if first == last || first + 1 == last {
            break;
        }
    }
    false
}

// [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p, q, r, s,
// t, u, v, w, x, y, z, null?, ', 0, 1, 2, 3, 4, 5, 6, 7, 8, 9]
fn get_index(c: char) -> u8 {
    if ('a'..='z').contains(&c) {
        (c as u8 - b'a') + 1
    } else if c == '\'' {
        28
    } else if ('0'..='9').contains(&c) {
        (c as u8 - b'0') + 29
    } else {
        27
    }
}

fn filter_num_fragments(chars: &mut [char]) {
    let mut end: usize = 0;
    let mut count = 0i32;
    let mut start = 0usize;

    while let Some(index) = index_of_number(chars, end) {
        let mut found_lowercase = false;
        for i in end..index {
            if !is_symbol(chars[i]) && !is_not_lowercase_alpha(chars[i]) {
                found_lowercase = true;
                break;
            }
        }
        if found_lowercase {
            count = 0;
        }
        if count == 0 {
            start = index;
        }
        end = index_of_non_number(chars, index);

        let mut value: i64 = 0;
        for &c in chars.iter().take(end).skip(index) {
            value = value * 10 + (c as i64 - '0' as i64);
        }

        if value > 255 || (end - index) > 8 {
            count = 0;
        } else {
            count += 1;
        }

        if count == 4 {
            for c in chars.iter_mut().take(end).skip(start) {
                *c = '*';
            }
            count = 0;
        }
    }
}

fn index_of_number(chars: &[char], off: usize) -> Option<usize> {
    (off..chars.len()).find(|&i| chars[i].is_ascii_digit())
}

fn index_of_non_number(chars: &[char], off: usize) -> usize {
    (off..chars.len())
        .find(|&i| !chars[i].is_ascii_digit())
        .unwrap_or(chars.len())
}

// Returns the lengths of the emulated characters for 'o', 'c', 'e', 's', and 'l' e.g.: "()" for
// 'o' would return 2.
fn get_emulated_domain_char_len(a: char, b: char, c: char) -> i32 {
    if a == b {
        return 1;
    }
    if a == 'o' && b == '0' {
        return 1;
    }
    if a == 'o' && b == '(' && c == ')' {
        return 2;
    }
    if a == 'c' && (b == '(' || b == '<' || b == '[') {
        return 1;
    }
    if a == 'e' && b == '\u{20AC}' {
        return 1;
    }
    if a == 's' && b == '$' {
        return 1;
    }
    if a == 'l' && b == 'i' {
        return 1;
    }
    0
}

// Used for getting the length of an emulated character, e.g. "[)" for 'd' would return 2 since
// it uses 2 characters to emulate the letter d.
fn get_emulated_bad_char_len(a: char, b: char, c: char) -> i32 {
    if a == b {
        return 1;
    }
    if ('a'..='m').contains(&a) {
        match a {
            'a' => {
                return if b == '4' || b == '@' || b == '^' {
                    1
                } else if b == '/' && c == '\\' {
                    2
                } else {
                    0
                };
            }
            'b' => {
                return if b == '6' || b == '8' {
                    1
                } else if (b == '1' && c == '3') || (b == 'i' && c == '3') {
                    2
                } else {
                    0
                };
            }
            'c' => return if matches!(b, '(' | '<' | '{' | '[') { 1 } else { 0 },
            'd' => {
                return if (b == '[' && c == ')') || (b == 'i' && c == ')') {
                    2
                } else {
                    0
                };
            }
            'e' => return if b == '3' || b == '\u{20AC}' { 1 } else { 0 },
            'f' => {
                return if b == 'p' && c == 'h' {
                    2
                } else if b == '\u{A3}' {
                    1
                } else {
                    0
                };
            }
            'g' => return if matches!(b, '9' | '6' | 'q') { 1 } else { 0 },
            'h' => return if b == '#' { 1 } else { 0 },
            'i' => {
                return if matches!(b, 'y' | 'l' | 'j' | '1' | '!' | ':' | ';' | '|') {
                    1
                } else {
                    0
                };
            }
            'j' | 'k' | 'm' => return 0,
            'l' => return if matches!(b, '1' | '|' | 'i') { 1 } else { 0 },
            _ => {}
        }
    }
    if ('n'..='z').contains(&a) {
        match a {
            'n' | 'p' | 'q' | 'r' | 'y' | 'z' => return 0,
            'o' => {
                return if b == '0' || b == '*' {
                    1
                } else if (b == '(' && c == ')')
                    || (b == '[' && c == ']')
                    || (b == '{' && c == '}')
                    || (b == '<' && c == '>')
                {
                    2
                } else {
                    0
                };
            }
            's' => return if matches!(b, '5' | 'z' | '$' | '2') { 1 } else { 0 },
            't' => return if b == '7' || b == '+' { 1 } else { 0 },
            'u' => {
                return if b == 'v' {
                    1
                } else if (b == '\\' && c == '/') || (b == '\\' && c == '|') || (b == '|' && c == '/') {
                    2
                } else {
                    0
                };
            }
            'v' => {
                return if (b == '\\' && c == '/') || (b == '\\' && c == '|') || (b == '|' && c == '/') {
                    2
                } else {
                    0
                };
            }
            'w' => return if b == 'v' && c == 'v' { 2 } else { 0 },
            'x' => {
                return if (b == ')' && c == '(')
                    || (b == '}' && c == '{')
                    || (b == ']' && c == '[')
                    || (b == '>' && c == '<')
                {
                    2
                } else {
                    0
                };
            }
            _ => {}
        }
    }
    if ('0'..='9').contains(&a) {
        if a == '0' {
            return if b == 'o' || b == 'O' {
                1
            } else if (b == '(' && c == ')') || (b == '{' && c == '}') || (b == '[' && c == ']') {
                2
            } else {
                0
            };
        }
        if a == '1' {
            return if b == 'l' { 1 } else { 0 };
        }
        return 0;
    }
    if a == ',' {
        return if b == '.' { 1 } else { 0 };
    }
    if a == '.' {
        return if b == ',' { 1 } else { 0 };
    }
    if a == '!' {
        return if b == 'i' { 1 } else { 0 };
    }
    0
}

fn is_bad_fragment(data: &CensorData, chars: &[char]) -> bool {
    let skip = chars.iter().all(|&c| is_numeral(c) || c == '\0');
    if skip {
        return true;
    }
    let i = hash(chars);
    if data.fragments.is_empty() {
        return false;
    }
    let mut first = 0usize;
    let mut last = data.fragments.len() - 1;
    if i == data.fragments[first] || i == data.fragments[last] {
        return true;
    }
    loop {
        let middle = (first + last) / 2;
        if i == data.fragments[middle] {
            return true;
        }
        if i < data.fragments[middle] {
            last = middle;
        } else {
            first = middle;
        }
        if first == last || first + 1 == last {
            break;
        }
    }
    false
}

fn hash(chars: &[char]) -> i32 {
    if chars.len() > 6 {
        return 0;
    }
    let mut k: i32 = 0;
    for n in 0..chars.len() {
        let c = chars[chars.len() - n - 1];
        if ('a'..='z').contains(&c) {
            k = k * 38 + (c as i32 - 'a' as i32 + 1);
        } else if c == '\'' {
            k = k * 38 + 27;
        } else if ('0'..='9').contains(&c) {
            k = k * 38 + (c as i32 - '0' as i32 + 28);
        } else if c != '\0' {
            return 0;
        }
    }
    k
}
