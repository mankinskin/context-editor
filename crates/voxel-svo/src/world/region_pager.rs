//! Region-paged open-world and bounded-map procedural terrain streaming
//! with configurable voxel scale (`0.25m–0.5m`) and fast surface/placement queries.

use std::collections::{
    HashMap,
    HashSet,
};

use bevy::prelude::*;

use crate::{
    svo::{
        VoxelMaterial,
        VoxelWorld,
    },
    world::world_gen::{
        fbm,
        noise2d,
        Biome,
        DEFAULT_SEED,
    },
};

/// World map topology mode: unbounded region-paged open world or finite skirmish map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldMapMode {
    /// Stream `(rx, rz)` regions of `region_size × region_size` voxels around focus points.
    OpenWorld {
        region_size: u32,
        active_radius_regions: u32,
    },
    /// Generate a single finite `[0..size_x, 0..size_z]` voxel terrain footprint.
    BoundedMap { size_x: u32, size_z: u32 },
}

impl Default for WorldMapMode {
    fn default() -> Self {
        Self::OpenWorld {
            region_size: 32,
            active_radius_regions: 2,
        }
    }
}

/// Procedural terrain configuration shared by `RegionPager` and simulation terrain queries.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct WorldGenConfig {
    pub seed: u64,
    pub mode: WorldMapMode,
    /// Physical size of 1 voxel in world meters (default `0.5m`; typical RTS range `0.25m–0.5m`).
    pub voxel_scale: f32,
    /// Baseline terrain surface height in voxels above `svo_origin.y`.
    pub base_height_voxels: f32,
    /// Maximum vertical relief amplitude in voxels.
    pub height_amplitude_voxels: f32,
    /// Maximum height delta (in meters) across a unit's radius still considered walkable.
    pub max_walkable_step: f32,
    /// SVO voxel coordinate corresponding to world `(0, 0, 0)`.
    pub svo_origin: IVec3,
}

impl Default for WorldGenConfig {
    fn default() -> Self {
        Self {
            seed: DEFAULT_SEED,
            mode: WorldMapMode::default(),
            voxel_scale: 0.5,
            base_height_voxels: 10.0,
            height_amplitude_voxels: 8.0,
            max_walkable_step: 1.5,
            svo_origin: IVec3::new(128, 4, 128),
        }
    }
}

impl WorldGenConfig {
    /// Convert world meters `(x, z)` into continuous voxel coordinates relative to `svo_origin`.
    #[inline]
    pub fn world_to_rel_voxel_xz(
        &self,
        x: f32,
        z: f32,
    ) -> Vec2 {
        let inv = 1.0 / self.voxel_scale.max(0.05);
        Vec2::new(x * inv, z * inv)
    }

    /// Convert relative voxel `(vx, vy, vz)` into SVO grid coordinates.
    #[inline]
    pub fn rel_to_svo(
        &self,
        rel: IVec3,
    ) -> IVec3 {
        self.svo_origin + rel
    }

    /// Deterministic surface height in relative voxels at relative voxel `(rx, rz)`.
    pub fn sample_surface_voxel_y(
        &self,
        rx: i32,
        rz: i32,
    ) -> i32 {
        let fx = rx as f32;
        let fz = rz as f32;
        let macro_hills =
            fbm(self.seed.wrapping_add(11), fx * 0.015, 0.0, fz * 0.015, 3);
        let micro_detail =
            noise2d(self.seed.wrapping_add(29), fx * 0.06, fz * 0.06) * 0.25;
        let h = self.base_height_voxels + (macro_hills + micro_detail) * self.height_amplitude_voxels;
        h.round().max(1.0) as i32
    }

    /// Deterministic biome at relative voxel `(rx, rz)`.
    pub fn sample_biome_rel(
        &self,
        rx: i32,
        rz: i32,
    ) -> Biome {
        let v = noise2d(
            self.seed.wrapping_add(101),
            (rx as f32) * 0.008,
            (rz as f32) * 0.008,
        );
        Biome::from_noise(v)
    }

    /// Check whether a relative voxel `(rx, rz)` is inside the active map bounds.
    pub fn in_map_bounds_rel(
        &self,
        rx: i32,
        rz: i32,
    ) -> bool {
        match self.mode {
            WorldMapMode::OpenWorld { .. } => true,
            WorldMapMode::BoundedMap { size_x, size_z } => {
                let half_x = (size_x as i32) / 2;
                let half_z = (size_z as i32) / 2;
                rx >= -half_x && rx < half_x && rz >= -half_z && rz < half_z
            }
        }
    }

