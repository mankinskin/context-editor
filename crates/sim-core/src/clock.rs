//! Deterministic simulation clock: Day/Night cycle, Year/Season cycle,
//! planetary insolation (`multipliers_at`), economic multipliers, and sun/sky lighting parameters.
//!
//! All authoritative cycle calculations use pure integer fixed-point math via
//! [`world_geo::fixed_math`] (zero host `f32` trigonometry or `powf`).

use glam::Vec3;
use serde::{
    Deserialize,
    Serialize,
};
use world_geo::fixed_math::{
    clamp_i32,
    dot3_q15,
    isqrt_u128,
    sin_cos_q15,
    Q15_ONE,
};
use world_geo::Bam16;

/// Default fixed simulation tick rate in Hz (50 ms per tick).
pub const DEFAULT_TICK_HZ: u32 = 20;
/// Default ticks per in-game 24-hour day (20 Hz × 120 s = 2,400 ticks/day).
pub const DEFAULT_TICKS_PER_DAY: u32 = 2_400;
/// Default in-game days per year (4 seasons × 4 days = 16 days/year).
pub const DEFAULT_DAYS_PER_YEAR: u32 = 16;

/// Peak northern summer phase offset (`0.35 * 65536 = 22938`).
const PEAK_SUMMER_BAM: Bam16 = Bam16(22_938);

/// Four-season annual cycle derived deterministically from [`SimClock::day_of_year`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Season {
    Spring = 0,
    Summer = 1,
    Autumn = 2,
    Winter = 3,
}

impl Season {
    pub fn label(self) -> &'static str {
        match self {
            Self::Spring => "Spring",
            Self::Summer => "Summer",
            Self::Autumn => "Autumn",
            Self::Winter => "Winter",
        }
    }

    #[inline]
    pub const fn from_year_bam(bam: Bam16) -> Self {
        match bam.0 >> 14 {
            0 => Self::Spring,
            1 => Self::Summer,
            2 => Self::Autumn,
            _ => Self::Winter,
        }
    }

    /// Presentation/legacy helper from `[0.0, 1.0)` year fraction.
    pub fn from_year_fraction(frac: f32) -> Self {
        let f = frac.rem_euclid(1.0);
        if f < 0.25 {
            Self::Spring
        } else if f < 0.50 {
            Self::Summer
        } else if f < 0.75 {
            Self::Autumn
        } else {
            Self::Winter
        }
    }
}

/// Economic multipliers driven directly by [`SimClock`] from tick 0.
///
/// Authoritative fields are integer Q15 / permille / Q8 values computed with zero `f32` ops.
/// The `*_mult` `f32` fields and `*_f32()` getters are read-only presentation mirrors kept
/// for UI/rendering bridges.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CycleMultipliers {
    /// Authoritative solar / daylight factor in Q15 (`0..=32767`).
    pub diurnal_solar_q15: i16,
    /// Authoritative baseline worker productivity in permille (`550..=1000`).
    pub diurnal_work_permille: u16,
    /// Authoritative replenishment / crop / forest regrowth in permille (`150..=1350`).
    pub seasonal_growth_permille: u16,
    /// Authoritative ambient temperature in Q8 degrees Celsius (`256 = 1.0 °C`).
    pub ambient_temp_c_q8: i16,

    /// Read-only presentation mirror of [`Self::diurnal_solar_q15`] in `[0.0, 1.0]`.
    pub diurnal_solar_mult: f32,
    /// Read-only presentation mirror of [`Self::diurnal_work_permille`] in `[0.55, 1.0]`.
    pub diurnal_work_mult: f32,
    /// Read-only presentation mirror of [`Self::seasonal_growth_permille`] in `[0.15, 1.35]`.
    pub seasonal_growth_mult: f32,
}

impl CycleMultipliers {
    #[inline]
    pub const fn from_authoritative(
        diurnal_solar_q15: i16,
        diurnal_work_permille: u16,
        seasonal_growth_permille: u16,
        ambient_temp_c_q8: i16,
    ) -> Self {
        Self {
            diurnal_solar_q15,
            diurnal_work_permille,
            seasonal_growth_permille,
            ambient_temp_c_q8,
            diurnal_solar_mult: (diurnal_solar_q15 as f32) / (Q15_ONE as f32),
            diurnal_work_mult: (diurnal_work_permille as f32) / 1000.0,
            seasonal_growth_mult: (seasonal_growth_permille as f32) / 1000.0,
        }
    }

