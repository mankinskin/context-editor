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
    CaptureChain,
    KernelInputPlugin,
};
use kernel_introspect::KernelIntrospectPlugin;
use sim_core::SimBevyPlugin;
use ui_shell::{
    launch_app,
    ui_command_channel,
    ui_state_channel,
    AppShellConfig,
};
use voxel_render::VoxelRenderPlugin;
use voxel_svo::{
    RegionPager,
    VoxelVolumePlugin,
    VoxelWorld,
};

use interaction::{
    setup_econ_rts,
    update_econ_rts,
    RtsBridge,
    RtsSelectionState,
    RtsSnapshot,
    RtsUiCmd,
    BRIDGE,
};
use keymap::ECON_RTS_PROFILE;
use ui::EconRtsHud;

fn main() {
    let (ui_state, state_handle) = ui_state_channel(RtsSnapshot::default());
    let (ui_cmds, cmd_sender) = ui_command_channel::<RtsUiCmd>();
    let _ = BRIDGE.set(RtsBridge {
        state: state_handle,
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
            app.insert_resource(ui_cmds);
            app.add_plugins((
                KernelInputPlugin::new(&ECON_RTS_PROFILE, CaptureChain::DEFAULT),
                VoxelVolumePlugin,
                VoxelRenderPlugin,
                DiagramRenderPlugin,
                CameraRigPlugin,
                KernelIntrospectPlugin,
                SimBevyPlugin { start_active: true },
            ));
            app.add_systems(Startup, setup_econ_rts);
            app.add_systems(Update, update_econ_rts);
        },
    );
}
