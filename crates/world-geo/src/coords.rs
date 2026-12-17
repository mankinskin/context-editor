//! Authoritative fixed-point coordinates, velocities, and binary angles.

use core::ops::{Add, AddAssign, Neg, Sub, SubAssign};
use serde::{Deserialize, Serialize};

use crate::fixed_math::{self, atan2_bam16, isqrt_u128, normalize_to_q15};

/// 16-bit Binary Angle Measurement (`0..65536` maps linearly to `[0, 2π)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub struct Bam16(pub u16);

impl Bam16 {
    pub const ZERO: Self = Self(0);
    pub const QUARTER_TURN: Self = Self(16_384);
    pub const HALF_TURN: Self = Self(32_768);
    pub const THREE_QUARTER_TURN: Self = Self(49_152);

    #[inline]
    pub const fn wrapping_add(self, rhs: Self) -> Self {
        Self(self.0.wrapping_add(rhs.0))
    }

    #[inline]
    pub const fn wrapping_sub(self, rhs: Self) -> Self {
        Self(self.0.wrapping_sub(rhs.0))
    }

    /// Shortest signed angular delta (`rhs - self`) in `[-32768, 32767]`.
    #[inline]
    pub const fn signed_delta(self, rhs: Self) -> i16 {
        rhs.0.wrapping_sub(self.0) as i16
    }

    /// Read-only conversion to radians (`f32`) for presentation/GPU rendering only.
    #[inline]
    pub fn to_radians_f32(self) -> f32 {
        (self.0 as f32) * (core::f32::consts::TAU / 65_536.0)
    }

    /// Read-only conversion from radians (`f32`) for UI/input bridging only.
    #[inline]
    pub fn from_radians_f32(radians: f32) -> Self {
        let turns = radians.rem_euclid(core::f32::consts::TAU) / core::f32::consts::TAU;
        Self((turns * 65_536.0) as u16)
    }
}

impl Add for Bam16 {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self::Output {
        self.wrapping_add(rhs)
    }
}

impl Sub for Bam16 {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self::Output {
        self.wrapping_sub(rhs)
    }
}

/// Authoritative `i64` fixed-point 3D world position (`1 unit = 1/1024 m ≈ 0.98 mm`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub struct WorldPos {
    pub x: i64,
    pub y: i64,
    pub z: i64,
}

impl WorldPos {
    pub const ZERO: Self = Self { x: 0, y: 0, z: 0 };

    #[inline]
    pub const fn new(x: i64, y: i64, z: i64) -> Self {
        Self { x, y, z }
    }

    /// Exact integer-meter constructor (`m * 1024`).
    #[inline]
    pub const fn from_whole_meters(x_m: i64, y_m: i64, z_m: i64) -> Self {
        Self {
            x: x_m * fixed_math::FIXED_SCALE,
            y: y_m * fixed_math::FIXED_SCALE,
            z: z_m * fixed_math::FIXED_SCALE,
        }
    }

    /// Read-only presentation helper: construct from `f64` meters.
    #[inline]
    pub fn from_meters(x: f64, y: f64, z: f64) -> Self {
        let s = fixed_math::FIXED_SCALE as f64;
        Self {
            x: (x * s).round() as i64,
            y: (y * s).round() as i64,
            z: (z * s).round() as i64,
        }
    }

    /// Read-only presentation helper: convert to `f64` meters.
    #[inline]
    pub fn to_meters_f64(self) -> [f64; 3] {
        let inv = 1.0 / (fixed_math::FIXED_SCALE as f64);
        [self.x as f64 * inv, self.y as f64 * inv, self.z as f64 * inv]
    }

    /// Read-only presentation helper: camera-relative floating-origin `f32` meters.
    #[inline]
    pub fn relative_to_f32(self, origin: WorldPos) -> [f32; 3] {
        let inv = 1.0 / (fixed_math::FIXED_SCALE as f64);
        [
            ((self.x - origin.x) as f64 * inv) as f32,
            ((self.y - origin.y) as f64 * inv) as f32,
            ((self.z - origin.z) as f64 * inv) as f32,
        ]
    }

