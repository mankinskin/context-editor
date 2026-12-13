//! Rolling frame and world telemetry (`FrameMetrics`).

use bevy::prelude::*;

use crate::Inspectable;

/// Rolling per-frame performance and scene statistics.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Inspectable)]
#[inspect(id = "frame_metrics", title = "Frame Metrics", default_open = false)]
pub struct FrameMetrics {
    /// Smoothed frames per second.
    #[inspect(read_only, label = "FPS")]
    pub fps: f32,
    /// Smoothed frame duration in milliseconds.
    #[inspect(read_only, label = "Frame (ms)")]
    pub frame_ms: f32,
    /// CPU time spent preparing SVO upload buffers in milliseconds.
    #[inspect(read_only, label = "CPU Prepare (ms)")]
    pub cpu_prepare_ms: f32,
    /// Active SVO octree node count uploaded to the GPU.
    #[inspect(read_only, label = "SVO Nodes")]
    pub svo_node_count: usize,
    /// Active SVO voxel brick count uploaded to the GPU.
    #[inspect(read_only, label = "SVO Bricks")]
    pub svo_brick_count: usize,
    /// Block-DAG deduplication ratio (`raw_nodes / dag_nodes`, ≥ 1.0).
    #[inspect(read_only, label = "DAG Dedup (x)")]
    pub dag_dedup_ratio: f32,
    /// Total live Bevy ECS entities in the world.
    #[inspect(read_only, label = "Entities")]
    pub entity_count: usize,
}

/// Bevy `Update` system that maintains a smoothed rolling FPS / frame-time
/// average and active entity count.
pub fn update_frame_metrics(
    time: Res<Time>,
    entities: Query<Entity>,
    mut metrics: ResMut<FrameMetrics>,
) {
    let dt = time.delta_secs();
    if dt > 0.0 && dt.is_finite() {
        let inst_ms = dt * 1000.0;
        let inst_fps = 1.0 / dt;
        if metrics.frame_ms <= 0.0 {
            metrics.frame_ms = inst_ms;
            metrics.fps = inst_fps;
        } else {
            const ALPHA: f32 = 0.1;
            metrics.frame_ms = metrics.frame_ms * (1.0 - ALPHA) + inst_ms * ALPHA;
            metrics.fps = metrics.fps * (1.0 - ALPHA) + inst_fps * ALPHA;
        }
    }
    metrics.entity_count = entities.iter().count();
}
