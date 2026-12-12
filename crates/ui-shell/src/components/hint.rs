//! Cross-platform hover tooltips & slim bottom [`HintBar`] (works identically
//! on Native Blitz/Vello and Web DOM).

use dioxus::prelude::*;

/// Description + optional shortcut shown in [`HintBar`] while hovering a control.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HoverHint {
    pub label: String,
    pub description: String,
    pub shortcut: Option<String>,
}

/// Provide a `Signal<Option<HoverHint>>` context at the root of a layout
/// (`DockLayout` or `HudOverlayLayout`).
pub fn use_hover_hint_provider() -> Signal<Option<HoverHint>> {
    use_context_provider(|| Signal::new(None::<HoverHint>))
}

/// Access the nearest ancestor's [`HoverHint`] signal, if provided.
pub fn use_hover_hint() -> Option<Signal<Option<HoverHint>>> {
    try_use_context::<Signal<Option<HoverHint>>>()
}

/// Update the active hover hint if a provider is present.
pub fn push_hover_hint(
    ctx: &mut Option<Signal<Option<HoverHint>>>,
    hint: HoverHint,
) {
    if let Some(sig) = ctx.as_mut() {
        if sig.read().as_ref() != Some(&hint) {
            sig.set(Some(hint));
        }
    }
}

/// Clear the active hover hint if it matches `label`.
pub fn clear_hover_hint(
    ctx: &mut Option<Signal<Option<HoverHint>>>,
    label: &str,
) {
    if let Some(sig) = ctx.as_mut() {
        let matches = sig.read().as_ref().is_some_and(|h| h.label == label);
        if matches {
            sig.set(None);
        }
    }
}

/// Format an HTML `title` attribute string combining description and shortcut.
pub fn format_title_attr(
    description: &str,
    shortcut: Option<&str>,
) -> String {
    match shortcut {
        Some(sc) if !sc.is_empty() => format!("{description} [{sc}]"),
        _ => description.to_string(),
    }
}

/// Slim bottom status/hint footer bar displaying the currently hovered
/// control's label, description, and live shortcut pill — or `default_hint`
/// when idle.
#[component]
pub fn HintBar(
    #[props(default = "Ctrl+K Command Palette · Tab Toggle Edit / Play".to_string())]
    default_hint: String,
) -> Element {
    let hint_ctx = use_hover_hint();
    let active = hint_ctx.and_then(|sig| sig.read().clone());

    rsx! {
        footer { class: "hint-bar ui-interactive pointer-events-auto h-6 px-3 flex items-center justify-between gap-3 border-t border-white/10 bg-slate-950/95 text-[11px] text-slate-300",
            if let Some(hint) = active {
                div { class: "hint-bar-active flex items-center gap-2 min-w-0 truncate",
                    span { class: "font-semibold text-sky-300 shrink-0", "{hint.label}" }
                    span { class: "text-slate-500 shrink-0", "—" }
                    span { class: "text-slate-300 truncate", "{hint.description}" }
                }
                if let Some(shortcut) = hint.shortcut {
                    span { class: "hint-bar-shortcut px-1.5 py-0.5 rounded bg-white/10 font-mono text-[10px] text-amber-200 shrink-0",
                        "{shortcut}"
                    }
                }
            } else {
                span { class: "hint-bar-idle text-slate-400 truncate", "{default_hint}" }
            }
        }
    }
}
