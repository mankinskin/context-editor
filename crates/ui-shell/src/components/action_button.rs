//! Reusable [`ActionButton`] with integrated HTML `title` tooltip, cross-platform
//! [`HoverHint`] updates, and live shortcut badge.

use dioxus::prelude::*;

use crate::{
    bridge::set_ui_pointer_dragging,
    components::hint::{
        clear_hover_hint,
        format_title_attr,
        push_hover_hint,
        use_hover_hint,
        HoverHint,
    },
};

/// Functional action button usable in editor toolbars, HUD hotbars, and modals.
#[component]
pub fn ActionButton(
    #[props(default)] id: Option<String>,
    label: String,
    description: String,
    #[props(default)] shortcut: Option<String>,
    #[props(default = false)] active: bool,
    #[props(default = false)] disabled: bool,
    #[props(extends = GlobalAttributes)] attributes: Vec<Attribute>,
    onclick: EventHandler<MouseEvent>,
) -> Element {
    let mut hint_ctx = use_hover_hint();
    let title_attr = format_title_attr(&description, shortcut.as_deref());

    let hover_hint = HoverHint {
        label: label.clone(),
        description: description.clone(),
        shortcut: shortcut.clone(),
    };
    let hover_hint_move = hover_hint.clone();
    let leave_label = label.clone();

    let btn_class = if disabled {
        "action-btn ui-interactive inline-flex items-center gap-1.5 px-2.5 py-1 rounded text-xs font-medium bg-white/5 text-slate-500 border border-white/10 cursor-not-allowed"
    } else if active {
        "action-btn action-btn-active ui-interactive inline-flex items-center gap-1.5 px-2.5 py-1 rounded text-xs font-medium bg-sky-500/30 text-sky-100 border border-sky-400/50 hover:bg-sky-500/40"
    } else {
        "action-btn ui-interactive inline-flex items-center gap-1.5 px-2.5 py-1 rounded text-xs font-medium bg-white/10 text-slate-100 border border-white/15 hover:bg-white/20"
    };

    rsx! {
        button {
            id: id.unwrap_or_default(),
            class: "{btn_class}",
            title: "{title_attr}",
            disabled: disabled,
            onpointerdown: move |_| set_ui_pointer_dragging(true),
            onmouseenter: move |_| push_hover_hint(&mut hint_ctx, hover_hint.clone()),
            onmousemove: move |_| push_hover_hint(&mut hint_ctx, hover_hint_move.clone()),
            onmouseleave: move |_| clear_hover_hint(&mut hint_ctx, &leave_label),
            onclick: move |evt| {
                if !disabled {
                    onclick.call(evt);
                }
            },
            ..attributes,
            span { "{label}" }
            if let Some(sc) = shortcut {
                span { class: "action-btn-shortcut px-1 py-0.5 rounded bg-black/30 font-mono text-[10px] text-slate-300",
                    "{sc}"
                }
            }
        }
    }
}
