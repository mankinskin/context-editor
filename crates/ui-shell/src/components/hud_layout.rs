//! First-class in-game UI scene shell ([`HudOverlayLayout`]) with 3×3 safe-area
//! anchors, click-through 3D viewport center, and input-isolated modal backdrop.

use dioxus::prelude::*;

use crate::{
    bridge::{
        set_ui_keyboard_captured,
        set_ui_pointer_dragging,
        set_ui_pointer_over,
    },
    components::hint::{
        use_hover_hint_provider,
        HintBar,
    },
};

/// Full-viewport click-through in-game HUD layout.
///
/// - Empty anchors and the root container carry `pointer-events: none` (no
///   `ui-interactive` class), so center-screen clicks and mouse look pass
///   straight through to the 3D scene.
/// - Populated interactive corner/edge widgets should wrap their content in
///   `.ui-interactive` (automatically applied by [`crate::ActionButton`] and
///   anchor shells when populated).
/// - When `modal` is `Some(...)`, a dimmed `.ui-interactive` backdrop captures
///   both pointer and keyboard input so gameplay keys never leak through.
#[component]
pub fn HudOverlayLayout(
    #[props(default)] top_left: Option<Element>,
    #[props(default)] top_center: Option<Element>,
    #[props(default)] top_right: Option<Element>,
    #[props(default)] bottom_left: Option<Element>,
    #[props(default)] bottom_center: Option<Element>,
    #[props(default)] bottom_right: Option<Element>,
    #[props(default)] center: Option<Element>,
    #[props(default)] modal: Option<Element>,
    #[props(default = false)] show_hint_bar: bool,
    #[props(default = "Tab Toggle Edit / Play · LMB Lock Mouse · Esc Release".to_string())]
    default_hint: String,
) -> Element {
    let _hint_provider = use_hover_hint_provider();
    let mut prev_modal = use_signal(|| false);
    let has_modal = modal.is_some();
    if has_modal != *prev_modal.read() {
        set_ui_keyboard_captured(has_modal);
        if !has_modal {
            set_ui_pointer_over(false);
        }
        prev_modal.set(has_modal);
    }

    rsx! {
        div { class: "hud-overlay-root fixed inset-0 w-screen h-screen flex flex-col pointer-events-none select-none",
            div { class: "hud-overlay flex-1 grid grid-cols-[1fr_auto_1fr] grid-rows-[auto_1fr_auto] p-3 gap-2 pointer-events-none min-h-0",
                // Row 1: top-left, top-center, top-right
                div { class: "hud-anchor-tl flex items-start justify-start pointer-events-none",
                    if let Some(el) = top_left {
                        div {
                            class: "hud-slot ui-interactive pointer-events-auto",
                            onpointerdown: move |_| set_ui_pointer_dragging(true),
                            onmouseenter: move |_| set_ui_pointer_over(true),
                            onmouseleave: move |_| set_ui_pointer_over(false),
                            {el}
                        }
                    }
                }
                div { class: "hud-anchor-tc flex items-start justify-center pointer-events-none",
                    if let Some(el) = top_center {
                        div {
                            class: "hud-slot ui-interactive pointer-events-auto",
                            onpointerdown: move |_| set_ui_pointer_dragging(true),
                            onmouseenter: move |_| set_ui_pointer_over(true),
                            onmouseleave: move |_| set_ui_pointer_over(false),
                            {el}
                        }
                    }
                }
                div { class: "hud-anchor-tr flex items-start justify-end pointer-events-none",
                    if let Some(el) = top_right {
                        div {
                            class: "hud-slot ui-interactive pointer-events-auto",
                            onpointerdown: move |_| set_ui_pointer_dragging(true),
                            onmouseenter: move |_| set_ui_pointer_over(true),
                            onmouseleave: move |_| set_ui_pointer_over(false),
                            {el}
                        }
                    }
                }

                // Row 2: left spacer, center reticle (strictly click-through!), right spacer
                div { class: "pointer-events-none" }
                div { class: "hud-anchor-center flex items-center justify-center pointer-events-none",
                    if let Some(el) = center {
                        {el}
                    }
                }
                div { class: "pointer-events-none" }

                // Row 3: bottom-left, bottom-center, bottom-right
                div { class: "hud-anchor-bl flex items-end justify-start pointer-events-none",
                    if let Some(el) = bottom_left {
                        div {
                            class: "hud-slot ui-interactive pointer-events-auto",
                            onpointerdown: move |_| set_ui_pointer_dragging(true),
                            onmouseenter: move |_| set_ui_pointer_over(true),
                            onmouseleave: move |_| set_ui_pointer_over(false),
                            {el}
                        }
                    }
                }
                div { class: "hud-anchor-bc flex items-end justify-center pointer-events-none",
                    if let Some(el) = bottom_center {
                        div {
                            class: "hud-slot ui-interactive pointer-events-auto",
                            onpointerdown: move |_| set_ui_pointer_dragging(true),
                            onmouseenter: move |_| set_ui_pointer_over(true),
                            onmouseleave: move |_| set_ui_pointer_over(false),
                            {el}
                        }
                    }
                }
                div { class: "hud-anchor-br flex items-end justify-end pointer-events-none",
                    if let Some(el) = bottom_right {
                        div {
                            class: "hud-slot ui-interactive pointer-events-auto",
                            onpointerdown: move |_| set_ui_pointer_dragging(true),
                            onmouseenter: move |_| set_ui_pointer_over(true),
                            onmouseleave: move |_| set_ui_pointer_over(false),
                            {el}
                        }
                    }
                }
            }

            if show_hint_bar {
                HintBar { default_hint: default_hint }
            }

            if let Some(modal_el) = modal {
                div {
                    class: "hud-modal-backdrop ui-interactive pointer-events-auto fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-sm",
                    onpointerdown: move |_| set_ui_pointer_dragging(true),
                    onmouseenter: move |_| set_ui_pointer_over(true),
                    onmouseleave: move |_| set_ui_pointer_over(false),
                    {modal_el}
                }
            }
        }
    }
}