    #[inline]
    pub fn diurnal_solar_f32(&self) -> f32 {
        (self.diurnal_solar_q15 as f32) / (Q15_ONE as f32)
    }

    #[inline]
    pub fn diurnal_work_f32(&self) -> f32 {
        (self.diurnal_work_permille as f32) / 1000.0
    }

    #[inline]
    pub fn seasonal_growth_f32(&self) -> f32 {
        (self.seasonal_growth_permille as f32) / 1000.0
    }
}

impl Default for CycleMultipliers {
    fn default() -> Self {
        Self::from_authoritative(Q15_ONE as i16, 1000, 1000, 18 * 256)
    }
}

/// Fixed-timestep deterministic simulation clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimClock {
    pub tick: u64,
    pub tick_hz: u32,
    pub ticks_per_day: u32,
    pub days_per_year: u32,
    /// Offset applied so tick 0 starts at mid-morning (default: 0.40 = 09:36).
    pub start_tick_offset: u64,
}

impl Default for SimClock {
    fn default() -> Self {
        Self {
            tick: 0,
            tick_hz: DEFAULT_TICK_HZ,
            ticks_per_day: DEFAULT_TICKS_PER_DAY,
            days_per_year: DEFAULT_DAYS_PER_YEAR,
            start_tick_offset: (DEFAULT_TICKS_PER_DAY as u64 * 4) / 10,
        }
    }
}

impl SimClock {
    pub fn new(
        tick_hz: u32,
        ticks_per_day: u32,
        days_per_year: u32,
    ) -> Self {
        let ticks_per_day = ticks_per_day.max(4);
        Self {
            tick: 0,
            tick_hz: tick_hz.max(1),
            ticks_per_day,
            days_per_year: days_per_year.max(4),
            start_tick_offset: (ticks_per_day as u64 * 4) / 10,
        }
    }

    /// Fixed simulation timestep in seconds (presentation/legacy helper).
    #[inline]
    pub fn dt_secs(&self) -> f32 {
        1.0 / (self.tick_hz.max(1) as f32)
    }

    /// Advance the clock by exactly one fixed tick.
    #[inline]
    pub fn advance(&mut self) {
        self.tick = self.tick.saturating_add(1);
    }

    /// Effective total ticks including initial time-of-day offset.
    #[inline]
    const fn calendar_ticks(&self) -> u64 {
        self.tick.saturating_add(self.start_tick_offset)
    }

    /// Authoritative time of day as [`Bam16`] (`0` = midnight, `16384` = 06:00, `32768` = noon).
    #[inline]
    pub const fn time_of_day_bam(&self) -> Bam16 {
        let tpd = if self.ticks_per_day > 0 {
            self.ticks_per_day as u128
        } else {
            1
        };
        let in_day = (self.calendar_ticks() as u128) % tpd;
        Bam16(((in_day * 65_536) / tpd) as u16)
    }

    /// Read-only presentation helper: normalized time of day in `[0.0, 1.0)`.
    pub fn time_of_day(&self) -> f32 {
        let tpd = self.ticks_per_day.max(1) as u64;
        (self.calendar_ticks() % tpd) as f32 / (tpd as f32)
    }

    /// Total elapsed days since calendar start.
    #[inline]
    pub const fn total_days(&self) -> u64 {
        let tpd = if self.ticks_per_day > 0 {
            self.ticks_per_day as u64
        } else {
            1
        };
        self.calendar_ticks() / tpd
    }

    /// Zero-based day within the current year (`0..days_per_year`).
    #[inline]
    pub const fn day_of_year(&self) -> u32 {
        let dpy = if self.days_per_year > 0 {
            self.days_per_year as u64
        } else {
            1
        };
        (self.total_days() % dpy) as u32
    }

    /// One-based year number (`1, 2, ...`).
    #[inline]
    pub const fn year(&self) -> u32 {
        let dpy = if self.days_per_year > 0 {
            self.days_per_year as u64
        } else {
            1
        };
        (self.total_days() / dpy) as u32 + 1
    }

