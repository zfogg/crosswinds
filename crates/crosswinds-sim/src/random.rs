//! Deterministic simulation randomness seeded from a UTF-8 string or nanosecond clock.

use std::{
    fmt,
    str::FromStr,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

/// Environment variable configuring the simulation random seed.
pub const RANDOM_SEED_ENV: &str = "CROSSWINDS_RANDOM_SEED";

/// Maximum number of UTF-8 glyphs (Unicode scalar values) accepted in a random seed string.
pub const MAX_RANDOM_SEED_GLYPHS: usize = 128;

const STRING_SEED_CONTEXT: &str = "crosswinds-sim random seed v1";
const NANOS_SEED_CONTEXT: &str = "crosswinds-sim nanosecond seed v1";
const SUBSEED_CONTEXT: &str = "crosswinds-sim subseed v1";

/// Errors produced when parsing or loading a simulation random seed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RandomSeedError {
    TooLong { glyphs: usize, max: usize },
    InvalidUnicode,
}

impl fmt::Display for RandomSeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::TooLong { glyphs, max } => {
                write!(
                    f,
                    "random seed must be at most {max} UTF-8 glyphs (got {glyphs})"
                )
            }
            Self::InvalidUnicode => write!(f, "{RANDOM_SEED_ENV} must be valid UTF-8"),
        }
    }
}

impl std::error::Error for RandomSeedError {}

/// Bounded label describing where a match's [`RandomSeed`] originated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RandomSeedSource {
    Explicit,
    Environment,
    SystemTime,
}

impl RandomSeedSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::Environment => "env",
            Self::SystemTime => "system_time",
        }
    }
}

/// Deterministic 64-bit simulation seed derived from a UTF-8 string, explicit integer,
/// or the computer's current nanosecond clock.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct RandomSeed(u64);

impl RandomSeed {
    /// Validate and hash a UTF-8 string (up to [`MAX_RANDOM_SEED_GLYPHS`] glyphs) into a seed.
    pub fn parse(input: &str) -> Result<Self, RandomSeedError> {
        let glyphs = input.chars().count();
        if glyphs > MAX_RANDOM_SEED_GLYPHS {
            return Err(RandomSeedError::TooLong {
                glyphs,
                max: MAX_RANDOM_SEED_GLYPHS,
            });
        }
        let digest = blake3::derive_key(STRING_SEED_CONTEXT, input.as_bytes());
        Ok(Self(u64::from_le_bytes(
            digest[..8].try_into().expect("blake3 key length"),
        )))
    }

    /// Construct a seed directly from a raw 64-bit value (e.g., network replication or replay).
    pub const fn from_u64(raw: u64) -> Self {
        Self(raw)
    }

    /// Hash a nanosecond Unix timestamp into a well-mixed seed.
    pub fn from_nanos(nanos: u128) -> Self {
        let digest = blake3::derive_key(NANOS_SEED_CONTEXT, &nanos.to_le_bytes());
        Self(u64::from_le_bytes(
            digest[..8].try_into().expect("blake3 key length"),
        ))
    }

    /// Initialize a seed from the computer's current nanosecond time.
    ///
    /// If two unseeded matches start within the same observable nanosecond tick,
    /// an internal tie-breaker counter prevents identical seeds.
    pub fn from_system_time() -> Self {
        static LAST_TICK: Mutex<(u128, u64)> = Mutex::new((0, 0));
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let sequence = {
            let mut guard = LAST_TICK
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if guard.0 == nanos {
                guard.1 = guard.1.wrapping_add(1);
                guard.1
            } else {
                *guard = (nanos, 0);
                0
            }
        };
        if sequence == 0 {
            Self::from_nanos(nanos)
        } else {
            let mut hasher = blake3::Hasher::new_derive_key(NANOS_SEED_CONTEXT);
            hasher.update(&nanos.to_le_bytes());
            hasher.update(&sequence.to_le_bytes());
            let hash = hasher.finalize();
            Self(u64::from_le_bytes(
                hash.as_bytes()[..8].try_into().expect("blake3 hash length"),
            ))
        }
    }

