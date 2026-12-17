//! Geological substrates, altitude-aware surface samples, terrain edit logs,
//! and procedural watershed geology.

use serde::{Deserialize, Serialize};

use crate::coords::{Bam16, WorldPos};
use crate::fixed_math::{
    atan2_bam16, clamp_i32, isqrt_u128, lerp_i64_q15, sin_cos_q15, FIXED_SCALE, Q15_ONE,
};
use crate::topology::{world_pos_to_cube_face_uv, SectorId, SurfaceFrame, SurfaceTopology};
use crate::wear::SurfaceWearMap;
use crate::DEFAULT_SECTOR_SIZE_M;

/// Geological substrate class exposed at or below the terrain surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum SubstrateKind {
    #[default]
    Topsoil = 0,
    AlluvialSilt = 1,
    Clay = 2,
    Limestone = 3,
    Granite = 4,
    IronVein = 5,
    CopperCoalVein = 6,
}

/// Altitude-aware deterministic surface, hydrology, aquifer, and soil sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SurfaceSample {
    pub frame: SurfaceFrame,
    /// Solid ground elevation in fixed-point world units (`1/1024 m`).
    pub ground_y: i64,
    /// Water surface elevation in fixed-point world units (`> ground_y` indicates open water/river).
    pub water_surface_y: i64,
    /// Dominant surface water flow direction (for sloped upland rivers/streams).
    pub water_flow_dir_bam: Bam16,
    /// Depth below `ground_y` to the local aquifer/water table in Q8 meters (`1/256 m`, used by `#9 Well / Aquifer Tap`).
    pub water_table_depth_q8: u16,
    /// Tillable topsoil thickness above bedrock/subsoil in Q8 meters (`1/256 m`, used by farms/trenching).
    pub soil_depth_q8: u16,
    /// Exposed geological substrate at this surface point.
    pub substrate: SubstrateKind,
    /// Soil fertility (`0..=255`, drives flora/crop yield & analytical grass shading).
    pub soil_fertility_q8: u8,
    /// Local soil moisture (`0..=255`, drives flora regrowth, mud, & analytical grass shading).
    pub moisture_q8: u8,
    /// Canopy cover density (`0..=255`, buffers moisture & light).
    pub canopy_q8: u8,
    /// Desire-path compaction (`0..=255`, increases movement/handcart speed & bares grass).
    pub trample_wear_q8: u8,
}

impl Default for SurfaceSample {
    fn default() -> Self {
        Self {
            frame: SurfaceFrame::default(),
            ground_y: 0,
            water_surface_y: 0,
            water_flow_dir_bam: Bam16::ZERO,
            water_table_depth_q8: 512,
            soil_depth_q8: 256,
            substrate: SubstrateKind::Topsoil,
            soil_fertility_q8: 160,
            moisture_q8: 128,
            canopy_q8: 0,
            trample_wear_q8: 0,
        }
    }
}

impl SurfaceSample {
    /// Returns water depth in fixed-point units (`0` if dry).
    #[inline]
    pub const fn water_depth(&self) -> i64 {
        if self.water_surface_y > self.ground_y {
            self.water_surface_y - self.ground_y
        } else {
            0
        }
    }

    /// Returns `Some(water_surface_y)` when open surface water is present (`water_surface_y > ground_y`).
    #[inline]
    pub const fn water_surface_opt(&self) -> Option<i64> {
        if self.water_surface_y > self.ground_y {
            Some(self.water_surface_y)
        } else {
            None
        }
    }
}

/// Compact parametric terrain edit operation layered on top of [`ProceduralGeology`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TerrainEditOp {
    /// Spherical excavation (tunnel mouth, blast cavity, mine cut).
    SphereCarve { center: WorldPos, radius_fp: i64 },
    /// Ballistic or orbital crater with rim uplift and inner bowl depth.
    CraterImpact {
        center: WorldPos,
        radius_fp: i64,
        depth_fp: i64,
        rim_height_fp: i64,
    },
    /// Rectangular/circular foundation leveling for structures (`BuildSpec` pad prep).
    FlattenPad {
        center: WorldPos,
        half_extents_fp: [i64; 2],
        target_y: i64,
        yaw: Bam16,
    },
    /// Single fine voxel material delta (fallback for surgical edits).
    VoxelDelta { pos: WorldPos, material_id: u16 },
}