    /// Authoritative progress through the current year as [`Bam16`].
    #[inline]
    pub const fn year_fraction_bam(&self) -> Bam16 {
        let tpd = if self.ticks_per_day > 0 {
            self.ticks_per_day as u128
        } else {
            1
        };
        let dpy = if self.days_per_year > 0 {
            self.days_per_year as u128
        } else {
            1
        };
        let ticks_per_year = dpy * tpd;
        let in_year = (self.calendar_ticks() as u128) % ticks_per_year;
        Bam16(((in_year * 65_536) / ticks_per_year) as u16)
    }

    /// Read-only presentation helper: normalized progress through the current year in `[0.0, 1.0)`.
    pub fn year_fraction(&self) -> f32 {
        let dpy = self.days_per_year.max(1) as f32;
        ((self.day_of_year() as f32) + self.time_of_day()) / dpy
    }

    /// Current season derived from [`Self::year_fraction_bam`].
    #[inline]
    pub const fn season(&self) -> Season {
        Season::from_year_bam(self.year_fraction_bam())
    }

    /// Jump the calendar time-of-day and/or day-of-year (preserving monotonic `tick`
    /// by adjusting `start_tick_offset`). Used by editor scrubbers and debug commands.
    pub fn set_calendar(
        &mut self,
        time_of_day: Option<f32>,
        day_of_year: Option<u32>,
    ) {
        let tpd = self.ticks_per_day.max(1) as u64;
        let dpy = self.days_per_year.max(1) as u64;

        let cur_year_zero = self.total_days() / dpy;
        let target_day = day_of_year
            .map(|d| (d as u64) % dpy)
            .unwrap_or_else(|| self.day_of_year() as u64);
        let target_tod = time_of_day
            .map(|t| t.rem_euclid(1.0))
            .unwrap_or_else(|| self.time_of_day());

        let target_tick_in_day = ((target_tod * (tpd as f32)).round() as u64).min(tpd - 1);
        let target_calendar = (cur_year_zero * dpy + target_day) * tpd + target_tick_in_day;

        // Keep `tick + start_tick_offset == target_calendar` (wrapping into next year if needed).
        let ticks_per_year = dpy * tpd;
        let mut adjusted = target_calendar;
        while adjusted < self.tick {
            adjusted = adjusted.saturating_add(ticks_per_year);
        }
        self.start_tick_offset = adjusted - self.tick;
    }

    /// Compute flat-plane economic multipliers using pure integer LUT math.
    pub const fn multipliers(&self) -> CycleMultipliers {
        let tod_bam = self.time_of_day_bam();
        let (_, cos_tod) = sin_cos_q15(tod_bam);
        // -1 at midnight (0.0), 0 at 06:00/18:00, +1 at noon (0.5).
        let sun_elev_q15 = -(cos_tod as i32);
        let diurnal_solar_q15 = if sun_elev_q15 > 0 { sun_elev_q15 as i16 } else { 0 };

        // Smooth transition from 550 at deep night to 1000 during full daylight.
        let daylight_blend_permille = clamp_i32(((sun_elev_q15 + 4915) * 1000) / 14_745, 0, 1000);
        let diurnal_work_permille = (550 + (450 * daylight_blend_permille) / 1000) as u16;

        // Seasonal growth curve: peaks in late Spring / Summer (~0.35), troughs in Winter (~0.85).
        let year_phase = self.year_fraction_bam().wrapping_sub(PEAK_SUMMER_BAM);
        let (_, seasonal_cos) = sin_cos_q15(year_phase);
        let seasonal_wave_permille = ((seasonal_cos as i32 + Q15_ONE) * 1000) / (2 * Q15_ONE);
        let seasonal_growth_permille = (150 + (1200 * seasonal_wave_permille) / 1000) as u16;

        let ambient_temp_c_q8 = (15 * 256 + (seasonal_cos as i32 >> 3) + (diurnal_solar_q15 as i32 >> 4)) as i16;

        CycleMultipliers::from_authoritative(
            diurnal_solar_q15,
            diurnal_work_permille,
            seasonal_growth_permille,
            ambient_temp_c_q8,
        )
    }

