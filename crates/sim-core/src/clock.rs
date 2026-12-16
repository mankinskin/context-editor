//! Deterministic simulation clock: Day/Night cycle, Year/Season cycle,
//! economic multipliers, and sun/sky lighting parameters.

use std::f32::consts::{
    FRAC_PI_2,
    TAU,
};

use glam::Vec3;
use serde::{
    Deserialize,
    Serialize,
};

/// Default fixed simulation tick rate in Hz (50 ms per tick).
pub const DEFAULT_TICK_HZ: u32 = 20;
/// Default ticks per in-game 24-hour day (20 Hz × 120 s = 2,400 ticks/day).
pub const DEFAULT_TICKS_PER_DAY: u32 = 2_400;
/// Default in-game days per year (4 seasons × 4 days = 16 days/year).
pub const DEFAULT_DAYS_PER_YEAR: u32 = 16;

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
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CycleMultipliers {
    /// Solar power / daylight factor in `[0.0, 1.0]`, peaking at noon (`0.5`).
    pub diurnal_solar_mult: f32,
    /// Baseline worker productivity multiplier in `[0.55, 1.0]` (reduced at night
    /// unless mitigated by local light fields in R3).
    pub diurnal_work_mult: f32,
    /// Replenishment / crop / forest regrowth multiplier in `[0.15, 1.35]`.
    pub seasonal_growth_mult: f32,
}

impl Default for CycleMultipliers {
    fn default() -> Self {
        Self {
            diurnal_solar_mult: 1.0,
            diurnal_work_mult: 1.0,
            seasonal_growth_mult: 1.0,
        }
    }
}

/// Fixed-timestep deterministic simulation clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimClock {
    pub tick: u64,
    pub tick_hz: u32,
    pub ticks_per_day: u32,
    pub days_per_year: u32,
    /// Offset applied so tick 0 can start at morning (default: 0.30 = 07:12).
    pub start_tick_offset: u64,
}

impl Default for SimClock {
    fn default() -> Self {
        Self {
            tick: 0,
            tick_hz: DEFAULT_TICK_HZ,
            ticks_per_day: DEFAULT_TICKS_PER_DAY,
            days_per_year: DEFAULT_DAYS_PER_YEAR,
            start_tick_offset: (DEFAULT_TICKS_PER_DAY as u64 * 3) / 10,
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
            start_tick_offset: (ticks_per_day as u64 * 3) / 10,
        }
    }

    /// Fixed simulation timestep in seconds.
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
    fn calendar_ticks(&self) -> u64 {
        self.tick.saturating_add(self.start_tick_offset)
    }

    /// Normalized time of day in `[0.0, 1.0)` where `0.0` = midnight, `0.25` = 06:00,
    /// `0.50` = noon, `0.75` = 18:00.
    pub fn time_of_day(&self) -> f32 {
        let tpd = self.ticks_per_day.max(1) as u64;
        (self.calendar_ticks() % tpd) as f32 / (tpd as f32)
    }

    /// Total elapsed days since calendar start.
    pub fn total_days(&self) -> u64 {
        let tpd = self.ticks_per_day.max(1) as u64;
        self.calendar_ticks() / tpd
    }

    /// Zero-based day within the current year (`0..days_per_year`).
    pub fn day_of_year(&self) -> u32 {
        let dpy = self.days_per_year.max(1) as u64;
        (self.total_days() % dpy) as u32
    }

    /// One-based year number (`1, 2, ...`).
    pub fn year(&self) -> u32 {
        let dpy = self.days_per_year.max(1) as u64;
        (self.total_days() / dpy) as u32 + 1
    }

    /// Normalized progress through the current year in `[0.0, 1.0)`.
    pub fn year_fraction(&self) -> f32 {
        let dpy = self.days_per_year.max(1) as f32;
        ((self.day_of_year() as f32) + self.time_of_day()) / dpy
    }

    /// Current season derived from [`Self::year_fraction`].
    pub fn season(&self) -> Season {
        Season::from_year_fraction(self.year_fraction())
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

    /// Compute economic multipliers for the current clock state.
    pub fn multipliers(&self) -> CycleMultipliers {
        let tod = self.time_of_day();
        // Cosine wave: -1 at midnight (0.0), 0 at 06:00/18:00, +1 at noon (0.5).
        let sun_elev = -(tod * TAU).cos();
        let diurnal_solar_mult = sun_elev.max(0.0);

        // Smooth transition from 0.55 at deep night to 1.0 during full daylight.
        let daylight_blend = ((sun_elev + 0.15) / 0.45).clamp(0.0, 1.0);
        let diurnal_work_mult = 0.55 + 0.45 * daylight_blend;

        // Seasonal growth curve: peaks in late Spring / Summer (~0.35), troughs in Winter (~0.85).
        let year_phase = (self.year_fraction() - 0.35) * TAU;
        let seasonal_wave = 0.5 * (year_phase.cos() + 1.0); // [0.0, 1.0]
        let seasonal_growth_mult = 0.15 + 1.20 * seasonal_wave;

        CycleMultipliers {
            diurnal_solar_mult,
            diurnal_work_mult,
            seasonal_growth_mult,
        }
    }

    /// Normalized direction vector **toward** the sun (or moon at night so directional
    /// lighting never degenerates to zero).
    pub fn sun_direction(&self) -> Vec3 {
        let tod = self.time_of_day();
        let angle = tod * TAU - FRAC_PI_2; // 0.25 -> 0 (horizon east), 0.50 -> PI/2 (zenith)
        let seasonal_tilt = 0.28 + 0.15 * ((self.year_fraction() - 0.35) * TAU).cos();
        let dir = Vec3::new(angle.cos(), angle.sin().max(0.12), seasonal_tilt);
        dir.normalize_or_zero()
    }

    /// Normalized ambient light intensity in `[0.12, 1.0]`.
    pub fn ambient_intensity(&self) -> f32 {
        let solar = self.multipliers().diurnal_solar_mult;
        0.12 + 0.88 * solar.powf(0.65)
    }

    /// Linear RGB sky/sun tint transitioning smoothly through night, dawn/dusk, and noon.
    pub fn sky_tint(&self) -> [f32; 3] {
        let solar = self.multipliers().diurnal_solar_mult;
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
