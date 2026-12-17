//! Deterministic fixed-point math (`1/1024 m`), exact `u128` square root,
//! quarter-wave `sin_cos_q15` LUT, and octant `atan2_bam16` LUT.
//!
//! Zero host `std` floating-point transcendentals are used anywhere in this module.

use crate::coords::Bam16;

/// World coordinate fixed-point scale (`1024` units = `1.0 m`).
pub const FIXED_SCALE: i64 = 1024;
/// Shift corresponding to [`FIXED_SCALE`] (`1 << 10`).
pub const FIXED_SHIFT: u32 = 10;
/// Q15 unit constant (`1.0 ≈ 32767 / 32767`).
pub const Q15_ONE: i32 = 32_767;
/// Q8 unit constant (`1.0 = 256`).
pub const Q8_ONE: u16 = 256;

/// 257-entry quarter-wave sine LUT (`0..=π/2` in 256 intervals) scaled to Q15 (`32767`).
#[rustfmt::skip]
const SIN_Q15_LUT: [i16; 257] = [
        0,   201,   402,   603,   804,  1005,  1206,  1407,  1608,  1809,  2009,  2210,  2410,  2611,  2811,  3012,
     3212,  3412,  3612,  3811,  4011,  4210,  4410,  4609,  4808,  5007,  5205,  5404,  5602,  5800,  5998,  6195,
     6393,  6590,  6786,  6983,  7179,  7375,  7571,  7767,  7962,  8157,  8351,  8545,  8739,  8933,  9126,  9319,
     9512,  9704,  9896, 10087, 10278, 10469, 10659, 10849, 11039, 11228, 11417, 11605, 11793, 11980, 12167, 12353,
    12539, 12725, 12910, 13094, 13279, 13462, 13645, 13828, 14010, 14191, 14372, 14553, 14732, 14912, 15090, 15269,
    15446, 15623, 15800, 15976, 16151, 16325, 16499, 16673, 16846, 17018, 17189, 17360, 17530, 17700, 17869, 18037,
    18204, 18371, 18537, 18703, 18868, 19032, 19195, 19357, 19519, 19680, 19841, 20000, 20159, 20317, 20475, 20631,
    20787, 20942, 21096, 21250, 21403, 21554, 21705, 21856, 22005, 22154, 22301, 22448, 22594, 22739, 22884, 23027,
    23170, 23311, 23452, 23592, 23731, 23870, 24007, 24143, 24279, 24413, 24547, 24680, 24811, 24942, 25072, 25201,
    25329, 25456, 25582, 25708, 25832, 25955, 26077, 26198, 26319, 26438, 26556, 26674, 26790, 26905, 27019, 27133,
    27245, 27356, 27466, 27575, 27683, 27790, 27896, 28001, 28105, 28208, 28310, 28411, 28510, 28609, 28706, 28803,
    28898, 28992, 29085, 29177, 29268, 29358, 29447, 29534, 29621, 29706, 29791, 29874, 29956, 30037, 30117, 30195,
    30273, 30349, 30424, 30498, 30571, 30643, 30714, 30783, 30852, 30919, 30985, 31050, 31113, 31176, 31237, 31297,
    31356, 31414, 31470, 31526, 31580, 31633, 31685, 31736, 31785, 31833, 31880, 31926, 31971, 32014, 32057, 32098,
    32137, 32176, 32213, 32250, 32285, 32318, 32351, 32382, 32412, 32441, 32469, 32495, 32521, 32545, 32567, 32589,
    32609, 32628, 32646, 32663, 32678, 32692, 32705, 32717, 32728, 32737, 32745, 32752, 32757, 32761, 32765, 32766,
    32767,
];