    /// Read and validate [`RANDOM_SEED_ENV`] from the current process environment, if set.
    pub fn from_env() -> Result<Option<Self>, RandomSeedError> {
        let Some(raw) = std::env::var_os(RANDOM_SEED_ENV) else {
            return Ok(None);
        };
        let value = raw
            .into_string()
            .map_err(|_| RandomSeedError::InvalidUnicode)?;
        Self::parse(&value).map(Some)
    }

    /// Resolve an explicitly configured seed from CLI input or [`RANDOM_SEED_ENV`].
    pub fn resolve_configured(
        cli_seed: Option<&str>,
    ) -> Result<Option<(Self, RandomSeedSource)>, RandomSeedError> {
        if let Some(value) = cli_seed {
            return Ok(Some((Self::parse(value)?, RandomSeedSource::Explicit)));
        }
        Ok(Self::from_env()?.map(|seed| (seed, RandomSeedSource::Environment)))
    }

    /// Resolve a seed from CLI input, [`RANDOM_SEED_ENV`], or the current nanosecond time.
    pub fn resolve(cli_seed: Option<&str>) -> Result<(Self, RandomSeedSource), RandomSeedError> {
        if let Some(configured) = Self::resolve_configured(cli_seed)? {
            return Ok(configured);
        }
        Ok((Self::from_system_time(), RandomSeedSource::SystemTime))
    }

    /// Default seed for a new match when no explicit seed was passed to a constructor:
    /// respects a valid [`RANDOM_SEED_ENV`], otherwise uses the current nanosecond time.
    pub fn default_for_match() -> Self {
        match Self::from_env() {
            Ok(Some(seed)) => seed,
            _ => Self::from_system_time(),
        }
    }

    /// Return the underlying 64-bit seed value.
    pub const fn as_u64(self) -> u64 {
        self.0
    }

    /// Derive a domain-separated child seed for an independent simulation subsystem
    /// (e.g., skills, minions, hero bots, or rematches).
    pub fn derive(self, domain: &str, salt: u64) -> Self {
        let mut hasher = blake3::Hasher::new_derive_key(SUBSEED_CONTEXT);
        hasher.update(&self.0.to_le_bytes());
        hasher.update(&(domain.len() as u64).to_le_bytes());
        hasher.update(domain.as_bytes());
        hasher.update(&salt.to_le_bytes());
        let hash = hasher.finalize();
        Self(u64::from_le_bytes(
            hash.as_bytes()[..8].try_into().expect("blake3 hash length"),
        ))
    }

    /// Create a deterministic [`SimRng`] initialized from this seed.
    pub fn rng(self) -> SimRng {
        SimRng::from_seed(self)
    }
}

impl From<u64> for RandomSeed {
    fn from(raw: u64) -> Self {
        Self::from_u64(raw)
    }
}

impl FromStr for RandomSeed {
    type Err = RandomSeedError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Deterministic Xoshiro256++ PRNG used by all `crosswinds-sim` randomness.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SimRng {
    seed: RandomSeed,
    state: [u64; 4],
}

impl SimRng {
    /// Initialize a deterministic generator from `seed`.
    pub fn from_seed(seed: RandomSeed) -> Self {
        let mut sm = seed.as_u64();
        let state = [
            splitmix64(&mut sm),
            splitmix64(&mut sm),
            splitmix64(&mut sm),
            splitmix64(&mut sm),
        ];
        debug_assert!(state.iter().any(|&word| word != 0));
        Self { seed, state }
    }

    /// Return the [`RandomSeed`] that initialized this generator.
    pub const fn seed(&self) -> RandomSeed {
        self.seed
    }

    /// Derive an independent deterministic child generator without advancing `self`.
    pub fn fork(&self, domain: &str, salt: u64) -> Self {
        self.seed.derive(domain, salt).rng()
    }

    /// Generate the next uniformly distributed `u64`.
    pub fn next_u64(&mut self) -> u64 {
        let result = self.state[0]
            .wrapping_add(self.state[3])
            .rotate_left(23)
            .wrapping_add(self.state[0]);
        let t = self.state[1] << 17;
        self.state[2] ^= self.state[0];
        self.state[3] ^= self.state[1];
        self.state[1] ^= self.state[2];
        self.state[0] ^= self.state[3];
        self.state[2] ^= t;
        self.state[3] = self.state[3].rotate_left(45);
        result
    }