impl TerrainEditOp {
    /// Returns conservative horizontal `(min_x, min_z, max_x, max_z)` fixed-point bounds
    /// for dirty-region invalidation (`P0.3`).
    #[inline]
    pub const fn bounds_xz(&self) -> (i64, i64, i64, i64) {
        match *self {
            Self::SphereCarve { center, radius_fp }
            | Self::CraterImpact {
                center, radius_fp, ..
            } => {
                let r = if radius_fp > 0 { radius_fp } else { 0 };
                (center.x - r, center.z - r, center.x + r, center.z + r)
            }
            Self::FlattenPad {
                center,
                half_extents_fp,
                ..
            } => {
                let hx = half_extents_fp[0].abs();
                let hz = half_extents_fp[1].abs();
                let bound = hx + hz;
                (
                    center.x - bound,
                    center.z - bound,
                    center.x + bound,
                    center.z + bound,
                )
            }
            Self::VoxelDelta { pos, .. } => {
                let half = FIXED_SCALE / 2;
                (pos.x - half, pos.z - half, pos.x + half, pos.z + half)
            }
        }
    }

    /// Returns conservative 3D `(min, max)` [`WorldPos`] AABB for dirty-region invalidation.
    #[inline]
    pub const fn bounds_aabb(&self) -> (WorldPos, WorldPos) {
        let (min_x, min_z, max_x, max_z) = self.bounds_xz();
        match *self {
            Self::SphereCarve { center, radius_fp } => {
                let r = if radius_fp > 0 { radius_fp } else { 0 };
                (
                    WorldPos::new(min_x, center.y - r, min_z),
                    WorldPos::new(max_x, center.y + r, max_z),
                )
            }
            Self::CraterImpact {
                center,
                depth_fp,
                rim_height_fp,
                ..
            } => {
                let d = if depth_fp > 0 { depth_fp } else { 0 };
                let rim = if rim_height_fp > 0 { rim_height_fp } else { 0 };
                (
                    WorldPos::new(min_x, center.y - d - 32 * FIXED_SCALE, min_z),
                    WorldPos::new(max_x, center.y + rim + 32 * FIXED_SCALE, max_z),
                )
            }
            Self::FlattenPad { target_y, .. } => (
                WorldPos::new(min_x, target_y - 32 * FIXED_SCALE, min_z),
                WorldPos::new(max_x, target_y + 32 * FIXED_SCALE, max_z),
            ),
            Self::VoxelDelta { pos, .. } => {
                let half = FIXED_SCALE / 2;
                (
                    WorldPos::new(min_x, pos.y - half, min_z),
                    WorldPos::new(max_x, pos.y + half, max_z),
                )
            }
        }
    }

    #[inline]
    pub fn hash_into(&self, h: &mut u64) {
        let mix = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= b as u64;
                *h = h.wrapping_mul(0x0000_0100_0000_01B3);
            }
        };
        match *self {
            Self::SphereCarve { center, radius_fp } => {
                mix(h, &[0u8]);
                mix(h, &center.x.to_le_bytes());
                mix(h, &center.y.to_le_bytes());
                mix(h, &center.z.to_le_bytes());
                mix(h, &radius_fp.to_le_bytes());
            }
            Self::CraterImpact {
                center,
                radius_fp,
                depth_fp,
                rim_height_fp,
            } => {
                mix(h, &[1u8]);
                mix(h, &center.x.to_le_bytes());
                mix(h, &center.y.to_le_bytes());
                mix(h, &center.z.to_le_bytes());
                mix(h, &radius_fp.to_le_bytes());
                mix(h, &depth_fp.to_le_bytes());
                mix(h, &rim_height_fp.to_le_bytes());
            }
            Self::FlattenPad {
                center,
                half_extents_fp,
                target_y,
                yaw,
            } => {
                mix(h, &[2u8]);
                mix(h, &center.x.to_le_bytes());
                mix(h, &center.y.to_le_bytes());
                mix(h, &center.z.to_le_bytes());
                mix(h, &half_extents_fp[0].to_le_bytes());
                mix(h, &half_extents_fp[1].to_le_bytes());
                mix(h, &target_y.to_le_bytes());
                mix(h, &yaw.0.to_le_bytes());
            }
            Self::VoxelDelta { pos, material_id } => {
                mix(h, &[3u8]);
                mix(h, &pos.x.to_le_bytes());
                mix(h, &pos.y.to_le_bytes());
                mix(h, &pos.z.to_le_bytes());
                mix(h, &material_id.to_le_bytes());
            }
        }
    }
}

