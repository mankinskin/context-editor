//! Bevy runtime bridge for `sim-core`: canonical `FloatingOrigin`, `SimSet`
//! ordering, `GeologyTerrainQuery` stepping, `RegionPager::sync_terrain_edits`,
//! `VoxelLightingSettings` day/night + wind sync, `VoxelVolumeInstance` entity
//! mirroring, `VOLUME_FLAG_HIGHLIGHT`, and `VOLUME_FLAG_GHOST` blueprint preview.

use std::collections::HashMap;

use bevy::prelude::*;
use kernel_introspect::{
    Inspectable,
    InspectorField,
    InspectorFieldKind,
    InspectorSection,
    InspectorValue,
};
use voxel_render::VoxelLightingSettings;
use voxel_svo::{
    RegionPager,
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VoxelWorld,
    WorldGenConfig,
    VOLUME_FLAG_CAST_SHADOWS,
    VOLUME_FLAG_COLLIDABLE,
    VOLUME_FLAG_ENABLE_RAY_BEND,
    VOLUME_FLAG_GHOST,
    VOLUME_FLAG_HIGHLIGHT,
};

use world_geo::{
    compute_sector_weather,
    fixed_math::{
        sin_cos_q15,
        FIXED_SCALE,
    },
    Bam16,
    SurfaceFrame,
    SurfaceSample,
    WorldPos,
};

use crate::{
    archetype::ThemeId,
    clock::{
        CycleMultipliers,
        Season,
    },
    command::{
        ArchetypeId,
        SimCommand,
    },
    entity::{
        snap_to_grid,
        EntityLifecycle,
        SimEntityId,
    },
    picking::{
        PickFilter,
        PickTarget,
    },
    procedural_meshes::{
        archetype_voxel_size_m,
        build_all_stage_volumes,
    },
    terrain_query::{
        GeologyTerrainQuery,
        TerrainQuery,
    },
    world::{
        validate_blueprint_placement,
        SimConfig,
        SimWorld,
    },
};

/// Canonical floating origin synchronizing fixed-point [`WorldPos`] with SVO render space.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FloatingOrigin {
    pub world_origin: WorldPos,
}

/// Convert an authoritative [`WorldPos`] into SVO render-space `Vec3` using the
/// canonical [`FloatingOrigin`] and [`WorldGenConfig`].
#[inline]
pub fn world_pos_to_render_vec3(
    pos: WorldPos,
    origin: &FloatingOrigin,
    world_cfg: &WorldGenConfig,
) -> Vec3 {
    let dx = (pos.x - origin.world_origin.x) as f64 / (FIXED_SCALE as f64);
    let dy = (pos.y - origin.world_origin.y) as f64 / (FIXED_SCALE as f64);
    let dz = (pos.z - origin.world_origin.z) as f64 / (FIXED_SCALE as f64);
    let svo = world_cfg.svo_origin.as_vec3();
    let inv_scale = 1.0 / world_cfg.voxel_scale.max(0.05);
    Vec3::new(
        svo.x + (dx as f32) * inv_scale,
        svo.y + (dy as f32) * inv_scale,
        svo.z + (dz as f32) * inv_scale,
    )
}

/// Convert an SVO render-space `Vec3` back into an authoritative [`WorldPos`].
#[inline]
pub fn render_vec3_to_world_pos(
    render_pos: Vec3,
    origin: &FloatingOrigin,
    world_cfg: &WorldGenConfig,
) -> WorldPos {
    let svo = world_cfg.svo_origin.as_vec3();
    let scale = world_cfg.voxel_scale.max(0.05);
    let dx_m = ((render_pos.x - svo.x) * scale) as f64;
    let dy_m = ((render_pos.y - svo.y) * scale) as f64;
    let dz_m = ((render_pos.z - svo.z) * scale) as f64;
    WorldPos::new(
        origin.world_origin.x + (dx_m * FIXED_SCALE as f64).round() as i64,
        origin.world_origin.y + (dy_m * FIXED_SCALE as f64).round() as i64,
        origin.world_origin.z + (dz_m * FIXED_SCALE as f64).round() as i64,
    )
}

/// The same stage-aware proxy drives pointer picking and exported diagnostics.
pub fn visual_pick_bounds(sim: &SimWorld, id: SimEntityId) -> Option<crate::EntityPickBounds> {
    let i = sim.entities.slot_of(id)?;
    let arch = sim.entities.archetype_ids[i];
    let bounds = crate::entity_pick_bounds(
        arch,
        sim.entities.lifecycles[i],
        sim.entities.radii_units[i],
        sim.entities.flags[i].is_stationary(),
        Some(&sim.registry),
    );
    // Avoid inventory and equipment lookups for stage-independent proxies.
    match arch {
        ArchetypeId::GROUND_PILE | ArchetypeId::FARM_PLOT | ArchetypeId::CAMPFIRE =>
            Some(crate::picking::staged_bounds(
                bounds,
                arch,
                compute_entity_visual_stage(sim, id, i),
            )),
        _ => Some(bounds),
    }
}

/// Convenience wrapper for [`crate::picking::raycast_pick_target_filtered`] using Bevy's [`Ray3d`], [`FloatingOrigin`], and [`WorldGenConfig`].
pub fn raycast_pick_target_bevy(
    ray: Ray3d,
    max_dist_render: f32,
    origin: &FloatingOrigin,
    world_cfg: &WorldGenConfig,
    sim: &SimWorld,
) -> PickTarget {
    let geology = world_cfg.geology();
    crate::picking::raycast_with_bounds(
        ray.origin,
        *ray.direction,
        max_dist_render,
        world_cfg.svo_origin.as_vec3(),
        world_cfg.voxel_scale,
        origin.world_origin,
        &sim.entities,
        &geology,
        &sim.terrain_edits,
        PickFilter::All,
        None,
        |id, _| visual_pick_bounds(sim, id).expect("live entity"),
    )
}

/// Convenience wrapper for terrain/water-only raycasting (`PickFilter::TerrainAndWaterOnly`).
pub fn raycast_terrain_target_bevy(
    ray: Ray3d,
    max_dist_render: f32,
    origin: &FloatingOrigin,
    world_cfg: &WorldGenConfig,
    sim: &SimWorld,
) -> PickTarget {
    let geology = world_cfg.geology();
    crate::picking::raycast_with_bounds(
        ray.origin,
        *ray.direction,
        max_dist_render,
        world_cfg.svo_origin.as_vec3(),
        world_cfg.voxel_scale,
        origin.world_origin,
        &sim.entities,
        &geology,
        &sim.terrain_edits,
        PickFilter::TerrainAndWaterOnly,
        None,
        |id, _| visual_pick_bounds(sim, id).expect("live entity"),
    )
}

/// Presentation-interpolated [`PickTarget`] raycast matching [`SimVisualInterpolation`] positions.
pub fn raycast_pick_target_bevy_interpolated(
    ray: Ray3d,
    max_dist_render: f32,
    origin: &FloatingOrigin,
    world_cfg: &WorldGenConfig,
    sim: &SimWorld,
    interp: &SimVisualInterpolation,
    filter: PickFilter,
) -> PickTarget {
    let geology = world_cfg.geology();
    if filter == PickFilter::TerrainAndWaterOnly {
        return crate::picking::raycast_with_bounds(
            ray.origin,
            *ray.direction,
            max_dist_render,
            world_cfg.svo_origin.as_vec3(),
            world_cfg.voxel_scale,
            origin.world_origin,
            &sim.entities,
            &geology,
            &sim.terrain_edits,
            filter,
            None,
            |id, _| visual_pick_bounds(sim, id).expect("live entity"),
        );
    }
    let overrides: Vec<Option<Vec3>> = (0..sim.entities.capacity_len())
        .map(|i| {
            let id = sim.entities.id_at(i)?;
            if sim.entities.flags[i].is_stationary() {
                None
            } else {
                Some(interp.world_pos_m(
                    id,
                    sim.entities.positions[i],
                    false,
                    origin,
                ))
            }
        })
        .collect();
    crate::picking::raycast_with_bounds(
        ray.origin,
        *ray.direction,
        max_dist_render,
        world_cfg.svo_origin.as_vec3(),
        world_cfg.voxel_scale,
        origin.world_origin,
        &sim.entities,
        &geology,
        &sim.terrain_edits,
        filter,
        Some(&overrides),
        |id, _| visual_pick_bounds(sim, id).expect("live entity"),
    )
}

