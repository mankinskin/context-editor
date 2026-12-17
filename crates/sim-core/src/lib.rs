//! `sim-core` — Headless deterministic lockstep simulation kernel.
//!
//! Zero GPU (`wgpu`) or UI (`dioxus`) dependencies. Designed around:
//! - Fixed-timestep deterministic ticks with seeded PRNG and sorted command logs.
//! - SoA entity tables supporting unified mobile units and stationary structures.
//! - Day/Night + Year/Season clock driving lighting and economic multipliers from tick 0.
//! - Pure [`TerrainQuery`] boundary decoupling simulation from voxel/physics backends.

#[cfg(feature = "bevy")]
pub mod bevy_bridge;
pub mod clock;
pub mod command;
pub mod entity;
pub mod lockstep;
pub mod picking;
pub mod rng;
pub mod spatial_hash;
pub mod terrain_query;
pub mod world;

pub use world_geo::{
    self,
    fixed_math,
    Bam16,
    GeologyConfig,
    ProceduralGeology,
    SectorId,
    SectorWeather,
    SubstrateKind,
    SurfaceFrame,
    SurfaceSample,
    SurfaceTopology,
    TerrainEditLog,
    TerrainEditOp,
    WorldPos,
    WorldVel,
    DEFAULT_SECTOR_SIZE_M,
    DEFAULT_SURFACE_VOXEL_SCALE_M,
};

#[cfg(feature = "bevy")]
pub use bevy_bridge::{
    raycast_pick_target_bevy,
    render_vec3_to_world_pos,
    world_pos_to_render_vec3,
    BlueprintGhostPreview,
    FloatingOrigin,
    SelectedSimEntities,
    SimBevyPlugin,
    SimControl,
    SimEntityVisual,
    SimSet,
    SimTelemetry,
    SimVisualAssets,
    SimWorldRes,
    VoxelTerrainQuery,
};
pub use lockstep::{
    build_p0_lockstep_world,
    run_p0_lockstep_headless,
    P0_LOCKSTEP_SEED,
    P0_LOCKSTEP_TARGET_TICK,
};
pub use picking::{
    raycast_pick_target,
    PickTarget,
};

pub use clock::{
    CycleMultipliers,
    Season,
    SimClock,
    DEFAULT_DAYS_PER_YEAR,
    DEFAULT_TICKS_PER_DAY,
    DEFAULT_TICK_HZ,
};
pub use command::{
    ArchetypeId,
    CommandLog,
    FactionId,
    SimCommand,
    StampedCommand,
};
pub use entity::{
    snap_to_grid,
    AvatarStance,
    ControlMode,
    DirectInputState,
    EntityFlags,
    EntitySpawnSpec,
    EntityTable,
    OwnerId,
    SimEntityId,
};
pub use rng::SimRng;
pub use spatial_hash::{
    SpatialHashGrid,
    DEFAULT_SPATIAL_CELL_SIZE_FP,
};
pub use terrain_query::{
    FlatTerrainQuery,
    GeologyTerrainQuery,
    TerrainQuery,
    DEFAULT_WADE_LIMIT_FP,
};
pub use world::{
    SimConfig,
    SimWorld,
};
