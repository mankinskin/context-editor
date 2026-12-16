//! Bevy runtime bridge for `sim-core`: fixed-tick stepping, `WorldGenConfig`
//! terrain queries, `VoxelLightingSettings` day/night sync, and `VoxelVolumeInstance`
//! entity mirroring.

use std::collections::HashMap;

use bevy::prelude::*;
use kernel_introspect::Inspectable;
use voxel_render::VoxelLightingSettings;
use voxel_svo::{
    VoxelMaterial,
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VoxelWorld,
    WorldGenConfig,
};

use crate::{
    clock::{
        CycleMultipliers,
        Season,
    },
    command::ArchetypeId,
    entity::SimEntityId,
    terrain_query::TerrainQuery,
    world::{
        SimConfig,
        SimWorld,
    },
};

/// Adapter exposing [`WorldGenConfig`] through `sim-core`'s pure [`TerrainQuery`] trait.
pub struct VoxelTerrainQuery<'a> {
    pub config: &'a WorldGenConfig,
}

impl TerrainQuery for VoxelTerrainQuery<'_> {
    fn surface_height(
        &self,
        x: f32,
        z: f32,
    ) -> Option<f32> {
        self.config.surface_height_world(x, z)
    }

    fn is_walkable(
        &self,
        x: f32,
        z: f32,
        radius: f32,
    ) -> bool {
        self.config.is_walkable_world(x, z, radius)
    }

    fn can_place_footprint(
        &self,
        center: Vec3,
        half_extents: Vec3,
    ) -> bool {
        self.config.can_place_footprint_world(center, half_extents)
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

/// Internal mapping from `SimEntityId` to spawned Bevy `Entity`.
#[derive(Resource, Default)]
struct SimVisualMap(HashMap<SimEntityId, Entity>);

/// Registers [`SimWorldRes`], [`SimControl`], [`SimTelemetry`], lighting sync, and
/// `VoxelVolumeInstance` entity mirroring.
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
        app.add_systems(Startup, init_fallback_sim_visual_assets);
        app.add_systems(
            Update,
            (
                step_sim_world_system,
                sync_sim_lighting_system,
                sync_sim_entities_to_bevy_system,
            )
                .chain(),
        );
    }
}

