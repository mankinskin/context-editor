//! Pure fixed-point terrain query boundary decoupling `sim-core` from `voxel-svo` and physics crates.

use world_geo::fixed_math::FIXED_SCALE;
use world_geo::{
    ProceduralGeology,
    SurfaceFrame,
    SurfaceSample,
    SurfaceWearMap,
    TerrainEditLog,
    WorldPos,
};

/// Default maximum water depth a land unit can wade through (`0.75 m = 768` units).
pub const DEFAULT_WADE_LIMIT_FP: i64 = (FIXED_SCALE * 3) / 4;

/// Read-only terrain surface and placement query interface used during simulation ticks.
pub trait TerrainQuery {
    /// Sample deterministic surface elevation, water level, flow, aquifer, and substrate near `near_pos`.
    fn sample_surface(&self, near_pos: WorldPos) -> Option<SurfaceSample>;

    /// Return `true` if a mobile unit of `radius_units` (`1/1024 m`) can stand/walk at `pos`.
    fn is_walkable(&self, pos: WorldPos, radius_units: i32) -> bool;

    /// Return `true` if a stationary structure footprint centered at `center`
    /// with `half_extents` (`1/1024 m`) can be placed cleanly on terrain.
    fn can_place_footprint(&self, center: WorldPos, half_extents: WorldPos) -> bool;
}

/// [`TerrainQuery`] backed directly by `world-geo`'s pure integer [`ProceduralGeology`] + [`TerrainEditLog`]
/// (and optional [`SurfaceWearMap`]).
#[derive(Clone, Copy, Debug)]
pub struct GeologyTerrainQuery<'a> {
    pub geology: &'a ProceduralGeology,
    pub edits: &'a TerrainEditLog,
    pub wear: Option<&'a SurfaceWearMap>,
    pub wade_limit_fp: i64,
}

impl<'a> GeologyTerrainQuery<'a> {
    #[inline]
    pub const fn new(geology: &'a ProceduralGeology, edits: &'a TerrainEditLog) -> Self {
        Self {
            geology,
            edits,
            wear: None,
            wade_limit_fp: DEFAULT_WADE_LIMIT_FP,
        }
    }

    #[inline]
    pub const fn with_wear(
        geology: &'a ProceduralGeology,
        edits: &'a TerrainEditLog,
        wear: &'a SurfaceWearMap,
    ) -> Self {
        Self {
            geology,
            edits,
            wear: Some(wear),
            wade_limit_fp: DEFAULT_WADE_LIMIT_FP,
        }
    }
}

impl TerrainQuery for GeologyTerrainQuery<'_> {
    #[inline]
    fn sample_surface(&self, near_pos: WorldPos) -> Option<SurfaceSample> {
        match self.wear {
            Some(wear) => Some(
                self.geology
                    .sample_surface_with_wear(near_pos, self.edits, wear),
            ),
            None => self.geology.sample_surface(near_pos, self.edits),
        }
    }

    fn is_walkable(&self, pos: WorldPos, radius_units: i32) -> bool {
        let Some(center) = self.sample_surface(pos) else {
            return false;
        };
        if center.water_depth() > self.wade_limit_fp {
            return false;
        }
        let step = (radius_units as i64).max(FIXED_SCALE / 2);
        let offsets = [
            WorldPos::new(pos.x + step, pos.y, pos.z),
            WorldPos::new(pos.x - step, pos.y, pos.z),
            WorldPos::new(pos.x, pos.y, pos.z + step),
            WorldPos::new(pos.x, pos.y, pos.z - step),
        ];
        // Max walkable slope: ~1.25:1 (steep cliffs block land units).
        let max_dy = (step * 5) / 4;
        for off in offsets {
            let Some(s) = self.sample_surface(off) else {
                return false;
            };
            if s.water_depth() > self.wade_limit_fp {
                return false;
            }
            if (s.ground_y - center.ground_y).abs() > max_dy {
                return false;
            }
        }
        true
    }

    fn can_place_footprint(&self, center: WorldPos, half_extents: WorldPos) -> bool {
        let hx = half_extents.x.abs();
        let hz = half_extents.z.abs();
        let probes = [
            center,
            WorldPos::new(center.x - hx, center.y, center.z - hz),
            WorldPos::new(center.x + hx, center.y, center.z - hz),
            WorldPos::new(center.x - hx, center.y, center.z + hz),
            WorldPos::new(center.x + hx, center.y, center.z + hz),
        ];
        let mut min_y = i64::MAX;
        let mut max_y = i64::MIN;
        for p in probes {
            let Some(s) = self.sample_surface(p) else {
                return false;
            };
            if s.water_depth() > 0 {
                return false;
            }
            if s.ground_y < min_y {
                min_y = s.ground_y;
            }
            if s.ground_y > max_y {
                max_y = s.ground_y;
            }
        }
        max_y - min_y <= 2 * FIXED_SCALE
    }
}

/// Simple flat-plane [`TerrainQuery`] for fast headless unit tests.
#[derive(Clone, Copy, Debug)]
pub struct FlatTerrainQuery {
    pub ground_y: i64,
    pub half_bound_fp: Option<i64>,
}

impl Default for FlatTerrainQuery {
    fn default() -> Self {
        Self {
            ground_y: 0,
            half_bound_fp: None,
        }
    }
}

impl FlatTerrainQuery {
    #[inline]
    pub const fn bounded(ground_y: i64, half_bound_fp: i64) -> Self {
        Self {
            ground_y,
            half_bound_fp: Some(half_bound_fp.abs()),
        }
    }

    #[inline]
    const fn in_bounds(&self, x: i64, z: i64, margin: i64) -> bool {
        match self.half_bound_fp {
            Some(b) => x.abs() + margin <= b && z.abs() + margin <= b,
            None => true,
        }
    }
}

impl TerrainQuery for FlatTerrainQuery {
    fn sample_surface(&self, near_pos: WorldPos) -> Option<SurfaceSample> {
        if !self.in_bounds(near_pos.x, near_pos.z, 0) {
            return None;
        }
        Some(SurfaceSample {
            frame: SurfaceFrame {
                pos: WorldPos::new(near_pos.x, self.ground_y, near_pos.z),
                ..SurfaceFrame::default()
            },
            ground_y: self.ground_y,
            water_surface_y: self.ground_y,
            ..SurfaceSample::default()
        })
    }

    fn is_walkable(&self, pos: WorldPos, radius_units: i32) -> bool {
        let margin = if radius_units > 0 {
            radius_units as i64
        } else {
            0
        };
        self.in_bounds(pos.x, pos.z, margin)
    }

    fn can_place_footprint(&self, center: WorldPos, half_extents: WorldPos) -> bool {
        let margin = half_extents.x.abs().max(half_extents.z.abs());
        self.in_bounds(center.x, center.z, margin)
    }
}
