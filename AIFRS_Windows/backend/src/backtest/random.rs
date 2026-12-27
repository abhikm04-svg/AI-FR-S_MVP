//! NumPy's `default_rng(seed)`: a `SeedSequence` feeding PCG64, with the two draws the
//! goal simulation uses. Reproduced bit for bit, so a run gives the Python numbers.

const INIT_A: u32 = 0x43b0_d7e5;
const MULT_A: u32 = 0x931e_8875;
const INIT_B: u32 = 0x8b51_f9dd;
const MULT_B: u32 = 0x58f3_8ded;
const MIX_MULT_L: u32 = 0xca01_f9dd;
const MIX_MULT_R: u32 = 0x4973_f715;
const POOL: usize = 4;
const PCG_MULTIPLIER: u128 = 0x2360_ed05_1fc6_5da4_4385_df64_9fcc_f645;

fn hashmix(mut value: u32, constant: &mut u32) -> u32 {
    value ^= *constant;
    *constant = constant.wrapping_mul(MULT_A);
    value = value.wrapping_mul(*constant);
    value ^ (value >> 16)
}

fn mix(x: u32, y: u32) -> u32 {
    let result = MIX_MULT_L
        .wrapping_mul(x)
        .wrapping_sub(MIX_MULT_R.wrapping_mul(y));
    result ^ (result >> 16)
}

/// `SeedSequence(seed).generate_state(4, uint64)` for a 32-bit seed.
fn seed_state(seed: u32) -> [u64; 4] {
    let mut pool = [0u32; POOL];
    let mut constant = INIT_A;
    for (i, slot) in pool.iter_mut().enumerate() {
        *slot = hashmix(if i == 0 { seed } else { 0 }, &mut constant);
    }
    for source in 0..POOL {
        for target in 0..POOL {
            if source != target {
                let hashed = hashmix(pool[source], &mut constant);
                pool[target] = mix(pool[target], hashed);
            }
        }
    }
    let mut constant = INIT_B;
    let words: [u32; 8] = std::array::from_fn(|i| {
        let mut value = pool[i % POOL] ^ constant;
        constant = constant.wrapping_mul(MULT_B);
        value = value.wrapping_mul(constant);
        value ^ (value >> 16)
    });
    std::array::from_fn(|i| u64::from(words[2 * i]) | (u64::from(words[2 * i + 1]) << 32))
}

pub struct Pcg64 {
    state: u128,
    increment: u128,
    spare: Option<u32>,
}

impl Pcg64 {
    pub fn new(seed: u32) -> Self {
        let words = seed_state(seed);
        let joined = |high: u64, low: u64| (u128::from(high) << 64) | u128::from(low);
        let mut rng = Self {
            state: 0,
            increment: (joined(words[2], words[3]) << 1) | 1,
            spare: None,
        };
        rng.step();
        rng.state = rng.state.wrapping_add(joined(words[0], words[1]));
        rng.step();
        rng
    }

    fn step(&mut self) {
        self.state = self
            .state
            .wrapping_mul(PCG_MULTIPLIER)
            .wrapping_add(self.increment);
    }

    fn next_u64(&mut self) -> u64 {
        self.step();
        let folded = (self.state >> 64) as u64 ^ self.state as u64;
        folded.rotate_right((self.state >> 122) as u32)
    }

    fn next_u32(&mut self) -> u32 {
        if let Some(high) = self.spare.take() {
            return high;
        }
        let value = self.next_u64();
        self.spare = Some((value >> 32) as u32);
        value as u32
    }

    /// `rng.random()`: a float in [0, 1).
    pub fn random(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }

    /// `rng.integers(0, n)` for `n` from 1 to 2^32 - 1 (Lemire's method, as NumPy uses it).
    pub fn integer_below(&mut self, n: u32) -> u32 {
        if n == 1 {
            return 0;
        }
        let mut product = u64::from(self.next_u32()) * u64::from(n);
        if (product as u32) < n {
            let threshold = n.wrapping_neg() % n;
            while (product as u32) < threshold {
                product = u64::from(self.next_u32()) * u64::from(n);
            }
        }
        (product >> 32) as u32
    }
}
