//! Custom render-graph pipeline — delegates core SVO ray-march + depth-bridge
//! to [`voxel_render::VoxelRenderPlugin`] and layers the editor's
//! `WireframeOverlay` on top.
//!
//! # Pipeline
//!
//! ```text
//! EndMainPass → SvoRayMarch → DepthBridge → WireframeOverlay → Tonemapping
//! ```

pub mod glass;
pub mod wireframe_overlay;

pub use ui_shell::canvas_window_plugin;
#[cfg(target_arch = "wasm32")]
pub use ui_shell::sync_canvas_resolution;
pub use voxel_render::{
    depth_bridge,
    runtime_params,
    svo_ray_march,
    VoxelRenderLabel,
    VoxelRenderPlugin,
    VoxelRenderSettings,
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

use wireframe_overlay::WireframeOverlayNode;

/// Type-safe labels for editor-specific render-graph nodes.
#[derive(Debug, Hash, PartialEq, Eq, Clone, RenderLabel)]
pub enum ContextEditorLabel {
    /// Draw SVO wireframe lines on top of scene with depth testing.
    WireframeOverlay,
}

/// Registers [`VoxelRenderPlugin`] plus the editor wireframe overlay pass.
pub struct ContextEditorRenderPlugin;

impl Plugin for ContextEditorRenderPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.add_plugins(VoxelRenderPlugin);

        bevy::asset::embedded_asset!(app, "wireframe_overlay.wgsl");

        #[cfg(target_arch = "wasm32")]
        app.add_systems(PreUpdate, sync_canvas_resolution);

        app.add_systems(
            PostUpdate,
            (
                wireframe_overlay::init_wireframe_overlay,
                wireframe_overlay::upload_wireframe_data,
            )
                .chain(),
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

        core3d.add_node(ContextEditorLabel::WireframeOverlay, wireframe_node);
        core3d.add_node_edge(
            VoxelRenderLabel::DepthBridge,
            ContextEditorLabel::WireframeOverlay,
        );
        core3d.add_node_edge(
            ContextEditorLabel::WireframeOverlay,
            Node3d::Tonemapping,
        );
    }
}
