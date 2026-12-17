//! Planetary and flat-map surface topology, local tangent frames,
//! cube-sphere sector mapping, and deterministic sector weather.

use serde::{Deserialize, Serialize};

use crate::coords::{Bam16, WorldPos};
use crate::fixed_math::{
    self, clamp_i32, isqrt_u128, normalize_to_q15, sin_cos_q15, FIXED_SCALE, Q15_ONE,
};
use crate::DEFAULT_SECTOR_SIZE_M;

const Q30_ONE: i64 = 1 << 30;

#[inline]
const fn scale_round_i128(c: i64, r: i64, len_i: i128, half: i128) -> i64 {
    let num = (c as i128) * (r as i128);
    let adjusted = if num >= 0 { num + half } else { num - half };
    (adjusted / len_i) as i64
}

/// Planetary or flat-map surface topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SurfaceTopology {
    /// Bounded or open-world flat plane (`normal_up = (0, 1, 0)`).
    FlatPlane,
    /// Earth-scale 6-face pole-free cube-sphere (`radius_mm` in millimeters, e.g. `6_371_000_000`).
    CubeSpherePlanet { radius_mm: i64 },
}

impl Default for SurfaceTopology {
    fn default() -> Self {
        Self::FlatPlane
    }
}

impl SurfaceTopology {
    /// Earth-scale cube-sphere topology (`R = 6,371,000 m = 6,371,000,000 mm`).
    pub const EARTH_RADIUS_MM: i64 = 6_371_000_000;

    /// Returns the planetary radius in fixed-point world units (`1/1024 m`), or `0` for `FlatPlane`.
    #[inline]
    pub const fn radius_fp(self) -> i64 {
        match self {
            Self::FlatPlane => 0,
            Self::CubeSpherePlanet { radius_mm } => {
                ((radius_mm as i128 * FIXED_SCALE as i128) / 1000) as i64
            }
        }
    }

    /// Radially projects `pos` onto the reference surface (`y = 0` for `FlatPlane`,
    /// sphere surface `|p| = radius_fp` for `CubeSpherePlanet` with `< 1` unit error).
    #[inline]
    pub const fn project_to_surface(self, pos: WorldPos) -> WorldPos {
        match self {
            Self::FlatPlane => WorldPos::new(pos.x, 0, pos.z),
            Self::CubeSpherePlanet { .. } => {
                let r = self.radius_fp();
                if r <= 0 {
                    return WorldPos::ZERO;
                }
                let x2 = (pos.x as i128).unsigned_abs();
                let y2 = (pos.y as i128).unsigned_abs();
                let z2 = (pos.z as i128).unsigned_abs();
                let len = isqrt_u128(x2 * x2 + y2 * y2 + z2 * z2);
                if len == 0 {
                    return WorldPos::new(0, r, 0);
                }
                let len_i = len as i128;
                let half = len_i / 2;
                WorldPos::new(
                    scale_round_i128(pos.x, r, len_i, half),
                    scale_round_i128(pos.y, r, len_i, half),
                    scale_round_i128(pos.z, r, len_i, half),
                )
            }
        }
    }

    /// Computes the local orthonormal [`SurfaceFrame`] (Q15) at `pos`.
    #[inline]
    pub const fn surface_frame(self, pos: WorldPos) -> SurfaceFrame {
        match self {
            Self::FlatPlane => SurfaceFrame {
                pos: WorldPos::new(pos.x, 0, pos.z),
                normal_up_q15: [0, Q15_ONE as i16, 0],
                tangent_east_q15: [Q15_ONE as i16, 0, 0],
            },
            Self::CubeSpherePlanet { .. } => {
                let surface_pos = self.project_to_surface(pos);
                let normal_up_q15 = normalize_to_q15([surface_pos.x, surface_pos.y, surface_pos.z]);
                // Planetary east: world_north (0, 1, 0) x normal = (nz, 0, -nx).
                let horiz = surface_pos.x.abs().saturating_add(surface_pos.z.abs());
                let tangent_east_q15 = if horiz < 64 {
                    [Q15_ONE as i16, 0, 0]
                } else {
                    normalize_to_q15([surface_pos.z, 0, -surface_pos.x])
                };
                SurfaceFrame {
                    pos: surface_pos,
                    normal_up_q15,
                    tangent_east_q15,
                }
            }
        }
    }

