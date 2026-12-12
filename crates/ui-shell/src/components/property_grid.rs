//! Typed inspector controls, standalone [`FieldControl`], and data-driven
//! [`PropertyGrid`] unified directly on `kernel_introspect` schema types.

use dioxus::prelude::*;
use kernel_introspect::{
    InspectorEdit,
    InspectorField,
    InspectorFieldKind,
    InspectorSection,
    InspectorValue,
};

use crate::{
    bridge::{
        set_ui_keyboard_captured,
        set_ui_pointer_dragging,
    },
    components::{
        hint::{
            clear_hover_hint,
            push_hover_hint,
            use_hover_hint,
            HoverHint,
        },
        TreeSection,
    },
};

/// Two-column label + control row for inspector panels with integrated
/// cross-platform tooltip (`title` + [`HoverHint`]).
#[component]
pub fn InspectorRow(
    label: String,
    #[props(default)] tooltip: String,
    children: Element,
) -> Element {
    let mut hint_ctx = use_hover_hint();
    let hover_hint = HoverHint {
        label: label.clone(),
        description: tooltip.clone(),
        shortcut: None,
    };
    let hover_hint_move = hover_hint.clone();
    let leave_label = label.clone();

    rsx! {
        div {
            class: "inspector-row grid grid-cols-2 items-center gap-x-2 py-1 text-xs min-w-0",
            title: "{tooltip}",
            onmouseenter: move |_| {
                if !hover_hint.description.is_empty() {
                    push_hover_hint(&mut hint_ctx, hover_hint.clone());
                }
            },
            onmousemove: move |_| {
                if !hover_hint_move.description.is_empty() {
                    push_hover_hint(&mut hint_ctx, hover_hint_move.clone());
                }
            },
            onmouseleave: move |_| clear_hover_hint(&mut hint_ctx, &leave_label),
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

/// Step-based integer stepper (`−`, integer value, `+`).
#[component]
pub fn IntStepper(
    value: i32,
    min: i32,
    max: i32,
    step: i32,
    on_change: EventHandler<i32>,
) -> Element {
    let step = step.max(1);
    let clamped_dec = value.saturating_sub(step).clamp(min, max);
    let clamped_inc = value.saturating_add(step).clamp(min, max);
    rsx! {
        div { class: "int-stepper flex items-center gap-1 font-mono text-xs",
            button {
                class: "px-1.5 py-0.5 rounded bg-white/10 hover:bg-white/20 text-slate-200",
                onclick: move |_| on_change.call(clamped_dec),
                "-"
            }
            span { class: "min-w-[2.5rem] text-right text-emerald-300", "{value}" }
            button {
                class: "px-1.5 py-0.5 rounded bg-white/10 hover:bg-white/20 text-slate-200",
                onclick: move |_| on_change.call(clamped_inc),
                "+"
            }
        }
    }
}

/// Compact 3-axis numeric editor (`X`, `Y`, `Z` step buttons).
#[component]
pub fn Vec3Control(
    value: [f32; 3],
    step: f32,
    on_change: EventHandler<[f32; 3]>,
) -> Element {
    let step = if step.is_finite() && step > 0.0 {
        step
    } else {
        0.1
    };
    rsx! {
        div { class: "vec3-control flex items-center gap-1 font-mono text-[10px]",
            for (axis_idx, axis_label) in [(0usize, "X"), (1usize, "Y"), (2usize, "Z")] {
                {
                    let dec = {
                        let mut next = value;
                        next[axis_idx] -= step;
                        next
                    };
                    let inc = {
                        let mut next = value;
                        next[axis_idx] += step;
                        next
                    };
                    let cur = value[axis_idx];
                    rsx! {
                        div {
                            key: "{axis_label}",
                            class: "flex items-center gap-0.5 bg-white/5 rounded px-1 py-0.5",
                            span { class: "text-slate-400", "{axis_label}" }
                            button {
                                class: "px-0.5 hover:text-white text-slate-300",
                                onclick: move |_| on_change.call(dec),
                                "-"
                            }
                            span { class: "text-emerald-300", "{cur:.1}" }
                            button {
                                class: "px-0.5 hover:text-white text-slate-300",
                                onclick: move |_| on_change.call(inc),
                                "+"
                            }
                        }
                    }
                }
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
                onpointerdown: move |_| set_ui_pointer_dragging(true),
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

/// Standalone schema-driven control for a single promoted [`InspectorField`].
///
/// Used both inside [`PropertyGrid`] rows and in toolbars / in-game HUDs so
/// promoted parameters keep identical bounds, tooltips, and [`InspectorEdit`]
/// dispatch.
#[component]
pub fn FieldControl(
    section_id: String,
    field: InspectorField,
    on_change: EventHandler<InspectorEdit>,
    #[props(default = false)] show_label: bool,
) -> Element {
    let mut hint_ctx = use_hover_hint();
    let sec_id = section_id;
    let field_id = field.id;
    let label = field.label;
    let tooltip = field.tooltip;
    let hover_hint = HoverHint {
        label: label.clone(),
        description: tooltip.clone(),
        shortcut: None,
    };
    let hover_hint_move = hover_hint.clone();
    let leave_label = label.clone();

    let control = match (field.kind, field.value) {
        (
            InspectorFieldKind::FloatScrubber { min, max, step },
            InspectorValue::Float(v),
        ) => rsx! {
            FloatScrubber {
                value: v,
                min: min,
                max: max,
                step: step,
                on_change: move |next| on_change.call(InspectorEdit {
                    section_id: sec_id.clone(),
                    field_id: field_id.clone(),
                    value: InspectorValue::Float(next),
                }),
            }
        },
        (
            InspectorFieldKind::Slider { min, max, step },
            InspectorValue::Float(v),
        ) => rsx! {
            Slider {
                value: v,
                min: min,
                max: max,
                step: step,
                on_change: move |next| on_change.call(InspectorEdit {
                    section_id: sec_id.clone(),
                    field_id: field_id.clone(),
                    value: InspectorValue::Float(next),
                }),
            }
        },
        (
            InspectorFieldKind::IntStepper { min, max, step },
            InspectorValue::Int(v),
        ) => rsx! {
            IntStepper {
                value: v,
                min: min,
                max: max,
                step: step,
                on_change: move |next| on_change.call(InspectorEdit {
                    section_id: sec_id.clone(),
                    field_id: field_id.clone(),
                    value: InspectorValue::Int(next),
                }),
            }
        },
        (InspectorFieldKind::Toggle, InspectorValue::Bool(b)) => rsx! {
            Toggle {
                checked: b,
                on_change: move |next| on_change.call(InspectorEdit {
                    section_id: sec_id.clone(),
                    field_id: field_id.clone(),
                    value: InspectorValue::Bool(next),
                }),
            }
        },
        (
            InspectorFieldKind::Select { options },
            InspectorValue::Enum(current),
        ) => rsx! {
            Select {
                value: current,
                options: options,
                on_change: move |next| on_change.call(InspectorEdit {
                    section_id: sec_id.clone(),
                    field_id: field_id.clone(),
                    value: InspectorValue::Enum(next),
                }),
            }
        },
        (InspectorFieldKind::ColorSwatch, InspectorValue::Color(rgba)) => rsx! {
            ColorSwatch {
                rgba: rgba,
                on_change: move |next| on_change.call(InspectorEdit {
                    section_id: sec_id.clone(),
                    field_id: field_id.clone(),
                    value: InspectorValue::Color(next),
                }),
            }
        },
        (InspectorFieldKind::Vec3 { step }, InspectorValue::Vec3(v)) => rsx! {
            Vec3Control {
                value: v,
                step: step,
                on_change: move |next| on_change.call(InspectorEdit {
                    section_id: sec_id.clone(),
                    field_id: field_id.clone(),
                    value: InspectorValue::Vec3(next),
                }),
            }
        },
        (_, InspectorValue::ReadOnly(text)) => rsx! {
            ReadOnlyBadge { text: text }
        },
        (_, other) => rsx! {
            ReadOnlyBadge { text: format!("{other:?}") }
        },
    };

    if show_label {
        rsx! {
            div {
                class: "field-control ui-interactive inline-flex items-center gap-1.5 text-xs",
                title: "{tooltip}",
                onmouseenter: move |_| {
                    if !hover_hint.description.is_empty() {
                        push_hover_hint(&mut hint_ctx, hover_hint.clone());
                    }
                },
                onmousemove: move |_| {
                    if !hover_hint_move.description.is_empty() {
                        push_hover_hint(&mut hint_ctx, hover_hint_move.clone());
                    }
                },
                onmouseleave: move |_| clear_hover_hint(&mut hint_ctx, &leave_label),
                span { class: "text-slate-300", "{label}" }
                {control}
            }
        }
    } else {
        control
    }
}

/// Data-driven collapsible property grid consuming [`InspectorSection`] snapshots.
#[component]
pub fn PropertyGrid(
    sections: Vec<InspectorSection>,
    on_change: EventHandler<InspectorEdit>,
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
                                    let tooltip = field.tooltip.clone();
                                    rsx! {
                                        InspectorRow {
                                            key: "{field_id}",
                                            label: label,
                                            tooltip: tooltip,
                                            FieldControl {
                                                section_id: sec_id,
                                                field: field,
                                                on_change: on_change,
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
