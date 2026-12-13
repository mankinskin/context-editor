//! `kernel-introspect` — Shared entity/parameter introspection registry,
//! selection state, rolling frame metrics, and structured log ring buffer.
//!
//! Zero UI or rendering dependencies; works identically on Native and `wasm32`.

extern crate self as kernel_introspect;

pub mod bevy_inspectors;
pub mod inspector;
pub mod logs;
pub mod metrics;
pub mod selection;

#[cfg(feature = "bevy_light")]
pub use bevy_inspectors::register_selected_directional_light_inspector;
pub use bevy_inspectors::{
    register_selected_transform_inspector,
    register_standard_bevy_inspectors,
};

pub use inspector::{
    AppIntrospectExt,
    FieldMeta,
    FieldRef,
    InspectEnum,
    InspectValue,
    Inspectable,
    InspectableRegistry,
    InspectorEdit,
    InspectorField,
    InspectorFieldKind,
    InspectorSection,
    InspectorValue,
    SectionSchema,
    UiSceneSpec,
    UiSlotSource,
    UiSlotSpec,
};
pub use kernel_introspect_derive::{
    InspectEnum,
    Inspectable,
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
