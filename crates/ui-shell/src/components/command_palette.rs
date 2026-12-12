//! Fuzzy-filtered modal action launcher (`CommandPalette`).

use dioxus::prelude::*;

use crate::bridge::{
    set_ui_keyboard_captured,
    set_ui_pointer_over,
};

/// An actionable entry displayed inside [`CommandPalette`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteAction {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub category: String,
    pub shortcut: Option<String>,
}

/// Simple case-insensitive subsequence fuzzy scorer.
///
/// Returns `Some(score)` (higher is better) when all query characters appear in
/// order inside `candidate`, or `None` if there is no match.
pub fn fuzzy_match_score(
    query: &str,
    candidate: &str,
) -> Option<i32> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let c = candidate.to_lowercase();
    if c.contains(&q) {
        let starts_bonus = if c.starts_with(&q) { 50 } else { 20 };
        return Some(100 + starts_bonus - (c.len() as i32 - q.len() as i32));
    }

    let mut score = 0i32;
    let mut c_chars = c.chars().enumerate();
    let mut prev_match: Option<usize> = None;
    for q_ch in q.chars() {
        let found = c_chars.find(|(_, ch)| *ch == q_ch);
        let (idx, _) = found?;
        score += 10;
        if let Some(prev) = prev_match {
            if idx == prev + 1 {
                score += 15;
            }
        }
        prev_match = Some(idx);
    }
    Some(score)
}

/// Filter and sort actions by fuzzy relevance against `query`.
pub fn filter_palette_actions(
    actions: &[PaletteAction],
    query: &str,
) -> Vec<PaletteAction> {
    let mut scored: Vec<(i32, &PaletteAction)> = actions
        .iter()
        .filter_map(|action| {
            let combined = format!("{} {}", action.category, action.label);
            fuzzy_match_score(query, &combined).map(|score| (score, action))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(&b.1.label)));
    scored.into_iter().map(|(_, a)| a.clone()).collect()
}

/// Modal command launcher triggered by `Ctrl+K` / `/`.
///
/// Sets `keyboard_captured = true` while `open` is `true` so typing never leaks
/// into 3D camera or gameplay controls.
#[component]
pub fn CommandPalette(
    open: bool,
    actions: Vec<PaletteAction>,
    on_select: EventHandler<String>,
    on_close: EventHandler<()>,
) -> Element {
    let mut query = use_signal(String::new);

    set_ui_keyboard_captured(open);

    if !open {
        return rsx! {};
    }

    let filtered = filter_palette_actions(&actions, &query.read());
    let first_id = filtered.first().map(|a| a.id.clone());

    rsx! {
        div {
            class: "command-palette-backdrop ui-interactive pointer-events-auto fixed inset-0 z-50 flex items-start justify-center pt-20 bg-black/50 backdrop-blur-sm",
            onmouseenter: move |_| set_ui_pointer_over(true),
            onmouseleave: move |_| set_ui_pointer_over(false),
            div { class: "command-palette-modal w-full max-w-lg rounded-xl border border-white/20 bg-slate-950/95 shadow-2xl overflow-hidden",
                div { class: "flex items-center gap-2 px-3 py-2 border-b border-white/10",
                    input {
                        id: "command-palette-input",
                        class: "command-palette-input flex-1 bg-transparent text-sm text-white outline-none",
                        placeholder: "Type a command...",
                        value: "{query}",
                        oninput: move |evt| query.set(evt.value()),
                        onkeydown: move |evt| {
                            if evt.key() == Key::Escape {
                                query.set(String::new());
                                set_ui_keyboard_captured(false);
                                on_close.call(());
                            } else if evt.key() == Key::Enter {
                                if let Some(id) = first_id.clone() {
                                    query.set(String::new());
                                    set_ui_keyboard_captured(false);
                                    on_select.call(id);
                                }
                            }
                        },
                    }
                    button {
                        id: "command-palette-close",
                        class: "px-2 py-0.5 rounded bg-white/10 hover:bg-white/20 text-xs text-slate-300",
                        onclick: move |_| {
                            query.set(String::new());
                            set_ui_keyboard_captured(false);
                            on_close.call(());
                        },
                        "Esc"
                    }
                }
                div { class: "command-palette-list max-h-72 overflow-y-auto divide-y divide-white/5",
                    if filtered.is_empty() {
                        div { class: "px-4 py-3 text-xs text-slate-400", "No matching commands." }
                    } else {
                        for action in filtered {
                            {
                                let action_id = action.id.clone();
                                rsx! {
                                    button {
                                        key: "{action.id}",
                                        class: "command-palette-item w-full flex items-center justify-between px-4 py-2 text-left text-xs hover:bg-sky-500/20 text-slate-100",
                                        onclick: move |_| {
                                            query.set(String::new());
                                            set_ui_keyboard_captured(false);
                                            on_select.call(action_id.clone());
                                        },
                                        div { class: "flex flex-col gap-0.5 min-w-0",
                                            div { class: "flex items-center gap-2",
                                                span { class: "px-1.5 py-0.5 rounded bg-white/10 text-[10px] uppercase text-slate-300", "{action.category}" }
                                                span { "{action.label}" }
                                            }
                                            if let Some(desc) = action.description {
                                                span { class: "text-[11px] text-slate-400 truncate", "{desc}" }
                                            }
                                        }
                                        if let Some(shortcut) = action.shortcut {
                                            span { class: "px-1.5 py-0.5 rounded bg-white/10 font-mono text-[10px] text-amber-200 shrink-0", "{shortcut}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_matcher_ranks_prefix_above_subsequence() {
        let prefix = fuzzy_match_score("cam", "Camera: Orbit Mode").unwrap();
        let subseq = fuzzy_match_score("cam", "Carve Area Mesh").unwrap();
        assert!(prefix > subseq);
        assert!(fuzzy_match_score("xyz", "Camera: Orbit Mode").is_none());
    }

    #[test]
    fn filter_palette_actions_returns_matching_sorted_subset() {
        let actions = vec![
            PaletteAction {
                id: "undo".into(),
                label: "Undo Stroke".into(),
                description: Some("Undo the last voxel stroke".into()),
                category: "Edit".into(),
                shortcut: Some("Ctrl+Z".into()),
            },
            PaletteAction {
                id: "orbit".into(),
                label: "Switch to Orbit Camera".into(),
                description: None,
                category: "Camera".into(),
                shortcut: None,
            },
        ];
        let filtered = filter_palette_actions(&actions, "orbit");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id, "orbit");
    }
}