/// Ordered, serializable, deterministic log of [`TerrainEditOp`]s hashed into `SimWorld::state_hash()`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerrainEditLog {
    ops: Vec<TerrainEditOp>,
}

impl TerrainEditLog {
    pub fn new() -> Self {
        Self { ops: Vec::new() }
    }

    #[inline]
    pub fn push(&mut self, op: TerrainEditOp) {
        self.ops.push(op);
    }

    #[inline]
    pub fn ops(&self) -> &[TerrainEditOp] {
        &self.ops
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.ops.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    pub fn clear(&mut self) {
        self.ops.clear();
    }

    /// Mix all logged terrain edits into an FNV-1a state hash.
    pub fn hash_into(&self, h: &mut u64) {
        let len_bytes = (self.ops.len() as u64).to_le_bytes();
        for &b in &len_bytes {
            *h ^= b as u64;
            *h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
        for op in &self.ops {
            op.hash_into(h);
        }
    }
}

/// Configuration for [`ProceduralGeology`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GeologyConfig {
    pub world_seed: u64,
    pub topology: SurfaceTopology,
    /// Sector edge size in fixed-point units (`DEFAULT_SECTOR_SIZE_M * FIXED_SCALE`).
    pub sector_size_fp: i64,
    /// Sea / lowland basin water level in fixed-point units.
    pub sea_level_y: i64,
}

impl Default for GeologyConfig {
    fn default() -> Self {
        Self {
            world_seed: 0x5EED_0003,
            topology: SurfaceTopology::FlatPlane,
            sector_size_fp: DEFAULT_SECTOR_SIZE_M * FIXED_SCALE,
            sea_level_y: 0,
        }
    }
}

/// Pure integer/fixed-point procedural geology & watershed sampler shared identically
/// by `crates/sim-core` (headless L1 tests & live simulation) and `crates/voxel-svo`
/// (`RegionPager` voxelization).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProceduralGeology {
    pub config: GeologyConfig,
}

impl Default for ProceduralGeology {
    fn default() -> Self {
        Self::new(GeologyConfig::default())
    }
}

impl ProceduralGeology {
    pub const fn new(config: GeologyConfig) -> Self {
        Self { config }
    }

    /// Maps a [`WorldPos`] to its owning [`SectorId`].
    #[inline]
    pub const fn sector_id_of(&self, pos: WorldPos) -> SectorId {
        self.config.topology.sector_id_of(pos, self.config.sector_size_fp)
    }

    /// Returns the river centerline X coordinate (in fixed-point units) for a given `z_fp`
    /// on `FlatPlane` (useful for tests, scenarios, and watershed placement).
    #[inline]
    pub const fn river_center_x_fp(&self, z_fp: i64) -> i64 {
        let seed_phase = (self.config.world_seed & 0xFFFF) as u16;
        let a1 = Bam16((((z_fp / FIXED_SCALE) * 410) as i32 + seed_phase as i32) as u16);
        let a2 = Bam16((((z_fp / FIXED_SCALE) * 1020) as i32 + (seed_phase as i32 * 3)) as u16);
        let (s1, _) = sin_cos_q15(a1);
        let (s2, _) = sin_cos_q15(a2);
        let m1 = ((s1 as i64) * 16 * FIXED_SCALE) / (Q15_ONE as i64);
        let m2 = ((s2 as i64) * 5 * FIXED_SCALE) / (Q15_ONE as i64);
        m1 + m2
    }

    /// Evaluates deterministic layered surface geology (`Base + Watersheds + TerrainEditLog`)
    /// near `near_pos`.
    pub fn sample_surface(
        &self,
        near_pos: WorldPos,
        edits: &TerrainEditLog,
    ) -> Option<SurfaceSample> {
        let frame = self.config.topology.surface_frame(near_pos);
        let (ux, uz, is_planet) = match self.config.topology {
            SurfaceTopology::FlatPlane => (near_pos.x, near_pos.z, false),
            SurfaceTopology::CubeSpherePlanet { .. } => {
                let (face, u_q30, v_q30) = world_pos_to_cube_face_uv(near_pos);
                // Map face-local UV into meter-scale fixed-point coordinates with face offset.
                let face_offset = (face as i64) * 4096 * FIXED_SCALE;
                let lx = ((u_q30 as i128 * 2048 * FIXED_SCALE as i128) >> 30) as i64 + face_offset;
                let lz = ((v_q30 as i128 * 2048 * FIXED_SCALE as i128) >> 30) as i64;
                (lx, lz, true)
            }
        };

        let mut sample = self.sample_base_watershed(frame, ux, uz, is_planet, near_pos);
        self.apply_edits(&mut sample, near_pos, is_planet, edits);
        Some(sample)
    }