    /// Return the deterministic terrain surface height in world meters at `(x, z)`,
    /// or `None` if `(x, z)` is outside a `BoundedMap`.
    pub fn surface_height_world(
        &self,
        x: f32,
        z: f32,
    ) -> Option<f32> {
        let rel = self.world_to_rel_voxel_xz(x, z);
        let rx = rel.x.floor() as i32;
        let rz = rel.y.floor() as i32;
        if !self.in_map_bounds_rel(rx, rz) {
            return None;
        }
        let vy = self.sample_surface_voxel_y(rx, rz);
        Some((vy as f32) * self.voxel_scale)
    }

    /// Return `true` if a mobile unit of `radius` meters can stand at `(x, z)`.
    pub fn is_walkable_world(
        &self,
        x: f32,
        z: f32,
        radius: f32,
    ) -> bool {
        let Some(center_y) = self.surface_height_world(x, z) else {
            return false;
        };
        let r = radius.max(self.voxel_scale * 0.5);
        for (dx, dz) in [(r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)] {
            let Some(ny) = self.surface_height_world(x + dx, z + dz) else {
                return false;
            };
            if (ny - center_y).abs() > self.max_walkable_step {
                return false;
            }
        }
        true
    }

    /// Return `true` if a stationary structure footprint centered at `center` with
    /// `half_extents` meters fits in bounds and has acceptable ground flatness.
    pub fn can_place_footprint_world(
        &self,
        center: Vec3,
        half_extents: Vec3,
    ) -> bool {
        let Some(center_y) = self.surface_height_world(center.x, center.z) else {
            return false;
        };
        let hx = half_extents.x.max(0.25);
        let hz = half_extents.z.max(0.25);
        for (dx, dz) in [
            (-hx, -hz),
            (hx, -hz),
            (-hx, hz),
            (hx, hz),
        ] {
            let Some(cy) = self.surface_height_world(center.x + dx, center.z + dz) else {
                return false;
            };
            if (cy - center_y).abs() > self.max_walkable_step * 1.25 {
                return false;
            }
        }
        true
    }
}

/// Tracks streamed `(rx, rz)` horizontal terrain regions inside a [`VoxelWorld`].
#[derive(Resource, Clone, Debug, Default)]
pub struct RegionPager {
    loaded_regions: HashMap<IVec2, Vec<IVec3>>,
    bounded_generated: bool,
}

impl RegionPager {
    pub fn loaded_region_count(&self) -> usize {
        self.loaded_regions.len()
    }

    pub fn is_region_loaded(
        &self,
        region_key: IVec2,
    ) -> bool {
        self.loaded_regions.contains_key(&region_key)
    }

    /// Clear all tracked regions and reset the [`VoxelWorld`] before regenerating.
    pub fn reset(
        &mut self,
        world: &mut VoxelWorld,
    ) {
        let depth = world.max_depth;
        *world = VoxelWorld::new(depth);
        self.loaded_regions.clear();
        self.bounded_generated = false;
    }

    /// Stream terrain regions around `focus_world_xz` (in world meters), generating at
    /// most `max_regions_per_step` new regions per call and evicting out-of-radius
    /// regions in `OpenWorld` mode. Returns `(generated_count, evicted_count)`.
    pub fn stream_around_focus(
        &mut self,
        world: &mut VoxelWorld,
        config: &WorldGenConfig,
        focus_world_xz: Vec2,
        max_regions_per_step: usize,
    ) -> (usize, usize) {
        let side = 1i32 << world.max_depth;
        match config.mode {
            WorldMapMode::BoundedMap { size_x, size_z } => {
                if self.bounded_generated {
                    return (0, 0);
                }
                let half_x = (size_x as i32) / 2;
                let half_z = (size_z as i32) / 2;
                let mut voxels = Vec::new();
                for rz in -half_z..half_z {
                    for rx in -half_x..half_x {
                        Self::fill_column(world, config, rx, rz, side, &mut voxels);
                    }
                }
                self.loaded_regions.insert(IVec2::ZERO, voxels);
                self.bounded_generated = true;
                (1, 0)
            }
            WorldMapMode::OpenWorld {
                region_size,
                active_radius_regions,
            } => {
                let rs = region_size.max(8) as i32;
                let rad = active_radius_regions as i32;
                let rel_focus = config.world_to_rel_voxel_xz(focus_world_xz.x, focus_world_xz.y);
                let center_region = IVec2::new(
                    (rel_focus.x.floor() as i32).div_euclid(rs),
                    (rel_focus.y.floor() as i32).div_euclid(rs),
                );

                let mut desired = HashSet::new();
                let mut missing = Vec::new();
                for dz in -rad..=rad {
                    for dx in -rad..=rad {
                        let key = center_region + IVec2::new(dx, dz);
                        desired.insert(key);
                        if !self.loaded_regions.contains_key(&key) {
                            missing.push((dx * dx + dz * dz, key));
                        }
                    }
                }

                // Evict out-of-range regions first to keep SVO node count bounded.
                let to_evict: Vec<IVec2> = self
                    .loaded_regions
                    .keys()
                    .copied()
                    .filter(|k| !desired.contains(k))
                    .collect();
                let evicted = to_evict.len();
                for key in to_evict {
                    if let Some(voxels) = self.loaded_regions.remove(&key) {
                        for v in voxels {
                            world.remove_voxel(v);
                        }
                    }
                }

                // Generate closest missing regions within per-step budget.
                missing.sort_by_key(|(dist_sq, key)| (*dist_sq, key.x, key.y));
                let budget = max_regions_per_step.max(1);
                let mut generated = 0usize;
                for (_, key) in missing.into_iter().take(budget) {
                    let mut voxels = Vec::new();
                    let rx0 = key.x * rs;
                    let rz0 = key.y * rs;
                    for rz in rz0..(rz0 + rs) {
                        for rx in rx0..(rx0 + rs) {
                            Self::fill_column(world, config, rx, rz, side, &mut voxels);
                        }
                    }
                    self.loaded_regions.insert(key, voxels);
                    generated += 1;
                }

                (generated, evicted)
            }
        }
    }

