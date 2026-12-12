//! Rolling frame and world telemetry (`FrameMetrics`).

use bevy::prelude::*;

/// Rolling per-frame performance and scene statistics.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameMetrics {
    pub fps: f32,
    pub frame_ms: f32,
    pub cpu_prepare_ms: f32,
    pub svo_node_count: usize,
    pub svo_brick_count: usize,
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