/// Ordered `Update` system sets for deterministic Bevy ↔ `SimWorld` execution.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SimSet {
    InputCapture,
    CommandEnqueue,
    StepWorld,
    SyncTerrainEdits,
    SyncVisualsAndLighting,
    Telemetry,
}

/// Adapter exposing [`WorldGenConfig`] through `sim-core`'s pure [`TerrainQuery`] trait.
pub struct VoxelTerrainQuery<'a> {
    pub config: &'a WorldGenConfig,
}

impl TerrainQuery for VoxelTerrainQuery<'_> {
    fn sample_surface(
        &self,
        near_pos: WorldPos,
    ) -> Option<SurfaceSample> {
        let [x, _, z] = near_pos.to_meters_f64();
        let y_m = self.config.surface_height_world(x as f32, z as f32)?;
        let ground_y = (y_m as f64 * FIXED_SCALE as f64).round() as i64;
        Some(SurfaceSample {
            frame: SurfaceFrame {
                pos: WorldPos::new(near_pos.x, ground_y, near_pos.z),
                ..SurfaceFrame::default()
            },
            ground_y,
            water_surface_y: ground_y,
            ..SurfaceSample::default()
        })
    }

    fn is_walkable(
        &self,
        pos: WorldPos,
        radius_units: i32,
    ) -> bool {
        let [x, _, z] = pos.to_meters_f64();
        let r_m = (radius_units as f64) / (FIXED_SCALE as f64);
        self.config
            .is_walkable_world(x as f32, z as f32, r_m as f32)
    }

    fn can_place_footprint(
        &self,
        center: WorldPos,
        half_extents: WorldPos,
    ) -> bool {
        let [cx, cy, cz] = center.to_meters_f64();
        let [hx, hy, hz] = half_extents.to_meters_f64();
        self.config.can_place_footprint_world(
            Vec3::new(cx as f32, cy as f32, cz as f32),
            Vec3::new(hx as f32, hy as f32, hz as f32),
        )
    }
}

/// Bevy resource owning the deterministic [`SimWorld`].
#[derive(Resource)]
pub struct SimWorldRes(pub SimWorld);

impl Default for SimWorldRes {
    fn default() -> Self {
        Self(SimWorld::new(0xDEAD_BEEF_CAFE_BABE, SimConfig::default()))
    }
}

/// Live simulation transport & speed controls shared by `apps/level-editor` and `apps/econ-rts`.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Inspectable)]
#[inspect(id = "sim_control", title = "Simulation", default_open = true)]
pub struct SimControl {
    /// When `false`, the simulation systems idle (used when static scenes are open in `level-editor`).
    pub active: bool,
    /// Pause/resume fixed-tick advancement.
    pub paused: bool,
    /// Time multiplier (`0.25x`–`10.0x`).
    #[inspect(slider(min = 0.25, max = 10.0, step = 0.25))]
    pub speed_multiplier: f32,
    /// One-shot flag set by UI to advance exactly one tick while paused.
    #[inspect(skip)]
    pub step_once_requested: bool,
    /// Optional target tick at which the simulation automatically pauses without overshooting.
    #[inspect(skip)]
    pub pause_at_tick: Option<u64>,
    #[inspect(skip)]
    pub accumulator_secs: f32,
}

impl Default for SimControl {
    fn default() -> Self {
        Self {
            active: false,
            paused: true,
            speed_multiplier: 1.0,
            step_once_requested: false,
            pause_at_tick: None,
            accumulator_secs: 0.0,
        }
    }
}

/// Read-only simulation telemetry updated each frame for HUDs and inspectors.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct SimTelemetry {
    pub tick: u64,
    pub time_of_day: f32,
    pub day_of_year: u32,
    pub year: u32,
    pub season: Option<Season>,
    pub multipliers: CycleMultipliers,
    pub entity_count: usize,
    pub state_hash: u64,
}

/// Marker component linking a Bevy visual entity back to its deterministic [`SimEntityId`].
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SimEntityVisual {
    pub sim_id: SimEntityId,
}

/// Shared voxel volume handles used to visualize units, flora, structures, and lifecycle stages.
#[derive(Resource, Clone, Default)]
pub struct SimVisualAssets {
    pub unit_volume: Option<Handle<VoxelVolumeAsset>>,
    pub structure_volume: Option<Handle<VoxelVolumeAsset>>,
    pub stage_volumes: HashMap<(ArchetypeId, u8), Handle<VoxelVolumeAsset>>,
}

impl SimVisualAssets {
    /// Resolve the deduplicated [`VoxelVolumeAsset`] handle for `(archetype_id, stage)`,
    /// falling back gracefully to construction stage, `(archetype_id, 0)`, then
    /// `structure_volume` / `unit_volume`.
    pub fn volume_for(
        &self,
        archetype_id: ArchetypeId,
        stage: u8,
    ) -> Option<Handle<VoxelVolumeAsset>> {
        if let Some(h) = self.stage_volumes.get(&(archetype_id, stage)) {
            return Some(h.clone());
        }
        if stage >= 200 {
            if let Some(h) =
                self.stage_volumes.get(&(ArchetypeId::STOCKPILE, stage))
            {
                return Some(h.clone());
            }
        }
        if stage != 0 {
            if let Some(h) = self.stage_volumes.get(&(archetype_id, 0)) {
                return Some(h.clone());
            }
        }
        if archetype_id.0 >= ArchetypeId::STRUCTURE_STOCKPILE.0 {
            self.structure_volume.clone()
        } else {
            self.unit_volume.clone()
        }
    }
}

/// Selected simulation entity IDs highlighted with `VOLUME_FLAG_HIGHLIGHT`.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectedSimEntities(pub Vec<SimEntityId>);

/// Active structure blueprint ghost preview rendered with `VOLUME_FLAG_GHOST`.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlueprintGhostPreview {
    pub archetype: Option<ArchetypeId>,
    pub pos: WorldPos,
    pub yaw: Bam16,
    pub valid: bool,
}

/// Presentation-only sub-tick visual interpolation between deterministic [`SimWorld`] ticks.
///
/// Never read by `SimWorld::step()` or `SimWorld::state_hash()`.
#[derive(Resource, Clone, Debug)]
pub struct SimVisualInterpolation {
    pub alpha: f32,
    prev_positions: HashMap<SimEntityId, WorldPos>,
    last_tick: u64,
    last_seed: u64,
}

impl Default for SimVisualInterpolation {
    fn default() -> Self {
        Self {
            alpha: 1.0,
            prev_positions: HashMap::new(),
            last_tick: 0,
            last_seed: 0,
        }
    }
}

impl SimVisualInterpolation {
    /// Interpolated entity world position in meters relative to `origin.world_origin`.
    #[inline]
    pub fn world_pos_m(
        &self,
        id: SimEntityId,
        curr_pos: WorldPos,
        is_stationary: bool,
        origin: &FloatingOrigin,
    ) -> Vec3 {
        let curr_m = Vec3::new(
            (curr_pos.x - origin.world_origin.x) as f32 / (FIXED_SCALE as f32),
            (curr_pos.y - origin.world_origin.y) as f32 / (FIXED_SCALE as f32),
            (curr_pos.z - origin.world_origin.z) as f32 / (FIXED_SCALE as f32),
        );
        if is_stationary {
            return curr_m;
        }
        let Some(prev_pos) = self.prev_positions.get(&id).copied() else {
            return curr_m;
        };
        let prev_m = Vec3::new(
            (prev_pos.x - origin.world_origin.x) as f32 / (FIXED_SCALE as f32),
            (prev_pos.y - origin.world_origin.y) as f32 / (FIXED_SCALE as f32),
            (prev_pos.z - origin.world_origin.z) as f32 / (FIXED_SCALE as f32),
        );
        if prev_m.distance_squared(curr_m) > 16.0 {
            return curr_m;
        }
        prev_m.lerp(curr_m, self.alpha.clamp(0.0, 1.0))
    }

