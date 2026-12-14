//! `graph-editor` — Interactive 3D Context Graph Viewer & Editor (Phase 3A-lite).
//!
//! Built on the shared kernel with **zero voxel or physics dependencies**:
//! - `ui-shell`: `DockLayout`, `PropertyGrid`, `CommandPalette`, `LogConsole`, `use_ui_state`
//! - `camera-rig`: `CameraRigPlugin` (`OrbitFocus`, `Orthographic`, `FreeFly`)
//! - `kernel-input`: compile-time validated `GRAPH_EDITOR_PROFILE`
//! - `kernel-introspect`: `#[derive(Inspectable)]` `GraphSimConfig`, `CameraRigState`,
//!   `FrameMetrics`, and standard Bevy `SelectedTransform` inspector
//! - `diagram-render` (`default-features = false`): depth-tested edges, cluster
//!   containment AABBs, and X-ray selection highlights

mod graph;
mod keymap;
mod ui;

use bevy::prelude::*;
use camera_rig::{
    CameraRigPlugin,
    CameraRigSettings,
};
use diagram_render::DiagramRenderPlugin;
use kernel_input::{
    CaptureChain,
    KernelInputPlugin,
};
use kernel_introspect::{
    register_standard_bevy_inspectors,
    AppIntrospectExt,
    FrameMetrics,
    InspectableRegistry,
    KernelIntrospectPlugin,
};
use ui_shell::{
    launch_app,
    ui_command_channel,
    ui_state_channel,
    AppShellConfig,
};

use graph::{
    process_graph_commands,
    setup_graph_scene,
    sync_graph_hud_state,
    update_graph_simulation_and_diagrams,
    GraphBridge,
    GraphCmd,
    GraphSimConfig,
    GraphSnapshot,
    BRIDGE,
};
use keymap::GRAPH_EDITOR_PROFILE;
use ui::GraphEditorRootUi;

const GRAPH_CAPTURE_CHAIN: CaptureChain = CaptureChain::DEFAULT;

fn register_graph_inspectors(mut registry: ResMut<InspectableRegistry>) {
    register_standard_bevy_inspectors(&mut registry);
}

fn main() {
    let (ui_state, state_handle) = ui_state_channel(GraphSnapshot::default());
    let (ui_cmds, cmd_sender) = ui_command_channel::<GraphCmd>();
    let _ = BRIDGE.set(GraphBridge {
        state: state_handle,
        cmds: cmd_sender,
    });

    launch_app(
        AppShellConfig {
            title: "Context Editor — 3D Graph Editor".to_string(),
            ..Default::default()
        },
        GraphEditorRootUi,
        move |app| {
            app.insert_resource(ui_state);
            app.insert_resource(ui_cmds);
            app.init_resource::<GraphSimConfig>();
            app.add_plugins((
                KernelInputPlugin::new(
                    &GRAPH_EDITOR_PROFILE,
                    GRAPH_CAPTURE_CHAIN,
                ),
                CameraRigPlugin,
                DiagramRenderPlugin,
                KernelIntrospectPlugin,
            ));
            app.register_inspectable_resource::<GraphSimConfig>()
                .register_inspectable_resource::<CameraRigSettings>()
                .register_inspectable_resource::<FrameMetrics>();
            app.add_systems(
                Startup,
                (register_graph_inspectors, setup_graph_scene),
            );
            app.add_systems(
                Update,
                (
                    process_graph_commands,
                    update_graph_simulation_and_diagrams,
                )
                    .chain(),
            );
            app.add_systems(
                PostUpdate,
                sync_graph_hud_state
                    .after(bevy::transform::TransformSystems::Propagate)
                    .after(bevy::camera::CameraUpdateSystems),
            );
        },
    );
}
