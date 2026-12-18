//! `econ-rts` — Open-World Real-Time Economic RTS (R0 vertical slice).
//!
//! Built on the shared `context-editor` kernel:
//! - `sim-core` (`SimBevyPlugin`) for deterministic lockstep ticks, Day/Night + Year clock,
//!   and SoA mobile units / stationary structures
//! - `voxel-svo` (`RegionPager` + `WorldGenConfig`) for procedural open-world & bounded terrain
//! - `voxel-render` (`VoxelRenderPlugin`) for SVO ray-marching & single-pass GPU TLAS instances
//! - `diagram-render`, `camera-rig`, `kernel-input`, and `ui-shell` (`HudOverlayLayout`)

mod interaction;
mod keymap;
mod ui;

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
    launch_app,
    ui_command_channel,
    ui_state_channel,
    AppShellConfig,
    NativeUiSet,
};
use voxel_render::{
    VoxelRenderPlugin,
    VoxelRenderSettings,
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
    RtsBridge,
    RtsSelectionState,
    RtsSnapshot,
    RtsUiCmd,
    BRIDGE,
    ECON_RTS_CAPTURE_CHAIN,
};
#[cfg(not(target_arch = "wasm32"))]
use interaction::{
    perf_bench_orbit_system,
    perf_bench_setup_window_system,
    perf_bench_telemetry_system,
};
use keymap::PROFILE_STRATEGIC_RTS;
use ui::EconRtsHud;

fn main() {
    let (ui_state, state_handle) = ui_state_channel(RtsSnapshot::default());
    let (ui_overlays, overlay_handle) =
        ui_state_channel(ProjectedOverlayState::default());
    let (ui_cmds, cmd_sender) = ui_command_channel::<RtsUiCmd>();
    let _ = BRIDGE.set(RtsBridge {
        state: state_handle,
        overlays: overlay_handle,
        cmds: cmd_sender,
    });

    launch_app(
        AppShellConfig {
            title: "Context Editor — Open-World Economic RTS".to_string(),
            ..Default::default()
        },
        EconRtsHud,
        move |app| {
            app.insert_resource(VoxelWorld::new(8));
            app.init_resource::<RegionPager>();
            app.init_resource::<RtsSelectionState>();
            app.insert_resource(ui_state);
            app.insert_resource(ui_overlays);
            app.insert_resource(ui_cmds);
            app.add_plugins((
                KernelInputPlugin::new(
                    &PROFILE_STRATEGIC_RTS,
                    ECON_RTS_CAPTURE_CHAIN,
                ),
                VoxelVolumePlugin,
                VoxelRenderPlugin,
                DiagramRenderPlugin,
                CameraRigPlugin,
                KernelIntrospectPlugin,
                SimBevyPlugin { start_active: true },
            ));
            app.insert_resource(VoxelRenderSettings {
                render_scale: 0.65,
                ..Default::default()
            });
            app.add_systems(Startup, setup_econ_rts);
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
                    .before(NativeUiSet::Paint),
            );
            #[cfg(not(target_arch = "wasm32"))]
            {
                app.add_systems(Startup, perf_bench_setup_window_system);
                app.add_systems(
                    Update,
                    perf_bench_orbit_system
                        .before(camera_rig::camera_rig_orbit_and_ortho_system),
                );
                app.add_systems(
                    PostUpdate,
                    perf_bench_telemetry_system.after(project_rts_overlays),
                );
            }
        },
    );
}
