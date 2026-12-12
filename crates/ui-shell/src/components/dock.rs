//! Functional dockable layout (`DockLayout`) with collapsible sidebars,
//! top toolbar, bottom drawer, and transparent 3D viewport pass-through.

use dioxus::prelude::*;

use crate::{
    bridge::{
        set_ui_pointer_dragging,
        set_ui_pointer_over,
    },
    components::hint::{
        use_hover_hint_provider,
        HintBar,
    },
};

/// Multi-region dockable workbench layout over a transparent 3D viewport.
///
/// The center viewport carries `pointer-events-none` (no `ui-interactive`
/// class), so mouse interaction passes straight through to the Bevy 3D scene
/// on both Native (`native-ui`) and Web (`wasm32`).
#[component]
pub fn DockLayout(
    #[props(default)] toolbar: Option<Element>,
    #[props(default)] left: Option<Element>,
    #[props(default = "Scene".to_string())] left_title: String,
    #[props(default = true)] default_left_open: bool,
    #[props(default)] right: Option<Element>,
    #[props(default = "Inspector".to_string())] right_title: String,
    #[props(default = true)] default_right_open: bool,
    #[props(default)] bottom: Option<Element>,
    #[props(default = "Console".to_string())] bottom_title: String,
    #[props(default = false)] default_bottom_open: bool,
    #[props(default)] center_overlay: Option<Element>,
    #[props(default = "Ctrl+K Command Palette · Tab Toggle Edit / Play · RMB Drag Camera".to_string())]
    default_hint: String,
) -> Element {
    let _hint_provider = use_hover_hint_provider();
    let mut left_open = use_signal(move || default_left_open);
    let mut right_open = use_signal(move || default_right_open);
    let mut bottom_open = use_signal(move || default_bottom_open);

    rsx! {
        div { class: "dock-layout fixed inset-0 w-screen h-screen flex flex-col pointer-events-none select-none",
            if let Some(toolbar_el) = toolbar {
                header {
                    class: "dock-toolbar ui-interactive pointer-events-auto flex items-center justify-between gap-2 px-3 py-1.5 border-b border-white/15 bg-slate-950/90 backdrop-blur-md",
                    onpointerdown: move |_| set_ui_pointer_dragging(true),
                    onmouseenter: move |_| set_ui_pointer_over(true),
                    onmouseleave: move |_| set_ui_pointer_over(false),
                    {toolbar_el}
                }
            }

            div { class: "dock-body flex-1 flex min-h-0 pointer-events-none",
                if let Some(left_el) = left {
                    if *left_open.read() {
                        aside {
                            class: "dock-sidebar-left ui-interactive pointer-events-auto w-72 max-w-[30vw] flex flex-col border-r border-white/15 bg-slate-950/85 backdrop-blur-md",
                            onpointerdown: move |_| set_ui_pointer_dragging(true),
                            onmouseenter: move |_| set_ui_pointer_over(true),
                            onmouseleave: move |_| set_ui_pointer_over(false),
                            div { class: "dock-panel-header flex items-center justify-between px-3 py-1.5 border-b border-white/10 text-xs font-semibold uppercase tracking-wide text-slate-300",
                                span { "{left_title}" }
                                button {
                                    class: "dock-toggle-btn dock-toggle-left text-xs px-1.5 py-0.5 rounded bg-white/10 hover:bg-white/20 text-slate-200",
                                    onclick: move |_| left_open.set(false),
                                    "◀"
                                }
                            }
                            div { class: "dock-panel-body flex-1 overflow-y-auto p-3",
                                {left_el}
                            }
                        }
                    } else {
                        div {
                            class: "dock-collapsed-left ui-interactive pointer-events-auto flex flex-col items-center p-1 bg-slate-950/80 border-r border-white/15",
                            onpointerdown: move |_| set_ui_pointer_dragging(true),
                            onmouseenter: move |_| set_ui_pointer_over(true),
                            onmouseleave: move |_| set_ui_pointer_over(false),
                            button {
                                class: "dock-toggle-btn dock-toggle-left text-xs px-1.5 py-1 rounded bg-white/10 hover:bg-white/20 text-slate-200",
                                title: "Expand {left_title}",
                                onclick: move |_| left_open.set(true),
                                "▶"
                            }
                        }
                    }
                }

                // Transparent center 3D viewport pass-through
                main { class: "dock-viewport flex-1 relative pointer-events-none",
                    if let Some(overlay_el) = center_overlay {
                        div { class: "dock-center-overlay absolute inset-0 flex items-center justify-center pointer-events-none",
                            {overlay_el}
                        }
                    }
                }

                if let Some(right_el) = right {
                    if *right_open.read() {
                        aside {
                            class: "dock-sidebar-right ui-interactive pointer-events-auto w-80 max-w-[32vw] flex flex-col border-l border-white/15 bg-slate-950/85 backdrop-blur-md",
                            onpointerdown: move |_| set_ui_pointer_dragging(true),
                            onmouseenter: move |_| set_ui_pointer_over(true),
                            onmouseleave: move |_| set_ui_pointer_over(false),
                            div { class: "dock-panel-header flex items-center justify-between px-3 py-1.5 border-b border-white/10 text-xs font-semibold uppercase tracking-wide text-slate-300",
                                span { "{right_title}" }
                                button {
                                    class: "dock-toggle-btn dock-toggle-right text-xs px-1.5 py-0.5 rounded bg-white/10 hover:bg-white/20 text-slate-200",
                                    onclick: move |_| right_open.set(false),
                                    "▶"
                                }
                            }
                            div { class: "dock-panel-body flex-1 overflow-y-auto p-3",
                                {right_el}
                            }
                        }
                    } else {
                        div {
                            class: "dock-collapsed-right ui-interactive pointer-events-auto flex flex-col items-center p-1 bg-slate-950/80 border-l border-white/15",
                            onpointerdown: move |_| set_ui_pointer_dragging(true),
                            onmouseenter: move |_| set_ui_pointer_over(true),
                            onmouseleave: move |_| set_ui_pointer_over(false),
                            button {
                                class: "dock-toggle-btn dock-toggle-right text-xs px-1.5 py-1 rounded bg-white/10 hover:bg-white/20 text-slate-200",
                                title: "Expand {right_title}",
                                onclick: move |_| right_open.set(true),
                                "◀"
                            }
                        }
                    }
                }
            }

            if let Some(bottom_el) = bottom {
                if *bottom_open.read() {
                    section {
                        class: "dock-bottom ui-interactive pointer-events-auto h-44 flex flex-col border-t border-white/15 bg-slate-950/90 backdrop-blur-md",
                        onpointerdown: move |_| set_ui_pointer_dragging(true),
                        onmouseenter: move |_| set_ui_pointer_over(true),
                        onmouseleave: move |_| set_ui_pointer_over(false),
                        div { class: "dock-panel-header flex items-center justify-between px-3 py-1 border-b border-white/10 text-xs font-semibold uppercase tracking-wide text-slate-300",
                            span { "{bottom_title}" }
                            button {
                                class: "dock-toggle-btn dock-toggle-bottom text-xs px-1.5 py-0.5 rounded bg-white/10 hover:bg-white/20 text-slate-200",
                                onclick: move |_| bottom_open.set(false),
                                "▼"
                            }
                        }
                        div { class: "dock-panel-body flex-1 overflow-y-auto p-2",
                            {bottom_el}
                        }
                    }
                } else {
                    div {
                        class: "dock-collapsed-bottom ui-interactive pointer-events-auto flex items-center justify-between px-3 py-1 border-t border-white/15 bg-slate-950/85",
                        onpointerdown: move |_| set_ui_pointer_dragging(true),
                        onmouseenter: move |_| set_ui_pointer_over(true),
                        onmouseleave: move |_| set_ui_pointer_over(false),
                        span { class: "text-[11px] uppercase tracking-wide text-slate-400", "{bottom_title}" }
                        button {
                            class: "dock-toggle-btn dock-toggle-bottom text-xs px-1.5 py-0.5 rounded bg-white/10 hover:bg-white/20 text-slate-200",
                            onclick: move |_| bottom_open.set(true),
                            "▲"
                        }
                    }
                }
            }

            HintBar { default_hint: default_hint }
        }
    }
}
