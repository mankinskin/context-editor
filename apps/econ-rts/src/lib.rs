//! Library entrypoint exposing shared headless-safe `econ-rts` schedule wiring
//! for both the binary entrypoint (`src/main.rs`) and deterministic integration tests.

pub mod interaction;
pub mod keymap;
pub mod ui;

use bevy::prelude::*;
use camera_rig::CameraRigPlugin;
use diagram_render::DiagramRenderPlugin;
use kernel_input::{
    InputSet,
    KernelInputPlugin,
};
use kernel_introspect::KernelIntrospectPlugin;
use sim_core::{
    SimBevyPlugin,
    SimSet,
};
use ui_shell::{
    ui_command_channel,
    ui_state_channel,
    NativeUiSet,
    UiCommandSender,
    UiCommands,
    UiState,
    UiStateHandle,
};
use voxel_svo::{
    RegionPager,
    VoxelVolumePlugin,
    VoxelWorld,
};

use interaction::{
    enforce_rts_camera_clearance,
    project_rts_overlays,
    propose_rts_marquee_capture,
    push_rts_snapshot,
    setup_econ_rts,
    update_econ_rts,
    ProjectedOverlayState,
    RtsSelectionState,
    RtsSnapshot,
    RtsUiCmd,
    ECON_RTS_CAPTURE_CHAIN,
};
use keymap::PROFILE_STRATEGIC_RTS;

/// Per-`App` UI snapshot & command channels injected into [`configure_econ_rts_core`]
/// so headless tests never touch the global `BRIDGE` `OnceLock`.
pub struct EconRtsChannels {
    pub ui_state: UiState<RtsSnapshot>,
    pub ui_overlays: UiState<ProjectedOverlayState>,
    pub ui_cmds: UiCommands<RtsUiCmd>,
}

/// UI-side handles returned by [`EconRtsChannels::new_headless`].
pub struct EconRtsChannelHandles {
    pub state: UiStateHandle<RtsSnapshot>,
    pub overlays: UiStateHandle<ProjectedOverlayState>,
    pub cmds: UiCommandSender<RtsUiCmd>,
}

impl EconRtsChannels {
    pub fn new_headless() -> (Self, EconRtsChannelHandles) {
        let (ui_state, state) = ui_state_channel(RtsSnapshot::default());
        let (ui_overlays, overlays) =
            ui_state_channel(ProjectedOverlayState::default());
        let (ui_cmds, cmds) = ui_command_channel::<RtsUiCmd>();
        (
            Self {
                ui_state,
                ui_overlays,
                ui_cmds,
            },
            EconRtsChannelHandles {
                state,
                overlays,
                cmds,
            },
        )
    }
}

/// Register all non-GPU production resources, plugins, and `PreUpdate`/`Update`/`PostUpdate`
/// systems for `econ-rts`.
///
/// GPU/rendering (`VoxelRenderPlugin`, `VoxelRenderSettings`), Dioxus `BRIDGE` `OnceLock`,
/// `launch_app`, and native `perf_bench_*` systems remain in `src/main.rs`.
pub fn configure_econ_rts_core(
    app: &mut App,
    channels: EconRtsChannels,
    run_default_setup: bool,
) {
    app.insert_resource(VoxelWorld::new(8));
    app.init_resource::<RegionPager>();
    app.init_resource::<RtsSelectionState>();
    app.insert_resource(channels.ui_state);
    app.insert_resource(channels.ui_overlays);
    app.insert_resource(channels.ui_cmds);
    app.add_plugins((
        KernelInputPlugin::new(&PROFILE_STRATEGIC_RTS, ECON_RTS_CAPTURE_CHAIN),
        VoxelVolumePlugin,
        DiagramRenderPlugin,
        CameraRigPlugin,
        KernelIntrospectPlugin,
        SimBevyPlugin { start_active: true },
    ));
    if run_default_setup {
        app.add_systems(Startup, setup_econ_rts);
    }
    app.add_systems(
        PreUpdate,
        propose_rts_marquee_capture.in_set(InputSet::ProposeCapture),
    );
    app.configure_sets(
        Update,
        SimSet::InputCapture.after(enforce_rts_camera_clearance),
    );
    app.add_systems(
        Update,
        (
            enforce_rts_camera_clearance
                .after(camera_rig::camera_rig_orbit_and_ortho_system),
            update_econ_rts.in_set(SimSet::CommandEnqueue),
            push_rts_snapshot.in_set(SimSet::Telemetry),
        ),
    );
    app.add_systems(
        PostUpdate,
        project_rts_overlays
            .after(bevy::transform::TransformSystems::Propagate)
            .after(bevy::camera::CameraUpdateSystems)
            .before(NativeUiSet::Paint),
    );
}
