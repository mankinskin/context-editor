//! `econ-rts` — Open-World Real-Time Economic RTS (R0 vertical slice).
//!
//! Built on the shared `context-editor` kernel:
//! - `sim-core` (`SimBevyPlugin`) for deterministic lockstep ticks, Day/Night + Year clock,
//!   and SoA mobile units / stationary structures
//! - `voxel-svo` (`RegionPager` + `WorldGenConfig`) for procedural open-world & bounded terrain
//! - `voxel-render` (`VoxelRenderPlugin`) for SVO ray-marching & single-pass GPU TLAS instances
//! - `diagram-render`, `camera-rig`, `kernel-input`, and `ui-shell` (`HudOverlayLayout`)

use bevy::prelude::*;
#[cfg(not(target_arch = "wasm32"))]
use econ_rts::interaction::{
    perf_bench_orbit_system,
    perf_bench_setup_window_system,
    perf_bench_telemetry_system,
    project_rts_overlays,
};
use econ_rts::{
    configure_econ_rts_core,
    interaction::{
        RtsBridge,
        BRIDGE,
    },
    ui::EconRtsHud,
    EconRtsChannels,
};
use ui_shell::{
    launch_app,
    AppShellConfig,
};
use voxel_render::{
    VoxelRenderPlugin,
    VoxelRenderSettings,
};

fn main() {
    let (channels, handles) = EconRtsChannels::new_headless();
    let _ = BRIDGE.set(RtsBridge {
        state: handles.state,
        overlays: handles.overlays,
        cmds: handles.cmds,
    });

    launch_app(
        AppShellConfig {
            title: "Context Editor — Open-World Economic RTS".to_string(),
            ..Default::default()
        },
        EconRtsHud,
        move |app| {
            // Add VoxelRenderPlugin (and VoxelRenderSettings) before configure_econ_rts_core
            // so VoxelRenderLabel::DepthBridge exists in Core3d's RenderGraph before
            // DiagramRenderPlugin adds its DepthBridge edge.
            app.add_plugins(VoxelRenderPlugin);
            app.insert_resource(VoxelRenderSettings {
                render_scale: 0.65,
                ..Default::default()
            });
            #[cfg(target_arch = "wasm32")]
            econ_rts::interaction::apply_url_render_overrides(app);
            configure_econ_rts_core(app, channels, true);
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