    /// Interpolated entity position in SVO render space.
    #[inline]
    pub fn render_pos(
        &self,
        id: SimEntityId,
        curr_pos: WorldPos,
        is_stationary: bool,
        origin: &FloatingOrigin,
        world_cfg: &WorldGenConfig,
    ) -> Vec3 {
        let wm = self.world_pos_m(id, curr_pos, is_stationary, origin);
        let svo = world_cfg.svo_origin.as_vec3();
        let inv_scale = 1.0 / world_cfg.voxel_scale.max(0.05);
        svo + wm * inv_scale
    }

    fn capture_prev(
        &mut self,
        sim: &SimWorld,
    ) {
        self.prev_positions.clear();
        for i in 0..sim.entities.capacity_len() {
            if let Some(id) = sim.entities.id_at(i) {
                if !sim.entities.flags[i].is_stationary() {
                    self.prev_positions.insert(id, sim.entities.positions[i]);
                }
            }
        }
        self.last_tick = sim.clock.tick;
        self.last_seed = sim.seed;
    }
}

/// Marker component for queued `SimCommand::PlaceBlueprint` ghost visuals
/// rendered while commands are still pending in `CommandLog` (e.g. while paused).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingBlueprintVisual {
    pub sequence: u32,
}

/// Marker component for the single blueprint ghost `VoxelVolumeInstance`.
#[derive(Component)]
struct BlueprintGhostVisual;

/// Internal mapping from `SimEntityId` to spawned Bevy `(Entity, ArchetypeId, visual_stage)`.
#[derive(Resource, Default)]
struct SimVisualMap {
    entries: HashMap<SimEntityId, (Entity, ArchetypeId, u8)>,
    last_tick: u64,
    last_seed: u64,
}

/// Registers [`FloatingOrigin`], [`SimWorldRes`], [`SimControl`], [`SimTelemetry`],
/// [`SelectedSimEntities`], [`BlueprintGhostPreview`], [`SimSet`] ordering,
/// lighting/wind sync, `RegionPager::sync_terrain_edits`, and `VoxelVolumeInstance`
/// entity mirroring.
pub struct SimBevyPlugin {
    /// Start active & unpaused (true for `apps/econ-rts`, false for `apps/level-editor`).
    pub start_active: bool,
}

impl Default for SimBevyPlugin {
    fn default() -> Self {
        Self {
            start_active: false,
        }
    }
}

impl Plugin for SimBevyPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.init_resource::<FloatingOrigin>();
        app.init_resource::<SimWorldRes>();
        app.init_resource::<WorldGenConfig>();
        app.insert_resource(SimControl {
            active: self.start_active,
            paused: !self.start_active,
            ..Default::default()
        });
        app.init_resource::<SimTelemetry>();
        app.init_resource::<SimVisualAssets>();
        app.init_resource::<SimVisualMap>();
        app.init_resource::<SimVisualInterpolation>();
        app.init_resource::<SelectedSimEntities>();
        app.init_resource::<BlueprintGhostPreview>();
        app.configure_sets(
            Update,
            (
                SimSet::InputCapture,
                SimSet::CommandEnqueue,
                SimSet::StepWorld,
                SimSet::SyncTerrainEdits,
                SimSet::SyncVisualsAndLighting,
                SimSet::Telemetry,
            )
                .chain(),
        );
        app.add_systems(Startup, init_fallback_sim_visual_assets);
        app.add_systems(
            Update,
            (
                step_sim_world_system.in_set(SimSet::StepWorld),
                sync_terrain_edits_system.in_set(SimSet::SyncTerrainEdits),
                (
                    sync_sim_lighting_system,
                    sync_surface_wear_system,
                    sync_sim_entities_to_bevy_system,
                    sync_blueprint_ghost_system,
                    sync_pending_blueprint_visuals_system,
                )
                    .in_set(SimSet::SyncVisualsAndLighting),
                update_sim_telemetry_system.in_set(SimSet::Telemetry),
            ),
        );
    }
}

fn init_fallback_sim_visual_assets(
    mut visuals: ResMut<SimVisualAssets>,
    mut assets: ResMut<Assets<VoxelVolumeAsset>>,
) {
    if visuals.stage_volumes.is_empty() {
        visuals.stage_volumes = build_all_stage_volumes(&mut assets);
    }
    if visuals.unit_volume.is_none() {
        visuals.unit_volume = visuals
            .stage_volumes
            .get(&(ArchetypeId::PIONEER, 0))
            .cloned();
    }
    if visuals.structure_volume.is_none() {
        visuals.structure_volume = visuals
            .stage_volumes
            .get(&(ArchetypeId::SHELTER, 0))
            .cloned();
    }
}

fn step_sim_world_system(
    time: Res<Time>,
    mut sim: ResMut<SimWorldRes>,
    mut control: ResMut<SimControl>,
    mut interp: ResMut<SimVisualInterpolation>,
    world_cfg: Res<WorldGenConfig>,
) {
    if sim.0.clock.tick < interp.last_tick || sim.0.seed != interp.last_seed {
        interp.prev_positions.clear();
        interp.last_tick = sim.0.clock.tick;
        interp.last_seed = sim.0.seed;
    }

    if !control.active || (control.paused && !control.step_once_requested) {
        interp.alpha = 1.0;
        return;
    }

    let dt_tick = sim.0.clock.dt_secs();

    if control.step_once_requested {
        control.step_once_requested = false;
        interp.capture_prev(&sim.0);
        let geology = world_cfg.geology();
        let edits_snapshot = sim.0.terrain_edits.clone();
        let wear_snapshot = sim.0.surface_wear.clone();
        let terrain = GeologyTerrainQuery::with_wear(
            &geology,
            &edits_snapshot,
            &wear_snapshot,
        );
        sim.0.step(&terrain);
        if control
            .pause_at_tick
            .is_some_and(|target| sim.0.clock.tick >= target)
        {
            control.paused = true;
            control.pause_at_tick = None;
            control.accumulator_secs = 0.0;
        }
        interp.alpha = 1.0;
    } else if !control.paused {
        let speed = control.speed_multiplier.clamp(0.25, 10.0);
        // Clamp frame delta to avoid spiral of death when returning from background tabs.
        let frame_dt = time.delta_secs().min(0.1) * speed;
        control.accumulator_secs += frame_dt;

        if control.accumulator_secs < dt_tick {
            interp.alpha = (control.accumulator_secs / dt_tick).clamp(0.0, 1.0);
            return;
        }

        let geology = world_cfg.geology();

        let mut steps = 0u32;
        while control.accumulator_secs >= dt_tick && steps < 8 {
            if control
                .pause_at_tick
                .is_some_and(|target| sim.0.clock.tick >= target)
            {
                control.paused = true;
                control.pause_at_tick = None;
                control.accumulator_secs = 0.0;
                break;
            }
            interp.capture_prev(&sim.0);
            let edits_snapshot = sim.0.terrain_edits.clone();
            let wear_snapshot = sim.0.surface_wear.clone();
            let terrain = GeologyTerrainQuery::with_wear(
                &geology,
                &edits_snapshot,
                &wear_snapshot,
            );
            sim.0.step(&terrain);
            control.accumulator_secs -= dt_tick;
            steps += 1;
            if control
                .pause_at_tick
                .is_some_and(|target| sim.0.clock.tick >= target)
            {
                control.paused = true;
                control.pause_at_tick = None;
                control.accumulator_secs = 0.0;
                break;
            }
        }
        if steps == 8 {
            control.accumulator_secs = 0.0;
        }
        interp.alpha = if control.paused {
            1.0
        } else {
            (control.accumulator_secs / dt_tick).clamp(0.0, 1.0)
        };
    }
}

