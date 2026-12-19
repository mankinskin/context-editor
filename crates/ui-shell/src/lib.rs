//! `ui-shell` — Reusable 2D Dioxus UI over 3D Bevy runtime.
//!
//! Works on both:
//! - **Native (`native-ui` feature):** renders any Dioxus root component with
//!   Blitz + Vello CPU into a transparent Bevy `Sprite` overlay on `RenderLayers::layer(31)`.
//! - **Web (`wasm32`):** mounts the Dioxus root component into the browser DOM
//!   over the Bevy WebGPU `<canvas>` and keeps canvas resolution in sync.

pub mod asset_store;
pub mod bridge;
pub mod canvas;
pub mod components;
pub mod file_io;
pub mod gpu_policy;

#[cfg(all(not(target_arch = "wasm32"), feature = "native-ui"))]
pub mod native_ui;
#[cfg(not(target_arch = "wasm32"))]
pub mod perf;

#[cfg(not(target_arch = "wasm32"))]
pub use asset_store::discover_workspace_assets_dir;
pub use asset_store::{
    is_valid_relative_uri,
    slugify_asset_uri,
    AssetStore,
    StorageBackend,
};
pub use bridge::{
    set_ui_keyboard_captured,
    set_ui_pointer_dragging,
    set_ui_pointer_over,
    sync_ui_input_state,
    ui_command_channel,
    ui_keyboard_captured,
    ui_pointer_dragging,
    ui_pointer_over,
    ui_state_channel,
    use_ui_state,
    use_ui_state_reactive,
    UiCommandSender,
    UiCommands,
    UiState,
    UiStateHandle,
};
#[cfg(target_arch = "wasm32")]
pub use canvas::sync_canvas_resolution;
pub use canvas::{
    canvas_window_plugin,
    window_plugin_from_config,
};
pub use components::{
    badges_meaningfully_changed,
    project_world_to_screen_px,
    project_world_to_screen_quantized,
    ActionButton,
    ColorSwatch,
    CommandPalette,
    DataTable,
    DockLayout,
    FieldControl,
    FloatScrubber,
    GlassPanel,
    HintBar,
    HoverHint,
    HudOverlayLayout,
    InspectorRow,
    IntStepper,
    LogConsole,
    LogEntry,
    LogLevel,
    PaletteAction,
    ProjectedBadge,
    ProjectedBadgeKind,
    ProjectedOverlayLayer,
    ProjectedTone,
    PropertyGrid,
    ReadOnlyBadge,
    Select,
    Slider,
    TableAlign,
    TableCell,
    TableColumn,
    TableRow,
    Toggle,
    TreeSection,
    Vec3Control,
    DEFAULT_MAX_PROJECTED_BADGES,
};
pub use kernel_introspect::{
    InspectorEdit,
    InspectorField,
    InspectorFieldKind,
    InspectorSection,
    InspectorValue,
};
pub use gpu_policy::{
    HardwareGpuPolicyPlugin,
    HardwareGpuVerified,
    HARDWARE_GPU_REQUIRED_MARKER,
};
#[cfg(all(not(target_arch = "wasm32"), feature = "native-ui"))]
pub use native_ui::NativeUiPlugin;

use bevy::prelude::*;

/// `PostUpdate` system set for native UI rasterization so 3D-to-2D overlay
/// projection systems can run `.before(NativeUiSet::Paint)` on the same frame.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NativeUiSet {
    Paint,
}

/// Shared input-capture state updated each frame by the UI host.
///
/// 3D camera controllers, raycast pickers, and gameplay input systems should
/// respect these flags so UI interaction never leaks into the 3D viewport.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiInputState {
    /// `true` when the pointer is hovering an interactive UI element or
    /// actively dragging inside one.
    pub pointer_over_ui: bool,
    /// `true` when a UI control (such as a text input) has keyboard focus.
    pub keyboard_captured: bool,
}

/// Configuration for launching a 2D-UI + 3D-Bevy application via [`launch_app`].
#[derive(Clone, Debug)]
pub struct AppShellConfig {
    pub title: String,
    pub initial_width: f32,
    pub initial_height: f32,
    /// CSS selector of the `<canvas>` element used on `wasm32` targets.
    pub canvas_selector: String,
    /// Optional app-specific stylesheet appended after the built-in base
    /// stylesheet on native targets (`native-ui`).
    pub native_stylesheet: Option<&'static str>,
}

impl Default for AppShellConfig {
    fn default() -> Self {
        Self {
            title: "Context Editor".to_string(),
            initial_width: 1280.0,
            initial_height: 720.0,
            canvas_selector: "#bevy-canvas".to_string(),
            native_stylesheet: None,
        }
    }
}

/// Launch a Bevy 3D application overlaid with an app-owned Dioxus 2D UI.
///
/// On `wasm32`, Dioxus mounts `root_ui` into the DOM before Bevy starts.
/// On native targets, requires the `native-ui` feature and renders `root_ui`
/// inside the Bevy window via Blitz + Vello CPU.
pub fn launch_app(
    config: AppShellConfig,
    root_ui: fn() -> dioxus::prelude::Element,
    configure_bevy: impl FnOnce(&mut App),
) {
    #[cfg(target_arch = "wasm32")]
    {
        gpu_policy::install_webgpu_guard_or_panic();
        dioxus::launch(root_ui);
        let mut app = App::new();
        app.add_plugins(DefaultPlugins.set(window_plugin_from_config(&config)));
        app.add_plugins(HardwareGpuPolicyPlugin);
        app.init_resource::<UiInputState>();
        app.add_systems(
            PreUpdate,
            (sync_canvas_resolution, sync_ui_input_state),
        );
        configure_bevy(&mut app);
        app.run();
    }

    #[cfg(all(not(target_arch = "wasm32"), feature = "native-ui"))]
    {
        if let Err(err) = gpu_policy::enforce_native_preflight_env() {
            bevy::log::error!("{err}");
            panic!("{err}");
        }
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(window_plugin_from_config(&config))
                .set(bevy::render::RenderPlugin {
                    render_creation:
                        bevy::render::settings::RenderCreation::Automatic(
                            bevy::render::settings::WgpuSettings {
                                power_preference:
                                    bevy::render::settings::PowerPreference::HighPerformance,
                                force_fallback_adapter: false,
                                ..default()
                            },
                        ),
                    ..default()
                }),
        );
        app.add_plugins(HardwareGpuPolicyPlugin);
        app.init_resource::<UiInputState>();
        app.add_plugins(
            NativeUiPlugin::new(root_ui)
                .with_stylesheet(config.native_stylesheet),
        );
        app.add_systems(Update, perf::update_frame_metrics);
        configure_bevy(&mut app);
        app.run();
    }

    #[cfg(all(not(target_arch = "wasm32"), not(feature = "native-ui")))]
    {
        let _ = (config, root_ui, configure_bevy);
        panic!("native launch requires the ui-shell/native-ui feature");
    }
}
