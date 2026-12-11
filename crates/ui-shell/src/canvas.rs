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

/// On WASM, force-sync the Bevy [`Window`] resolution from the actual canvas
/// element dimensions each frame.
#[cfg(target_arch = "wasm32")]
pub fn sync_canvas_resolution(mut windows: Query<&mut Window>) {
    let Some(canvas) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("bevy-canvas"))
    else {
        return;
    };
    let width = canvas.client_width().max(1) as f32;
    let height = canvas.client_height().max(1) as f32;

    for mut window in &mut windows {
        let current_width = window.resolution.physical_width() as f32;
        let current_height = window.resolution.physical_height() as f32;
        if (current_width - width).abs() > 1.0
            || (current_height - height).abs() > 1.0
        {
            window
                .resolution
                .set_physical_resolution(width as u32, height as u32);
        }
    }
}