fn init_fallback_sim_visual_assets(
    mut visuals: ResMut<SimVisualAssets>,
    mut assets: ResMut<Assets<VoxelVolumeAsset>>,
) {
    if visuals.unit_volume.is_none() {
        let mut svo = VoxelWorld::new(4);
        let body = VoxelMaterial::new(72, 168, 240, 12);
        let head = VoxelMaterial::new(235, 215, 175, 14);
        for z in 1..5 {
            for y in 0..4 {
                for x in 1..5 {
                    svo.set_voxel(IVec3::new(x, y, z), body);
                }
            }
        }
        for z in 2..4 {
            for y in 4..6 {
                for x in 2..4 {
                    svo.set_voxel(IVec3::new(x, y, z), head);
                }
            }
        }
        if let Some(vol) = VoxelVolumeAsset::from_world_region(
            &svo,
            IVec3::new(1, 0, 1),
            IVec3::new(5, 6, 5),
        ) {
            visuals.unit_volume = Some(assets.add(vol));
        }
    }

    if visuals.structure_volume.is_none() {
        let mut svo = VoxelWorld::new(4);
        let wall = VoxelMaterial::new(176, 138, 92, 22);
        let roof = VoxelMaterial::new(142, 66, 54, 20);
        for z in 0..8 {
            for y in 0..5 {
                for x in 0..8 {
                    let is_edge = x == 0 || x == 7 || z == 0 || z == 7 || y == 0;
                    if is_edge {
                        svo.set_voxel(IVec3::new(x, y, z), wall);
                    }
                }
            }
        }
        for z in 0..8 {
            for x in 0..8 {
                svo.set_voxel(IVec3::new(x, 5, z), roof);
            }
        }
        if let Some(vol) = VoxelVolumeAsset::from_world_region(
            &svo,
            IVec3::ZERO,
            IVec3::new(8, 6, 8),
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
    mut telemetry: ResMut<SimTelemetry>,
) {
    if !control.active {
        return;
    }

    let terrain = VoxelTerrainQuery { config: &world_cfg };
    let dt_tick = sim.0.clock.dt_secs();

    if control.step_once_requested {
        control.step_once_requested = false;
        sim.0.step(&terrain);
    } else if !control.paused {
        let speed = control.speed_multiplier.clamp(0.25, 10.0);
        // Clamp frame delta to avoid spiral of death when returning from background tabs.
        let frame_dt = time.delta_secs().min(0.1) * speed;
        control.accumulator_secs += frame_dt;

        let mut steps = 0u32;
        while control.accumulator_secs >= dt_tick && steps < 8 {
            sim.0.step(&terrain);
            control.accumulator_secs -= dt_tick;
            steps += 1;
        }
        if steps == 8 {
            control.accumulator_secs = 0.0;
        }
    }

    telemetry.tick = sim.0.clock.tick;
    telemetry.time_of_day = sim.0.clock.time_of_day();
    telemetry.day_of_year = sim.0.clock.day_of_year();
    telemetry.year = sim.0.clock.year();
    telemetry.season = Some(sim.0.clock.season());
    telemetry.multipliers = sim.0.multipliers;
    telemetry.entity_count = sim.0.entities.active_count();
    telemetry.state_hash = sim.0.state_hash();
}

fn sync_sim_lighting_system(
    control: Res<SimControl>,
    sim: Res<SimWorldRes>,
    mut lighting: Option<ResMut<VoxelLightingSettings>>,
) {
    if !control.active {
        return;
    }
    let Some(ref mut lighting) = lighting else {
        return;
    };
    let sun_dir = sim.0.clock.sun_direction();
    let tint = sim.0.clock.sky_tint();
    let intensity = sim.0.clock.ambient_intensity();
    lighting.light_dir = sun_dir;
    lighting.light_color = [
        tint[0] * intensity,
        tint[1] * intensity,
        tint[2] * intensity,
    ];
    lighting.ambient_intensity = intensity;
}

fn sync_sim_entities_to_bevy_system(
    mut commands: Commands,
    control: Res<SimControl>,
    sim: Res<SimWorldRes>,
    world_cfg: Res<WorldGenConfig>,
    visuals: Res<SimVisualAssets>,
    mut visual_map: ResMut<SimVisualMap>,
    mut transforms: Query<&mut Transform, With<SimEntityVisual>>,
) {
    if !control.active {
        return;
    }

    // Despawn Bevy entities whose SimEntityId is no longer alive.
    visual_map.0.retain(|sim_id, bevy_entity| {
        if sim.0.entities.slot_of(*sim_id).is_some() {
            true
        } else {
            commands.entity(*bevy_entity).despawn();
            false
        }
    });

    let svo_origin_world = world_cfg.svo_origin.as_vec3();
    let inv_scale = 1.0 / world_cfg.voxel_scale.max(0.05);

    for i in 0..sim.0.entities.capacity_len() {
        let Some(sim_id) = sim.0.entities.id_at(i) else {
            continue;
        };
        let pos = sim.0.entities.positions[i];
        let yaw = sim.0.entities.yaws[i];
        let is_stationary = sim.0.entities.is_stationary[i];
        let archetype = sim.0.entities.archetype_ids[i];

        // Map world meters into SVO voxel space so instances align with VoxelWorld terrain.
        let visual_pos = Vec3::new(
            svo_origin_world.x + pos.x * inv_scale,
            svo_origin_world.y + pos.y * inv_scale,
            svo_origin_world.z + pos.z * inv_scale,
        );
        let rot = Quat::from_rotation_y(yaw);

        if let Some(&bevy_entity) = visual_map.0.get(&sim_id) {
            if let Ok(mut tf) = transforms.get_mut(bevy_entity) {
                tf.translation = visual_pos;
                tf.rotation = rot;
            }
        } else {
            let handle = if is_stationary || archetype.0 >= ArchetypeId::STRUCTURE_STOCKPILE.0 {
                visuals.structure_volume.clone()
            } else {
                visuals.unit_volume.clone()
            };
            if let Some(volume) = handle {
                let entity = commands
                    .spawn((
                        Transform::from_translation(visual_pos).with_rotation(rot),
                        GlobalTransform::default(),
                        VoxelVolumeInstance::new(volume),
                        SimEntityVisual { sim_id },
                    ))
                    .id();
                visual_map.0.insert(sim_id, entity);
            }
        }
    }
}
