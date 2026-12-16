//! Pure terrain query boundary decoupling `sim-core` from `voxel-svo` and physics crates.

use glam::Vec3;

/// Read-only terrain surface and placement query interface used during simulation ticks.
pub trait TerrainQuery {
    /// Return the walkable ground height `y` (in world meters) at horizontal `(x, z)`,
    /// or `None` if `(x, z)` is out of bounds or void.
    fn surface_height(
        &self,
        x: f32,
        z: f32,
    ) -> Option<f32>;

    /// Return `true` if a mobile unit of `radius` meters can stand at `(x, z)`.
    fn is_walkable(
        &self,
        x: f32,
        z: f32,
        radius: f32,
    ) -> bool;

    /// Return `true` if a stationary structure footprint centered at `center`
    /// with `half_extents` meters can be placed cleanly on terrain.
    fn can_place_footprint(
        &self,
        center: Vec3,
        half_extents: Vec3,
    ) -> bool;
}

/// Simple flat-plane [`TerrainQuery`] for fast headless unit tests.
#[derive(Clone, Copy, Debug)]
pub struct FlatTerrainQuery {
    pub ground_y: f32,
    pub half_bound: Option<f32>,
}

impl Default for FlatTerrainQuery {
    fn default() -> Self {
        Self {
            ground_y: 0.0,
            half_bound: None,
        }
    }
}

impl FlatTerrainQuery {
    pub fn bounded(
        ground_y: f32,
        half_bound: f32,
    ) -> Self {
        Self {
            ground_y,
            half_bound: Some(half_bound.abs()),
        }
    }

    fn in_bounds(
        &self,
        x: f32,
        z: f32,
        margin: f32,
    ) -> bool {
        match self.half_bound {
            Some(b) => x.abs() + margin <= b && z.abs() + margin <= b,
            None => true,
        }
    }
}

impl TerrainQuery for FlatTerrainQuery {
    fn surface_height(
        &self,
        x: f32,
        z: f32,
    ) -> Option<f32> {
        self.in_bounds(x, z, 0.0).then_some(self.ground_y)
    }

    fn is_walkable(
        &self,
        x: f32,
        z: f32,
        radius: f32,
    ) -> bool {
        self.in_bounds(x, z, radius.max(0.0))
    }

    fn can_place_footprint(
        &self,
        center: Vec3,
        half_extents: Vec3,
    ) -> bool {
        let margin = half_extents.x.max(half_extents.z).max(0.0);
        self.in_bounds(center.x, center.z, margin)
    }
}
