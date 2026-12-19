//! `turnbased-rpg` — 3D Tile-Grid Turn-Based Tactical RPG (rebranded from `strategy-rpg`).
//!
//! Built on the shared kernel:
//! - `voxel-render` (`VoxelRenderPlugin`) for mutable SVO ray-marched terrain
//!   + single-pass GPU TLAS `VoxelVolumeInstance` units & cover props
//! - `diagram-render` (`DiagramRenderPlugin`) for tactical cursor, unit halo,
//!   and A* movement path arrows
//! - `camera-rig` (`CameraRigPlugin`) + `kernel-input` (`STRATEGY_RPG_PROFILE`)
//!   for seamless RTS Orbit / Top-Down Ortho / RTS Free-Cam / Unit FPS views
//! - `ui-shell` (`HudOverlayLayout`, `ActionButton`, `CommandPalette`, `use_ui_state`)

mod battlefield;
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
use ui_shell::{
    launch_app,
    ui_command_channel,
    ui_state_channel,
    AppShellConfig,
};
use voxel_render::VoxelRenderPlugin;
use voxel_svo::{
    VoxelVolumePlugin,
    VoxelWorld,
};

use battlefield::{
    setup_strategy_rpg,
    update_strategy_rpg,
    RpgBridge,
    RpgCmd,
    RpgSnapshot,
    BRIDGE,
};
use keymap::STRATEGY_UNIT_CONTROL_PROFILE;
use ui::StrategyRpgHud;

fn main() {
    let (ui_state, state_handle) = ui_state_channel(RpgSnapshot::default());
    let (ui_cmds, cmd_sender) = ui_command_channel::<RpgCmd>();
    let _ = BRIDGE.set(RpgBridge {
        state: state_handle,
        cmds: cmd_sender,
    });

    launch_app(
        AppShellConfig {
            title: "Context Editor — Turn-Based Tactical RPG".to_string(),
            ..Default::default()
        },
        StrategyRpgHud,
        move |app| {
            install_scene(app, ui_state, ui_cmds);
            app.add_plugins(VoxelRenderPlugin);
            app.add_plugins(DiagramRenderPlugin);
        },
    );
}

fn install_scene(
    app: &mut App,
    ui_state: ui_shell::UiState<RpgSnapshot>,
    ui_cmds: ui_shell::UiCommands<RpgCmd>,
) {
    app.insert_resource(VoxelWorld::new(8));
    app.insert_resource(battlefield::build_strategy_rpg_asset_store());
    app.insert_resource(ui_state);
    app.insert_resource(ui_cmds);
    app.add_plugins((
        KernelInputPlugin::new(
            &STRATEGY_UNIT_CONTROL_PROFILE,
            CaptureChain::DEFAULT,
        ),
        VoxelVolumePlugin,
        CameraRigPlugin,
        KernelIntrospectPlugin,
    ));
    app.add_systems(Startup, setup_strategy_rpg);
    app.add_systems(Update, update_strategy_rpg);
}

#[cfg(test)]
mod interaction;
