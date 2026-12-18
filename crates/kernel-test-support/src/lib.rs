//! `kernel-test-support` — Transport-free shared scenario, 3-level interaction,
//! diagnostic, independent CPU oracle, and deterministic headless Bevy driver.

pub mod diagnostics;
#[cfg(feature = "bevy-driver")]
pub mod driver;
pub mod interaction;
pub mod oracle;
pub mod scenario;

pub use serde_json;

pub use diagnostics::{
    DiagnosticChannel,
    FailureDiagnosticBundle,
    ProbeProvider,
    StepDiagnostic,
    TraceRecord,
    TraceStep,
};
#[cfg(feature = "bevy-driver")]
pub use driver::{
    lock_global_state,
    sync_headless_camera_system,
    DriverError,
    GlobalStateGuard,
    HeadlessAppHarness,
    HeadlessCorePlugins,
    WorldProbeProvider,
    WorldProbeRef,
};
pub use interaction::{
    ActionAck,
    InteractionLevel,
    InteractionStep,
    InteractionValidationError,
    MouseButtonKind,
    WaitOutcome,
    WaitPolicy,
};
pub use oracle::{
    pick_nearest_candidate,
    pick_nearest_with_surface,
    project_marquee_selection,
    project_point_to_viewport,
    ray_march_surface,
    ray_vs_obb_yaw,
    ray_vs_vertical_cylinder,
    viewport_ray_from_matrices,
    OracleBounds,
    OracleCandidate,
    OraclePick,
    OracleSurfaceSample,
    Ray,
};
pub use scenario::{
    build_suite_orderings,
    deterministic_shuffle,
    verify_aba_equivalence,
    verify_ordering_independence,
    AbaOutcome,
    AliasError,
    AliasMap,
    BoundAlias,
    DeterministicRng,
    GenerationSafeId,
    ScenarioDescriptor,
    TargetRef,
    ViewportSpec,
};