    /// Evaluates deterministic layered surface geology (`Base + Watersheds + TerrainEditLog`)
    /// near `pos` and overlays dynamic trample compaction from `wear`.
    #[inline]
    pub fn sample_surface_with_wear(
        &self,
        pos: WorldPos,
        edits: &TerrainEditLog,
        wear: &SurfaceWearMap,
    ) -> SurfaceSample {
        let mut sample = self.sample_surface(pos, edits).unwrap_or_default();
        sample.trample_wear_q8 = sample.trample_wear_q8.max(wear.get_wear_q8(pos));
        sample
    }

    fn sample_base_watershed(
        &self,
        frame: SurfaceFrame,
        ux: i64,
        uz: i64,
        is_planet: bool,
        near_pos: WorldPos,
    ) -> SurfaceSample {
        let seed = self.config.world_seed;
        let river_half_w = 6 * FIXED_SCALE;
        let downstream_z = 256 * FIXED_SCALE;

        // Monotonically non-increasing valley floor from upland (z < 256m) to lowland (z >= 256m).
        let dist_above_mouth = (downstream_z - uz).max(0);
        let valley_floor_y = self.config.sea_level_y + (dist_above_mouth * 24) / 512;
        let river_water_y = valley_floor_y + FIXED_SCALE;

        let cx = self.river_center_x_fp(uz);
        let cx_next = self.river_center_x_fp(uz + FIXED_SCALE);
        let water_flow_dir_bam = atan2_bam16(FIXED_SCALE, cx_next - cx);

        let dx_river = (ux - cx).abs();
        let (ground_y, water_surface_y, in_river) = if dx_river < river_half_w {
            let t_q15 = (((river_half_w - dx_river) as i128 * Q15_ONE as i128)
                / river_half_w as i128) as i32;
            let t2_q15 = ((t_q15 as i64 * t_q15 as i64) >> 15) as i32;
            let channel_depth = ((2 * FIXED_SCALE * t2_q15 as i64) / Q15_ONE as i64)
                + (FIXED_SCALE / 4);
            (river_water_y - channel_depth, river_water_y, true)
        } else {
            let bank_dist = dx_river - river_half_w;
            let ridge_t_q15 = if bank_dist >= 96 * FIXED_SCALE {
                Q15_ONE
            } else {
                let raw = ((bank_dist as i128 * Q15_ONE as i128) / (96 * FIXED_SCALE) as i128) as i32;
                smoothstep_q15(raw)
            };

            let hill_q15 = if is_planet {
                fbm_3d_q15(seed, near_pos.x, near_pos.y, near_pos.z, 64 * FIXED_SCALE, 4)
            } else {
                fbm_2d_q15(seed, ux, uz, 64 * FIXED_SCALE, 4)
            };
            // Hills modulated by distance from river so the channel never gets dammed.
            let hill_amp = (18 * FIXED_SCALE * ridge_t_q15 as i64) / (Q15_ONE as i64);
            let hill_y = ((hill_q15 as i64) * hill_amp) / (Q15_ONE as i64);
            let ridge_uplift = (12 * FIXED_SCALE * ridge_t_q15 as i64) / (Q15_ONE as i64);
            let gy = river_water_y + (FIXED_SCALE / 2) + ridge_uplift + hill_y.max(-FIXED_SCALE / 4);
            let wy = self.config.sea_level_y;
            (gy, wy, wy > gy)
        };

        // Estimate local slope from base elevation differences for strata/rock exposure.
        let step = 2 * FIXED_SCALE;
        let h_px = self.base_height_approx(ux + step, uz, is_planet, near_pos);
        let h_nx = self.base_height_approx(ux - step, uz, is_planet, near_pos);
        let h_pz = self.base_height_approx(ux, uz + step, is_planet, near_pos);
        let h_nz = self.base_height_approx(ux, uz - step, is_planet, near_pos);
        let slope_fp = (h_px - h_nx).abs() + (h_pz - h_nz).abs();

        // Aquifer / water table depth in Q8 meters (0 in river, shallow near banks, deep on ridges).
        let water_table_depth_q8: u16 = if in_river {
            0
        } else {
            let above_river = (ground_y - river_water_y).max(0);
            let raw_q8 = (above_river * 256) / FIXED_SCALE + 64;
            if raw_q8 > u16::MAX as i64 {
                u16::MAX
            } else {
                raw_q8 as u16
            }
        };

        // Moisture (255 in river/banks, tapering with height above water table + noise).
        let moist_noise = (value_noise_2d_q15(seed ^ 0x4D4F_4953, ux, uz, 48 * FIXED_SCALE) >> 9) as i32;
        let moisture_q8: u8 = if in_river {
            255
        } else {
            let depth_penalty = (water_table_depth_q8 as i32) >> 4;
            clamp_i32(225 - depth_penalty + moist_noise, 24, 255) as u8
        };

        // Mineral vein & rock strata classification.
        let vein_noise = value_noise_2d_q15(seed ^ 0x5645_494E, ux, uz, 20 * FIXED_SCALE);
        let elev_above_valley = ground_y - valley_floor_y;
        let substrate = if dx_river <= river_half_w + 8 * FIXED_SCALE {
            SubstrateKind::AlluvialSilt
        } else if dx_river > river_half_w + 16 * FIXED_SCALE && vein_noise > 24_500 {
            if (hash2i(seed ^ 0x4F52_4531, ux / (20 * FIXED_SCALE), uz / (20 * FIXED_SCALE)) & 1) == 0 {
                SubstrateKind::IronVein
            } else {
                SubstrateKind::CopperCoalVein
            }
        } else if slope_fp > 4 * FIXED_SCALE || elev_above_valley > 22 * FIXED_SCALE {
            SubstrateKind::Granite
        } else if slope_fp > 2 * FIXED_SCALE || elev_above_valley > 14 * FIXED_SCALE {
            SubstrateKind::Limestone
        } else if dx_river < 24 * FIXED_SCALE && moisture_q8 > 165 {
            SubstrateKind::Clay
        } else {
            SubstrateKind::Topsoil
        };

        // Soil depth in Q8 meters.
        let soil_depth_q8: u16 = match substrate {
            SubstrateKind::AlluvialSilt => 512,
            SubstrateKind::Clay => 384,
            SubstrateKind::Topsoil => clamp_i32(320 - (slope_fp * 48 / FIXED_SCALE) as i32, 96, 448) as u16,
            SubstrateKind::Limestone => 64,
            SubstrateKind::Granite | SubstrateKind::IronVein | SubstrateKind::CopperCoalVein => 0,
        };

        // Soil fertility (0..=255).
        let soil_fertility_q8: u8 = match substrate {
            SubstrateKind::AlluvialSilt => 235,
            SubstrateKind::Clay => 180,
            SubstrateKind::Topsoil => clamp_i32(140 + ((moisture_q8 as i32) >> 2), 90, 225) as u8,
            SubstrateKind::Limestone => 72,
            SubstrateKind::Granite | SubstrateKind::IronVein | SubstrateKind::CopperCoalVein => 32,
        };

        // Canopy cover (0 in river/rock/veins, patchy forest groves on fertile moist hills).
        let canopy_noise = fbm_2d_q15(seed ^ 0x4341_4E4F, ux, uz, 40 * FIXED_SCALE, 3);
        let canopy_q8: u8 = if in_river || soil_depth_q8 < 96 {
            0
        } else if canopy_noise > 4_000 {
            clamp_i32(((canopy_noise - 4_000) >> 7) + 40, 0, 240) as u8
        } else {
            0
        };

        SurfaceSample {
            frame,
            ground_y,
            water_surface_y,
            water_flow_dir_bam,
            water_table_depth_q8,
            soil_depth_q8,
            substrate,
            soil_fertility_q8,
            moisture_q8,
            canopy_q8,
            trample_wear_q8: 0,
        }
    }