    /// Maps a [`WorldPos`] to its owning [`SectorId`].
    #[inline]
    pub const fn sector_id_of(self, pos: WorldPos, sector_size_fp: i64) -> SectorId {
        let size = if sector_size_fp > 0 {
            sector_size_fp
        } else {
            DEFAULT_SECTOR_SIZE_M * FIXED_SCALE
        };
        match self {
            Self::FlatPlane => SectorId {
                face: 0,
                gx: pos.x.div_euclid(size) as i32,
                gz: pos.z.div_euclid(size) as i32,
            },
            Self::CubeSpherePlanet { .. } => {
                let (face, u_q30, v_q30) = world_pos_to_cube_face_uv(pos);
                let raw_half = self.radius_fp() / size;
                let half_face_sectors = if raw_half > 1 { raw_half } else { 1 };
                let gx = ((u_q30 as i128 * half_face_sectors as i128) >> 30) as i32;
                let gz = ((v_q30 as i128 * half_face_sectors as i128) >> 30) as i32;
                SectorId { face, gx, gz }
            }
        }
    }

    /// Returns the approximate center [`WorldPos`] of `sector` on this topology.
    #[inline]
    pub const fn sector_center(self, sector: SectorId, sector_size_fp: i64) -> WorldPos {
        let size = if sector_size_fp > 0 {
            sector_size_fp
        } else {
            DEFAULT_SECTOR_SIZE_M * FIXED_SCALE
        };
        match self {
            Self::FlatPlane => WorldPos::new(
                (sector.gx as i64) * size + size / 2,
                0,
                (sector.gz as i64) * size + size / 2,
            ),
            Self::CubeSpherePlanet { .. } => {
                let raw_half = self.radius_fp() / size;
                let half_face_sectors = if raw_half > 1 { raw_half } else { 1 };
                let u_q30 = (((sector.gx as i128 * 2 + 1) * Q30_ONE as i128)
                    / (half_face_sectors as i128 * 2)) as i64;
                let v_q30 = (((sector.gz as i128 * 2 + 1) * Q30_ONE as i128)
                    / (half_face_sectors as i128 * 2)) as i64;
                let cube_pt = cube_face_uv_to_dir(sector.face, u_q30, v_q30);
                self.project_to_surface(cube_pt)
            }
        }
    }
}

/// Projects any 3D [`WorldPos`] onto cube-sphere `(face: 0..6, u_q30, v_q30)` where `u, v in [-Q30_ONE, Q30_ONE]`.
#[inline]
pub const fn world_pos_to_cube_face_uv(pos: WorldPos) -> (u8, i64, i64) {
    let ax = pos.x.unsigned_abs();
    let ay = pos.y.unsigned_abs();
    let az = pos.z.unsigned_abs();

    if ax == 0 && ay == 0 && az == 0 {
        return (2, 0, 0); // +Y pole default
    }

    let (face, u_num, v_num, denom) = if ax >= ay && ax >= az {
        if pos.x >= 0 {
            (0u8, -pos.z, pos.y, ax as i128)
        } else {
            (1u8, pos.z, pos.y, ax as i128)
        }
    } else if ay >= ax && ay >= az {
        if pos.y >= 0 {
            (2u8, pos.x, -pos.z, ay as i128)
        } else {
            (3u8, pos.x, pos.z, ay as i128)
        }
    } else if pos.z >= 0 {
        (4u8, pos.x, pos.y, az as i128)
    } else {
        (5u8, -pos.x, pos.y, az as i128)
    };

    let u_q30 = (((u_num as i128) * (Q30_ONE as i128)) / denom) as i64;
    let v_q30 = (((v_num as i128) * (Q30_ONE as i128)) / denom) as i64;
    (face, u_q30, v_q30)
}

/// Maps cube-sphere `(face: 0..6, u_q30, v_q30)` back to an unnormalized [`WorldPos`] on the cube.
#[inline]
pub const fn cube_face_uv_to_dir(face: u8, u_q30: i64, v_q30: i64) -> WorldPos {
    match face {
        0 => WorldPos::new(Q30_ONE, v_q30, -u_q30),
        1 => WorldPos::new(-Q30_ONE, v_q30, u_q30),
        2 => WorldPos::new(u_q30, Q30_ONE, -v_q30),
        3 => WorldPos::new(u_q30, -Q30_ONE, v_q30),
        4 => WorldPos::new(u_q30, v_q30, Q30_ONE),
        _ => WorldPos::new(-u_q30, v_q30, -Q30_ONE),
    }
}

/// Local tangent frame at a sampled world surface point (Q15 unit vectors).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SurfaceFrame {
    pub pos: WorldPos,
    pub normal_up_q15: [i16; 3],
    pub tangent_east_q15: [i16; 3],
}

impl Default for SurfaceFrame {
    fn default() -> Self {
        Self {
            pos: WorldPos::ZERO,
            normal_up_q15: [0, Q15_ONE as i16, 0],
            tangent_east_q15: [Q15_ONE as i16, 0, 0],
        }
    }
}

