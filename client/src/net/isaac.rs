const SIZEL: i32 = 8;
const SIZE: usize = 1 << SIZEL;
const MASK: i32 = ((SIZE - 1) as i32) << 2;

pub struct IsaacRng {
    count: i32,
    results: [i32; SIZE],
    memory: [i32; SIZE],
    accumulator: i32,
    last_result: i32,
    counter: i32,
}

impl IsaacRng {
    pub fn new(seed: &[i32]) -> Self {
        let mut results = [0i32; SIZE];
        results[..seed.len()].copy_from_slice(seed);
        let mut rng = IsaacRng {
            count: 0,
            results,
            memory: [0i32; SIZE],
            accumulator: 0,
            last_result: 0,
            counter: 0,
        };
        rng.initialise();
        rng
    }

    fn initialise(&mut self) {
        let mut a: i32 = 0x9e3779b9u32 as i32;
        let mut b = a;
        let mut c = a;
        let mut d = a;
        let mut e = a;
        let mut f = a;
        let mut g = a;
        let mut h = a;

        macro_rules! mix {
            () => {
                a ^= b << 11;
                d = d.wrapping_add(a);
                b = b.wrapping_add(c);
                b ^= ((c as u32) >> 2) as i32;
                e = e.wrapping_add(b);
                c = c.wrapping_add(d);
                c ^= d << 8;
                f = f.wrapping_add(c);
                d = d.wrapping_add(e);
                d ^= ((e as u32) >> 16) as i32;
                g = g.wrapping_add(d);
                e = e.wrapping_add(f);
                e ^= f << 10;
                h = h.wrapping_add(e);
                f = f.wrapping_add(g);
                f ^= ((g as u32) >> 4) as i32;
                a = a.wrapping_add(f);
                g = g.wrapping_add(h);
                g ^= h << 8;
                b = b.wrapping_add(g);
                h = h.wrapping_add(a);
                h ^= ((a as u32) >> 9) as i32;
                c = c.wrapping_add(h);
                a = a.wrapping_add(b);
            };
        }

        for _ in 0..4 {
            mix!();
        }

        for i in (0..SIZE).step_by(8) {
            a = a.wrapping_add(self.results[i]);
            b = b.wrapping_add(self.results[i + 1]);
            c = c.wrapping_add(self.results[i + 2]);
            d = d.wrapping_add(self.results[i + 3]);
            e = e.wrapping_add(self.results[i + 4]);
            f = f.wrapping_add(self.results[i + 5]);
            g = g.wrapping_add(self.results[i + 6]);
            h = h.wrapping_add(self.results[i + 7]);
            mix!();
            self.memory[i] = a;
            self.memory[i + 1] = b;
            self.memory[i + 2] = c;
            self.memory[i + 3] = d;
            self.memory[i + 4] = e;
            self.memory[i + 5] = f;
            self.memory[i + 6] = g;
            self.memory[i + 7] = h;
        }

        for i in (0..SIZE).step_by(8) {
            a = a.wrapping_add(self.memory[i]);
            b = b.wrapping_add(self.memory[i + 1]);
            c = c.wrapping_add(self.memory[i + 2]);
            d = d.wrapping_add(self.memory[i + 3]);
            e = e.wrapping_add(self.memory[i + 4]);
            f = f.wrapping_add(self.memory[i + 5]);
            g = g.wrapping_add(self.memory[i + 6]);
            h = h.wrapping_add(self.memory[i + 7]);
            mix!();
            self.memory[i] = a;
            self.memory[i + 1] = b;
            self.memory[i + 2] = c;
            self.memory[i + 3] = d;
            self.memory[i + 4] = e;
            self.memory[i + 5] = f;
            self.memory[i + 6] = g;
            self.memory[i + 7] = h;
        }

        self.isaac();
        self.count = SIZE as i32;
    }

    fn isaac(&mut self) {
        self.counter = self.counter.wrapping_add(1);
        self.last_result = self.last_result.wrapping_add(self.counter);

        let mut a = 0usize;
        let mut b = SIZE / 2;

        macro_rules! step {
            ($accumulator_update:expr) => {
                let x = self.memory[a];
                self.accumulator ^= $accumulator_update;
                self.accumulator = self.accumulator.wrapping_add(self.memory[b]);
                b += 1;
                let y = self.memory[((x & MASK) >> 2) as usize]
                    .wrapping_add(self.accumulator)
                    .wrapping_add(self.last_result);
                self.memory[a] = y;
                let result = self.memory[(((y >> SIZEL) & MASK) >> 2) as usize].wrapping_add(x);
                self.results[a] = result;
                self.last_result = result;
                a += 1;
            };
        }

        while a < SIZE / 2 {
            step!(self.accumulator << 13);
            step!(((self.accumulator as u32) >> 6) as i32);
            step!(self.accumulator << 2);
            step!(((self.accumulator as u32) >> 16) as i32);
        }

        b = 0;
        while b < SIZE / 2 {
            step!(self.accumulator << 13);
            step!(((self.accumulator as u32) >> 6) as i32);
            step!(self.accumulator << 2);
            step!(((self.accumulator as u32) >> 16) as i32);
        }
    }

    pub fn value(&mut self) -> i32 {
        if self.count == 0 {
            self.isaac();
            self.count = (SIZE - 1) as i32;
        } else {
            self.count -= 1;
        }
        self.results[self.count as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_java_reference_values() {
        let mut rng = IsaacRng::new(&[1, 2, 3, 4]);
        let expected = [
            -621246914,
            1957022519,
            -1345000077,
            -2021884860,
            -1882702437,
        ];
        for e in expected {
            assert_eq!(rng.value(), e);
        }
    }
}