    #[inline]
    fn base_height_approx(&self, ux: i64, uz: i64, is_planet: bool, near_pos: WorldPos) -> i64 {
        let river_half_w = 6 * FIXED_SCALE;
        let downstream_z = 256 * FIXED_SCALE;
        let dist_above_mouth = (downstream_z - uz).max(0);
        let valley_floor_y = self.config.sea_level_y + (dist_above_mouth * 24) / 512;
        let river_water_y = valley_floor_y + FIXED_SCALE;
        let cx = self.river_center_x_fp(uz);
        let dx_river = (ux - cx).abs();
        if dx_river < river_half_w {
            river_water_y - FIXED_SCALE
        } else {
            let bank_dist = dx_river - river_half_w;
            let ridge_t_q15 = if bank_dist >= 96 * FIXED_SCALE {
                Q15_ONE
            } else {
                let raw = ((bank_dist as i128 * Q15_ONE as i128) / (96 * FIXED_SCALE) as i128) as i32;
                smoothstep_q15(raw)
            };
            let hill_q15 = if is_planet {
                fbm_3d_q15(
                    self.config.world_seed,
                    near_pos.x,
                    near_pos.y,
                    near_pos.z,
                    64 * FIXED_SCALE,
                    4,
                )
            } else {
                fbm_2d_q15(self.config.world_seed, ux, uz, 64 * FIXED_SCALE, 4)
            };
            let hill_amp = (18 * FIXED_SCALE * ridge_t_q15 as i64) / (Q15_ONE as i64);
            let hill_y = ((hill_q15 as i64) * hill_amp) / (Q15_ONE as i64);
            let ridge_uplift = (12 * FIXED_SCALE * ridge_t_q15 as i64) / (Q15_ONE as i64);
            river_water_y + (FIXED_SCALE / 2) + ridge_uplift + hill_y.max(-FIXED_SCALE / 4)
        }
    }