/// 257-entry first-octant `atan(t / 256)` LUT returning [`Bam16`] units in `0..=8192`.
#[rustfmt::skip]
const ATAN_OCTANT_LUT: [u16; 257] = [
        0,    41,    81,   122,   163,   204,   244,   285,   326,   367,   407,   448,   489,   529,   570,   610,
      651,   692,   732,   773,   813,   854,   894,   935,   975,  1015,  1056,  1096,  1136,  1177,  1217,  1257,
     1297,  1337,  1377,  1417,  1457,  1497,  1537,  1577,  1617,  1656,  1696,  1736,  1775,  1815,  1854,  1894,
     1933,  1973,  2012,  2051,  2090,  2129,  2168,  2207,  2246,  2285,  2324,  2363,  2401,  2440,  2478,  2517,
     2555,  2594,  2632,  2670,  2708,  2746,  2784,  2822,  2860,  2897,  2935,  2973,  3010,  3047,  3085,  3122,
     3159,  3196,  3233,  3270,  3307,  3344,  3380,  3417,  3453,  3490,  3526,  3562,  3599,  3635,  3670,  3706,
     3742,  3778,  3813,  3849,  3884,  3920,  3955,  3990,  4025,  4060,  4095,  4129,  4164,  4199,  4233,  4267,
     4302,  4336,  4370,  4404,  4438,  4471,  4505,  4539,  4572,  4605,  4639,  4672,  4705,  4738,  4771,  4803,
     4836,  4869,  4901,  4933,  4966,  4998,  5030,  5062,  5094,  5125,  5157,  5188,  5220,  5251,  5282,  5313,
     5344,  5375,  5406,  5437,  5467,  5498,  5528,  5559,  5589,  5619,  5649,  5679,  5708,  5738,  5768,  5797,
     5826,  5856,  5885,  5914,  5943,  5972,  6000,  6029,  6058,  6086,  6114,  6142,  6171,  6199,  6227,  6254,
     6282,  6310,  6337,  6365,  6392,  6419,  6446,  6473,  6500,  6527,  6554,  6580,  6607,  6633,  6660,  6686,
     6712,  6738,  6764,  6790,  6815,  6841,  6867,  6892,  6917,  6943,  6968,  6993,  7018,  7043,  7068,  7092,
     7117,  7141,  7166,  7190,  7214,  7238,  7262,  7286,  7310,  7334,  7358,  7381,  7405,  7428,  7451,  7475,
     7498,  7521,  7544,  7566,  7589,  7612,  7635,  7657,  7679,  7702,  7724,  7746,  7768,  7790,  7812,  7834,
     7856,  7877,  7899,  7920,  7942,  7963,  7984,  8005,  8026,  8047,  8068,  8089,  8110,  8131,  8151,  8172,
     8192,
];

/// Exact integer floor square root (`isqrt`) for `u128`.
///
/// The square root of any `u128` fits in `u64` (`isqrt(u128::MAX) == u64::MAX`).
#[inline]
pub const fn isqrt_u128(n: u128) -> u64 {
    if n < 2 {
        return n as u64;
    }
    let mut x0 = 1u128 << ((128 - n.leading_zeros()).div_ceil(2));
    loop {
        let x1 = (x0 + n / x0) >> 1;
        if x1 >= x0 {
            return x0 as u64;
        }
        x0 = x1;
    }
}

/// Evaluate quarter-wave sine in `[0, 16384]` BAM16 units via linear interpolation.
#[inline]
const fn sin_quarter_q15(within: u16) -> i16 {
    if within >= 16_384 {
        return SIN_Q15_LUT[256];
    }
    let idx = (within >> 6) as usize;
    let frac = (within & 63) as i32;
    let a = SIN_Q15_LUT[idx] as i32;
    let b = SIN_Q15_LUT[idx + 1] as i32;
    (a + (((b - a) * frac + 32) >> 6)) as i16
}