impl SurfaceFrame {
    /// Computes the local north tangent vector (`normal_up × tangent_east`) in Q15.
    #[inline]
    pub const fn tangent_north_q15(&self) -> [i16; 3] {
        let n = [
            self.normal_up_q15[0] as i64,
            self.normal_up_q15[1] as i64,
            self.normal_up_q15[2] as i64,
        ];
        let e = [
            self.tangent_east_q15[0] as i64,
            self.tangent_east_q15[1] as i64,
            self.tangent_east_q15[2] as i64,
        ];
        let c = fixed_math::cross3_i128(n, e);
        normalize_to_q15([c[0] as i64, c[1] as i64, c[2] as i64])
    }
}

/// Deterministic coarse planetary/flat sector identifier (`64 m × 64 m` default on `FlatPlane`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub struct SectorId {
    /// Cube-sphere face index (`0..6`; always `0` on `FlatPlane`).
    pub face: u8,
    pub gx: i32,
    pub gz: i32,
}

impl SectorId {
    #[inline]
    pub const fn new(face: u8, gx: i32, gz: i32) -> Self {
        Self { face, gx, gz }
    }
}

/// Deterministic coarse per-sector weather state driving scent, wind-sway, rain, and warmth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct SectorWeather {
    pub wind_dir_bam: Bam16,
    /// Wind speed in Q8 meters/second (`256 = 1.0 m/s`).
    pub wind_speed_q8: u16,
    /// Precipitation intensity (`0 = dry`, `255 = storm`).
    pub precipitation_q8: u8,
    /// Valley/surface fog density (`0 = clear`, `255 = dense`).
    pub fog_density_q8: u8,
    /// Ambient temperature in Q8 degrees Celsius (`256 = 1.0 °C`).
    pub ambient_temp_c_q8: i16,
}

#[inline]
const fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Pure integer calculation of deterministic [`SectorWeather`] from world seed, tick,
/// sector coordinates, diurnal solar Q15 (`0..=32767`), and seasonal ambient temperature (Q8 °C).
pub const fn compute_sector_weather(
    world_seed: u64,
    tick: u64,
    sector: SectorId,
    diurnal_solar_q15: i16,
    base_temp_c_q8: i16,
) -> SectorWeather {
    // Weather evolves in 200-tick (~10 s) macro windows while remaining spatially coherent.
    let weather_epoch = tick / 200;
    let sector_mix = ((sector.face as u64) << 48)
        ^ (((sector.gx as i64 as u64) & 0xFFFF_FFFF) << 16)
        ^ ((sector.gz as i64 as u64) & 0xFFFF_FFFF);
    let h0 = splitmix64(world_seed ^ weather_epoch.wrapping_mul(0xD1B5_4A32_D192_ED03) ^ sector_mix);
    let h1 = splitmix64(h0 ^ 0xA24B_AED4_963E_E407);

    // Smooth global prevailing wind + local sector gust perturbation.
    let global_wind_h = splitmix64(world_seed ^ weather_epoch.wrapping_mul(0x94D0_49BB_1331_11EB));
    let base_dir = (global_wind_h & 0xFFFF) as u16;
    let local_offset = (((h0 & 0x0FFF) as i32) - 2048) as i16;
    let wind_dir_bam = Bam16(base_dir.wrapping_add(local_offset as u16));

    // Wind speed in Q8 m/s: 1.0 m/s (256) to 9.0 m/s (2304).
    let wind_speed_q8 = 256 + ((h0 >> 16) % 2049) as u16;

    // Precipitation: dry ~70% of the time, light-to-storm ~30%.
    let precip_roll = (h1 & 0xFF) as u8;
    let precipitation_q8 = if precip_roll < 178 {
        0
    } else {
        (((precip_roll - 178) as u16 * 255) / 77) as u8
    };

    // Morning/night fog when solar is low and wind is calm.
    let cool_factor = if diurnal_solar_q15 < 8192 {
        (8192 - diurnal_solar_q15 as i32) >> 6
    } else {
        0
    };
    let fog_raw = ((h1 >> 8) & 0x7F) as i32 + cool_factor - (wind_speed_q8 as i32 >> 4);
    let fog_density_q8 = clamp_i32(fog_raw, 0, 255) as u8;

    // Slight cooling during precipitation and local microclimate variation (±2 °C).
    let local_temp_delta = (((h1 >> 16) & 0x3FF) as i32) - 512;
    let rain_cooling = (precipitation_q8 as i32) * 2;
    let (_, cos_wind) = sin_cos_q15(wind_dir_bam);
    let wind_chill = (cos_wind as i32) >> 8;
    let temp = clamp_i32(
        base_temp_c_q8 as i32 + local_temp_delta - rain_cooling + wind_chill,
        i16::MIN as i32,
        i16::MAX as i32,
    ) as i16;

    SectorWeather {
        wind_dir_bam,
        wind_speed_q8,
        precipitation_q8,
        fog_density_q8,
        ambient_temp_c_q8: temp,
    }
}