fn sync_terrain_edits_system(
    control: Res<SimControl>,
    sim: Res<SimWorldRes>,
    world_cfg: Res<WorldGenConfig>,
    vw: Option<ResMut<VoxelWorld>>,
    pager: Option<ResMut<RegionPager>>,
) {
    if !control.active {
        return;
    }
    if let (Some(mut vw), Some(mut pager)) = (vw, pager) {
        pager.sync_terrain_edits(&mut vw, &world_cfg, &sim.0.terrain_edits);
    }
}

fn sync_surface_wear_system(
    control: Res<SimControl>,
    mut sim: ResMut<SimWorldRes>,
    world_cfg: Res<WorldGenConfig>,
    vw: Option<ResMut<VoxelWorld>>,
    pager: Option<ResMut<RegionPager>>,
) {
    if !control.active {
        return;
    }
    if let (Some(mut vw), Some(mut pager)) = (vw, pager) {
        let geology = world_cfg.geology();
        let edits_snapshot = sim.0.terrain_edits.clone();
        pager.sync_surface_wear(
            &mut vw,
            &world_cfg,
            &geology,
            &edits_snapshot,
            &mut sim.0.surface_wear,
            64,
        );
    }
}

fn sync_sim_lighting_system(
    control: Res<SimControl>,
    sim: Res<SimWorldRes>,
    origin: Res<FloatingOrigin>,
    mut lighting: Option<ResMut<VoxelLightingSettings>>,
) {
    if !control.active {
        return;
    }
    let Some(ref mut lighting) = lighting else {
        return;
    };
    let mut sun_dir = sim.0.clock.sun_direction();
    let raw_tint = sim.0.clock.sky_tint();
    let raw_intensity = sim.0.clock.ambient_intensity();
    let solar = sim.0.multipliers.diurnal_solar_f32().clamp(0.0, 1.0);
    // Keep daytime scenes (including late afternoon `Solar ~0.34`) crisp and sunlit
    // with warm golden-white sunlight and readable shadows, while preserving night/dawn.
    let daylight = ((solar - 0.05) / 0.28).clamp(0.0, 1.0);
    if daylight > 0.0 {
        let min_elev = 0.42 * daylight;
        if sun_dir.y < min_elev {
            sun_dir.y = min_elev;
            sun_dir = sun_dir.normalize_or_zero();
        }
    }
    let sunlit_tint = [1.0_f32, 0.97, 0.90];
    let tint = [
        raw_tint[0] + (sunlit_tint[0] - raw_tint[0]) * daylight * 0.85,
        raw_tint[1] + (sunlit_tint[1] - raw_tint[1]) * daylight * 0.85,
        raw_tint[2] + (sunlit_tint[2] - raw_tint[2]) * daylight * 0.85,
    ];
    let intensity = raw_intensity.max(0.82 * daylight);
    // Scale by 2.4 to compensate for PBR `albedo / PI` diffuse normalization in `svo_ray_march.wgsl`.
    let sun_gain = (intensity * 2.45).max(2.55 * daylight);
    let next_light_color =
        [tint[0] * sun_gain, tint[1] * sun_gain, tint[2] * sun_gain];

    // Read-only presentation wind & weather from deterministic SectorWeather.
    let sector = sim
        .0
        .config
        .topology
        .sector_id_of(origin.world_origin, sim.0.config.sector_size_fp);
    let weather = compute_sector_weather(
        sim.0.seed,
        sim.0.clock.tick,
        sector,
        sim.0.multipliers.diurnal_solar_q15,
        16 * 256,
    );
    let (sin_w, cos_w) = sin_cos_q15(weather.wind_dir_bam);
    let wind_speed = (weather.wind_speed_q8 as f32) / 256.0;
    let wind_x = (sin_w as f32 / 32767.0) * wind_speed;
    let wind_z = (cos_w as f32 / 32767.0) * wind_speed;
    let sim_time_secs =
        (sim.0.clock.tick as f32) / (sim.0.clock.tick_hz.max(1) as f32);
    // `fog_density_q8` is a normalized [0..255] intensity; scale to a world-unit
    // extinction coefficient (max 0.004/unit -> ~250-unit visibility in dense fog)
    // so the exponential fog in `svo_ray_march.wgsl` produces subtle haze rather
    // than occluding the entire 3D viewport at RTS camera distances (~36 units).
    let fog_density = ((weather.fog_density_q8 as f32) / 255.0) * 0.004;
    let next_env_wind_time = [wind_x, wind_z, sim_time_secs, fog_density];
    let rain = (weather.precipitation_q8 as f32) / 255.0;
    let next_env_weather = [rain, 1.0 - rain * 0.5, 0.0, 0.0];

    if lighting.light_dir != sun_dir {
        lighting.light_dir = sun_dir;
    }
    if lighting.light_color != next_light_color {
        lighting.light_color = next_light_color;
    }
    if lighting.ambient_intensity != intensity {
        lighting.ambient_intensity = intensity;
    }
    if lighting.env_wind_time != next_env_wind_time {
        lighting.env_wind_time = next_env_wind_time;
    }
    if lighting.env_weather != next_env_weather {
        lighting.env_weather = next_env_weather;
    }
}

#[inline]
fn compute_entity_visual_stage(
    sim: &SimWorld,
    sim_id: SimEntityId,
    slot: usize,
) -> u8 {
    let lifecycle = sim.entities.lifecycles[slot];
    match lifecycle {
        EntityLifecycle::Blueprint => return 200,
        EntityLifecycle::UnderConstruction => {
            if let Some(site) = sim.economy.construction_sites.get(&sim_id) {
                let total = site.work_total_ticks.max(1);
                if site.work_done_ticks * 2 >= total {
                    return 202;
                }
            }
            return 201;
        },
        EntityLifecycle::Exhausted | EntityLifecycle::Destroyed => return 0,
        EntityLifecycle::Active => {},
    }

    let archetype = sim.entities.archetype_ids[slot];
    match archetype {
        ArchetypeId::PIONEER | ArchetypeId::PROTAGONIST => {
            if sim
                .economy
                .storage
                .get(&sim_id)
                .is_some_and(|inv| !inv.slots.is_empty())
            {
                1
            } else if sim
                .economy
                .equipment
                .get(&sim_id)
                .is_some_and(|eq| eq.equipped_tool.is_some())
            {
                2
            } else {
                0
            }
        },
        ArchetypeId::BERRY_BUSH => {
            let has_berries =
                sim.economy.deposit_ecology.get(&sim_id).is_some_and(|dep| {
                    dep.remaining_yields.iter().any(|(_, rem)| *rem > 0)
                });
            u8::from(has_berries)
        },
        ArchetypeId::GROUND_PILE => {
            let total_qty: u32 = sim
                .economy
                .ground_piles
                .get(&sim_id)
                .map_or(0, |gp| gp.stacks.iter().map(|s| s.amount()).sum());
            if total_qty <= 2 {
                0
            } else if total_qty <= 8 {
                1
            } else {
                2
            }
        },
        ArchetypeId::HANDCART => {
            let loaded = sim
                .economy
                .storage
                .get(&sim_id)
                .is_some_and(|inv| !inv.slots.is_empty());
            u8::from(loaded)
        },
        ArchetypeId::CAMPFIRE => {
            let lit = sim.economy.production.get(&sim_id).is_some_and(|p| {
                p.active_recipe.is_some() || !p.input_buffer.is_empty()
            });
            u8::from(lit)
        },
        ArchetypeId::STOCKPILE => {
            let Some(inv) = sim.economy.storage.get(&sim_id) else {
                return 0;
            };
            let mass = inv.current_mass(&sim.registry);
            if mass == 0 {
                0
            } else {
                let pct = (mass.saturating_mul(100)) / inv.max_mass.max(1);
                if pct <= 25 {
                    1
                } else if pct <= 50 {
                    2
                } else if pct <= 75 {
                    3
                } else {
                    4
                }
            }
        },
        ArchetypeId::FARM_PLOT => {
            let Some(prod) = sim.economy.production.get(&sim_id) else {
                return 0;
            };
            if !prod.output_buffer.is_empty() {
                3
            } else if let Some(recipe_id) = prod.active_recipe {
                let total_ticks = sim
                    .registry
                    .recipe(recipe_id)
                    .map_or(200, |r| r.work_ticks.max(1));
                if prod.progress_ticks == 0 {
                    0
                } else if prod.progress_ticks * 2 <= total_ticks {
                    1
                } else {
                    2
                }
            } else {
                0
            }
        },
        _ => 0,
    }
}

