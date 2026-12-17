//! Opt-in native frame-time telemetry logger (`CONTEXT_LOG_PERF=1`).

use std::sync::OnceLock;

use bevy::prelude::*;
use kernel_introspect::FrameMetrics;

fn log_perf_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("CONTEXT_LOG_PERF").is_some())
}

/// Emits `PERF_TELEMETRY fps=... frame_ms=...` once per second when
/// `CONTEXT_LOG_PERF` is set in the environment.
pub fn update_frame_metrics(
    time: Res<Time>,
    metrics: Option<Res<FrameMetrics>>,
    mut accum_secs: Local<f32>,
) {
    if !log_perf_enabled() {
        return;
    }
    let Some(metrics) = metrics else {
        return;
    };
    *accum_secs += time.delta_secs();
    if *accum_secs >= 1.0 {
        *accum_secs -= 1.0;
        #[cfg(all(not(target_arch = "wasm32"), feature = "native-ui"))]
        bevy::log::info!(
            "PERF_TELEMETRY fps={:.1} frame_ms={:.2}",
            metrics.fps,
            metrics.frame_ms
        );
        #[cfg(not(all(not(target_arch = "wasm32"), feature = "native-ui")))]
        eprintln!(
            "PERF_TELEMETRY fps={:.1} frame_ms={:.2}",
            metrics.fps,
            metrics.frame_ms
        );
    }
}