    fn apply_edits(
        &self,
        sample: &mut SurfaceSample,
        near_pos: WorldPos,
        is_planet: bool,
        edits: &TerrainEditLog,
    ) {
        for &op in edits.ops() {
            match op {
                TerrainEditOp::CraterImpact {
                    center,
                    radius_fp,
                    depth_fp,
                    rim_height_fp,
                } => {
                    if radius_fp <= 0 {
                        continue;
                    }
                    let d = if is_planet {
                        near_pos.distance_fp(center)
                    } else {
                        near_pos.distance_xz_fp(center)
                    };
                    if d >= radius_fp as u64 {
                        continue;
                    }
                    let aquifer_y =
                        sample.ground_y - ((sample.water_table_depth_q8 as i64 * FIXED_SCALE) >> 8);
                    let r_q15 =
                        ((d as i128 * Q15_ONE as i128) / (radius_fp as i128)) as i32;

                    // Inner bowl: 0..0.75 R (24576 in Q15)
                    let bowl_limit = 24_576i32;
                    if r_q15 < bowl_limit {
                        let u_q15 = ((r_q15 as i64 * Q15_ONE as i64) / bowl_limit as i64) as i32;
                        let u2_q15 = ((u_q15 as i64 * u_q15 as i64) >> 15) as i32;
                        let factor_q15 = Q15_ONE - u2_q15;
                        let cut = (depth_fp.max(0) as i128 * factor_q15 as i128 / Q15_ONE as i128) as i64;
                        sample.ground_y -= cut;
                        sample.canopy_q8 = 0;
                        sample.soil_depth_q8 = 0;
                        if r_q15 < 8_192 && depth_fp >= 4 * FIXED_SCALE {
                            sample.substrate = SubstrateKind::IronVein;
                        } else {
                            sample.substrate = SubstrateKind::Granite;
                        }
                    }

                    // Rim uplift: 0.60..1.00 R (19660..32767)
                    let rim_start = 19_660i32;
                    if r_q15 >= rim_start {
                        let span = Q15_ONE - rim_start;
                        let mid = rim_start + span / 2;
                        let dist_from_peak = (r_q15 - mid).abs();
                        let half_span = (span / 2).max(1);
                        let rim_q15 = clamp_i32(
                            Q15_ONE - (dist_from_peak * Q15_ONE) / half_span,
                            0,
                            Q15_ONE,
                        );
                        let lift = (rim_height_fp.max(0) as i128 * rim_q15 as i128
                            / Q15_ONE as i128) as i64;
                        sample.ground_y += lift;
                        sample.canopy_q8 = 0;
                    }

                    if sample.ground_y < aquifer_y {
                        sample.water_table_depth_q8 = 0;
                        sample.water_surface_y = sample.water_surface_y.max(aquifer_y);
                    } else {
                        let new_depth_q8 = ((sample.ground_y - aquifer_y) * 256) / FIXED_SCALE;
                        sample.water_table_depth_q8 =
                            new_depth_q8.clamp(0, u16::MAX as i64) as u16;
                    }
                }
                TerrainEditOp::SphereCarve { center, radius_fp } => {
                    if radius_fp <= 0 {
                        continue;
                    }
                    let d_xz = near_pos.distance_xz_fp(center);
                    if d_xz < radius_fp as u64 {
                        let r_sq = (radius_fp as u128) * (radius_fp as u128);
                        let d_sq = (d_xz as u128) * (d_xz as u128);
                        let dy = isqrt_u128(r_sq.saturating_sub(d_sq)) as i64;
                        let carve_y = center.y - dy;
                        if carve_y < sample.ground_y {
                            sample.ground_y = carve_y;
                            sample.substrate = SubstrateKind::Granite;
                            sample.soil_depth_q8 = 0;
                            sample.canopy_q8 = 0;
                        }
                    }
                }
                TerrainEditOp::FlattenPad {
                    center,
                    half_extents_fp,
                    target_y,
                    yaw,
                } => {
                    let dx = near_pos.x - center.x;
                    let dz = near_pos.z - center.z;
                    let (sin_y, cos_y) = sin_cos_q15(yaw);
                    let local_x = ((dx as i128 * cos_y as i128 + dz as i128 * sin_y as i128)
                        / Q15_ONE as i128) as i64;
                    let local_z = ((-dx as i128 * sin_y as i128 + dz as i128 * cos_y as i128)
                        / Q15_ONE as i128) as i64;
                    if local_x.abs() <= half_extents_fp[0].abs()
                        && local_z.abs() <= half_extents_fp[1].abs()
                    {
                        sample.ground_y = target_y;
                        sample.canopy_q8 = 0;
                        if sample.trample_wear_q8 < 128 {
                            sample.trample_wear_q8 = 128;
                        }
                    }
                }
                TerrainEditOp::VoxelDelta { pos, material_id } => {
                    let half = FIXED_SCALE / 2;
                    if (near_pos.x - pos.x).abs() <= half && (near_pos.z - pos.z).abs() <= half {
                        if material_id == 0 {
                            sample.ground_y = sample.ground_y.min(pos.y - half);
                        } else {
                            sample.ground_y = sample.ground_y.max(pos.y + half);
                        }
                    }
                }
            }
        }
    }
}

