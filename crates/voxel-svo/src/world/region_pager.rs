//! Region-paged open-world and bounded-map procedural terrain streaming
//! with deterministic `world-geo` geology, upland rivers, and incremental
//! `TerrainEditLog` synchronization (`0.25m–0.5m` voxel scale).

use std::collections::{
    HashMap,
    HashSet,
};

use bevy::prelude::*;
use world_geo::fixed_math::FIXED_SCALE;
use world_geo::{
    GeologyConfig,
    ProceduralGeology,
    SubstrateKind,
    SurfaceSample,
    SurfaceWearMap,
    TerrainEditLog,
    TerrainEditOp,
    WorldPos,
    DEFAULT_SURFACE_VOXEL_SCALE_M,
    WEAR_CELL_SIZE_M,
};

use crate::{
    svo::{
        VoxelMaterial,
        VoxelWorld,
    },
    world::world_gen::{
        noise2d,
        Biome,
        DEFAULT_SEED,
        MATERIAL_DIRT,
        MATERIAL_STONE,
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
    /// SVO voxel coordinate corresponding to `world_origin`.
    pub svo_origin: IVec3,
    /// Fixed-point world coordinate corresponding to `svo_origin` (`WorldPos::ZERO` by default).
    pub world_origin: WorldPos,
}

impl Default for WorldGenConfig {
    fn default() -> Self {
        Self {
            seed: DEFAULT_SEED,
            mode: WorldMapMode::default(),
            voxel_scale: DEFAULT_SURFACE_VOXEL_SCALE_M,
            base_height_voxels: 10.0,
            height_amplitude_voxels: 8.0,
            max_walkable_step: 1.5,
            svo_origin: IVec3::new(128, 4, 128),
            world_origin: WorldPos::ZERO,
        }
    }
}

impl WorldGenConfig {
    /// Fixed-point size of 1 voxel in `world_geo` units (`1/1024 m`).
    #[inline]
    pub fn voxel_fp(&self) -> i64 {
        ((self.voxel_scale.max(0.05) as f64) * (FIXED_SCALE as f64))
            .round()
            .max(1.0) as i64
    }

    /// Construct the deterministic [`ProceduralGeology`] sampler for this world seed.
    #[inline]
    pub fn geology(&self) -> ProceduralGeology {
        ProceduralGeology::new(GeologyConfig {
            world_seed: self.seed,
            ..GeologyConfig::default()
        })
    }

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

    /// Convert an authoritative [`WorldPos`] into integer voxel coordinates relative to `svo_origin`.
    #[inline]
    pub fn world_pos_to_rel_voxel(&self, pos: WorldPos) -> IVec3 {
        let vfp = self.voxel_fp();
        IVec3::new(
            (pos.x - self.world_origin.x).div_euclid(vfp) as i32,
            (pos.y - self.world_origin.y).div_euclid(vfp) as i32,
            (pos.z - self.world_origin.z).div_euclid(vfp) as i32,
        )
    }

    /// Convert relative voxel `(rx, ry, rz)` into an authoritative [`WorldPos`] (column center in XZ).
    #[inline]
    pub fn rel_voxel_to_world_pos(&self, rel: IVec3) -> WorldPos {
        let vfp = self.voxel_fp();
        let half = vfp / 2;
        WorldPos::new(
            self.world_origin.x + (rel.x as i64) * vfp + half,
            self.world_origin.y + (rel.y as i64) * vfp,
            self.world_origin.z + (rel.z as i64) * vfp + half,
        )
    }

    /// Convert relative voxel `(vx, vy, vz)` into SVO grid coordinates.
    #[inline]
    pub fn rel_to_svo(
        &self,
        rel: IVec3,
    ) -> IVec3 {
        self.svo_origin + rel
    }

    /// Convert an authoritative [`WorldPos`] directly into SVO grid coordinates.
    #[inline]
    pub fn world_pos_to_svo(&self, pos: WorldPos) -> IVec3 {
        self.rel_to_svo(self.world_pos_to_rel_voxel(pos))
    }

    /// Convert SVO grid coordinates into an authoritative [`WorldPos`].
    #[inline]
    pub fn svo_to_world_pos(&self, svo: IVec3) -> WorldPos {
        self.rel_voxel_to_world_pos(svo - self.svo_origin)
    }

    /// Sample deterministic geology + `TerrainEditLog` at an authoritative [`WorldPos`],
    /// returning `None` if `(pos.x, pos.z)` is outside a `BoundedMap`.
    pub fn sample_surface_world(
        &self,
        pos: WorldPos,
        edits: &TerrainEditLog,
    ) -> Option<SurfaceSample> {
        let rel = self.world_pos_to_rel_voxel(pos);
        if !self.in_map_bounds_rel(rel.x, rel.z) {
            return None;
        }
        self.geology().sample_surface(pos, edits)
    }

    /// Deterministic surface height in relative voxels at relative voxel `(rx, rz)`.
    pub fn sample_surface_voxel_y(
        &self,
        rx: i32,
        rz: i32,
    ) -> i32 {
        let pos = self.rel_voxel_to_world_pos(IVec3::new(rx, 0, rz));
        let empty = TerrainEditLog::new();
        let Some(sample) = self.geology().sample_surface(pos, &empty) else {
            return 1;
        };
        let vfp = self.voxel_fp();
        ((sample.ground_y - self.world_origin.y).div_euclid(vfp) as i32).max(1)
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
        let pos = WorldPos::from_meters(x as f64, 0.0, z as f64) + self.world_origin;
        let empty = TerrainEditLog::new();
        let sample = self.sample_surface_world(pos, &empty)?;
        let [_, y_m, _] = sample.frame.pos.to_meters_f64();
        let _ = y_m;
        Some((sample.ground_y as f64 / FIXED_SCALE as f64) as f32)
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

/// Vivid river-blue/teal water material for streamed river channels.
const RIVER_WATER_MATERIAL: VoxelMaterial = VoxelMaterial::new(34, 132, 216, 4);

/// Map a [`SurfaceSample`] to `(surface_material, subsurface_material)` using
/// substrate, fertility, moisture, and desire-path trample wear.
#[inline]
pub fn surface_sample_materials(sample: &SurfaceSample) -> (VoxelMaterial, VoxelMaterial) {
    let dirt = VoxelMaterial::unpack(MATERIAL_DIRT);
    let stone = VoxelMaterial::unpack(MATERIAL_STONE);
    let is_wet_shoreline = sample.water_depth() > 0 || sample.water_table_depth_q8 <= 195;

    let meadow_grass = |fert_q8: u8, moist_q8: u8, wear_q8: u8| -> VoxelMaterial {
        let fert = (fert_q8 as f32) / 255.0;
        let moist = (moist_q8 as f32) / 255.0;
        let wear = (wear_q8 as f32) / 255.0;
        let lush = (fert * 0.65 + moist * 0.35).clamp(0.0, 1.0);
        let grass_r = 92.0 + (48.0 - 92.0) * lush;
        let grass_g = 156.0 + (188.0 - 156.0) * lush;
        let grass_b = 50.0 + (42.0 - 50.0) * lush;
        // Desire-path wear blends grass toward compacted dirt.
        let r = (grass_r + (124.0 - grass_r) * wear).round() as u8;
        let g = (grass_g + (90.0 - grass_g) * wear).round() as u8;
        let b = (grass_b + (56.0 - grass_b) * wear).round() as u8;
        VoxelMaterial::new(r, g, b, 19)
    };

    match sample.substrate {
        SubstrateKind::AlluvialSilt => {
            if !is_wet_shoreline && sample.soil_fertility_q8 > 90 {
                (
                    meadow_grass(
                        sample.soil_fertility_q8,
                        sample.moisture_q8,
                        sample.trample_wear_q8,
                    ),
                    dirt,
                )
            } else {
                let wet = (sample.moisture_q8 as f32) / 255.0;
                let r = (182.0 - wet * 26.0).round() as u8;
                let g = (154.0 - wet * 22.0).round() as u8;
                let b = (104.0 - wet * 16.0).round() as u8;
                (VoxelMaterial::new(r, g, b, 24), dirt)
            }
        }
        SubstrateKind::Topsoil => (
            meadow_grass(
                sample.soil_fertility_q8,
                sample.moisture_q8,
                sample.trample_wear_q8,
            ),
            dirt,
        ),
        SubstrateKind::Clay => {
            if !is_wet_shoreline && sample.soil_fertility_q8 > 90 {
                (
                    meadow_grass(
                        sample.soil_fertility_q8,
                        sample.moisture_q8,
                        sample.trample_wear_q8,
                    ),
                    dirt,
                )
            } else {
                (VoxelMaterial::new(164, 118, 84, 22), dirt)
            }
        }
        SubstrateKind::Limestone => (VoxelMaterial::new(204, 198, 180, 26), stone),
        SubstrateKind::Granite => (VoxelMaterial::new(68, 66, 72, 28), stone),
        SubstrateKind::IronVein => (VoxelMaterial::new_metallic(158, 98, 76, 16, true), stone),
        SubstrateKind::CopperCoalVein => (VoxelMaterial::new(78, 118, 102, 20), stone),
    }
}

/// Tracks streamed `(rx, rz)` horizontal terrain regions inside a [`VoxelWorld`].
#[derive(Resource, Clone, Debug, Default)]
pub struct RegionPager {
    loaded_regions: HashMap<IVec2, Vec<IVec3>>,
    bounded_generated: bool,
    applied_edit_count: usize,
    dirty_regions: HashSet<IVec2>,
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

    pub fn applied_edit_count(&self) -> usize {
        self.applied_edit_count
    }

    pub fn has_dirty_regions(&self) -> bool {
        !self.dirty_regions.is_empty()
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
        self.applied_edit_count = 0;
        self.dirty_regions.clear();
    }

    /// Incrementally detect new [`TerrainEditOp`] entries in `edits`, mark only
    /// overlapping loaded regions dirty, and re-stream them into `world`.
    ///
    /// Returns the number of dirty regions re-streamed.
    pub fn sync_terrain_edits(
        &mut self,
        world: &mut VoxelWorld,
        config: &WorldGenConfig,
        edits: &TerrainEditLog,
    ) -> usize {
        let ops = edits.ops();
        if ops.len() < self.applied_edit_count {
            self.applied_edit_count = 0;
            for &key in self.loaded_regions.keys() {
                self.dirty_regions.insert(key);
            }
        }

        for op in &ops[self.applied_edit_count..] {
            self.mark_regions_dirty_for_op(config, op);
        }
        self.applied_edit_count = ops.len();

        if self.dirty_regions.is_empty() {
            return 0;
        }

        let side = 1i32 << world.max_depth;
        let geology = config.geology();
        let dirty: Vec<IVec2> = self.dirty_regions.drain().collect();
        let mut restreamed = 0usize;

        for key in dirty {
            let Some(old_voxels) = self.loaded_regions.remove(&key) else {
                continue;
            };
            for v in old_voxels {
                world.remove_voxel(v);
            }
            let mut new_voxels = Vec::new();
            match config.mode {
                WorldMapMode::BoundedMap { size_x, size_z } => {
                    let half_x = (size_x as i32) / 2;
                    let half_z = (size_z as i32) / 2;
                    for rz in -half_z..half_z {
                        for rx in -half_x..half_x {
                            Self::fill_column_geology(
                                world,
                                config,
                                &geology,
                                edits,
                                None,
                                rx,
                                rz,
                                side,
                                &mut new_voxels,
                            );
                        }
                    }
                }
                WorldMapMode::OpenWorld { region_size, .. } => {
                    let rs = region_size.max(8) as i32;
                    let rx0 = key.x * rs;
                    let rz0 = key.y * rs;
                    for rz in rz0..(rz0 + rs) {
                        for rx in rx0..(rx0 + rs) {
                            Self::fill_column_geology(
                                world,
                                config,
                                &geology,
                                edits,
                                None,
                                rx,
                                rz,
                                side,
                                &mut new_voxels,
                            );
                        }
                    }
                }
            }
            self.loaded_regions.insert(key, new_voxels);
            restreamed += 1;
        }

        restreamed
    }

    /// Incrementally update top surface voxel materials for up to `max_cells` dirty
    /// `2m × 2m` [`SurfaceWearMap`] cells without re-streaming full terrain regions.
    ///
    /// Returns the number of dirty cells that overlapped loaded regions and were updated.
    pub fn sync_surface_wear(
        &mut self,
        voxel_world: &mut VoxelWorld,
        config: &WorldGenConfig,
        geology: &ProceduralGeology,
        edits: &TerrainEditLog,
        wear: &mut SurfaceWearMap,
        max_cells: usize,
    ) -> usize {
        let dirty = wear.take_dirty_cells(max_cells);
        if dirty.is_empty() {
            return 0;
        }
        let svo_side = 1i32 << voxel_world.max_depth;
        let vfp = config.voxel_fp();
        let mut updated_cells = 0usize;

        let wear_cell_fp = WEAR_CELL_SIZE_M * FIXED_SCALE;
        for (cell_x, cell_z, _wear_q8) in dirty {
            let min_x_fp = (cell_x as i64) * wear_cell_fp;
            let max_x_fp = ((cell_x + 1) as i64) * wear_cell_fp - 1;
            let min_z_fp = (cell_z as i64) * wear_cell_fp;
            let max_z_fp = ((cell_z + 1) as i64) * wear_cell_fp - 1;

            let min_rel = config.world_pos_to_rel_voxel(WorldPos::new(min_x_fp, 0, min_z_fp));
            let max_rel = config.world_pos_to_rel_voxel(WorldPos::new(max_x_fp, 0, max_z_fp));

            let mut cell_touched = false;
            for rz in min_rel.z..=max_rel.z {
                for rx in min_rel.x..=max_rel.x {
                    let is_loaded = match config.mode {
                        WorldMapMode::BoundedMap { .. } => {
                            self.bounded_generated && config.in_map_bounds_rel(rx, rz)
                        }
                        WorldMapMode::OpenWorld { region_size, .. } => {
                            let rs = region_size.max(8) as i32;
                            let key = IVec2::new(rx.div_euclid(rs), rz.div_euclid(rs));
                            self.loaded_regions.contains_key(&key)
                        }
                    };
                    if !is_loaded {
                        continue;
                    }

                    let col_pos = config.rel_voxel_to_world_pos(IVec3::new(rx, 0, rz));
                    let sample = geology.sample_surface_with_wear(col_pos, edits, wear);
                    if sample.water_surface_y > sample.ground_y {
                        continue;
                    }
                    let top_y = (sample.ground_y - config.world_origin.y).div_euclid(vfp) as i32;
                    let svo = config.rel_to_svo(IVec3::new(rx, top_y, rz));
                    if svo.x < 0
                        || svo.y < 0
                        || svo.z < 0
                        || svo.x >= svo_side
                        || svo.y >= svo_side
                        || svo.z >= svo_side
                    {
                        continue;
                    }
                    let (surface_mat, _) = surface_sample_materials(&sample);
                    voxel_world.set_voxel(svo, surface_mat);
                    cell_touched = true;
                }
            }
            if cell_touched {
                updated_cells += 1;
            }
        }

        updated_cells
    }

    fn mark_regions_dirty_for_op(&mut self, config: &WorldGenConfig, op: &TerrainEditOp) {
        match config.mode {
            WorldMapMode::BoundedMap { .. } => {
                if self.bounded_generated {
                    self.dirty_regions.insert(IVec2::ZERO);
                }
            }
            WorldMapMode::OpenWorld { region_size, .. } => {
                let rs = region_size.max(8) as i32;
                let (min_x, min_z, max_x, max_z) = op.bounds_xz();
                let min_rel = config.world_pos_to_rel_voxel(WorldPos::new(min_x, 0, min_z));
                let max_rel = config.world_pos_to_rel_voxel(WorldPos::new(max_x, 0, max_z));
                let r_min_x = min_rel.x.div_euclid(rs);
                let r_max_x = max_rel.x.div_euclid(rs);
                let r_min_z = min_rel.z.div_euclid(rs);
                let r_max_z = max_rel.z.div_euclid(rs);
                for rz in r_min_z..=r_max_z {
                    for rx in r_min_x..=r_max_x {
                        let key = IVec2::new(rx, rz);
                        if self.loaded_regions.contains_key(&key) {
                            self.dirty_regions.insert(key);
                        }
                    }
                }
            }
        }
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
        let empty = TerrainEditLog::new();
        self.stream_around_focus_with_edits(
            world,
            config,
            focus_world_xz,
            max_regions_per_step,
            &empty,
        )
    }

    /// Stream terrain regions around `focus_world_xz` while evaluating
    /// [`ProceduralGeology`] + [`TerrainEditLog`] and incrementally re-streaming any
    /// dirty regions overlapping new terrain edits.
    pub fn stream_around_focus_with_edits(
        &mut self,
        world: &mut VoxelWorld,
        config: &WorldGenConfig,
        focus_world_xz: Vec2,
        max_regions_per_step: usize,
        edits: &TerrainEditLog,
    ) -> (usize, usize) {
        self.stream_around_focus_with_edits_and_wear(
            world,
            config,
            focus_world_xz,
            max_regions_per_step,
            edits,
            None,
        )
    }

    /// Stream terrain regions around `focus_world_xz` while evaluating
    /// [`ProceduralGeology`] + [`TerrainEditLog`] + optional [`SurfaceWearMap`]
    /// and incrementally re-streaming any dirty regions overlapping new terrain edits.
    pub fn stream_around_focus_with_edits_and_wear(
        &mut self,
        world: &mut VoxelWorld,
        config: &WorldGenConfig,
        focus_world_xz: Vec2,
        max_regions_per_step: usize,
        edits: &TerrainEditLog,
        wear: Option<&SurfaceWearMap>,
    ) -> (usize, usize) {
        self.sync_terrain_edits(world, config, edits);
        let side = 1i32 << world.max_depth;
        let geology = config.geology();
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
                        Self::fill_column_geology(
                            world,
                            config,
                            &geology,
                            edits,
                            wear,
                            rx,
                            rz,
                            side,
                            &mut voxels,
                        );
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
                            Self::fill_column_geology(
                                world,
                                config,
                                &geology,
                                edits,
                                wear,
                                rx,
                                rz,
                                side,
                                &mut voxels,
                            );
                        }
                    }
                    self.loaded_regions.insert(key, voxels);
                    generated += 1;
                }

                (generated, evicted)
            }
        }
    }

    fn fill_column_geology(
        world: &mut VoxelWorld,
        config: &WorldGenConfig,
        geology: &ProceduralGeology,
        edits: &TerrainEditLog,
        wear: Option<&SurfaceWearMap>,
        rx: i32,
        rz: i32,
        svo_side: i32,
        out_voxels: &mut Vec<IVec3>,
    ) {
        let col_pos = config.rel_voxel_to_world_pos(IVec3::new(rx, 0, rz));
        let Some(sample) = (match wear {
            Some(w) => Some(geology.sample_surface_with_wear(col_pos, edits, w)),
            None => geology.sample_surface(col_pos, edits),
        }) else {
            return;
        };
        let vfp = config.voxel_fp();
        let top_y = (sample.ground_y - config.world_origin.y).div_euclid(vfp) as i32;
        let (surface_mat, sub_mat) = surface_sample_materials(&sample);

        // Fill an 8-voxel solid subsurface column so CraterImpact carves and steep hills never punch into void.
        let min_y = top_y - 7;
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

        // Fill water voxels from ground_y up to water_surface_y whenever open water is present.
        if sample.water_surface_y > sample.ground_y {
            let water_vy_raw = (sample.water_surface_y - config.world_origin.y).div_euclid(vfp) as i32;
            let water_top_y = water_vy_raw.max(top_y + 1);
            let water_mat = RIVER_WATER_MATERIAL;
            for ry in (top_y + 1)..=water_top_y {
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
                world.set_voxel(svo, water_mat);
                out_voxels.push(svo);
            }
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
        assert!((h_half - h_quarter).abs() < 1e-4);

        // Outside 32×32 at 0.5m/voxel (half-extent = 8m) must return None / false.
        assert!(cfg_half.surface_height_world(20.0, 0.0).is_none());
        assert!(!cfg_half.can_place_footprint_world(Vec3::new(20.0, 0.0, 0.0), Vec3::ONE));
        assert!(cfg_half.can_place_footprint_world(Vec3::ZERO, Vec3::ONE));
    }

    #[test]
    fn region_pager_streams_upland_river_water_and_re_streams_crater_edits() {
        let config = WorldGenConfig {
            seed: 0x5EED_0003,
            mode: WorldMapMode::OpenWorld {
                region_size: 16,
                active_radius_regions: 2,
            },
            voxel_scale: DEFAULT_SURFACE_VOXEL_SCALE_M,
            svo_origin: IVec3::new(128, 16, 128),
            ..Default::default()
        };
        let mut world = VoxelWorld::new(8);
        let mut pager = RegionPager::default();
        let mut edits = TerrainEditLog::new();

        pager.stream_around_focus_with_edits(&mut world, &config, Vec2::ZERO, 32, &edits);

        // Verify river centerline at z = 0m has MATERIAL_WATER voxels above ground_y.
        let geology = config.geology();
        let cx_fp = geology.river_center_x_fp(0);
        let river_pos = WorldPos::new(cx_fp, 0, 0);
        let river_sample = config.sample_surface_world(river_pos, &edits).unwrap();
        assert!(river_sample.water_surface_y > river_sample.ground_y);

        let vfp = config.voxel_fp();
        let rel_xz = config.world_pos_to_rel_voxel(river_pos);
        let ground_vy = (river_sample.ground_y - config.world_origin.y).div_euclid(vfp) as i32;
        let water_svo = config.rel_to_svo(IVec3::new(rel_xz.x, ground_vy + 1, rel_xz.z));
        let water_mat = world.get_voxel(water_svo).expect("river channel must have water voxel");
        assert_eq!(water_mat, RIVER_WATER_MATERIAL);

        // Append a CraterImpact away from the river and verify incremental dirty re-stream.
        let crater_pos = WorldPos::from_whole_meters(16, 0, 0);
        let before_sample = config.sample_surface_world(crater_pos, &edits).unwrap();
        let before_rel = config.world_pos_to_rel_voxel(crater_pos);
        let before_vy = (before_sample.ground_y - config.world_origin.y).div_euclid(vfp) as i32;
        let before_svo = config.rel_to_svo(IVec3::new(before_rel.x, before_vy, before_rel.z));
        assert!(world.get_voxel(before_svo).is_some());

        edits.push(TerrainEditOp::CraterImpact {
            center: crater_pos,
            radius_fp: 6 * FIXED_SCALE,
            depth_fp: 4 * FIXED_SCALE,
            rim_height_fp: 1 * FIXED_SCALE,
        });
        let restreamed = pager.sync_terrain_edits(&mut world, &config, &edits);
        assert!(restreamed >= 1 && restreamed <= 4, "only overlapping regions should re-stream, got {restreamed}");
        assert_eq!(pager.applied_edit_count(), 1);
        // Old pre-crater surface voxel must now be carved out (air).
        assert!(world.get_voxel(before_svo).is_none());
    }

    #[test]
    fn river_shoreline_and_valley_meadow_materials() {
        let config = WorldGenConfig {
            seed: 0x5EED_0003,
            mode: WorldMapMode::OpenWorld {
                region_size: 16,
                active_radius_regions: 2,
            },
            voxel_scale: DEFAULT_SURFACE_VOXEL_SCALE_M,
            svo_origin: IVec3::new(128, 16, 128),
            ..Default::default()
        };
        let geology = config.geology();
        let edits = TerrainEditLog::new();
        let cx_fp = geology.river_center_x_fp(0);

        // River centerline (0m): open water above riverbed.
        let river_sample = geology
            .sample_surface(WorldPos::new(cx_fp, 0, 0), &edits)
            .unwrap();
        assert!(river_sample.water_depth() > 0);
        let (river_bed, _) = surface_sample_materials(&river_sample);
        assert_eq!((river_bed.r, river_bed.g, river_bed.b), (156, 132, 88));
        assert_eq!(
            (RIVER_WATER_MATERIAL.r, RIVER_WATER_MATERIAL.g, RIVER_WATER_MATERIAL.b),
            (34, 132, 216)
        );

        // Shoreline (1.5m outside 6m river half-width => 7.5m from centerline): sandy ochre bank.
        let shore_sample = geology
            .sample_surface(WorldPos::new(cx_fp + (750 * FIXED_SCALE) / 100, 0, 0), &edits)
            .unwrap();
        assert!(shore_sample.water_table_depth_q8 <= 195);
        let (shore_mat, _) = surface_sample_materials(&shore_sample);
        assert!(
            shore_mat.r > shore_mat.g && shore_mat.g > shore_mat.b,
            "shoreline should be sandy ochre, got rgb=({}, {}, {})",
            shore_mat.r,
            shore_mat.g,
            shore_mat.b
        );

        // Valley meadow (10m, 12m, 20m from centerline): lush green meadow turf (G > R, G > B).
        for dist_m in [10i64, 12, 20] {
            let meadow_sample = geology
                .sample_surface(WorldPos::new(cx_fp + dist_m * FIXED_SCALE, 0, 0), &edits)
                .unwrap();
            let (meadow_mat, _) = surface_sample_materials(&meadow_sample);
            assert!(
                meadow_mat.g > meadow_mat.r && meadow_mat.g > meadow_mat.b,
                "valley meadow at {dist_m}m should be green turf (G > R && G > B), got rgb=({}, {}, {}) (wt_q8={})",
                meadow_mat.r,
                meadow_mat.g,
                meadow_mat.b,
                meadow_sample.water_table_depth_q8,
            );
        }
    }

    #[test]
    fn sync_surface_wear_updates_worn_columns_within_budget_without_restreaming() {
        let config = WorldGenConfig {
            seed: 0x5EED_0003,
            mode: WorldMapMode::OpenWorld {
                region_size: 16,
                active_radius_regions: 2,
            },
            voxel_scale: DEFAULT_SURFACE_VOXEL_SCALE_M,
            svo_origin: IVec3::new(128, 16, 128),
            ..Default::default()
        };
        let mut world = VoxelWorld::new(8);
        let mut pager = RegionPager::default();
        let edits = TerrainEditLog::new();
        let geology = config.geology();

        pager.stream_around_focus_with_edits(&mut world, &config, Vec2::ZERO, 32, &edits);
        let initial_regions = pager.loaded_region_count();
        assert!(initial_regions > 0);

        // Pick a dry meadow position away from the river so grass tints toward dirt.
        let cx_fp = geology.river_center_x_fp(0);
        let pos_a = WorldPos::new(cx_fp + 12 * FIXED_SCALE, 0, 0);
        let pos_b = WorldPos::new(cx_fp + 14 * FIXED_SCALE, 0, 0);
        let pos_c = WorldPos::new(cx_fp + 16 * FIXED_SCALE, 0, 0);

        let vfp = config.voxel_fp();
        let sample_before = geology.sample_surface(pos_a, &edits).unwrap();
        let rel_a = config.world_pos_to_rel_voxel(pos_a);
        let top_vy = (sample_before.ground_y - config.world_origin.y).div_euclid(vfp) as i32;
        let svo_a = config.rel_to_svo(IVec3::new(rel_a.x, top_vy, rel_a.z));
        let mat_before = world.get_voxel(svo_a).expect("meadow surface voxel must exist");

        let mut wear = SurfaceWearMap::new();
        wear.add_wear(pos_a, 240);
        wear.add_wear(pos_b, 240);
        wear.add_wear(pos_c, 240);

        // Budget of 2 cells should update 2 cells and leave 1 dirty cell for the next frame.
        let updated_1 = pager.sync_surface_wear(&mut world, &config, &geology, &edits, &mut wear, 2);
        assert_eq!(updated_cells_check(updated_1), 2);
        assert_eq!(pager.loaded_region_count(), initial_regions);

        let mat_after = world.get_voxel(svo_a).expect("worn surface voxel must exist");
        assert_ne!(
            mat_before, mat_after,
            "sync_surface_wear must tint worn grass voxel toward compacted dirt"
        );
        assert!(
            mat_after.r > mat_before.r && mat_after.g < mat_before.g,
            "worn turf should shift warmer/browner: before={mat_before:?}, after={mat_after:?}"
        );

        // Second call drains the remaining 1 dirty cell.
        let updated_2 = pager.sync_surface_wear(&mut world, &config, &geology, &edits, &mut wear, 2);
        assert_eq!(updated_2, 1);

        // Third call has no dirty cells left.
        let updated_3 = pager.sync_surface_wear(&mut world, &config, &geology, &edits, &mut wear, 64);
        assert_eq!(updated_3, 0);
    }

    fn updated_cells_check(v: usize) -> usize {
        v
    }
}