#[inline]
fn compute_instance_flags_and_bend(
    archetype: ArchetypeId,
    stage: u8,
    is_selected: bool,
) -> (u32, [f32; 4]) {
    if stage == 200 {
        let mut flags = VOLUME_FLAG_GHOST;
        if is_selected {
            flags |= VOLUME_FLAG_HIGHLIGHT;
        }
        return (flags, [0.0; 4]);
    }

    let cast_shadows = match archetype {
        ArchetypeId::BERRY_BUSH
        | ArchetypeId::REEDS
        | ArchetypeId::LOOSE_STONE
        | ArchetypeId::FALLEN_BRANCH
        | ArchetypeId::TREE_SAPLING
        | ArchetypeId::TREE_STUMP
        | ArchetypeId::EXHAUSTED_VEIN
        | ArchetypeId::GROUND_PILE => false,
        ArchetypeId::STOCKPILE => stage >= 1,
        ArchetypeId::FARM_PLOT => stage >= 2,
        _ => true,
    };

    let (ray_bend, bend_params) = match archetype {
        ArchetypeId::TIMBER_TREE => (true, [0.10, 0.07, 1.2, 0.22]),
        ArchetypeId::TREE_SAPLING | ArchetypeId::REEDS =>
            (true, [0.14, 0.10, 1.8, 0.35]),
        ArchetypeId::FARM_PLOT if stage == 3 => (true, [0.08, 0.06, 2.0, 0.40]),
        _ => (false, [0.0; 4]),
    };

    let mut flags = VOLUME_FLAG_COLLIDABLE;
    if cast_shadows {
        flags |= VOLUME_FLAG_CAST_SHADOWS;
    }
    if ray_bend {
        flags |= VOLUME_FLAG_ENABLE_RAY_BEND;
    }
    if is_selected {
        flags |= VOLUME_FLAG_HIGHLIGHT;
    }
    (flags, bend_params)
}

#[allow(clippy::too_many_arguments)]
fn sync_sim_entities_to_bevy_system(
    mut commands: Commands,
    control: Res<SimControl>,
    sim: Res<SimWorldRes>,
    origin: Res<FloatingOrigin>,
    world_cfg: Res<WorldGenConfig>,
    visuals: Res<SimVisualAssets>,
    selected: Res<SelectedSimEntities>,
    interp: Res<SimVisualInterpolation>,
    mut visual_map: ResMut<SimVisualMap>,
    mut instances: Query<
        (&mut Transform, &mut VoxelVolumeInstance),
        (
            With<SimEntityVisual>,
            Without<BlueprintGhostVisual>,
            Without<PendingBlueprintVisual>,
        ),
    >,
) {
    if !control.active {
        return;
    }

    // Despawn all visual entities if SimWorld was reset/regenerated (tick went backwards or seed changed).
    if sim.0.clock.tick < visual_map.last_tick
        || sim.0.seed != visual_map.last_seed
    {
        for (_, (bevy_entity, _, _)) in visual_map.entries.drain() {
            commands.entity(bevy_entity).despawn();
        }
    }
    visual_map.last_tick = sim.0.clock.tick;
    visual_map.last_seed = sim.0.seed;

    // Despawn Bevy entities whose SimEntityId is no longer alive or whose archetype changed.
    visual_map.entries.retain(|sim_id, (bevy_entity, arch, _)| {
        if let Some(slot) = sim.0.entities.slot_of(*sim_id) {
            if sim.0.entities.archetype_ids[slot] == *arch {
                return true;
            }
        }
        commands.entity(*bevy_entity).despawn();
        false
    });

    let world_voxel_scale = world_cfg.voxel_scale.max(0.05);

    for i in 0..sim.0.entities.capacity_len() {
        let Some(sim_id) = sim.0.entities.id_at(i) else {
            continue;
        };
        let yaw = sim.0.entities.yaws[i].to_radians_f32();
        let archetype = sim.0.entities.archetype_ids[i];
        let stage = compute_entity_visual_stage(&sim.0, sim_id, i);

        // Map authoritative/interpolated WorldPos into SVO render space via canonical FloatingOrigin.
        let is_stationary = sim.0.entities.flags[i].is_stationary();
        let visual_pos = interp.render_pos(
            sim_id,
            sim.0.entities.positions[i],
            is_stationary,
            &origin,
            &world_cfg,
        );
        let rot = Quat::from_rotation_y(yaw);
        let is_selected = selected.0.contains(&sim_id);
        let (next_flags, next_bend) =
            compute_instance_flags_and_bend(archetype, stage, is_selected);
        let next_voxel_scale =
            archetype_voxel_size_m(archetype, stage) / world_voxel_scale;

        if let Some((bevy_entity, _, cached_stage)) =
            visual_map.entries.get_mut(&sim_id)
        {
            if let Ok((mut tf, mut inst)) = instances.get_mut(*bevy_entity) {
                if tf.translation != visual_pos {
                    tf.translation = visual_pos;
                }
                if tf.rotation != rot {
                    tf.rotation = rot;
                }
                if *cached_stage != stage {
                    if let Some(vol) = visuals.volume_for(archetype, stage) {
                        inst.asset = vol;
                    }
                    *cached_stage = stage;
                }
                if (inst.voxel_scale - next_voxel_scale).abs() > 1e-4 {
                    inst.voxel_scale = next_voxel_scale;
                }
                if inst.flags != next_flags {
                    inst.flags = next_flags;
                }
                if inst.bend_params != next_bend {
                    inst.bend_params = next_bend;
                }
            }
        } else if let Some(volume) = visuals.volume_for(archetype, stage) {
            let mut inst = VoxelVolumeInstance::new(volume);
            inst.voxel_scale = next_voxel_scale;
            inst.flags = next_flags;
            inst.bend_params = next_bend;
            let entity = commands
                .spawn((
                    Transform::from_translation(visual_pos).with_rotation(rot),
                    GlobalTransform::default(),
                    inst,
                    SimEntityVisual { sim_id },
                ))
                .id();
            visual_map
                .entries
                .insert(sim_id, (entity, archetype, stage));
        }
    }
}

