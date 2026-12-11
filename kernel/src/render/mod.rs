//! Custom render-graph pipeline — delegates core SVO ray-march + depth-bridge
//! to [`voxel_render::VoxelRenderPlugin`] and wireframe overlay to
//! [`editor_tools::WireframeOverlayRenderPlugin`].

pub mod glass;

pub use editor_tools::{
    wireframe_overlay,
    EditorRenderLabel as ContextEditorLabel,
    WireframeOverlayRenderPlugin,
};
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

use bevy::prelude::*;

/// Registers [`VoxelRenderPlugin`] plus [`WireframeOverlayRenderPlugin`].
pub struct ContextEditorRenderPlugin;

impl Plugin for ContextEditorRenderPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.add_plugins(VoxelRenderPlugin);
        app.add_plugins(WireframeOverlayRenderPlugin);

        #[cfg(target_arch = "wasm32")]
        app.add_systems(PreUpdate, sync_canvas_resolution);
    }
}
