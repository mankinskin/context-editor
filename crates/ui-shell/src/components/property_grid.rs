//! Typed inspector controls and data-driven [`PropertyGrid`].

use dioxus::prelude::*;

use crate::{
    bridge::set_ui_keyboard_captured,
    components::TreeSection,
};

/// Typed value carried by a [`PropertyField`] or [`PropertyChange`].
#[derive(Clone, Debug, PartialEq)]
pub enum PropertyValue {
    Float(f32),
    Int(i32),
    Bool(bool),
    Enum(String),
    Color([f32; 4]),
    ReadOnly(String),
}

/// Control metadata describing how a [`PropertyField`] should be rendered.
#[derive(Clone, Debug, PartialEq)]
pub enum PropertyKind {
    FloatScrubber {
        min: f32,
        max: f32,
        step: f32,
    },
    Slider {
        min: f32,
        max: f32,
        step: f32,
    },
    Toggle,
    Select {
        options: Vec<String>,
    },
    ColorSwatch,
    ReadOnlyBadge,
}

/// One row inside a [`PropertySection`].
#[derive(Clone, Debug, PartialEq)]
pub struct PropertyField {
    pub id: String,
    pub label: String,
    pub kind: PropertyKind,
    pub value: PropertyValue,
}

/// A collapsible group of [`PropertyField`] rows rendered by [`PropertyGrid`].
#[derive(Clone, Debug, PartialEq)]
pub struct PropertySection {
    pub id: String,
    pub title: String,
    pub default_open: bool,
    pub fields: Vec<PropertyField>,
}

/// Mutation emitted when the user edits a control inside [`PropertyGrid`].
#[derive(Clone, Debug, PartialEq)]
pub struct PropertyChange {
    pub section_id: String,
    pub field_id: String,
    pub value: PropertyValue,
}

/// Two-column label + control row for inspector panels.
#[component]
pub fn InspectorRow(
    label: String,
    children: Element,
) -> Element {
    rsx! {
        div { class: "inspector-row grid grid-cols-2 items-center gap-x-2 py-1 text-xs min-w-0",
            span { class: "inspector-label text-slate-300 truncate", "{label}" }
            div { class: "inspector-control flex items-center justify-end gap-1 min-w-0",
                {children}
            }
        }
    }
}

/// Step-based numeric float scrubber (`−`, numeric value, `+`).
#[component]
pub fn FloatScrubber(
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    on_change: EventHandler<f32>,
) -> Element {
    let clamped_dec = (value - step).clamp(min, max);
    let clamped_inc = (value + step).clamp(min, max);
    rsx! {
        div { class: "float-scrubber flex items-center gap-1 font-mono text-xs",
            button {
                class: "px-1.5 py-0.5 rounded bg-white/10 hover:bg-white/20 text-slate-200",
                onclick: move |_| on_change.call(clamped_dec),
                "-"
            }
            span { class: "min-w-[3.5rem] text-right text-emerald-300", "{value:.2}" }
            button {
                class: "px-1.5 py-0.5 rounded bg-white/10 hover:bg-white/20 text-slate-200",
                onclick: move |_| on_change.call(clamped_inc),
                "+"
            }
        }
    }
}

/// Range slider paired with a monospace value readout.
#[component]
pub fn Slider(
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    on_change: EventHandler<f32>,
) -> Element {
    rsx! {
        div { class: "ui-slider flex items-center gap-1.5 w-full min-w-0",
            input {
                r#type: "range",
                class: "flex-1 min-w-0 w-full accent-sky-400",
                min: "{min}",
                max: "{max}",
                step: "{step}",
                value: "{value}",
                oninput: move |evt| {
                    if let Ok(parsed) = evt.value().parse::<f32>() {
                        on_change.call(parsed.clamp(min, max));
                    }
                },
            }
            span { class: "font-mono text-[11px] text-emerald-300 w-10 text-right", "{value:.2}" }
        }
    }
}

/// Boolean toggle button / checkbox.
#[component]
pub fn Toggle(
    checked: bool,
    on_change: EventHandler<bool>,
) -> Element {
    let state_label = if checked { "ON" } else { "OFF" };
    let state_class = if checked {
        "ui-toggle ui-toggle-on px-2 py-0.5 rounded text-[11px] font-mono bg-emerald-500/30 border border-emerald-400/50 text-emerald-200"
    } else {
        "ui-toggle ui-toggle-off px-2 py-0.5 rounded text-[11px] font-mono bg-white/10 border border-white/15 text-slate-400"
    };
    rsx! {
        button {
            class: "{state_class}",
            onclick: move |_| on_change.call(!checked),
            "{state_label}"
        }
    }
}

/// Option selector cycling or choosing from discrete string options.
#[component]
pub fn Select(
    value: String,
    options: Vec<String>,
    on_change: EventHandler<String>,
) -> Element {
    rsx! {
        select {
            class: "ui-select w-full rounded bg-slate-900 border border-white/20 px-1.5 py-0.5 text-xs text-slate-100",
            value: "{value}",
            onfocus: move |_| set_ui_keyboard_captured(true),
            onblur: move |_| set_ui_keyboard_captured(false),
            onchange: move |evt| on_change.call(evt.value()),
            for opt in options {
                option {
                    value: "{opt}",
                    selected: opt == value,
                    "{opt}"
                }
            }
        }
    }
}