fn sync_blueprint_ghost_system(
    mut commands: Commands,
    control: Res<SimControl>,
    preview: Res<BlueprintGhostPreview>,
    origin: Res<FloatingOrigin>,
    world_cfg: Res<WorldGenConfig>,
    visuals: Res<SimVisualAssets>,
    mut ghost_q: Query<
        (Entity, &mut Transform, &mut VoxelVolumeInstance),
        (
            With<BlueprintGhostVisual>,
            Without<SimEntityVisual>,
            Without<PendingBlueprintVisual>,
        ),
    >,
) {
    let Some(arch) = preview.archetype else {
        for (e, _, _) in &ghost_q {
            commands.entity(e).despawn();
        }
        return;
    };
    if !control.active {
        for (e, _, _) in &ghost_q {
            commands.entity(e).despawn();
        }
        return;
    }

    let pos = world_pos_to_render_vec3(preview.pos, &origin, &world_cfg);
    let rot = Quat::from_rotation_y(preview.yaw.to_radians_f32());
    let flags = if preview.valid {
        VOLUME_FLAG_GHOST | VOLUME_FLAG_HIGHLIGHT
    } else {
        VOLUME_FLAG_GHOST
    };
    let voxel_scale =
        archetype_voxel_size_m(arch, 0) / world_cfg.voxel_scale.max(0.05);

    if let Some((_, mut tf, mut inst)) = ghost_q.iter_mut().next() {
        tf.translation = pos;
        tf.rotation = rot;
        inst.flags = flags;
        inst.voxel_scale = voxel_scale;
        if let Some(vol) = visuals.volume_for(arch, 0) {
            inst.asset = vol;
        }
    } else if let Some(volume) = visuals.volume_for(arch, 0) {
        let mut inst = VoxelVolumeInstance::new(volume);
        inst.flags = flags;
        inst.voxel_scale = voxel_scale;
        commands.spawn((
            Transform::from_translation(pos).with_rotation(rot),
            GlobalTransform::default(),
            inst,
            BlueprintGhostVisual,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_pending_blueprint_visuals_system(
    mut commands: Commands,
    control: Res<SimControl>,
    sim: Res<SimWorldRes>,
    origin: Res<FloatingOrigin>,
    world_cfg: Res<WorldGenConfig>,
    visuals: Res<SimVisualAssets>,
    mut pending_q: Query<
        (
            Entity,
            &PendingBlueprintVisual,
            &mut Transform,
            &mut VoxelVolumeInstance,
        ),
        (Without<SimEntityVisual>, Without<BlueprintGhostVisual>),
    >,
) {
    if !control.active {
        for (e, _, _, _) in &pending_q {
            commands.entity(e).despawn();
        }
        return;
    }

    let mut desired: Vec<(u32, ArchetypeId, WorldPos, Bam16)> = Vec::new();
    let geology = world_cfg.geology();
    let terrain = GeologyTerrainQuery::with_wear(
        &geology,
        &sim.0.terrain_edits,
        &sim.0.surface_wear,
    );
    for sc in sim.0.pending_commands() {
        if let SimCommand::PlaceBlueprint {
            archetype_id,
            pos,
            yaw,
            snap_grid_fp,
        } = sc.command
        {
            let placed = validate_blueprint_placement(
                &sim.0.registry,
                &terrain,
                archetype_id,
                pos,
                snap_grid_fp,
                sim.0.p0_compat_mode,
            )
            .unwrap_or_else(|_| snap_to_grid(pos, snap_grid_fp));
            desired.push((sc.sequence, archetype_id, placed, yaw));
        }
    }

    let mut existing: HashMap<u32, Entity> = HashMap::new();
    for (e, tag, _, _) in &pending_q {
        if desired.iter().any(|(seq, _, _, _)| *seq == tag.sequence) {
            existing.insert(tag.sequence, e);
        } else {
            commands.entity(e).despawn();
        }
    }

    let world_voxel_scale = world_cfg.voxel_scale.max(0.05);
    for (seq, arch, placed, yaw) in desired {
        let render_pos = world_pos_to_render_vec3(placed, &origin, &world_cfg);
        let rot = Quat::from_rotation_y(yaw.to_radians_f32());
        let voxel_scale = archetype_voxel_size_m(arch, 200) / world_voxel_scale;
        let flags = VOLUME_FLAG_GHOST | VOLUME_FLAG_HIGHLIGHT;

        if let Some(&e) = existing.get(&seq) {
            if let Ok((_, _, mut tf, mut inst)) = pending_q.get_mut(e) {
                if tf.translation != render_pos {
                    tf.translation = render_pos;
                }
                if tf.rotation != rot {
                    tf.rotation = rot;
                }
                if (inst.voxel_scale - voxel_scale).abs() > 1e-4 {
                    inst.voxel_scale = voxel_scale;
                }
                if inst.flags != flags {
                    inst.flags = flags;
                }
                if let Some(vol) = visuals.volume_for(arch, 200) {
                    inst.asset = vol;
                }
            }
        } else if let Some(vol) = visuals.volume_for(arch, 200) {
            let mut inst = VoxelVolumeInstance::new(vol);
            inst.voxel_scale = voxel_scale;
            inst.flags = flags;
            commands.spawn((
                Transform::from_translation(render_pos).with_rotation(rot),
                GlobalTransform::default(),
                inst,
                PendingBlueprintVisual { sequence: seq },
            ));
        }
    }
}

fn update_sim_telemetry_system(
    sim: Res<SimWorldRes>,
    mut telemetry: ResMut<SimTelemetry>,
) {
    telemetry.tick = sim.0.clock.tick;
    telemetry.time_of_day = sim.0.clock.time_of_day();
    telemetry.day_of_year = sim.0.clock.day_of_year();
    telemetry.year = sim.0.clock.year();
    telemetry.season = Some(sim.0.clock.season());
    telemetry.multipliers = sim.0.multipliers;
    telemetry.entity_count = sim.0.entities.active_count();
    telemetry.state_hash = sim.0.state_hash();
}

#[inline]
fn ro_field(
    id: impl Into<String>,
    label: impl Into<String>,
    tooltip: impl Into<String>,
    val: impl Into<String>,
) -> InspectorField {
    InspectorField {
        id: id.into(),
        label: label.into(),
        tooltip: tooltip.into(),
        kind: InspectorFieldKind::ReadOnlyBadge,
        value: InspectorValue::ReadOnly(val.into()),
    }
}

/// Build `kernel-introspect` [`InspectorSection`]s for a live [`SimEntityId`]
/// inside [`SimWorld`], ready to feed into `ui_shell::PropertyGrid`.
pub fn build_sim_entity_inspector_sections(
    sim: &SimWorld,
    entity_id: SimEntityId,
    theme: ThemeId,
) -> Vec<InspectorSection> {
    let Some(slot) = sim.entities.slot_of(entity_id) else {
        return Vec::new();
    };
    let mut sections = Vec::new();
    let arch_id = sim.entities.archetype_ids[slot];
    let arch_name = sim
        .registry
        .archetype(arch_id)
        .map(|a| a.labels.label(theme).to_string())
        .unwrap_or_else(|| format!("Archetype({})", arch_id.0));
    let [xm, ym, zm] = sim.entities.positions[slot].to_meters_f64();
    let sector = sim.entities.sector_ids[slot];

    // 1. Identity & Transform
    sections.push(InspectorSection {
        id: "sim_identity".to_string(),
        title: format!(
            "{arch_name} (#{}:{})",
            entity_id.index, entity_id.generation
        ),
        default_open: true,
        fields: vec![
            ro_field(
                "archetype",
                "Archetype",
                "Resolved archetype name for active theme",
                arch_name,
            ),
            ro_field(
                "lifecycle",
                "Lifecycle",
                "Current entity lifecycle state",
                format!("{:?}", sim.entities.lifecycles[slot]),
            ),
            ro_field(
                "control_mode",
                "Control Mode",
                "Unit autonomy or possession mode",
                format!("{:?}", sim.entities.control_modes[slot]),
            ),
            ro_field(
                "faction",
                "Faction",
                "Owning faction ID",
                format!("{}", sim.entities.factions[slot].0),
            ),
            ro_field(
                "sector",
                "Sector",
                "Spatial sector coordinates",
                format!("({}, {}, {})", sector.face, sector.gx, sector.gz),
            ),
            ro_field(
                "position",
                "Position",
                "Authoritative fixed-point position in meters",
                format!("{xm:.2}m, {ym:.2}m, {zm:.2}m"),
            ),
        ],
    });

    // 2. Storage / Inventory / Ground Pile
    if let Some(inv) = sim.economy.storage.get(&entity_id) {
        let used_mass = inv.current_mass(&sim.registry);
        let mut fields = vec![ro_field(
            "mass",
            "Mass",
            "Used / maximum inventory mass",
            format!(
                "{used_mass} / {} kg ({} / {} slots)",
                inv.max_mass,
                inv.slots.len(),
                inv.max_slots
            ),
        )];
        for (idx, stack) in inv.slots.iter().enumerate() {
            let dur_str = stack
                .durability()
                .map(|d| format!(" (dur {d})"))
                .unwrap_or_default();
            fields.push(ro_field(
                format!("slot_{idx}"),
                format!("{:?}", stack.item()),
                "Stored item stack",
                format!("x{}{dur_str}", stack.amount()),
            ));
        }
        sections.push(InspectorSection {
            id: "sim_storage".to_string(),
            title: "Inventory".to_string(),
            default_open: true,
            fields,
        });
    } else if let Some(pile) = sim.economy.ground_piles.get(&entity_id) {
        let mut fields = Vec::new();
        for (idx, stack) in pile.stacks.iter().enumerate() {
            fields.push(ro_field(
                format!("pile_{idx}"),
                format!("{:?}", stack.item()),
                "Ground pile stack",
                format!("x{}", stack.amount()),
            ));
        }
        if let Some(decay) = pile.decay_ticks_remaining {
            fields.push(ro_field(
                "decay",
                "Decay Ticks",
                "Ticks remaining before decay",
                format!("{decay}"),
            ));
        }
        sections.push(InspectorSection {
            id: "sim_ground_pile".to_string(),
            title: "Ground Pile".to_string(),
            default_open: true,
            fields,
        });
    }

    // 3. Equipment
    if let Some(eq) = sim.economy.equipment.get(&entity_id) {
        let tool_str = match &eq.equipped_tool {
            Some(t) =>
                format!("{:?} (dur {})", t.item(), t.durability().unwrap_or(0)),
            None => "None".to_string(),
        };
        let cart_str = match eq.hitched_cart {
            Some(c) => format!("#{}:{}", c.index, c.generation),
            None => "None".to_string(),
        };
        sections.push(InspectorSection {
            id: "sim_equipment".to_string(),
            title: "Equipment".to_string(),
            default_open: true,
            fields: vec![
                ro_field(
                    "tool",
                    "Equipped Tool",
                    "Active tool and remaining durability",
                    tool_str,
                ),
                ro_field(
                    "cart",
                    "Hitched Cart",
                    "Currently hitched handcart entity",
                    cart_str,
                ),
            ],
        });
    }

    // 4. Construction / Production / Ecology
    if let Some(site) = sim.economy.construction_sites.get(&entity_id) {
        let target_name = sim
            .registry
            .archetype(site.target_archetype)
            .map(|a| a.labels.label(theme).to_string())
            .unwrap_or_else(|| {
                format!("Archetype({})", site.target_archetype.0)
            });
        let mut fields = vec![
            ro_field(
                "target",
                "Target",
                "Structure being constructed",
                target_name,
            ),
            ro_field(
                "work",
                "Work Progress",
                "Completed / total construction ticks",
                format!("{} / {}", site.work_done_ticks, site.work_total_ticks),
            ),
        ];
        for (idx, (item, req_qty)) in site.required.iter().enumerate() {
            let deliv: u32 = site
                .delivered
                .iter()
                .filter(|s| s.item() == *item)
                .map(|s| s.amount())
                .sum();
            fields.push(ro_field(
                format!("mat_{idx}"),
                format!("{item:?}"),
                "Delivered / required construction material",
                format!("{deliv} / {req_qty}"),
            ));
        }
        sections.push(InspectorSection {
            id: "sim_construction".to_string(),
            title: "Construction Site".to_string(),
            default_open: true,
            fields,
        });
    }

    if let Some(prod) = sim.economy.production.get(&entity_id) {
        let recipe_str = prod
            .active_recipe
            .map(|r| format!("{r:?}"))
            .unwrap_or_else(|| "Idle".to_string());
        let mut fields = vec![
            ro_field(
                "recipe",
                "Active Recipe",
                "Currently active production recipe",
                recipe_str,
            ),
            ro_field(
                "progress",
                "Progress Ticks",
                "Current recipe work ticks",
                format!("{}", prod.progress_ticks),
            ),
            ro_field(
                "workers",
                "Assigned Workers",
                "Workers operating this station",
                format!("{}", prod.assigned_workers.len()),
            ),
        ];
        if !prod.output_buffer.is_empty() {
            let out_summary: Vec<String> = prod
                .output_buffer
                .iter()
                .map(|s| format!("{:?} x{}", s.item(), s.amount()))
                .collect();
            fields.push(ro_field(
                "outputs",
                "Output Buffer",
                "Completed items awaiting pickup",
                out_summary.join(", "),
            ));
        }
        sections.push(InspectorSection {
            id: "sim_production".to_string(),
            title: "Production".to_string(),
            default_open: true,
            fields,
        });
    }

    if let Some(eco) = sim.economy.deposit_ecology.get(&entity_id) {
        let mut fields = Vec::new();
        for (idx, (item, rem)) in eco.remaining_yields.iter().enumerate() {
            fields.push(ro_field(
                format!("yield_{idx}"),
                format!("{item:?}"),
                "Remaining harvestable yield",
                format!("{rem}"),
            ));
        }
        if eco.growth_accum_units > 0 {
            fields.push(ro_field(
                "growth",
                "Growth",
                "Sapling/flora growth progress",
                format!("{}", eco.growth_accum_units),
            ));
        }
        sections.push(InspectorSection {
            id: "sim_ecology".to_string(),
            title: "Resource Deposit".to_string(),
            default_open: true,
            fields,
        });
    }

    // 5. Active Task & Contracts
    let mut task_fields = Vec::new();
    if let Some(job) = sim.worker_jobs.get(&entity_id) {
        task_fields.push(ro_field(
            "worker_task",
            "Worker Task",
            "Autonomous/ordered worker task state",
            format!("{:?}", job.task),
        ));
    }
    let related_contracts: Vec<String> = sim
        .contracts
        .entries
        .values()
        .filter(|c| {
            c.claimed_by == Some(entity_id)
                || c.kind.target_entity() == entity_id
        })
        .map(|c| format!("#{} {:?}", c.id.0, c.kind))
        .collect();
    if !related_contracts.is_empty() {
        task_fields.push(ro_field(
            "contracts",
            "Contracts",
            "Active contracts claimed by or targeting this entity",
            related_contracts.join("; "),
        ));
    }
    if !task_fields.is_empty() {
        sections.push(InspectorSection {
            id: "sim_tasks".to_string(),
            title: "Tasks & Contracts".to_string(),
            default_open: true,
            fields: task_fields,
        });
    }

    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_sim_lighting_keeps_fog_extinction_bounded_for_rts_visibility() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<FloatingOrigin>();
        app.init_resource::<SimWorldRes>();
        app.init_resource::<VoxelLightingSettings>();
        app.insert_resource(SimControl {
            active: true,
            paused: false,
            ..Default::default()
        });
        app.add_systems(Update, sync_sim_lighting_system);
        app.update();

        let lighting = app.world().resource::<VoxelLightingSettings>();
        let fog_density = lighting.env_wind_time[3];
        assert!(
            fog_density <= 0.004,
            "fog_density {fog_density} must be scaled to world-unit extinction (<= 0.004)"
        );
        // At a 40-unit RTS camera distance, fog_amount = 1 - exp(-40 * fog_density) must stay < 0.20.
        let fog_amount_at_40 = 1.0 - (-40.0 * fog_density).exp();
        assert!(
            fog_amount_at_40 < 0.20,
            "fog_amount at 40 units ({fog_amount_at_40}) must not obscure the 3D scene"
        );
    }

    #[test]
    fn procedural_stage_volumes_are_tightly_bounded_and_deduplicated() {
        let mut assets = Assets::<VoxelVolumeAsset>::default();
        let stage_volumes = build_all_stage_volumes(&mut assets);
        let visuals = SimVisualAssets {
            unit_volume: stage_volumes.get(&(ArchetypeId::PIONEER, 0)).cloned(),
            structure_volume: stage_volumes
                .get(&(ArchetypeId::SHELTER, 0))
                .cloned(),
            stage_volumes,
        };

        // Check every generated asset has max_depth <= 4 and ground-center origin_anchor.
        for (&(arch, stage), handle) in &visuals.stage_volumes {
            let vol = assets
                .get(handle)
                .expect("registered stage volume must exist in Assets");
            assert!(
                vol.svo.max_depth <= 4,
                "archetype {arch:?} stage {stage} max_depth {} exceeds 4",
                vol.svo.max_depth
            );
            let expected_anchor = Vec3::new(
                vol.dimensions.x as f32 * 0.5,
                0.0,
                vol.dimensions.z as f32 * 0.5,
            );
            assert!(
                (vol.origin_anchor - expected_anchor).length() < 1e-4,
                "archetype {arch:?} stage {stage} anchor {:?} != expected {:?}",
                vol.origin_anchor,
                expected_anchor
            );
        }

        // Verify fallback behavior: stage 200..202 on SHELTER falls back to STOCKPILE construction stage.
        let bp_shelter = visuals.volume_for(ArchetypeId::SHELTER, 200).unwrap();
        let bp_stockpile =
            visuals.volume_for(ArchetypeId::STOCKPILE, 200).unwrap();
        assert_eq!(bp_shelter, bp_stockpile);

        // Verify shadow-ray pruning & wind ray-bend flags.
        let (clutter_flags, _) =
            compute_instance_flags_and_bend(ArchetypeId::LOOSE_STONE, 0, false);
        assert_eq!(clutter_flags & VOLUME_FLAG_CAST_SHADOWS, 0);

        let (tree_flags, tree_bend) =
            compute_instance_flags_and_bend(ArchetypeId::TIMBER_TREE, 0, false);
        assert_ne!(tree_flags & VOLUME_FLAG_CAST_SHADOWS, 0);
        assert_ne!(tree_flags & VOLUME_FLAG_ENABLE_RAY_BEND, 0);
        assert!(tree_bend[0] > 0.0);

        let (ripe_farm_flags, _) =
            compute_instance_flags_and_bend(ArchetypeId::FARM_PLOT, 3, false);
        assert_ne!(ripe_farm_flags & VOLUME_FLAG_ENABLE_RAY_BEND, 0);
    }

    #[test]
    fn build_sim_entity_inspector_sections_populates_live_sections() {
        let mut sim = SimWorld::new(42, SimConfig::default());
        let id = sim.entities.spawn(crate::EntitySpawnSpec {
            archetype_id: ArchetypeId::PIONEER,
            faction: crate::FactionId(1),
            owner: crate::OwnerId::Faction(crate::FactionId(1)),
            flags: crate::EntityFlags::MOBILE,
            pos: WorldPos::from_whole_meters(4, 0, 6),
            yaw: Bam16::ZERO,
            max_speed_units_s: 3 * FIXED_SCALE as i32,
            radius_units: FIXED_SCALE as i32 / 2,
            sector_id: world_geo::SectorId::new(0, 0, 0),
            control_mode: crate::ControlMode::Autonomous,
            avatar_stance: crate::AvatarStance::SelfCareAndLocalLead,
        });
        sim.economy.storage.insert(id, crate::Inventory::new(4, 40));
        sim.economy
            .seed_item_into_storage(
                &sim.registry,
                id,
                crate::ItemKind::Timber,
                2,
            )
            .unwrap();
        sim.economy
            .seed_tool_into_equipment(
                &sim.registry,
                id,
                crate::ItemKind::StoneAxe,
            )
            .unwrap();

        let sections =
            build_sim_entity_inspector_sections(&sim, id, ThemeId::Medieval);
        assert!(sections.iter().any(|s| s.id == "sim_identity"));
        assert!(sections.iter().any(|s| s.id == "sim_storage"));
        assert!(sections.iter().any(|s| s.id == "sim_equipment"));
    }

    #[test]
    fn sim_visual_interpolation_and_interpolated_raycast_do_not_mutate_sim() {
        let mut sim = SimWorld::new(77, SimConfig::default());
        let id = sim.entities.spawn(crate::EntitySpawnSpec {
            archetype_id: ArchetypeId::PIONEER,
            faction: crate::FactionId(1),
            owner: crate::OwnerId::Faction(crate::FactionId(1)),
            flags: crate::EntityFlags::MOBILE,
            pos: WorldPos::from_whole_meters(0, 0, 0),
            yaw: Bam16::ZERO,
            max_speed_units_s: 4 * FIXED_SCALE as i32,
            radius_units: 460,
            sector_id: world_geo::SectorId::new(0, 0, 0),
            control_mode: crate::ControlMode::Autonomous,
            avatar_stance: crate::AvatarStance::SelfCareAndLocalLead,
        });
        let origin = FloatingOrigin::default();
        let cfg = WorldGenConfig::default();

        let mut interp = SimVisualInterpolation::default();
        interp.capture_prev(&sim);
        // Move unit to +2m in X on the new tick, interpolate halfway (alpha = 0.5 -> +1m).
        sim.entities.positions[0] = WorldPos::from_whole_meters(2, 0, 0);
        interp.alpha = 0.5;
        let hash_before = sim.state_hash();

        let wm =
            interp.world_pos_m(id, sim.entities.positions[0], false, &origin);
        assert!((wm.x - 1.0).abs() < 1e-4, "expected 1.0m, got {}", wm.x);
        let rp = interp.render_pos(
            id,
            sim.entities.positions[0],
            false,
            &origin,
            &cfg,
        );
        let expected_rp = world_pos_to_render_vec3(
            WorldPos::from_whole_meters(1, 0, 0),
            &origin,
            &cfg,
        );
        assert!((rp - expected_rp).length() < 1e-4);

        // Interpolated ray aimed at x=1.0m hits the unit, while TerrainAndWaterOnly skips it.
        let target_render = expected_rp + Vec3::new(0.0, 1.0, 0.0);
        let ray_origin = target_render + Vec3::new(0.0, 4.0, 4.0);
        let ray = Ray3d::new(
            ray_origin,
            Dir3::new(target_render - ray_origin).unwrap(),
        );
        let hit = raycast_pick_target_bevy_interpolated(
            ray,
            256.0,
            &origin,
            &cfg,
            &sim,
            &interp,
            PickFilter::All,
        );
        assert_eq!(hit, PickTarget::Entity(id));

        let terrain_hit =
            raycast_terrain_target_bevy(ray, 256.0, &origin, &cfg, &sim);
        assert_eq!(terrain_hit.entity_id(), None);
        assert_eq!(sim.state_hash(), hash_before);
    }

    #[test]
    fn sync_pending_blueprint_visuals_spawns_and_despawns_with_command_queue() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.init_resource::<Assets<VoxelVolumeAsset>>();
        app.init_resource::<FloatingOrigin>();
        app.init_resource::<WorldGenConfig>();
        app.init_resource::<SimVisualAssets>();
        app.init_resource::<SimWorldRes>();
        app.insert_resource(SimControl {
            active: true,
            paused: true,
            ..Default::default()
        });
        app.add_systems(Startup, init_fallback_sim_visual_assets);
        app.add_systems(Update, sync_pending_blueprint_visuals_system);
        app.update();

        let cfg = app.world().resource::<WorldGenConfig>().clone();
        let river_x = cfg.geology().river_center_x_fp(0);
        let bp_pos = WorldPos::new(river_x + 12 * FIXED_SCALE, 0, 0);

        {
            let mut sim = app.world_mut().resource_mut::<SimWorldRes>();
            sim.0.enqueue_command(
                0,
                crate::FactionId(1),
                SimCommand::PlaceBlueprint {
                    archetype_id: ArchetypeId::STOCKPILE,
                    pos: bp_pos,
                    yaw: Bam16::ZERO,
                    snap_grid_fp: Some(FIXED_SCALE),
                },
            );
        }

        app.update();
        let count_while_pending = app
            .world_mut()
            .query::<&PendingBlueprintVisual>()
            .iter(app.world())
            .count();
        assert_eq!(count_while_pending, 1);

        // Drain the command by stepping SimWorld once; visual must despawn cleanly.
        {
            let geology = cfg.geology();
            let mut sim = app.world_mut().resource_mut::<SimWorldRes>();
            let edits = sim.0.terrain_edits.clone();
            let terrain = GeologyTerrainQuery::new(&geology, &edits);
            sim.0.step(&terrain);
        }
        app.update();
        let count_after_exec = app
            .world_mut()
            .query::<&PendingBlueprintVisual>()
            .iter(app.world())
            .count();
        assert_eq!(count_after_exec, 0);
    }
}
