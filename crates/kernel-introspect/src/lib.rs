//! `kernel-introspect` — Shared entity/parameter introspection registry,
//! selection state, rolling frame metrics, and structured log ring buffer.
//!
//! Zero UI or rendering dependencies; works identically on Native and `wasm32`.

pub mod inspector;
pub mod logs;
pub mod metrics;
pub mod selection;

pub use inspector::{
    InspectableRegistry,
    InspectorEdit,
    InspectorField,
    InspectorFieldKind,
    InspectorSection,
    InspectorValue,
};
pub use logs::{
    CapturedLogLevel,
    CapturedLogRecord,
    LogRingBuffer,
    LogRingBufferLayer,
};
pub use metrics::{
    update_frame_metrics,
    FrameMetrics,
};
pub use selection::SelectedEntities;

use bevy::prelude::*;

/// Initializes [`InspectableRegistry`], [`SelectedEntities`], [`FrameMetrics`],
/// and [`LogRingBuffer`] and keeps frame metrics updated each frame.
pub struct KernelIntrospectPlugin;

impl Plugin for KernelIntrospectPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.init_resource::<InspectableRegistry>();
        app.init_resource::<SelectedEntities>();
        app.init_resource::<FrameMetrics>();
        app.init_resource::<LogRingBuffer>();
        app.add_systems(Update, update_frame_metrics);
    }
}
