// Bit-exact port of java.util.Random's linear congruential generator - only setSeed()/nextInt()
// are needed (GameFont::draw_alpha_text_with_shadow reseeds it per call for a deterministic
// per-message "flicker" alpha).
pub struct JavaRandom {
    seed: u64,
}

const MULTIPLIER: u64 = 0x5DEECE66D;
const ADDEND: u64 = 0xB;
const MASK: u64 = (1 << 48) - 1;

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        let mut rng = JavaRandom { seed: 0 };
        rng.set_seed(seed);
        rng
    }

    pub fn set_seed(&mut self, seed: i64) {
        self.seed = (seed as u64 ^ MULTIPLIER) & MASK;
    }

    pub fn next_int(&mut self) -> i32 {
        self.seed = (self.seed.wrapping_mul(MULTIPLIER).wrapping_add(ADDEND)) & MASK;
        (self.seed >> (48 - 32)) as i32
    }
}

pub fn rand_f64() -> f64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    use std::cell::Cell;

    thread_local! {
        static SEED: Cell<u64> = Cell::new(
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().subsec_nanos() as u64 | 1
        );
    }

    SEED.with(|seed| {
        let mut x = seed.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        seed.set(x);
        (x >> 11) as f64 / (1u64 << 53) as f64
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches_known_values() {
        let mut rng = JavaRandom::new(0);
        assert_eq!(rng.next_int(), -1155484576);
        assert_eq!(rng.next_int(), -723955400);

        let mut rng = JavaRandom::new(42);
        assert_eq!(rng.next_int(), -1170105035);
    }
}
