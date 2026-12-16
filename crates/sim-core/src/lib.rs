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
pub mod rng;
pub mod terrain_query;
pub mod world;

#[cfg(feature = "bevy")]
pub use bevy_bridge::{
    SimBevyPlugin,
    SimControl,
    SimEntityVisual,
    SimTelemetry,
    SimVisualAssets,
    SimWorldRes,
    VoxelTerrainQuery,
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
    EntitySpawnSpec,
    EntityTable,
    SimEntityId,
};
pub use rng::SimRng;
pub use terrain_query::{
    FlatTerrainQuery,
    TerrainQuery,
};
pub use world::{
    SimConfig,
    SimWorld,
};
