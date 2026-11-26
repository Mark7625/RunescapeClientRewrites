use super::isaac::IsaacRng;

pub struct OutBuffer {
    pub buffer: Vec<u8>,
    pub position: usize,
}

impl OutBuffer {
    pub fn new() -> Self {
        OutBuffer { buffer: vec![0u8; 5000], position: 0 }
    }

    pub fn put(&mut self, i: i32) {
        self.buffer[self.position] = i as u8;
        self.position += 1;
    }

    pub fn put_opcode(&mut self, cipher: &mut IsaacRng, opcode: i32) {
        self.buffer[self.position] = (opcode.wrapping_add(cipher.value())) as u8;
        self.position += 1;
    }

    pub fn put_int(&mut self, i: i32) {
        self.put(i >> 24);
        self.put(i >> 16);
        self.put(i >> 8);
        self.put(i);
    }

    pub fn put_short(&mut self, i: i32) {
        self.put(i >> 8);
        self.put(i);
    }

    pub fn put_string(&mut self, s: &str) {
        for b in s.bytes() {
            self.buffer[self.position] = b;
            self.position += 1;
        }
        self.put(10);
    }

    pub fn put_bytes(&mut self, bytes: &[u8]) {
        self.buffer[self.position..self.position + bytes.len()].copy_from_slice(bytes);
        self.position += bytes.len();
    }

    // Buffer.generateKeys() round-trips the pre-opcode-10 bytes through
    // `new BigInteger(buf).toByteArray()` where real RSA encryption would go, but since the
    // first byte is always opcode 10 (high bit clear) that round-trip reproduces the input
    // bytes unchanged - so this just prefixes the existing buffer with its own length byte.
    pub fn generate_keys(&mut self) {
        let inner = self.buffer[0..self.position].to_vec();
        self.position = 0;
        self.put(inner.len() as i32);
        self.put_bytes(&inner);
    }
}