    /// Compute planetary location-aware multipliers at a unit Q15 surface normal (`normal_up_q15`).
    ///
    /// Opposite sides of a `CubeSpherePlanet` (`+X` vs `-X`) receive opposite diurnal solar
    /// insolation simultaneously, and northern vs southern hemispheres (`+Y` vs `-Y`) receive
    /// opposite seasonal warmth & growth curves. Uses zero `f32` operations.
    pub const fn multipliers_at(
        &self,
        normal_up_q15: [i16; 3],
    ) -> CycleMultipliers {
        let tod_bam = self.time_of_day_bam();
        // At tod = 0.5 (32768), sun_lon = 0 -> sun over +X meridian.
        let sun_lon_bam = tod_bam.wrapping_add(Bam16::HALF_TURN);
        let (sin_lon, cos_lon) = sin_cos_q15(sun_lon_bam);

        let year_phase = self.year_fraction_bam().wrapping_sub(PEAK_SUMMER_BAM);
        let (_, tilt_cos) = sin_cos_q15(year_phase);
        // ~23.4 deg Earth axial tilt: sin(23.4°) * 32767 ≈ 13000.
        let sun_y_q15 = ((tilt_cos as i32 * 13_000) / Q15_ONE) as i16;
        let horiz_sq = (Q15_ONE as u128) * (Q15_ONE as u128)
            - ((sun_y_q15 as i32 * sun_y_q15 as i32) as u128);
        let horiz_q15 = isqrt_u128(horiz_sq) as i32;
        let sun_x_q15 = ((cos_lon as i32 * horiz_q15) / Q15_ONE) as i16;
        let sun_z_q15 = ((sin_lon as i32 * horiz_q15) / Q15_ONE) as i16;

        let sun_elev_q15 = clamp_i32(
            dot3_q15(normal_up_q15, [sun_x_q15, sun_y_q15, sun_z_q15]),
            -Q15_ONE,
            Q15_ONE,
        );
        let diurnal_solar_q15 = if sun_elev_q15 > 0 { sun_elev_q15 as i16 } else { 0 };

        let daylight_blend_permille = clamp_i32(((sun_elev_q15 + 4915) * 1000) / 14_745, 0, 1000);
        let diurnal_work_permille = (550 + (450 * daylight_blend_permille) / 1000) as u16;

        // Latitude-aware seasonal warmth: northern hemisphere (+Y) peaks when tilt_cos > 0,
        // southern hemisphere (-Y) peaks when tilt_cos < 0, equator has mild year-round warmth.
        let lat_q15 = normal_up_q15[1] as i32;
        let hemisphere_tilt_q15 = (lat_q15 * tilt_cos as i32) / Q15_ONE;
        let equatorial_warmth = Q15_ONE - (lat_q15.abs() * 20_000) / Q15_ONE;
        let seasonal_wave_permille = clamp_i32(
            ((Q15_ONE / 2 + hemisphere_tilt_q15 + equatorial_warmth / 4) * 1000) / Q15_ONE,
            0,
            1000,
        );
        let seasonal_growth_permille = (150 + (1200 * seasonal_wave_permille) / 1000) as u16;

        let base_lat_temp_c_q8 = ((equatorial_warmth * 28 * 256) / Q15_ONE) - (4 * 256);
        let ambient_temp_c_q8 = clamp_i32(
            base_lat_temp_c_q8 + (hemisphere_tilt_q15 >> 3) + (diurnal_solar_q15 as i32 >> 4),
            i16::MIN as i32,
            i16::MAX as i32,
        ) as i16;

        CycleMultipliers::from_authoritative(
            diurnal_solar_q15,
            diurnal_work_permille,
            seasonal_growth_permille,
            ambient_temp_c_q8,
        )
    }

    /// Read-only presentation helper: normalized direction vector **toward** the sun
    /// (or moon at night so directional lighting never degenerates to zero).
    pub fn sun_direction(&self) -> Vec3 {
        let angle_bam = self.time_of_day_bam().wrapping_sub(Bam16::QUARTER_TURN);
        let (sin_a, cos_a) = sin_cos_q15(angle_bam);
        let (_, tilt_cos) = sin_cos_q15(self.year_fraction_bam().wrapping_sub(PEAK_SUMMER_BAM));
        let seasonal_tilt = 0.28 + 0.15 * ((tilt_cos as f32) / (Q15_ONE as f32));
        let dir = Vec3::new(
            (cos_a as f32) / (Q15_ONE as f32),
            ((sin_a as f32) / (Q15_ONE as f32)).max(0.12),
            seasonal_tilt,
        );
        dir.normalize_or_zero()
    }

