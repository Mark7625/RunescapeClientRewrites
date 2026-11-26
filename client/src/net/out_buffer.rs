use super::isaac::IsaacRng;

pub struct OutBuffer {
    pub buffer: Vec<u8>,
    pub position: usize,
}

impl OutBuffer {
    pub fn new() -> Self {
        OutBuffer {
            buffer: vec![0u8; 5000],
            position: 0,
        }
    }

    pub fn put(&mut self, i: i32) {
        self.buffer[self.position] = i as u8;
        self.position += 1;
    }

    pub fn put_opcode(&mut self, cipher: &mut IsaacRng, opcode: i32) {
        self.buffer[self.position] = (opcode.wrapping_add(cipher.value())) as u8;
        self.position += 1;
    }

    pub fn put_24_bit_int(&mut self, i: i32) {
        self.put(i >> 16);
        self.put(i >> 8);
        self.put(i);
    }

    pub fn put_byte_c(&mut self, i: i32) {
        self.put(-i);
    }

    pub fn put_byte_s(&mut self, j: i32) {
        self.put(128 - j);
    }

    pub fn put_bytes_a(&mut self, i: usize, buf: &[u8], j: usize) {
        for k in (i..i + j).rev() {
            self.buffer[self.position] = buf[k].wrapping_add(128);
            self.position += 1;
        }
    }

    pub fn put_int(&mut self, i: i32) {
        self.put(i >> 24);
        self.put(i >> 16);
        self.put(i >> 8);
        self.put(i);
    }

    pub fn put_le_int(&mut self, j: i32) {
        self.put(j);
        self.put(j >> 8);
        self.put(j >> 16);
        self.put(j >> 24);
    }

    pub fn put_le_short(&mut self, i: i32) {
        self.put(i);
        self.put(i >> 8);
    }

    pub fn put_le_short_a(&mut self, j: i32) {
        self.put(j + 128);
        self.put(j >> 8);
    }

    pub fn put_long(&mut self, l: i64) {
        self.put((l >> 56) as i32);
        self.put((l >> 48) as i32);
        self.put((l >> 40) as i32);
        self.put((l >> 32) as i32);
        self.put((l >> 24) as i32);
        self.put((l >> 16) as i32);
        self.put((l >> 8) as i32);
        self.put(l as i32);
    }

    pub fn put_short(&mut self, i: i32) {
        self.put(i >> 8);
        self.put(i);
    }

    pub fn put_short_a(&mut self, j: i32) {
        self.put(j >> 8);
        self.put(j + 128);
    }

    pub fn put_size_byte(&mut self, i: usize) {
        self.buffer[self.position - i - 1] = i as u8;
    }

    pub fn put_string(&mut self, s: &str) {
        for b in s.bytes() {
            self.buffer[self.position] = b;
            self.position += 1;
        }
        self.put(10);
    }

    pub fn put_bytes(&mut self, buf: &[u8], length: usize, start_position: usize) {
        self.buffer[self.position..self.position + length]
            .copy_from_slice(&buf[start_position..start_position + length]);
        self.position += length;
    }

    // Buffer.generateKeys() round-trips the pre-opcode-10 bytes through
    // `new BigInteger(buf).toByteArray()` where real RSA encryption would go, but since the
    // first byte is always opcode 10 (high bit clear) that round-trip reproduces the input
    // bytes unchanged - so this just prefixes the existing buffer with its own length byte.
    pub fn generate_keys(&mut self) {
        let inner = self.buffer[0..self.position].to_vec();
        self.position = 0;
        self.put(inner.len() as i32);
        self.put_bytes(&inner, inner.len(), 0);
    }
}