#[inline]
const fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[inline]
const fn hash2i(seed: u64, ix: i64, iz: i64) -> u64 {
    let mx = (ix as u64).wrapping_mul(0x517C_C1B7_2722_0A95);
    let mz = (iz as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    splitmix64(seed ^ mx ^ mz.rotate_left(17))
}

#[inline]
const fn hash3i(seed: u64, ix: i64, iy: i64, iz: i64) -> u64 {
    let mx = (ix as u64).wrapping_mul(0x517C_C1B7_2722_0A95);
    let my = (iy as u64).wrapping_mul(0xD1B5_4A32_D192_ED03);
    let mz = (iz as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    splitmix64(seed ^ mx ^ my.rotate_left(21) ^ mz.rotate_left(41))
}

#[inline]
const fn smoothstep_q15(t_q15: i32) -> i32 {
    let t = clamp_i32(t_q15, 0, Q15_ONE) as i64;
    let t2 = (t * t) >> 15;
    let three_minus_2t = 3 * (Q15_ONE as i64) - 2 * t;
    ((t2 * three_minus_2t) >> 15) as i32
}

#[inline]
const fn hash_to_q15(h: u64) -> i64 {
    ((h & 0xFFFF) as i64) - 32_767
}

#[inline]
const fn value_noise_2d_q15(seed: u64, x_fp: i64, z_fp: i64, cell_size_fp: i64) -> i32 {
    let cell = if cell_size_fp > 0 { cell_size_fp } else { FIXED_SCALE };
    let ix = x_fp.div_euclid(cell);
    let iz = z_fp.div_euclid(cell);
    let rx = x_fp.rem_euclid(cell);
    let rz = z_fp.rem_euclid(cell);
    let fx_q15 = smoothstep_q15(((rx as i128 * Q15_ONE as i128) / cell as i128) as i32);
    let fz_q15 = smoothstep_q15(((rz as i128 * Q15_ONE as i128) / cell as i128) as i32);

    let v00 = hash_to_q15(hash2i(seed, ix, iz));
    let v10 = hash_to_q15(hash2i(seed, ix + 1, iz));
    let v01 = hash_to_q15(hash2i(seed, ix, iz + 1));
    let v11 = hash_to_q15(hash2i(seed, ix + 1, iz + 1));

    let nx0 = lerp_i64_q15(v00, v10, fx_q15);
    let nx1 = lerp_i64_q15(v01, v11, fx_q15);
    lerp_i64_q15(nx0, nx1, fz_q15) as i32
}

#[inline]
const fn fbm_2d_q15(
    seed: u64,
    x_fp: i64,
    z_fp: i64,
    base_cell_fp: i64,
    octaves: u32,
) -> i32 {
    let mut sum: i64 = 0;
    let mut amp: i64 = 16_384;
    let mut norm: i64 = 0;
    let mut cell = base_cell_fp;
    let mut i = 0u32;
    while i < octaves {
        let n = value_noise_2d_q15(seed ^ (i as u64).wrapping_mul(0x9E37_79B9), x_fp, z_fp, cell);
        sum += (n as i64) * amp;
        norm += amp;
        amp >>= 1;
        cell = if cell > FIXED_SCALE * 2 { cell >> 1 } else { FIXED_SCALE };
        i += 1;
    }
    if norm == 0 {
        0
    } else {
        clamp_i32((sum / norm) as i32, -Q15_ONE, Q15_ONE)
    }
}

#[inline]
const fn value_noise_3d_q15(
    seed: u64,
    x_fp: i64,
    y_fp: i64,
    z_fp: i64,
    cell_size_fp: i64,
) -> i32 {
    let cell = if cell_size_fp > 0 { cell_size_fp } else { FIXED_SCALE };
    let ix = x_fp.div_euclid(cell);
    let iy = y_fp.div_euclid(cell);
    let iz = z_fp.div_euclid(cell);
    let rx = x_fp.rem_euclid(cell);
    let ry = y_fp.rem_euclid(cell);
    let rz = z_fp.rem_euclid(cell);
    let fx = smoothstep_q15(((rx as i128 * Q15_ONE as i128) / cell as i128) as i32);
    let fy = smoothstep_q15(((ry as i128 * Q15_ONE as i128) / cell as i128) as i32);
    let fz = smoothstep_q15(((rz as i128 * Q15_ONE as i128) / cell as i128) as i32);

    let c000 = hash_to_q15(hash3i(seed, ix, iy, iz));
    let c100 = hash_to_q15(hash3i(seed, ix + 1, iy, iz));
    let c010 = hash_to_q15(hash3i(seed, ix, iy + 1, iz));
    let c110 = hash_to_q15(hash3i(seed, ix + 1, iy + 1, iz));
    let c001 = hash_to_q15(hash3i(seed, ix, iy, iz + 1));
    let c101 = hash_to_q15(hash3i(seed, ix + 1, iy, iz + 1));
    let c011 = hash_to_q15(hash3i(seed, ix, iy + 1, iz + 1));
    let c111 = hash_to_q15(hash3i(seed, ix + 1, iy + 1, iz + 1));

    let x00 = lerp_i64_q15(c000, c100, fx);
    let x10 = lerp_i64_q15(c010, c110, fx);
    let x01 = lerp_i64_q15(c001, c101, fx);
    let x11 = lerp_i64_q15(c011, c111, fx);

    let y0 = lerp_i64_q15(x00, x10, fy);
    let y1 = lerp_i64_q15(x01, x11, fy);
    lerp_i64_q15(y0, y1, fz) as i32
}

#[inline]
const fn fbm_3d_q15(
    seed: u64,
    x_fp: i64,
    y_fp: i64,
    z_fp: i64,
    base_cell_fp: i64,
    octaves: u32,
) -> i32 {
    let mut sum: i64 = 0;
    let mut amp: i64 = 16_384;
    let mut norm: i64 = 0;
    let mut cell = base_cell_fp;
    let mut i = 0u32;
    while i < octaves {
        let n = value_noise_3d_q15(
            seed ^ (i as u64).wrapping_mul(0x9E37_79B9),
            x_fp,
            y_fp,
            z_fp,
            cell,
        );
        sum += (n as i64) * amp;
        norm += amp;
        amp >>= 1;
        cell = if cell > FIXED_SCALE * 2 { cell >> 1 } else { FIXED_SCALE };
        i += 1;
    }
    if norm == 0 {
        0
    } else {
        clamp_i32((sum / norm) as i32, -Q15_ONE, Q15_ONE)
    }
}
