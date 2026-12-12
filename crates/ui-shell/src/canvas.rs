use bevy::prelude::*;

use crate::AppShellConfig;

/// Build a [`WindowPlugin`] from an [`AppShellConfig`].
pub fn window_plugin_from_config(config: &AppShellConfig) -> WindowPlugin {
    WindowPlugin {
        primary_window: Some(Window {
            title: config.title.clone(),
            resolution: (
                config.initial_width as u32,
                config.initial_height as u32,
            )
                .into(),
            #[cfg(target_arch = "wasm32")]
            canvas: Some(config.canvas_selector.clone()),
            #[cfg(target_arch = "wasm32")]
            fit_canvas_to_parent: true,
            #[cfg(target_arch = "wasm32")]
            prevent_default_event_handling: true,
            ..default()
        }),
        ..default()
    }
}

/// Default [`WindowPlugin`] attaching Bevy to `#bevy-canvas` on WASM and a
/// standard 1280×720 desktop window on native targets.
pub fn canvas_window_plugin() -> WindowPlugin {
    window_plugin_from_config(&AppShellConfig::default())
}

/// On WASM, keep the Bevy [`Window`] logical resolution and scale factor in sync
/// with the canvas parent container (or browser viewport) so resizing the window
/// always updates both the WebGPU swapchain and the inline canvas dimensions.
#[cfg(target_arch = "wasm32")]
pub fn sync_canvas_resolution(mut windows: Query<&mut Window>) {
    let Some(web_window) = web_sys::window() else {
        return;
    };
    let canvas = web_window
        .document()
        .and_then(|d| d.get_element_by_id("bevy-canvas"));

    // Read the parent container (not `canvas.client_width()`, which is pinned by
    // `bevy_winit`'s inline `style="width: ...px; height: ...px"`).
    let parent_dims = canvas
        .as_ref()
        .and_then(|el| el.parent_element())
        .map(|parent| (parent.client_width(), parent.client_height()))
        .filter(|&(w, h)| w > 0 && h > 0);

    let (logical_w, logical_h) = match parent_dims {
        Some((w, h)) => (w as f32, h as f32),
        None => {
            let w = web_window
                .inner_width()
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(1280.0) as f32;
            let h = web_window
                .inner_height()
                .ok()
                .and_then(|v| v.as_f64())
                .unwrap_or(720.0) as f32;
            (w.max(1.0), h.max(1.0))
        },
    };

    let dpr = (web_window.device_pixel_ratio() as f32).max(1.0);

    for mut window in &mut windows {
        let scale_changed = (window.resolution.scale_factor() - dpr).abs() > 0.01;
        let size_changed = (window.width() - logical_w).abs() > 0.5
            || (window.height() - logical_h).abs() > 0.5;
        if scale_changed {
            window.resolution.set_scale_factor(dpr);
        }
        if size_changed || scale_changed {
            window.resolution.set(logical_w, logical_h);
        }
    }
}
