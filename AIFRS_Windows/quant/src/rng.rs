//! NumPy's `default_rng(seed)`: `SeedSequence` feeding PCG64 (XSL-RR), with the same bounded
//! integers and doubles, so a simulation draws exactly the paths the Python app drew.

const MULTIPLIER: u128 = (2_549_297_995_355_413_924 << 64) | 4_865_540_595_714_422_341;

pub struct Rng {
    state: u128,
    increment: u128,
    /// Upper half of the last 64-bit draw, kept for the next 32-bit one.
    spare: Option<u32>,
}

fn seed_words(seed: u32) -> [u64; 4] {
    let mut hash = 0x43b0_d7e5_u32;
    let mut hashed = |value: u32| {
        let mut v = value ^ hash;
        hash = hash.wrapping_mul(0x931e_8875);
        v = v.wrapping_mul(hash);
        v ^ (v >> 16)
    };
    let mut pool = [hashed(seed), hashed(0), hashed(0), hashed(0)];
    for source in 0..4 {
        for target in 0..4 {
            if source != target {
                let mixed = 0xca01_f9dd_u32
                    .wrapping_mul(pool[target])
                    .wrapping_sub(0x4973_f715_u32.wrapping_mul(hashed(pool[source])));
                pool[target] = mixed ^ (mixed >> 16);
            }
        }
    }

    let mut hash = 0x8b51_f9dd_u32;
    let mut word = |i: usize| {
        let mut v = pool[i % 4] ^ hash;
        hash = hash.wrapping_mul(0x58f3_8ded);
        v = v.wrapping_mul(hash);
        u64::from(v ^ (v >> 16))
    };
    std::array::from_fn(|i| word(2 * i) | (word(2 * i + 1) << 32))
}

impl Rng {
    pub fn new(seed: u32) -> Self {
        let [a, b, c, d] = seed_words(seed).map(u128::from);
        let mut rng = Self { state: 0, increment: (((c << 64) | d) << 1) | 1, spare: None };
        rng.step();
        rng.state = rng.state.wrapping_add((a << 64) | b);
        rng.step();
        rng
    }

    fn step(&mut self) {
        self.state = self.state.wrapping_mul(MULTIPLIER).wrapping_add(self.increment);
    }

    fn next_u64(&mut self) -> u64 {
        self.step();
        let folded = (self.state >> 64) as u64 ^ self.state as u64;
        folded.rotate_right((self.state >> 122) as u32)
    }

    fn next_u32(&mut self) -> u32 {
        if let Some(spare) = self.spare.take() {
            return spare;
        }
        let drawn = self.next_u64();
        self.spare = Some((drawn >> 32) as u32);
        drawn as u32
    }

    /// A double in [0, 1).
    pub fn random(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// An integer in 0..n (Lemire's method, as NumPy draws ranges below 2^32).
    pub fn below(&mut self, n: u32) -> u32 {
        if n <= 1 {
            return 0;
        }
        let threshold = n.wrapping_neg() % n;
        loop {
            let product = u64::from(self.next_u32()) * u64::from(n);
            if product as u32 >= threshold {
                return (product >> 32) as u32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_of_one_draws_nothing() {
        let (mut a, mut b) = (Rng::new(7), Rng::new(7));
        assert_eq!(a.below(1), 0);
        assert_eq!(a.random(), b.random());
    }
}
