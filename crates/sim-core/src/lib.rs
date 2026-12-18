//! `sim-core` — Headless deterministic lockstep simulation kernel.
//!
//! Zero GPU (`wgpu`) or UI (`dioxus`) dependencies. Designed around:
//! - Fixed-timestep deterministic ticks with seeded PRNG and sorted command logs.
//! - SoA entity tables supporting unified mobile units and stationary structures.
//! - Day/Night + Year/Season clock driving lighting and economic multipliers from tick 0.
//! - Pure [`TerrainQuery`] boundary decoupling simulation from voxel/physics backends.

pub mod archetype;
pub mod behavior;
#[cfg(feature = "bevy")]
pub mod bevy_bridge;
pub mod clock;
pub mod command;
pub mod contracts;
pub mod economy;
pub mod entity;
pub mod lockstep;
pub mod picking;
#[cfg(feature = "bevy")]
pub mod procedural_meshes;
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
    build_sim_entity_inspector_sections,
    raycast_pick_target_bevy,
    raycast_pick_target_bevy_interpolated,
    raycast_terrain_target_bevy,
    render_vec3_to_world_pos,
    world_pos_to_render_vec3,
    BlueprintGhostPreview,
    FloatingOrigin,
    PendingBlueprintVisual,
    SelectedSimEntities,
    SimBevyPlugin,
    SimControl,
    SimEntityVisual,
    SimSet,
    SimTelemetry,
    SimVisualAssets,
    SimVisualInterpolation,
    SimWorldRes,
    VoxelTerrainQuery,
};
pub use lockstep::{
    build_canonical_scenario,
    build_p0_lockstep_world,
    build_s01_bootstrap_world,
    build_s02_depletion_world,
    run_canonical_scenario_headless,
    run_p0_lockstep_headless,
    CanonicalScenario,
    CanonicalScenarioResult,
    P0_LOCKSTEP_SEED,
    P0_LOCKSTEP_TARGET_TICK,
};
pub use picking::{
    entity_pick_bounds,
    raycast_pick_target,
    raycast_pick_target_filtered,
    EntityPickBounds,
    PickFilter,
    PickTarget,
};

pub use archetype::{
    ArchetypeCategory,
    ArchetypeRegistry,
    BuildCategory,
    BuildSpec,
    EcologySpec,
    EmitterSpec,
    EntityArchetype,
    HarvestSpec,
    ItemDef,
    ItemKind,
    MobilitySpec,
    ProductionSpec,
    RecipeDef,
    RecipeId,
    StorageSpec,
    ThemeId,
    ThemeLabels,
    ToolClass,
};
pub use behavior::{
    dist_sq_xz,
    hash_worker_jobs,
    WorkerJobState,
    WorkerJobTable,
    WorkerTask,
    CART_TRAIL_DIST_FP,
    HAND_CRAFT_PILE_RANGE_FP,
    HAND_CRAFT_PILE_RANGE_SQ,
    INTERACT_RANGE_FP,
    INTERACT_RANGE_SQ,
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
pub use contracts::{
    ContractEntry,
    ContractId,
    ContractKind,
    ContractLedger,
};
pub use economy::{
    ConstructionSiteState,
    ConstructionSiteTable,
    DepositEcologyState,
    DepositEcologyTable,
    EconomyError,
    EconomyState,
    EquipmentSlots,
    EquipmentTable,
    FactionInfluenceState,
    FactionInfluenceTable,
    GroundPileState,
    GroundPileTable,
    Inventory,
    ItemLedgerCounts,
    ItemStack,
    MassConservationError,
    MassLedger,
    ProductionState,
    ProductionTable,
    SectorSummary,
    SectorSummaryTable,
    StorageTable,
};
pub use entity::{
    snap_to_grid,
    AvatarStance,
    ControlMode,
    DirectInputState,
    EntityFlags,
    EntityLifecycle,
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
    validate_blueprint_placement,
    PlacementInvalidReason,
    SimConfig,
    SimWorld,
};