    /// Generate the next uniformly distributed `u32`.
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    /// Generate a fair coin flip.
    pub fn next_bool(&mut self) -> bool {
        (self.next_u64() >> 63) != 0
    }

    /// Generate a uniform `f32` in `[0.0, 1.0)`.
    pub fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) * (1.0 / (1u32 << 24) as f32)
    }

    /// Generate a uniform `f64` in `[0.0, 1.0)`.
    pub fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / (1u64 << 53) as f64)
    }

    /// Return `true` with probability `probability` (clamped to `[0.0, 1.0]`).
    pub fn chance(&mut self, probability: f32) -> bool {
        if probability <= 0.0 || !probability.is_finite() {
            return false;
        }
        if probability >= 1.0 {
            return true;
        }
        self.next_f32() < probability
    }

    /// Generate an unbiased integer in `0..upper`.
    ///
    /// # Panics
    /// Panics if `upper == 0`.
    pub fn range_u64(&mut self, upper: u64) -> u64 {
        assert!(upper > 0, "SimRng::range_u64 upper bound must be non-zero");
        let threshold = upper.wrapping_neg() % upper;
        loop {
            let value = self.next_u64();
            if value >= threshold {
                return value % upper;
            }
        }
    }

    /// Generate an unbiased `u32` in `0..upper`.
    ///
    /// # Panics
    /// Panics if `upper == 0`.
    pub fn range_u32(&mut self, upper: u32) -> u32 {
        self.range_u64(u64::from(upper)) as u32
    }

    /// Generate an unbiased `usize` in `0..upper`.
    ///
    /// # Panics
    /// Panics if `upper == 0`.
    pub fn range_usize(&mut self, upper: usize) -> usize {
        self.range_u64(upper as u64) as usize
    }

    /// Generate an unbiased `i32` in `min..max_exclusive`.
    ///
    /// # Panics
    /// Panics if `min >= max_exclusive`.
    pub fn range_i32(&mut self, min: i32, max_exclusive: i32) -> i32 {
        assert!(
            min < max_exclusive,
            "SimRng::range_i32 requires min < max_exclusive"
        );
        let span = (i64::from(max_exclusive) - i64::from(min)) as u64;
        (i64::from(min) + self.range_u64(span) as i64) as i32
    }

    /// Generate a uniform `f32` in `[min, max)`.
    ///
    /// # Panics
    /// Panics if `min >= max` or either bound is non-finite.
    pub fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        assert!(
            min.is_finite() && max.is_finite() && min < max,
            "SimRng::range_f32 requires finite min < max"
        );
        min + self.next_f32() * (max - min)
    }

    /// Choose a uniformly random element from `items`, or `None` if empty.
    pub fn choose<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            return None;
        }
        Some(&items[self.range_usize(items.len())])
    }

    /// Shuffle `items` in place using Fisher-Yates.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.range_usize(i + 1);
            items.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_any_utf8_string_up_to_128_glyphs_deterministically() {
        let ascii = RandomSeed::parse("crosswinds-seed-42").unwrap();
        assert_eq!(ascii, RandomSeed::parse("crosswinds-seed-42").unwrap());
        assert_ne!(ascii, RandomSeed::parse("crosswinds-seed-43").unwrap());

        let empty = RandomSeed::parse("").unwrap();
        assert_eq!(empty, RandomSeed::parse("").unwrap());
        assert_ne!(empty, ascii);

        let exact_128_unicode = "🌪".repeat(MAX_RANDOM_SEED_GLYPHS);
        assert!(exact_128_unicode.len() > MAX_RANDOM_SEED_GLYPHS);
        assert_eq!(exact_128_unicode.chars().count(), MAX_RANDOM_SEED_GLYPHS);
        assert!(RandomSeed::parse(&exact_128_unicode).is_ok());

        let too_long = "🌪".repeat(MAX_RANDOM_SEED_GLYPHS + 1);
        assert_eq!(
            RandomSeed::parse(&too_long),
            Err(RandomSeedError::TooLong {
                glyphs: MAX_RANDOM_SEED_GLYPHS + 1,
                max: MAX_RANDOM_SEED_GLYPHS,
            })
        );
    }

    #[test]
    fn nanosecond_and_system_time_seeds_are_well_mixed_and_unique() {
        let a = RandomSeed::from_nanos(1_700_000_000_000_000_000);
        let b = RandomSeed::from_nanos(1_700_000_000_000_000_001);
        assert_ne!(a, b);
        assert_eq!(a, RandomSeed::from_nanos(1_700_000_000_000_000_000));

        let first = RandomSeed::from_system_time();
        let second = RandomSeed::from_system_time();
        assert_ne!(first, second);
    }

    #[test]
    fn sim_rng_is_deterministic_and_domain_separated() {
        let seed = RandomSeed::parse("gale-reach-🌬").unwrap();
        let mut rng_a = seed.rng();
        let mut rng_b = seed.rng();
        for _ in 0..64 {
            assert_eq!(rng_a.next_u64(), rng_b.next_u64());
        }

        let mut skills = seed.derive("skills", 0).rng();
        let mut minions = seed.derive("minions", 0).rng();
        let mut bot = seed.derive("bot", 0).rng();
        assert_ne!(skills.next_u64(), minions.next_u64());
        assert_ne!(skills.next_u64(), bot.next_u64());

        // Zero seed still yields a valid non-zero generator state.
        let mut zero_rng = RandomSeed::from_u64(0).rng();
        assert_ne!(zero_rng.next_u64(), 0);
    }

    #[test]
    fn sim_rng_helpers_respect_bounds_and_shuffle() {
        let mut rng = RandomSeed::parse("helpers").unwrap().rng();
        for _ in 0..256 {
            let f = rng.next_f32();
            assert!((0.0..1.0).contains(&f));
            let d = rng.next_f64();
            assert!((0.0..1.0).contains(&d));
            let ranged = rng.range_f32(-3.5, 2.5);
            assert!((-3.5..2.5).contains(&ranged));
            let i = rng.range_i32(-5, 5);
            assert!((-5..5).contains(&i));
            let u = rng.range_usize(7);
            assert!(u < 7);
        }
        assert!(!rng.chance(0.0));
        assert!(!rng.chance(-1.0));
        assert!(!rng.chance(f32::NAN));
        assert!(rng.chance(1.0));
        assert!(rng.chance(2.0));

        let mut items = [0, 1, 2, 3, 4, 5, 6, 7];
        rng.shuffle(&mut items);
        assert_ne!(items, [0, 1, 2, 3, 4, 5, 6, 7]);
        let mut sorted = items;
        sorted.sort();
        assert_eq!(sorted, [0, 1, 2, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn match_state_randomness_is_reproducible_for_same_utf8_seed_and_distinct_for_different_seeds()
    {
        let seed_a = RandomSeed::parse("gale-reach-seed-🌬").unwrap();
        let seed_b = RandomSeed::parse("gale-reach-seed-⚡").unwrap();
        let mut game_a1 = crate::MatchState::arena_with_seed(
            [crate::HeroId::Sable; 5],
            [crate::HeroId::Brann; 5],
            seed_a,
        );
        let mut game_a2 = crate::MatchState::arena_with_seed(
            [crate::HeroId::Sable; 5],
            [crate::HeroId::Brann; 5],
            seed_a,
        );
        let mut game_b = crate::MatchState::arena_with_seed(
            [crate::HeroId::Sable; 5],
            [crate::HeroId::Brann; 5],
            seed_b,
        );

        assert_eq!(game_a1.random_seed(), seed_a);
        assert_eq!(game_a1.arena_cover_seed(), Some(seed_a.as_u64()));
        assert_eq!(
            game_a1.terrain().cover_heights(),
            game_a2.terrain().cover_heights()
        );
        assert_ne!(
            game_a1.terrain().cover_heights(),
            game_b.terrain().cover_heights()
        );

        let rolls_a1: Vec<u64> = (0..16).map(|_| game_a1.rng().next_u64()).collect();
        let rolls_a2: Vec<u64> = (0..16).map(|_| game_a2.rng().next_u64()).collect();
        let rolls_b: Vec<u64> = (0..16).map(|_| game_b.rng().next_u64()).collect();
        assert_eq!(rolls_a1, rolls_a2);
        assert_ne!(rolls_a1, rolls_b);
    }
}
