//! Custom render-graph pipeline — SVO ray-march + depth-bridge renderer.
//!
//! # Pipeline
//!
//! ```text
//! EndMainPass → SvoRayMarch → DepthBridge → WireframeOverlay → Tonemapping
//! ```
//!
//! | Stage | Purpose |
//! |---|---|
//! | `SvoRayMarch` | Direct SVO ray march — per-pixel colour + NDC depth |
//! | `DepthBridge` | Copy NDC depth from storage buffer to hardware depth attachment |
//! | `WireframeOverlay` | Draw SVO wireframe lines with depth testing |

pub mod depth_bridge;
pub mod glass;
pub mod runtime_params;
pub mod svo_ray_march;
pub mod wireframe_overlay;

pub use ui_shell::canvas_window_plugin;
#[cfg(target_arch = "wasm32")]
pub use ui_shell::sync_canvas_resolution;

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

use depth_bridge::DepthBridgeNode;
use svo_ray_march::SvoRayMarchNode;
use wireframe_overlay::WireframeOverlayNode;

// ---------------------------------------------------------------------------
// Node labels
// ---------------------------------------------------------------------------

/// Type-safe labels for every node in the context-editor render graph.
#[derive(Debug, Hash, PartialEq, Eq, Clone, RenderLabel)]
pub enum ContextEditorLabel {
    /// SVO direct ray march — per-pixel colour and NDC depth output.
    SvoRayMarch,
    /// Copy NDC depth from storage buffer to hardware Depth32Float attachment.
    DepthBridge,
    /// Draw SVO wireframe lines on top of scene with depth testing.
    WireframeOverlay,
}

// ---------------------------------------------------------------------------
// Plugin
// ---------------------------------------------------------------------------

/// Registers the context-editor render graph inside Bevy's `Core3d` sub-graph.
pub struct ContextEditorRenderPlugin;

impl Plugin for ContextEditorRenderPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        // Embed WGSL shaders into the binary so they are available on WASM
        // without a filesystem or asset-serving HTTP path.
        bevy::asset::embedded_asset!(app, "depth_bridge.wgsl");
        bevy::asset::embedded_asset!(app, "wireframe_overlay.wgsl");
        bevy::asset::embedded_asset!(app, "svo_ray_march.wgsl");

        // On WASM, force-sync the Window resolution from the actual canvas
        // size before any render-related systems read it.
        #[cfg(target_arch = "wasm32")]
        app.add_systems(PreUpdate, sync_canvas_resolution);

        // Main world: resource init + per-frame uniform updates.
        app.add_systems(
            PostUpdate,
            (
                wireframe_overlay::init_wireframe_overlay,
                wireframe_overlay::upload_wireframe_data,
            )
                .chain(),
        );

        app.add_systems(
            PostUpdate,
            (
                crate::gpu::svo_transform::init_svo_transform,
                crate::gpu::svo_transform::update_svo_transform,
            )
                .chain(),
        );

        app.add_systems(
            PostUpdate,
            (
                svo_ray_march::init_ray_march_buffers,
                svo_ray_march::init_ray_march_uniforms,
                svo_ray_march::update_ray_march_uniforms,
            )
                .chain(),
        );

        app.add_systems(
            PostUpdate,
            (
                depth_bridge::init_svo_depth_texture,
                depth_bridge::init_depth_bridge_uniforms,
                depth_bridge::update_depth_bridge_uniforms,
            )
                .chain(),
        );

        // Extract main-world resources into the render sub-app each frame.
        app.add_plugins(ExtractResourcePlugin::<crate::gpu::SvoDoubleBuffer>::default())
            .add_plugins(ExtractResourcePlugin::<wireframe_overlay::WireframeOverlayBuffers>::default())
            .add_plugins(ExtractResourcePlugin::<crate::gpu::SvoTransformBuffer>::default())
            .add_plugins(ExtractResourcePlugin::<svo_ray_march::SvoRayMarchBuffers>::default())
            .add_plugins(ExtractResourcePlugin::<svo_ray_march::SvoRayMarchUniformBuffer>::default())
            .add_plugins(ExtractResourcePlugin::<depth_bridge::SvoDepthTexture>::default())
            .add_plugins(ExtractResourcePlugin::<depth_bridge::DepthBridgeUniformBuffer>::default());

        // Guard: RenderApp is absent in headless / test contexts.
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };

        // Render-world systems: pipeline queueing and bind group rebuild.
        render_app.add_systems(
            Render,
            (
                wireframe_overlay::queue_wireframe_pipeline,
                wireframe_overlay::rebuild_wireframe_bind_group,
            )
                .chain()
                .in_set(RenderSystems::Queue),
        );

        render_app.add_systems(
            Render,
            (
                svo_ray_march::queue_ray_march_pipelines,
                svo_ray_march::rebuild_ray_march_bind_groups,
            )
                .chain()
                .in_set(RenderSystems::Queue),
        );

        render_app.add_systems(
            Render,
            (
                depth_bridge::queue_depth_bridge_pipeline,
                depth_bridge::rebuild_depth_bridge_bind_group,
            )
                .chain()
                .in_set(RenderSystems::Queue),
        );

        // Construct nodes that need FromWorld before borrowing the graph.
        let wireframe_node =
            WireframeOverlayNode::from_world(render_app.world_mut());
        let svo_ray_march_node =
            SvoRayMarchNode::from_world(render_app.world_mut());

        let mut graph = render_app.world_mut().resource_mut::<RenderGraph>();

        // Register nodes in the Core3d camera sub-graph so they execute
        // WITHIN the camera pipeline — after 3D rendering, before tonemapping
        // and upscaling.
        let core3d = graph.sub_graph_mut(Core3d);

        core3d.add_node(ContextEditorLabel::SvoRayMarch, svo_ray_march_node);
        core3d.add_node(
            ContextEditorLabel::DepthBridge,
            DepthBridgeNode::default(),
        );
        core3d.add_node(ContextEditorLabel::WireframeOverlay, wireframe_node);

        core3d.add_node_edge(
            ContextEditorLabel::SvoRayMarch,
            ContextEditorLabel::DepthBridge,
        );
        core3d.add_node_edge(
            ContextEditorLabel::DepthBridge,
            ContextEditorLabel::WireframeOverlay,
        );

        // Anchor into the existing Core3d sub-graph:
        //   ... → EndMainPass → [our chain] → Tonemapping → Upscaling → ...
        core3d.add_node_edge(
            Node3d::EndMainPass,
            ContextEditorLabel::SvoRayMarch,
        );
        core3d.add_node_edge(
            ContextEditorLabel::WireframeOverlay,
            Node3d::Tonemapping,
        );
    }
}
