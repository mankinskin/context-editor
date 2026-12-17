//! Bevy runtime bridge for `sim-core`: canonical `FloatingOrigin`, `SimSet`
//! ordering, `GeologyTerrainQuery` stepping, `RegionPager::sync_terrain_edits`,
//! `VoxelLightingSettings` day/night + wind sync, `VoxelVolumeInstance` entity
//! mirroring, `VOLUME_FLAG_HIGHLIGHT`, and `VOLUME_FLAG_GHOST` blueprint preview.

use std::collections::HashMap;

use bevy::prelude::*;
use kernel_introspect::Inspectable;
use voxel_render::VoxelLightingSettings;
use voxel_svo::{
    RegionPager,
    VoxelMaterial,
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VoxelWorld,
    WorldGenConfig,
    VOLUME_FLAG_GHOST,
    VOLUME_FLAG_HIGHLIGHT,
    VOLUME_FLAGS_DEFAULT,
};

use world_geo::fixed_math::{
    sin_cos_q15,
    FIXED_SCALE,
};
use world_geo::{
    compute_sector_weather,
    Bam16,
    SurfaceFrame,
    SurfaceSample,
    WorldPos,
};

use crate::{
    clock::{
        CycleMultipliers,
        Season,
    },
    command::ArchetypeId,
    entity::SimEntityId,
    picking::{
        raycast_pick_target,
        PickTarget,
    },
    terrain_query::{
        GeologyTerrainQuery,
        TerrainQuery,
    },
    world::{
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

/// Convenience wrapper for [`raycast_pick_target`] using Bevy's [`Ray3d`], [`FloatingOrigin`], and [`WorldGenConfig`].
pub fn raycast_pick_target_bevy(
    ray: Ray3d,
    max_dist_render: f32,
    origin: &FloatingOrigin,
    world_cfg: &WorldGenConfig,
    sim: &SimWorld,
) -> PickTarget {
    let geology = world_cfg.geology();
    raycast_pick_target(
        ray.origin,
        *ray.direction,
        max_dist_render,
        world_cfg.svo_origin.as_vec3(),
        world_cfg.voxel_scale,
        origin.world_origin,
        &sim.entities,
        &geology,
        &sim.terrain_edits,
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
    fn sample_surface(&self, near_pos: WorldPos) -> Option<SurfaceSample> {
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

    fn is_walkable(&self, pos: WorldPos, radius_units: i32) -> bool {
        let [x, _, z] = pos.to_meters_f64();
        let r_m = (radius_units as f64) / (FIXED_SCALE as f64);
        self.config.is_walkable_world(x as f32, z as f32, r_m as f32)
    }

    fn can_place_footprint(&self, center: WorldPos, half_extents: WorldPos) -> bool {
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

/// Shared voxel volume handles used to visualize R0 mobile units and stationary structures.
#[derive(Resource, Clone, Default)]
pub struct SimVisualAssets {
    pub unit_volume: Option<Handle<VoxelVolumeAsset>>,
    pub structure_volume: Option<Handle<VoxelVolumeAsset>>,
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

/// Marker component for the single blueprint ghost `VoxelVolumeInstance`.
#[derive(Component)]
struct BlueprintGhostVisual;

/// Internal mapping from `SimEntityId` to spawned Bevy `Entity` & `ArchetypeId`.
#[derive(Resource, Default)]
struct SimVisualMap {
    entries: HashMap<SimEntityId, (Entity, ArchetypeId)>,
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
                    sync_sim_entities_to_bevy_system,
                    sync_blueprint_ghost_system,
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
    if visuals.unit_volume.is_none() {
        let mut svo = VoxelWorld::new(4);
        let boots = VoxelMaterial::new(52, 56, 68, 22);
        let tunic = VoxelMaterial::new(48, 156, 236, 14);
        let belt = VoxelMaterial::new(232, 188, 64, 12);
        let head = VoxelMaterial::new(242, 214, 174, 14);
        let crest = VoxelMaterial::new(220, 72, 56, 12);
        // Boots (y = 0..2)
        for z in 1..5 {
            for y in 0..2 {
                for x in 1..5 {
                    svo.set_voxel(IVec3::new(x, y, z), boots);
                }
            }
        }
        // Tunic + belt (y = 2..5)
        for z in 1..5 {
            for y in 2..5 {
                for x in 1..5 {
                    let mat = if y == 2 { belt } else { tunic };
                    svo.set_voxel(IVec3::new(x, y, z), mat);
                }
            }
        }
        // Head + crest (y = 5..7)
        for z in 2..4 {
            for y in 5..7 {
                for x in 2..4 {
                    let mat = if y == 6 && z == 3 { crest } else { head };
                    svo.set_voxel(IVec3::new(x, y, z), mat);
                }
            }
        }
        if let Some(vol) = VoxelVolumeAsset::from_world_region(
            &svo,
            IVec3::new(1, 0, 1),
            IVec3::new(5, 7, 5),
        ) {
            visuals.unit_volume = Some(assets.add(vol));
        }
    }

    if visuals.structure_volume.is_none() {
        let mut svo = VoxelWorld::new(4);
        let foundation = VoxelMaterial::new(138, 140, 146, 26);
        let wall = VoxelMaterial::new(212, 184, 138, 22);
        let timber = VoxelMaterial::new(104, 72, 46, 24);
        let roof = VoxelMaterial::new(188, 76, 54, 18);
        let ridge = VoxelMaterial::new(156, 58, 42, 18);
        for z in 0..10 {
            for y in 0..6 {
                for x in 0..10 {
                    let is_edge = x == 0 || x == 9 || z == 0 || z == 9 || y == 0;
                    if is_edge {
                        let is_corner = (x == 0 || x == 9) && (z == 0 || z == 9);
                        let mat = if y < 2 {
                            foundation
                        } else if is_corner {
                            timber
                        } else {
                            wall
                        };
                        svo.set_voxel(IVec3::new(x, y, z), mat);
                    }
                }
            }
        }
        // Stepped pitched terracotta roof (y = 6..9)
        for step in 0..3 {
            let y = 6 + step;
            let min_c = step;
            let max_c = 10 - step;
            for z in min_c..max_c {
                for x in min_c..max_c {
                    let mat = if step == 2 { ridge } else { roof };
                    svo.set_voxel(IVec3::new(x, y, z), mat);
                }
            }
        }
        if let Some(vol) = VoxelVolumeAsset::from_world_region(
            &svo,
            IVec3::ZERO,
            IVec3::new(10, 9, 10),
        ) {
            visuals.structure_volume = Some(assets.add(vol));
        }
    }
}

fn step_sim_world_system(
    time: Res<Time>,
    mut sim: ResMut<SimWorldRes>,
    mut control: ResMut<SimControl>,
    world_cfg: Res<WorldGenConfig>,
) {
    if !control.active || (control.paused && !control.step_once_requested) {
        return;
    }

    let dt_tick = sim.0.clock.dt_secs();

    if control.step_once_requested {
        control.step_once_requested = false;
        let geology = world_cfg.geology();
        let edits_snapshot = sim.0.terrain_edits.clone();
        let terrain = GeologyTerrainQuery::new(&geology, &edits_snapshot);
        sim.0.step(&terrain);
        if control
            .pause_at_tick
            .is_some_and(|target| sim.0.clock.tick >= target)
        {
            control.paused = true;
            control.pause_at_tick = None;
            control.accumulator_secs = 0.0;
        }
    } else if !control.paused {
        let speed = control.speed_multiplier.clamp(0.25, 10.0);
        // Clamp frame delta to avoid spiral of death when returning from background tabs.
        let frame_dt = time.delta_secs().min(0.1) * speed;
        control.accumulator_secs += frame_dt;

        if control.accumulator_secs < dt_tick {
            return;
        }

        let geology = world_cfg.geology();
        let edits_snapshot = sim.0.terrain_edits.clone();
        let terrain = GeologyTerrainQuery::new(&geology, &edits_snapshot);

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
        if steps == 8 && control.pause_at_tick.is_none() {
            control.accumulator_secs = 0.0;
        } else if steps == 8 {
            control.accumulator_secs = 0.0;
        }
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
    let next_light_color = [
        tint[0] * sun_gain,
        tint[1] * sun_gain,
        tint[2] * sun_gain,
    ];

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
    let sim_time_secs = (sim.0.clock.tick as f32) / (sim.0.clock.tick_hz.max(1) as f32);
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

fn sync_sim_entities_to_bevy_system(
    mut commands: Commands,
    control: Res<SimControl>,
    sim: Res<SimWorldRes>,
    origin: Res<FloatingOrigin>,
    world_cfg: Res<WorldGenConfig>,
    visuals: Res<SimVisualAssets>,
    selected: Res<SelectedSimEntities>,
    mut visual_map: ResMut<SimVisualMap>,
    mut instances: Query<(&mut Transform, &mut VoxelVolumeInstance), With<SimEntityVisual>>,
) {
    if !control.active {
        return;
    }

    // Despawn all visual entities if SimWorld was reset/regenerated (tick went backwards or seed changed).
    if sim.0.clock.tick < visual_map.last_tick || sim.0.seed != visual_map.last_seed {
        for (_, (bevy_entity, _)) in visual_map.entries.drain() {
            commands.entity(bevy_entity).despawn();
        }
    }
    visual_map.last_tick = sim.0.clock.tick;
    visual_map.last_seed = sim.0.seed;

    // Despawn Bevy entities whose SimEntityId is no longer alive or whose archetype changed.
    visual_map.entries.retain(|sim_id, (bevy_entity, arch)| {
        if let Some(slot) = sim.0.entities.slot_of(*sim_id) {
            if sim.0.entities.archetype_ids[slot] == *arch {
                return true;
            }
        }
        commands.entity(*bevy_entity).despawn();
        false
    });

    for i in 0..sim.0.entities.capacity_len() {
        let Some(sim_id) = sim.0.entities.id_at(i) else {
            continue;
        };
        let yaw = sim.0.entities.yaws[i].to_radians_f32();
        let is_stationary = sim.0.entities.flags[i].is_stationary();
        let archetype = sim.0.entities.archetype_ids[i];

        // Map authoritative WorldPos into SVO render space via canonical FloatingOrigin.
        let visual_pos = world_pos_to_render_vec3(sim.0.entities.positions[i], &origin, &world_cfg);
        let rot = Quat::from_rotation_y(yaw);
        let is_selected = selected.0.contains(&sim_id);

        if let Some(&(bevy_entity, _)) = visual_map.entries.get(&sim_id) {
            if let Ok((mut tf, mut inst)) = instances.get_mut(bevy_entity) {
                if tf.translation != visual_pos {
                    tf.translation = visual_pos;
                }
                if tf.rotation != rot {
                    tf.rotation = rot;
                }
                let next_flags = if is_selected {
                    inst.flags | VOLUME_FLAG_HIGHLIGHT
                } else {
                    inst.flags & !VOLUME_FLAG_HIGHLIGHT
                };
                if inst.flags != next_flags {
                    inst.flags = next_flags;
                }
            }
        } else {
            let handle = if is_stationary || archetype.0 >= ArchetypeId::STRUCTURE_STOCKPILE.0 {
                visuals.structure_volume.clone()
            } else {
                visuals.unit_volume.clone()
            };
            if let Some(volume) = handle {
                let mut inst = VoxelVolumeInstance::new(volume);
                inst.flags = if is_selected {
                    VOLUME_FLAGS_DEFAULT | VOLUME_FLAG_HIGHLIGHT
                } else {
                    VOLUME_FLAGS_DEFAULT
                };
                let entity = commands
                    .spawn((
                        Transform::from_translation(visual_pos).with_rotation(rot),
                        GlobalTransform::default(),
                        inst,
                        SimEntityVisual { sim_id },
                    ))
                    .id();
                visual_map.entries.insert(sim_id, (entity, archetype));
            }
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
    mut ghost_q: Query<(Entity, &mut Transform, &mut VoxelVolumeInstance), With<BlueprintGhostVisual>>,
) {
    if !control.active || preview.archetype.is_none() {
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

    if let Some((_, mut tf, mut inst)) = ghost_q.iter_mut().next() {
        tf.translation = pos;
        tf.rotation = rot;
        inst.flags = flags;
    } else if let Some(volume) = visuals.structure_volume.clone() {
        let mut inst = VoxelVolumeInstance::new(volume);
        inst.flags = flags;
        commands.spawn((
            Transform::from_translation(pos).with_rotation(rot),
            GlobalTransform::default(),
            inst,
            BlueprintGhostVisual,
        ));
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
}