    fn fill_column(
        world: &mut VoxelWorld,
        config: &WorldGenConfig,
        rx: i32,
        rz: i32,
        svo_side: i32,
        out_voxels: &mut Vec<IVec3>,
    ) {
        let top_y = config.sample_surface_voxel_y(rx, rz);
        let biome = config.sample_biome_rel(rx, rz);
        let surface_mat = VoxelMaterial::unpack(biome.surface_material());
        let sub_mat = VoxelMaterial::unpack(biome.subsurface_material());

        // Fill a 3-voxel thick crust at the surface for fast streaming and crisp SVO rays.
        let min_y = (top_y - 2).max(0);
        for ry in min_y..=top_y {
            let svo = config.rel_to_svo(IVec3::new(rx, ry, rz));
            if svo.x < 0
                || svo.y < 0
                || svo.z < 0
                || svo.x >= svo_side
                || svo.y >= svo_side
                || svo.z >= svo_side
            {
                continue;
            }
            let mat = if ry == top_y { surface_mat } else { sub_mat };
            world.set_voxel(svo, mat);
            out_voxels.push(svo);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_world_streams_and_evicts_regions_deterministically() {
        let config = WorldGenConfig {
            seed: 99,
            mode: WorldMapMode::OpenWorld {
                region_size: 16,
                active_radius_regions: 1,
            },
            voxel_scale: 0.5,
            ..Default::default()
        };

        let mut world = VoxelWorld::new(8);
        let mut pager = RegionPager::default();

        // 3×3 = 9 regions around (0, 0)
        let (gen1, ev1) = pager.stream_around_focus(&mut world, &config, Vec2::ZERO, 16);
        assert_eq!(gen1, 9);
        assert_eq!(ev1, 0);
        assert!(pager.is_region_loaded(IVec2::ZERO));

        // Move focus far enough to evict old regions and load new ones.
        let (gen2, ev2) =
            pager.stream_around_focus(&mut world, &config, Vec2::new(40.0, 0.0), 16);
        assert!(gen2 > 0);
        assert!(ev2 > 0);
        assert!(!pager.is_region_loaded(IVec2::new(-1, 0)));
    }

    #[test]
    fn bounded_map_clamps_queries_and_respects_voxel_scale() {
        let cfg_half = WorldGenConfig {
            seed: 7,
            mode: WorldMapMode::BoundedMap {
                size_x: 32,
                size_z: 32,
            },
            voxel_scale: 0.5,
            ..Default::default()
        };
        let cfg_quarter = WorldGenConfig {
            voxel_scale: 0.25,
            ..cfg_half
        };

        let h_half = cfg_half.surface_height_world(0.0, 0.0).unwrap();
        let h_quarter = cfg_quarter.surface_height_world(0.0, 0.0).unwrap();
        assert!((h_half - h_quarter * 2.0).abs() < 1e-4);

        // Outside 32×32 at 0.5m/voxel (half-extent = 8m) must return None / false.
        assert!(cfg_half.surface_height_world(20.0, 0.0).is_none());
        assert!(!cfg_half.can_place_footprint_world(Vec3::new(20.0, 0.0, 0.0), Vec3::ONE));
        assert!(cfg_half.can_place_footprint_world(Vec3::ZERO, Vec3::ONE));
    }
}
