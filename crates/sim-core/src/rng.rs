//! Deterministic platform-independent PRNG (`SplitMix64`) for lockstep simulation.

use serde::{
    Deserialize,
    Serialize,
};

/// Deterministic 64-bit PRNG producing identical sequences across Native and `wasm32`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimRng {
    state: u64,
}

impl SimRng {
    pub fn from_seed(seed: u64) -> Self {
        Self { state: seed }
    }

    #[inline]
    pub fn state(&self) -> u64 {
        self.state
    }

    /// Generate the next deterministic `u64`.
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Generate a deterministic `f32` in `[0.0, 1.0)`.
    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as u32) as f32 / ((1u32 << 24) as f32)
    }

    /// Generate a deterministic `f32` in `[min, max)`.
    #[inline]
    pub fn range_f32(
        &mut self,
        min: f32,
        max: f32,
    ) -> f32 {
        min + (max - min) * self.next_f32()
    }
}
