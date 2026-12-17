//! Deterministic platform-independent PRNG (`SplitMix64`) for lockstep simulation.

use serde::{
    Deserialize,
    Serialize,
};

#[inline]
const fn splitmix64_mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Deterministic 64-bit PRNG producing identical sequences across Native and `wasm32`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimRng {
    state: u64,
}

impl SimRng {
    pub const fn from_seed(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Derive an independent, deterministic per-sector, per-tick sub-PRNG stream.
    #[inline]
    pub const fn sector_rng(
        world_seed: u64,
        tick: u64,
        face: u8,
        gx: i32,
        gz: i32,
    ) -> Self {
        let s0 = splitmix64_mix(world_seed ^ 0x9E37_79B9_7F4A_7C15);
        let s1 = splitmix64_mix(s0 ^ tick.wrapping_mul(0xD1B5_4A32_D192_ED03));
        let sector_bits = ((face as u64) << 48)
            ^ (((gx as i64 as u64) & 0xFFFF_FFFF) << 16)
            ^ ((gz as i64 as u64) & 0xFFFF_FFFF);
        let s2 = splitmix64_mix(s1 ^ sector_bits ^ 0xA24B_AED4_963E_E407);
        Self { state: s2 }
    }

    #[inline]
    pub const fn state(&self) -> u64 {
        self.state
    }

    /// Generate the next deterministic `u64`.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        splitmix64_mix(self.state)
    }

    /// Generate a deterministic `u32`.
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    /// Generate a deterministic `i32` in `[min_inclusive, max_exclusive)`.
    ///
    /// Returns `min_inclusive` if `max_exclusive <= min_inclusive`.
    #[inline]
    pub fn range_i32(
        &mut self,
        min_inclusive: i32,
        max_exclusive: i32,
    ) -> i32 {
        if max_exclusive <= min_inclusive {
            return min_inclusive;
        }
        let span = (max_exclusive as i64 - min_inclusive as i64) as u64;
        let offset = (((self.next_u64() as u128) * (span as u128)) >> 64) as i64;
        (min_inclusive as i64 + offset) as i32
    }

    /// Deterministic Bernoulli trial with probability `prob_q8 / 256`.
    #[inline]
    pub fn chance_q8(
        &mut self,
        prob_q8: u8,
    ) -> bool {
        if prob_q8 == 0 {
            return false;
        }
        ((self.next_u64() >> 56) as u8) < prob_q8
    }

    /// Presentation/legacy helper only; do not use in authoritative sim state.
    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as u32) as f32 / ((1u32 << 24) as f32)
    }

    /// Presentation/legacy helper only; do not use in authoritative sim state.
    #[inline]
    pub fn range_f32(
        &mut self,
        min: f32,
        max: f32,
    ) -> f32 {
        min + (max - min) * self.next_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sector_rng_is_deterministic_and_independent() {
        let mut a1 = SimRng::sector_rng(12345, 100, 0, 3, -4);
        let mut a2 = SimRng::sector_rng(12345, 100, 0, 3, -4);
        assert_eq!(a1.next_u64(), a2.next_u64());
        assert_eq!(a1.next_u32(), a2.next_u32());

        let mut diff_seed = SimRng::sector_rng(12346, 100, 0, 3, -4);
        let mut diff_tick = SimRng::sector_rng(12345, 101, 0, 3, -4);
        let mut diff_face = SimRng::sector_rng(12345, 100, 1, 3, -4);
        let mut diff_gx = SimRng::sector_rng(12345, 100, 0, 4, -4);
        let mut diff_gz = SimRng::sector_rng(12345, 100, 0, 3, -3);

        let base = SimRng::sector_rng(12345, 100, 0, 3, -4).next_u64();
        assert_ne!(base, diff_seed.next_u64());
        assert_ne!(base, diff_tick.next_u64());
        assert_ne!(base, diff_face.next_u64());
        assert_ne!(base, diff_gx.next_u64());
        assert_ne!(base, diff_gz.next_u64());
    }

    #[test]
    fn range_i32_and_chance_q8_bounds() {
        let mut rng = SimRng::from_seed(999);
        for _ in 0..500 {
            let v = rng.range_i32(-10, 15);
            assert!((-10..15).contains(&v));
        }
        assert_eq!(rng.range_i32(7, 7), 7);
        assert_eq!(rng.range_i32(10, 5), 10);
        assert!(!rng.chance_q8(0));
    }
}
