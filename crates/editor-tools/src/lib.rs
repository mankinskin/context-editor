//! `editor-tools` — Opt-in voxel authoring tools, SDF cutting, wireframe
//! overlay, free-fly/FPS camera controller, and graphics debugger panel.

pub mod advanced_tools;
pub mod blueprint;
pub mod camera_rig;
pub mod character;
pub mod core;
pub mod debug_overlay;
pub mod gizmo;
pub mod input_actions;
pub mod presets;
pub mod sdf_cutting;
pub mod selection;
pub mod undo;
pub mod ux;
pub mod wireframe_overlay;

pub use blueprint::{
    extract_blueprint_from_region,
    stamp_blueprint_into_world,
    BlueprintLibrary,
};
pub use camera_rig::{
    CameraBookmark,
    CameraFocusHint,
    CameraModeKind,
    CameraPose,
    CameraRigPlugin,
    CameraRigSettings,
    OrthoAxis,
    VoxelCameraFocusPlugin,
};
pub use input_actions::{
    EditorToolAction,
    LevelEditorAction,
    CAPTURE_GIZMO_HANDLE,
    CAPTURE_VOXEL_TOOL,
    LAYER_EDIT_FREEFLY,
    LAYER_EDIT_ORBIT,
    LAYER_GLOBAL,
    LAYER_MODAL_UI,
    LAYER_PLAY_FPS,
    LEVEL_EDITOR_CAPTURE_CHAIN,
    PROFILE_EDIT_FREEFLY,
    PROFILE_EDIT_ORBIT,
    PROFILE_EDIT_ORTHO,
    PROFILE_MODAL_UI,
    PROFILE_PLAY_FPS,
};
pub use gizmo::{
    GizmoAxis,
    GizmoDragState,
    GizmoMode,
    GizmoSettings,
    TransformGizmoPlugin,
    TransformUndoStack,
};
pub use selection::{
    bake_entity_to_world,
    cut_voxel_region,
    detach_voxel_region_to_entity,
    fill_voxel_region,
    mirror_voxel_region,
    move_voxel_region,
    resolve_pick_with_instances,
    rotate_voxel_region_y90,
    BoxSelectState,
    InstancePickCandidate,
    LiveVoxelMove,
    MirrorAxis,
    NonPickable,
    PickBounds,
    PickCandidate,
    PickResult,
    SelectionPlugin,
    VoxelClipboard,
};
pub use undo::VoxelUndoStack;

pub use presets::{
    apply_registered_preset,
    register_world_presets,
    world_preset_names,
    PresetTransient,
    WorldPresetFn,
};

use bevy::{
    core_pipeline::core_3d::graph::{
        Core3d,
        Node3d,
    },
    prelude::*,
    render::{
        extract_resource::ExtractResourcePlugin,
        render_graph::{
            RenderGraph,
            RenderLabel,
        },
        Render,
        RenderApp,
        RenderSystems,
    },
};
use voxel_render::VoxelRenderLabel;

use wireframe_overlay::WireframeOverlayNode;

/// Type-safe label for the wireframe overlay render-graph node.
#[derive(Debug, Hash, PartialEq, Eq, Clone, RenderLabel)]
pub enum EditorRenderLabel {
    /// Draw SVO wireframe lines on top of scene with depth testing.
    WireframeOverlay,
}

/// Registers the wireframe overlay pass after [`VoxelRenderLabel::DepthBridge`]
/// and before [`Node3d::Tonemapping`] in Bevy's `Core3d` sub-graph.
///
/// Requires [`voxel_render::VoxelRenderPlugin`] to be added to the app first.
pub struct WireframeOverlayRenderPlugin;

impl Plugin for WireframeOverlayRenderPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        bevy::asset::embedded_asset!(app, "wireframe_overlay.wgsl");

        app.add_systems(
            PostUpdate,
            (
                wireframe_overlay::init_wireframe_overlay,
                wireframe_overlay::upload_wireframe_data,
            )
                .chain()
                .after(bevy::transform::TransformSystems::Propagate)
                .after(bevy::camera::CameraUpdateSystems),
        );

        app.add_plugins(ExtractResourcePlugin::<
            wireframe_overlay::WireframeOverlayBuffers,
        >::default());

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };

        render_app.add_systems(
            Render,
            (
                wireframe_overlay::queue_wireframe_pipeline,
                wireframe_overlay::rebuild_wireframe_bind_group,
            )
                .chain()
                .in_set(RenderSystems::Queue),
        );

        let wireframe_node =
            WireframeOverlayNode::from_world(render_app.world_mut());

        let mut graph = render_app.world_mut().resource_mut::<RenderGraph>();
        let core3d = graph.sub_graph_mut(Core3d);

        core3d.add_node(EditorRenderLabel::WireframeOverlay, wireframe_node);
        core3d.add_node_edge(
            VoxelRenderLabel::DepthBridge,
            EditorRenderLabel::WireframeOverlay,
        );
        core3d.add_node_edge(
            EditorRenderLabel::WireframeOverlay,
            Node3d::Tonemapping,
        );
    }
}

/// Convenience bundle plugin that registers all opt-in editor and graphics
/// debugger plugins (`EditorPlugin`, `AdvancedToolsPlugin`, `SdfCuttingPlugin`,
/// `EditorUxPlugin`, `DebugOverlayPlugin`, and `WireframeOverlayRenderPlugin`).
pub struct EditorToolsPlugin;

impl Plugin for EditorToolsPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.add_plugins((
            kernel_input::KernelInputCorePlugin,
            WireframeOverlayRenderPlugin,
            camera_rig::CameraRigPlugin,
            camera_rig::VoxelCameraFocusPlugin,
            core::EditorPlugin,
            selection::SelectionPlugin,
            gizmo::TransformGizmoPlugin,
            advanced_tools::AdvancedToolsPlugin,
            sdf_cutting::SdfCuttingPlugin,
            ux::EditorUxPlugin,
            debug_overlay::DebugOverlayPlugin,
        ));
    }
}

#[cfg(test)]
mod shader_validation_tests {
    use naga::valid::{
        Capabilities,
        ValidationFlags,
        Validator,
    };

    #[test]
    fn wireframe_overlay_wgsl_is_valid() {
        let source = include_str!("wireframe_overlay.wgsl");
        let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| {
            panic!(
                "WGSL parse failed for wireframe_overlay.wgsl:\n{}",
                e.emit_to_string(source)
            )
        });
        let mut validator =
            Validator::new(ValidationFlags::all(), Capabilities::all());
        validator.validate(&module).unwrap_or_else(|e| {
            panic!(
                "WGSL validation failed for wireframe_overlay.wgsl:\n{}",
                e.emit_to_string(source)
            )
        });
    }
}