    /// Exact squared distance in fixed-point units squared (`u128`, overflow-safe at Earth scale).
    #[inline]
    pub const fn distance_sq_u128(self, other: Self) -> u128 {
        let dx = self.x.abs_diff(other.x) as u128;
        let dy = self.y.abs_diff(other.y) as u128;
        let dz = self.z.abs_diff(other.z) as u128;
        dx * dx + dy * dy + dz * dz
    }

    /// Exact integer floor distance in fixed-point units (`1/1024 m`).
    #[inline]
    pub const fn distance_fp(self, other: Self) -> u64 {
        isqrt_u128(self.distance_sq_u128(other))
    }

    /// Exact squared horizontal `(X, Z)` distance in fixed-point units squared.
    #[inline]
    pub const fn distance_xz_sq_u128(self, other: Self) -> u128 {
        let dx = self.x.abs_diff(other.x) as u128;
        let dz = self.z.abs_diff(other.z) as u128;
        dx * dx + dz * dz
    }

    /// Exact integer floor horizontal `(X, Z)` distance in fixed-point units.
    #[inline]
    pub const fn distance_xz_fp(self, other: Self) -> u64 {
        isqrt_u128(self.distance_xz_sq_u128(other))
    }

    /// Unit Q15 direction vector from `self` toward `other`.
    #[inline]
    pub const fn dir_to_q15(self, other: Self) -> [i16; 3] {
        normalize_to_q15([
            other.x.saturating_sub(self.x),
            other.y.saturating_sub(self.y),
            other.z.saturating_sub(self.z),
        ])
    }

    /// Horizontal `(X, Z)` yaw angle from `self` toward `other`.
    #[inline]
    pub const fn yaw_to(self, other: Self) -> Bam16 {
        atan2_bam16(other.z.saturating_sub(self.z), other.x.saturating_sub(self.x))
    }
}

impl Add for WorldPos {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self::Output {
        Self {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
            z: self.z + rhs.z,
        }
    }
}

impl Sub for WorldPos {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self::Output {
        Self {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
            z: self.z - rhs.z,
        }
    }
}

impl AddAssign for WorldPos {
    #[inline]
    fn add_assign(&mut self, rhs: Self) {
        self.x += rhs.x;
        self.y += rhs.y;
        self.z += rhs.z;
    }
}

impl SubAssign for WorldPos {
    #[inline]
    fn sub_assign(&mut self, rhs: Self) {
        self.x -= rhs.x;
        self.y -= rhs.y;
        self.z -= rhs.z;
    }
}

impl Neg for WorldPos {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self::Output {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
        }
    }
}

/// Authoritative fixed-point velocity (`1/1024 m` per second).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub struct WorldVel {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl WorldVel {
    pub const ZERO: Self = Self { x: 0, y: 0, z: 0 };

    #[inline]
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub const fn speed_sq_u64(self) -> u64 {
        let x = self.x.unsigned_abs() as u64;
        let y = self.y.unsigned_abs() as u64;
        let z = self.z.unsigned_abs() as u64;
        x * x + y * y + z * z
    }

    #[inline]
    pub const fn speed_fp(self) -> u32 {
        isqrt_u128(self.speed_sq_u64() as u128) as u32
    }
}

impl Add for WorldVel {
    type Output = Self;
    #[inline]
    fn add(self, rhs: Self) -> Self::Output {
        Self {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
            z: self.z + rhs.z,
        }
    }
}

impl Sub for WorldVel {
    type Output = Self;
    #[inline]
    fn sub(self, rhs: Self) -> Self::Output {
        Self {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
            z: self.z - rhs.z,
        }
    }
}

impl Neg for WorldVel {
    type Output = Self;
    #[inline]
    fn neg(self) -> Self::Output {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
        }
    }
}