/// Deterministic quarter-wave LUT `(sin, cos)` in Q15 (`-32767..=32767`) for a [`Bam16`] angle.
///
/// Exact at all 4 cardinal angles (`0`, `16384`, `32768`, `49152`), with max error `<= 2` LSB.
#[inline]
pub const fn sin_cos_q15(angle: Bam16) -> (i16, i16) {
    let quadrant = angle.0 >> 14;
    let within = angle.0 & 0x3FFF;
    let s = sin_quarter_q15(within);
    let c = sin_quarter_q15(16_384 - within);
    match quadrant {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// Deterministic fixed-point `atan2(dy, dx)` returning [`Bam16`].
///
/// Overflow-safe for full `i64` range (including `i64::MIN`).
#[inline]
pub const fn atan2_bam16(dy: i64, dx: i64) -> Bam16 {
    if dx == 0 && dy == 0 {
        return Bam16(0);
    }
    let ax = dx.unsigned_abs();
    let ay = dy.unsigned_abs();
    let (major, minor) = if ax >= ay { (ax, ay) } else { (ay, ax) };

    // Ratio in Q12 (`0..=4096`).
    let ratio_q12 = ((minor as u128 * 4096) / (major as u128)) as u32;
    let idx = (ratio_q12 >> 4) as usize;
    let frac = (ratio_q12 & 15) as u32;
    let octant = if idx >= 256 {
        ATAN_OCTANT_LUT[256] as u32
    } else {
        let a = ATAN_OCTANT_LUT[idx] as u32;
        let b = ATAN_OCTANT_LUT[idx + 1] as u32;
        a + (((b - a) * frac + 8) >> 4)
    };

    let q1 = if ax >= ay { octant } else { 16_384 - octant };
    let full = match (dx >= 0, dy >= 0) {
        (true, true) => q1,
        (false, true) => 32_768 - q1,
        (false, false) => 32_768 + q1,
        (true, false) => 65_536 - q1,
    };
    Bam16(full as u16)
}

#[inline]
pub const fn clamp_i64(v: i64, min: i64, max: i64) -> i64 {
    if v < min {
        min
    } else if v > max {
        max
    } else {
        v
    }
}

#[inline]
pub const fn clamp_i32(v: i32, min: i32, max: i32) -> i32 {
    if v < min {
        min
    } else if v > max {
        max
    } else {
        v
    }
}

/// Linear interpolation between `a` and `b` using `t_q15` in `0..=32767` (`i128` safe).
#[inline]
pub const fn lerp_i64_q15(a: i64, b: i64, t_q15: i32) -> i64 {
    let t = clamp_i32(t_q15, 0, Q15_ONE) as i128;
    let diff = (b as i128) - (a as i128);
    a + ((diff * t + (Q15_ONE as i128 / 2)) / (Q15_ONE as i128)) as i64
}

/// Linear interpolation between `a` and `b` using `t_q8` in `0..=256`.
#[inline]
pub const fn lerp_i32_q8(a: i32, b: i32, t_q8: u16) -> i32 {
    let t = if t_q8 > Q8_ONE { Q8_ONE } else { t_q8 } as i64;
    let diff = (b as i64) - (a as i64);
    a + ((diff * t + 128) >> 8) as i32
}

/// Overflow-safe 3D dot product in `i128`.
#[inline]
pub const fn dot3_i128(a: [i64; 3], b: [i64; 3]) -> i128 {
    (a[0] as i128) * (b[0] as i128)
        + (a[1] as i128) * (b[1] as i128)
        + (a[2] as i128) * (b[2] as i128)
}

/// Q15 dot product of two Q15 unit vectors, returning Q15 (`-32767..=32767`).
#[inline]
pub const fn dot3_q15(a: [i16; 3], b: [i16; 3]) -> i32 {
    let sum = (a[0] as i32) * (b[0] as i32)
        + (a[1] as i32) * (b[1] as i32)
        + (a[2] as i32) * (b[2] as i32);
    sum / Q15_ONE
}

/// Overflow-safe 3D cross product in `i128`.
#[inline]
pub const fn cross3_i128(a: [i64; 3], b: [i64; 3]) -> [i128; 3] {
    [
        (a[1] as i128) * (b[2] as i128) - (a[2] as i128) * (b[1] as i128),
        (a[2] as i128) * (b[0] as i128) - (a[0] as i128) * (b[2] as i128),
        (a[0] as i128) * (b[1] as i128) - (a[1] as i128) * (b[0] as i128),
    ]
}

/// Normalize an `i64` 3D vector to a Q15 unit vector (`[0, 0, 0]` if input is zero).
#[inline]
pub const fn normalize_to_q15(v: [i64; 3]) -> [i16; 3] {
    let x2 = (v[0] as i128).unsigned_abs();
    let y2 = (v[1] as i128).unsigned_abs();
    let z2 = (v[2] as i128).unsigned_abs();
    let len_sq = x2 * x2 + y2 * y2 + z2 * z2;
    let len = isqrt_u128(len_sq);
    if len == 0 {
        return [0, 0, 0];
    }
    let len_i = len as i128;
    let scale = Q15_ONE as i128;
    [
        clamp_i32((((v[0] as i128) * scale) / len_i) as i32, -Q15_ONE, Q15_ONE) as i16,
        clamp_i32((((v[1] as i128) * scale) / len_i) as i32, -Q15_ONE, Q15_ONE) as i16,
        clamp_i32((((v[2] as i128) * scale) / len_i) as i32, -Q15_ONE, Q15_ONE) as i16,
    ]
}
