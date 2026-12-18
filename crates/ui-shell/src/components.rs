//! Generic reusable Dioxus UI primitives for `ui-shell` apps.

pub mod action_button;
pub mod command_palette;
pub mod data_table;
pub mod dock;
pub mod hint;
pub mod hud_layout;
pub mod log_console;
pub mod projected_overlay;
pub mod property_grid;

pub use action_button::ActionButton;
pub use command_palette::{
    filter_palette_actions,
    fuzzy_match_score,
    CommandPalette,
    PaletteAction,
};
pub use data_table::{
    sort_table_rows,
    DataTable,
    TableAlign,
    TableCell,
    TableColumn,
    TableRow,
};
pub use dock::DockLayout;
pub use hint::{
    clear_hover_hint,
    format_title_attr,
    push_hover_hint,
    use_hover_hint,
    use_hover_hint_provider,
    HintBar,
    HoverHint,
};
pub use hud_layout::HudOverlayLayout;
pub use log_console::{
    filter_log_entries,
    LogConsole,
    LogEntry,
    LogLevel,
};
pub use projected_overlay::{
    badges_meaningfully_changed,
    project_world_to_screen_px,
    project_world_to_screen_quantized,
    quantize_and_clip_projection,
    ProjectedBadge,
    ProjectedBadgeKind,
    ProjectedOverlayLayer,
    ProjectedTone,
    DEFAULT_MAX_PROJECTED_BADGES,
};
pub use property_grid::{
    ColorSwatch,
    FieldControl,
    FloatScrubber,
    InspectorRow,
    IntStepper,
    PropertyGrid,
    ReadOnlyBadge,
    Select,
    Slider,
    Toggle,
    Vec3Control,
};

use dioxus::prelude::*;

/// Translucent glass panel container that captures pointer input over the 3D scene.
#[component]
pub fn GlassPanel(
    title: String,
    children: Element,
) -> Element {
    rsx! {
        div {
            class: "glass-panel ui-interactive rounded-xl border border-white/20 bg-white/5 backdrop-blur-md p-4 shadow-2xl",
            div { class: "panel-header border-b border-white/10 pb-2 mb-4 font-bold text-white/80", "{title}" }
            div { class: "panel-content overflow-y-auto max-h-[80vh]", {children} }
        }
    }
}

/// Collapsible tree section with a ▶/▼ toggle header.
#[component]
pub fn TreeSection(
    label: String,
    default_open: bool,
    children: Element,
) -> Element {
    let mut open = use_signal(move || default_open);

    rsx! {
        div { class: "tree-section",
            button {
                class: "flex items-center gap-1 w-full text-left text-white/60 hover:text-white text-[11px] uppercase tracking-wide py-1",
                onclick: move |_| open.set(!open()),
                span { class: "font-mono text-[9px]", if *open.read() { "▼" } else { "▶" } }
                span { "{label}" }
            }
            if *open.read() {
                div { class: "pl-3 border-l border-white/10 space-y-1.5 pb-1",
                    {children}
                }
            }
        }
    }
}