    /// Read-only presentation helper: normalized ambient light intensity in `[0.12, 1.0]`.
    pub fn ambient_intensity(&self) -> f32 {
        let solar = self.multipliers().diurnal_solar_f32().clamp(0.0, 1.0);
        0.12 + 0.88 * (0.65 * solar + 0.35 * solar.sqrt())
    }

    /// Read-only presentation helper: linear RGB sky/sun tint transitioning smoothly
    /// through night, dawn/dusk, and noon.
    pub fn sky_tint(&self) -> [f32; 3] {
        let solar = self.multipliers().diurnal_solar_f32();
        let night = [0.22_f32, 0.28, 0.48];
        let dawn = [1.0_f32, 0.64, 0.38];
        let noon = [1.0_f32, 0.98, 0.93];

        if solar < 0.25 {
            let t = solar / 0.25;
            [
                night[0] + (dawn[0] - night[0]) * t,
                night[1] + (dawn[1] - night[1]) * t,
                night[2] + (dawn[2] - night[2]) * t,
            ]
        } else {
            let t = (solar - 0.25) / 0.75;
            [
                dawn[0] + (noon[0] - dawn[0]) * t,
                dawn[1] + (noon[1] - dawn[1]) * t,
                dawn[2] + (noon[2] - dawn[2]) * t,
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use world_geo::{SurfaceTopology, WorldPos};

    #[test]
    fn antipodal_multipliers_at_show_opposite_noon_midnight_and_seasons() {
        let mut clock = SimClock::new(20, 40, 16);
        // Set noon (0.5) on day 5 (northern summer, near year_fraction ~0.35).
        clock.set_calendar(Some(0.5), Some(5));

        let topo = SurfaceTopology::CubeSpherePlanet {
            radius_mm: SurfaceTopology::EARTH_RADIUS_MM,
        };
        let r = topo.radius_fp();
        let east_frame = topo.surface_frame(WorldPos::new(r, 0, 0));
        let west_frame = topo.surface_frame(WorldPos::new(-r, 0, 0));

        let east_mult = clock.multipliers_at(east_frame.normal_up_q15);
        let west_mult = clock.multipliers_at(west_frame.normal_up_q15);

        assert!(
            east_mult.diurnal_solar_q15 > 28_000,
            "+X should be near solar noon, got {}",
            east_mult.diurnal_solar_q15
        );
        assert_eq!(
            west_mult.diurnal_solar_q15, 0,
            "-X antipode should be at midnight"
        );
        assert!(east_mult.diurnal_work_permille > west_mult.diurnal_work_permille);

        // Advance half a day -> +X becomes midnight, -X becomes noon.
        for _ in 0..20 {
            clock.advance();
        }
        let east_midnight = clock.multipliers_at(east_frame.normal_up_q15);
        let west_noon = clock.multipliers_at(west_frame.normal_up_q15);
        assert_eq!(east_midnight.diurnal_solar_q15, 0);
        assert!(west_noon.diurnal_solar_q15 > 28_000);

        // Northern vs Southern mid-latitude seasonal opposition in northern summer.
        let north_mid = topo.surface_frame(WorldPos::new(r, r, 0));
        let south_mid = topo.surface_frame(WorldPos::new(r, -r, 0));
        let n_mult = clock.multipliers_at(north_mid.normal_up_q15);
        let s_mult = clock.multipliers_at(south_mid.normal_up_q15);
        assert!(
            n_mult.seasonal_growth_permille > s_mult.seasonal_growth_permille,
            "northern summer should favor +Y growth ({}) over -Y ({})",
            n_mult.seasonal_growth_permille,
            s_mult.seasonal_growth_permille
        );
        assert!(n_mult.ambient_temp_c_q8 > s_mult.ambient_temp_c_q8);
    }
}