/// Compact RGBA color swatch with hex preview and preset cycling.
#[component]
pub fn ColorSwatch(
    rgba: [f32; 4],
    #[props(default)] on_change: Option<EventHandler<[f32; 4]>>,
) -> Element {
    let r = (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u8;
    let hex = format!("#{r:02x}{g:02x}{b:02x}");

    rsx! {
        div { class: "color-swatch flex items-center gap-2 font-mono text-[11px]",
            if let Some(handler) = on_change {
                input {
                    r#type: "color",
                    class: "w-6 h-5 rounded border border-white/20 bg-transparent p-0",
                    value: "{hex}",
                    oninput: move |evt| {
                        if let Some(parsed) = parse_hex_rgb(&evt.value()) {
                            handler.call([parsed[0], parsed[1], parsed[2], rgba[3]]);
                        }
                    },
                }
            } else {
                span {
                    class: "inline-block w-4 h-4 rounded border border-white/25",
                    style: "background: {hex};",
                }
            }
            span { class: "text-slate-300", "{hex}" }
        }
    }
}

/// Read-only status or metric badge.
#[component]
pub fn ReadOnlyBadge(text: String) -> Element {
    rsx! {
        span { class: "readonly-badge px-2 py-0.5 rounded bg-white/10 font-mono text-[11px] text-slate-200",
            "{text}"
        }
    }
}

/// Data-driven collapsible property grid consuming [`PropertySection`] snapshots.
#[component]
pub fn PropertyGrid(
    sections: Vec<PropertySection>,
    on_change: EventHandler<PropertyChange>,
) -> Element {
    rsx! {
        div { class: "property-grid space-y-2",
            for section in sections {
                {
                    let section_id = section.id.clone();
                    rsx! {
                        TreeSection {
                            key: "{section.id}",
                            label: section.title.clone(),
                            default_open: section.default_open,
                            for field in section.fields {
                                {
                                    let sec_id = section_id.clone();
                                    let field_id = field.id.clone();
                                    let label = field.label.clone();
                                    rsx! {
                                        InspectorRow {
                                            key: "{field_id}",
                                            label: label,
                                            match (field.kind, field.value) {
                                                (PropertyKind::FloatScrubber { min, max, step }, PropertyValue::Float(v)) => rsx! {
                                                    FloatScrubber {
                                                        value: v,
                                                        min: min,
                                                        max: max,
                                                        step: step,
                                                        on_change: move |next| on_change.call(PropertyChange {
                                                            section_id: sec_id.clone(),
                                                            field_id: field_id.clone(),
                                                            value: PropertyValue::Float(next),
                                                        }),
                                                    }
                                                },
                                                (PropertyKind::Slider { min, max, step }, PropertyValue::Float(v)) => rsx! {
                                                    Slider {
                                                        value: v,
                                                        min: min,
                                                        max: max,
                                                        step: step,
                                                        on_change: move |next| on_change.call(PropertyChange {
                                                            section_id: sec_id.clone(),
                                                            field_id: field_id.clone(),
                                                            value: PropertyValue::Float(next),
                                                        }),
                                                    }
                                                },
                                                (PropertyKind::Toggle, PropertyValue::Bool(b)) => rsx! {
                                                    Toggle {
                                                        checked: b,
                                                        on_change: move |next| on_change.call(PropertyChange {
                                                            section_id: sec_id.clone(),
                                                            field_id: field_id.clone(),
                                                            value: PropertyValue::Bool(next),
                                                        }),
                                                    }
                                                },
                                                (PropertyKind::Select { options }, PropertyValue::Enum(current)) => rsx! {
                                                    Select {
                                                        value: current,
                                                        options: options,
                                                        on_change: move |next| on_change.call(PropertyChange {
                                                            section_id: sec_id.clone(),
                                                            field_id: field_id.clone(),
                                                            value: PropertyValue::Enum(next),
                                                        }),
                                                    }
                                                },
                                                (PropertyKind::ColorSwatch, PropertyValue::Color(rgba)) => rsx! {
                                                    ColorSwatch {
                                                        rgba: rgba,
                                                        on_change: move |next| on_change.call(PropertyChange {
                                                            section_id: sec_id.clone(),
                                                            field_id: field_id.clone(),
                                                            value: PropertyValue::Color(next),
                                                        }),
                                                    }
                                                },
                                                (_, PropertyValue::ReadOnly(text)) => rsx! {
                                                    ReadOnlyBadge { text: text }
                                                },
                                                (_, other) => rsx! {
                                                    ReadOnlyBadge { text: format!("{other:?}") }
                                                },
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
}

fn parse_hex_rgb(hex: &str) -> Option<[f32; 3]> {
    let clean = hex.strip_prefix('#')?;
    if clean.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&clean[0..2], 16).ok()? as f32 / 255.0;
    let g = u8::from_str_radix(&clean[2..4], 16).ok()? as f32 / 255.0;
    let b = u8::from_str_radix(&clean[4..6], 16).ok()? as f32 / 255.0;
    Some([r, g, b])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_hex_colors_and_rejects_malformed() {
        let rgb = parse_hex_rgb("#ff8000").unwrap();
        assert!((rgb[0] - 1.0).abs() < 1e-3);
        assert!((rgb[1] - 128.0 / 255.0).abs() < 1e-3);
        assert!((rgb[2] - 0.0).abs() < 1e-3);
        assert!(parse_hex_rgb("ff8000").is_none());
        assert!(parse_hex_rgb("#fff").is_none());
    }
}
