const BIT_MASKS: [i32; 33] = [
    0, 1, 3, 7, 15, 31, 63, 127, 255, 511, 1023, 2047, 4095, 8191, 16383, 32767, 65535, 0x1ffff,
    0x3ffff, 0x7ffff, 0xfffff, 0x1fffff, 0x3fffff, 0x7fffff, 0xffffff, 0x1ffffff, 0x3ffffff,
    0x7ffffff, 0xfffffff, 0x1fffffff, 0x3fffffff, 0x7fffffff, -1,
];

pub struct Buffer<'a> {
    pub data: &'a [u8],
    pub position: usize,
    pub bit_position: usize,
}

impl<'a> Buffer<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Buffer {
            data,
            position: 0,
            bit_position: 0,
        }
    }

    pub fn get(&mut self) -> i8 {
        let v = self.data[self.position] as i8;
        self.position += 1;
        v
    }

    pub fn get_unsigned_byte(&mut self) -> i32 {
        let v = self.data[self.position] as i32;
        self.position += 1;
        v
    }

    pub fn get_unsigned_byte_a(&mut self) -> i32 {
        let v = (self.data[self.position] as i32 - 128) & 0xff;
        self.position += 1;
        v
    }

    pub fn get_byte_c(&mut self) -> i8 {
        let v = -(self.data[self.position] as i8);
        self.position += 1;
        v
    }

    pub fn get_unsigned_byte_c(&mut self) -> i32 {
        let v = (-(self.data[self.position] as i32)) & 0xff;
        self.position += 1;
        v
    }

    pub fn get_byte_s(&mut self) -> i8 {
        let v = (128 - self.data[self.position] as i32) as i8;
        self.position += 1;
        v
    }

    pub fn get_unsigned_byte_s(&mut self) -> i32 {
        let v = (128 - self.data[self.position] as i32) & 0xff;
        self.position += 1;
        v
    }

    pub fn get_3_bytes(&mut self) -> i32 {
        let p = self.position;
        self.position += 3;
        ((self.data[p] as i32) << 16) + ((self.data[p + 1] as i32) << 8) + self.data[p + 2] as i32
    }

    pub fn get_int(&mut self) -> i32 {
        let p = self.position;
        self.position += 4;
        ((self.data[p] as i32) << 24)
            + ((self.data[p + 1] as i32) << 16)
            + ((self.data[p + 2] as i32) << 8)
            + self.data[p + 3] as i32
    }

    // Middle endian big int: C3 D4 A1 B2 (A1 smallest D4 biggest byte)
    pub fn get_me_b_int(&mut self) -> i32 {
        let p = self.position;
        self.position += 4;
        ((self.data[p + 1] as i32) << 24)
            + ((self.data[p] as i32) << 16)
            + ((self.data[p + 3] as i32) << 8)
            + self.data[p + 2] as i32
    }

    // Middle endian small int: B2 A1 D4 C3 (A1 smallest D4 biggest byte)
    pub fn get_me_s_int(&mut self) -> i32 {
        let p = self.position;
        self.position += 4;
        ((self.data[p + 2] as i32) << 24)
            + ((self.data[p + 3] as i32) << 16)
            + ((self.data[p] as i32) << 8)
            + self.data[p + 1] as i32
    }

    pub fn get_long(&mut self) -> i64 {
        let ms = self.get_int() as u32 as i64;
        let ls = self.get_int() as u32 as i64;
        (ms << 32) + ls
    }

    pub fn get_short(&mut self) -> i32 {
        let p = self.position;
        self.position += 2;
        let mut v = ((self.data[p] as i32) << 8) + self.data[p + 1] as i32;
        if v > 32767 {
            v -= 0x10000;
        }
        v
    }

    pub fn get_unsigned_short(&mut self) -> i32 {
        let p = self.position;
        self.position += 2;
        ((self.data[p + 1] as i32) << 8) + self.data[p] as i32
    }

    pub fn get_signed_le_short(&mut self) -> i32 {
        let p = self.position;
        self.position += 2;
        let mut v = ((self.data[p + 1] as i32) << 8) + self.data[p] as i32;
        if v > 32767 {
            v -= 0x10000;
        }
        v
    }

    pub fn get_signed_le_short_a(&mut self) -> i32 {
        let p = self.position;
        self.position += 2;
        let mut v = ((self.data[p + 1] as i32) << 8) + ((self.data[p] as i32 - 128) & 0xff);
        if v > 32767 {
            v -= 0x10000;
        }
        v
    }

    pub fn get_unsigned_le_short(&mut self) -> i32 {
        let p = self.position;
        self.position += 2;
        ((self.data[p] as i32) << 8) + self.data[p + 1] as i32
    }

    pub fn get_unsigned_le_short_a(&mut self) -> i32 {
        let p = self.position;
        self.position += 2;
        ((self.data[p] as i32) << 8) + ((self.data[p + 1] as i32 - 128) & 0xff)
    }

    pub fn get_unsigned_short_a(&mut self) -> i32 {
        let p = self.position;
        self.position += 2;
        ((self.data[p + 1] as i32) << 8) + ((self.data[p] as i32 - 128) & 0xff)
    }

    pub fn get_smart_a(&mut self) -> i32 {
        if (self.data[self.position] as i32) < 128 {
            self.get_unsigned_byte() - 64
        } else {
            self.get_unsigned_le_short() - 49152
        }
    }

    pub fn get_smart_b(&mut self) -> i32 {
        if (self.data[self.position] as i32) < 128 {
            self.get_unsigned_byte()
        } else {
            self.get_unsigned_le_short() - 32768
        }
    }

    pub fn get_string(&mut self) -> String {
        let start = self.position;
        while self.data[self.position] != 10 {
            self.position += 1;
        }
        let s = String::from_utf8_lossy(&self.data[start..self.position]).into_owned();
        self.position += 1;
        s
    }

    pub fn read_bytes(&mut self) -> Vec<u8> {
        let start = self.position;
        while self.data[self.position] != 10 {
            self.position += 1;
        }
        let bytes = self.data[start..self.position].to_vec();
        self.position += 1;
        bytes
    }

    pub fn read_bytes_into(&mut self, length: usize, start_position: usize, dest: &mut [u8]) {
        for i in start_position..start_position + length {
            dest[i] = self.data[self.position] as u8;
            self.position += 1;
        }
    }

    pub fn get_bytes(&mut self, start_pos: usize, end_pos: usize, buf: &mut [u8]) {
        for k in (end_pos..end_pos + start_pos).rev() {
            buf[k] = self.data[self.position] as u8;
            self.position += 1;
        }
    }

    pub fn init_bit_access(&mut self) {
        self.bit_position = self.position * 8;
    }

    pub fn finish_bit_access(&mut self) {
        self.position = (self.bit_position + 7) / 8;
    }

    pub fn read_bits(&mut self, num_bits: i32) -> i32 {
        let mut k = self.bit_position >> 3;
        let mut l = 8 - (self.bit_position & 7) as i32;
        let mut remaining = num_bits;
        self.bit_position += num_bits as usize;
        let mut val: i32 = 0;
        while remaining > l {
            val += ((self.data[k] as i32) & BIT_MASKS[l as usize]) << (remaining - l);
            remaining -= l;
            k += 1;
            l = 8;
        }
        if remaining == l {
            val += (self.data[k] as i32) & BIT_MASKS[l as usize];
        } else {
            val += ((self.data[k] as i32) >> (l - remaining)) & BIT_MASKS[remaining as usize];
        }
        val
    }
}
