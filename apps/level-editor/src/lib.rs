//! Library entrypoint exposing shared headless-safe `level-editor` schedule wiring
//! for both the binary entrypoint (`src/main.rs`) and deterministic integration tests.

pub mod bootstrap;
pub mod presets;
pub mod world;

use bevy::prelude::*;
use ui_shell::{
    ui_command_channel,
    ui_state_channel,
    UiCommandSender,
    UiCommands,
    UiState,
    UiStateHandle,
};

pub use world::{
    register_level_editor_presets,
    state::{
        editor_bridge_is_uninitialized,
        LevelEditorCommand,
        LevelEditorSnapshot,
        TelemetrySnapshot,
    },
};

/// Per-`App` UI snapshot & command channels injected into [`configure_level_editor_core`]
/// so headless tests never touch the global `EDITOR_BRIDGE` `OnceLock`.
pub struct LevelEditorChannels {
    pub ui_state: UiState<LevelEditorSnapshot>,
    pub ui_telemetry: UiState<TelemetrySnapshot>,
    pub ui_cmds: UiCommands<LevelEditorCommand>,
}

/// UI-side handles returned by [`LevelEditorChannels::new_headless`].
pub struct LevelEditorChannelHandles {
    pub state: UiStateHandle<LevelEditorSnapshot>,
    pub telemetry: UiStateHandle<TelemetrySnapshot>,
    pub cmds: UiCommandSender<LevelEditorCommand>,
}

impl LevelEditorChannels {
    pub fn new_headless() -> (Self, LevelEditorChannelHandles) {
        let (ui_state, state) = ui_state_channel(LevelEditorSnapshot::default());
        let (ui_telemetry, telemetry) =
            ui_state_channel(TelemetrySnapshot::default());
        let (ui_cmds, cmds) = ui_command_channel::<LevelEditorCommand>();
        (
            Self {
                ui_state,
                ui_telemetry,
                ui_cmds,
            },
            LevelEditorChannelHandles {
                state,
                telemetry,
                cmds,
            },
        )
    }
}

/// Register all non-GPU production resources, plugins, and `Startup`/`Update`/`PostUpdate`
/// systems for `level-editor`.
///
/// GPU/rendering (`VoxelRenderPlugin`), Dioxus `EDITOR_BRIDGE` `OnceLock`, and
/// `launch_app` remain exclusively in `world::run()`.
pub fn configure_level_editor_core(
    app: &mut App,
    channels: LevelEditorChannels,
    run_default_setup: bool,
) {
    world::configure_level_editor_core_inner(app, channels, run_default_setup);
}
