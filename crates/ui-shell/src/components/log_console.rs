//! Scrollable structured log viewer (`LogConsole`) with level and text filters.

use dioxus::prelude::*;

use crate::bridge::set_ui_keyboard_captured;

/// Severity level for a [`LogEntry`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }

    pub fn css_class(self) -> &'static str {
        match self {
            Self::Info => "log-level-info text-sky-300",
            Self::Warn => "log-level-warn text-amber-300",
            Self::Error => "log-level-error text-rose-400",
        }
    }
}

/// Structured log line rendered by [`LogConsole`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub level: LogLevel,
    pub target: String,
    pub message: String,
    pub timestamp: String,
}

/// Filter `entries` by optional minimum/exact level and case-insensitive substring.
pub fn filter_log_entries<'a>(
    entries: &'a [LogEntry],
    level_filter: Option<LogLevel>,
    text_filter: &str,
) -> Vec<&'a LogEntry> {
    let needle = text_filter.trim().to_lowercase();
    entries
        .iter()
        .filter(|entry| {
            let level_ok = match level_filter {
                None => true,
                Some(level) => entry.level == level,
            };
            if !level_ok {
                return false;
            }
            if needle.is_empty() {
                return true;
            }
            entry.message.to_lowercase().contains(&needle)
                || entry.target.to_lowercase().contains(&needle)
        })
        .collect()
}

/// Scrollable log viewer with `ALL`/`INFO`/`WARN`/`ERROR` level filters and
/// live text filtering.
#[component]
pub fn LogConsole(
    entries: Vec<LogEntry>,
    #[props(default)] on_clear: Option<EventHandler<()>>,
) -> Element {
    let mut level_filter = use_signal(|| None::<LogLevel>);
    let mut text_filter = use_signal(String::new);

    let active_level = *level_filter.read();
    let needle = text_filter.read().clone();
    let visible = filter_log_entries(&entries, active_level, &needle);

    rsx! {
        div { class: "log-console flex flex-col h-full gap-1.5 font-mono text-[11px]",
            div { class: "log-console-toolbar flex items-center gap-1.5",
                button {
                    id: "log-filter-all",
                    class: if active_level.is_none() {
                        "px-2 py-0.5 rounded bg-sky-500/30 text-sky-100"
                    } else {
                        "px-2 py-0.5 rounded bg-white/10 text-slate-300"
                    },
                    onclick: move |_| level_filter.set(None),
                    "ALL"
                }
                button {
                    id: "log-filter-info",
                    class: if active_level == Some(LogLevel::Info) {
                        "px-2 py-0.5 rounded bg-sky-500/30 text-sky-100"
                    } else {
                        "px-2 py-0.5 rounded bg-white/10 text-slate-300"
                    },
                    onclick: move |_| level_filter.set(Some(LogLevel::Info)),
                    "INFO"
                }
                button {
                    id: "log-filter-warn",
                    class: if active_level == Some(LogLevel::Warn) {
                        "px-2 py-0.5 rounded bg-amber-500/30 text-amber-100"
                    } else {
                        "px-2 py-0.5 rounded bg-white/10 text-slate-300"
                    },
                    onclick: move |_| level_filter.set(Some(LogLevel::Warn)),
                    "WARN"
                }
                button {
                    id: "log-filter-error",
                    class: if active_level == Some(LogLevel::Error) {
                        "px-2 py-0.5 rounded bg-rose-500/30 text-rose-100"
                    } else {
                        "px-2 py-0.5 rounded bg-white/10 text-slate-300"
                    },
                    onclick: move |_| level_filter.set(Some(LogLevel::Error)),
                    "ERROR"
                }
                input {
                    id: "log-filter-input",
                    class: "flex-1 rounded bg-slate-900 border border-white/15 px-2 py-0.5 text-[11px] text-slate-100",
                    placeholder: "Filter logs...",
                    value: "{text_filter}",
                    onfocus: move |_| set_ui_keyboard_captured(true),
                    onblur: move |_| set_ui_keyboard_captured(false),
                    oninput: move |evt| text_filter.set(evt.value()),
                }
                if let Some(clear_cb) = on_clear {
                    button {
                        id: "log-clear-btn",
                        class: "px-2 py-0.5 rounded bg-white/10 hover:bg-white/20 text-slate-300",
                        onclick: move |_| clear_cb.call(()),
                        "Clear"
                    }
                }
            }
            div { class: "log-console-entries flex-1 overflow-y-auto space-y-0.5",
                if visible.is_empty() {
                    div { class: "text-slate-500 py-1", "No log entries." }
                } else {
                    for entry in visible {
                        div { class: "log-entry flex items-baseline gap-2 py-0.5 border-b border-white/5",
                            span { class: "text-slate-500", "{entry.timestamp}" }
                            span { class: "font-bold {entry.level.css_class()}", "{entry.level.as_str()}" }
                            span { class: "text-slate-400", "{entry.target}" }
                            span { class: "text-slate-100 flex-1", "{entry.message}" }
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
    fn filters_by_level_and_substring() {
        let entries = vec![
            LogEntry {
                level: LogLevel::Info,
                target: "voxel_render".into(),
                message: "SVO uploaded".into(),
                timestamp: "00:01".into(),
            },
            LogEntry {
                level: LogLevel::Warn,
                target: "physics".into(),
                message: "Chunk collider rebuild slow".into(),
                timestamp: "00:02".into(),
            },
            LogEntry {
                level: LogLevel::Error,
                target: "voxel_render".into(),
                message: "Swapchain mismatch".into(),
                timestamp: "00:03".into(),
            },
        ];

        assert_eq!(filter_log_entries(&entries, None, "").len(), 3);
        assert_eq!(
            filter_log_entries(&entries, Some(LogLevel::Warn), "").len(),
            1
        );
        assert_eq!(filter_log_entries(&entries, None, "svo").len(), 1);
        assert_eq!(
            filter_log_entries(&entries, Some(LogLevel::Error), "voxel").len(),
            1
        );
    }
}
