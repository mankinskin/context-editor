//! `HudOverlayLayout` HUD for `apps/econ-rts` (R0).

use dioxus::prelude::*;
use sim_core::ArchetypeId;
use ui_shell::{
    use_ui_state,
    ActionButton,
    HudOverlayLayout,
};

use crate::interaction::{
    bridge,
    RtsUiCmd,
};

#[component]
pub fn EconRtsHud() -> Element {
    let b = bridge();
    let snap = use_ui_state(b.state.clone(), 60);
    let s = snap();
    let send = |cmd: RtsUiCmd| b.cmds.send(cmd);

    let hour = (s.time_of_day * 24.0).floor() as u32;
    let minute = ((s.time_of_day * 24.0).fract() * 60.0).floor() as u32;

    rsx! {
        HudOverlayLayout {
            show_hint_bar: true,
            default_hint: "LMB Select Unit / Place Structure · RMB Move Selected Units · A Select All · 1 Stockpile · 2 House · G Toggle Grid Snap · Space Pause".to_string(),
            top_left: rsx! {
                div { class: "flex flex-wrap items-center gap-2 px-3 py-1.5 rounded-lg bg-slate-950/80 border border-white/15 backdrop-blur-md text-xs font-mono",
                    span { class: "text-cyan-300 font-semibold", "ECON-RTS (R0)" }
                    span { class: "text-slate-500", "|" }
                    span { id: "rts-clock", "{hour:02}:{minute:02} · Y{s.year} D{s.day_of_year + 1} ({s.season})" }
                    span { class: "text-slate-500", "|" }
                    span { class: "text-amber-300", "Solar {s.solar_mult:.2}" }
                    span { class: "text-emerald-300", "Work {s.work_mult:.2}" }
                    span { class: "text-lime-300", "Growth {s.growth_mult:.2}" }
                }
            },
            top_right: rsx! {
                div { class: "flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-slate-950/80 border border-white/15 backdrop-blur-md text-xs font-mono",
                    ActionButton {
                        id: Some("btn-rts-pause".to_string()),
                        label: if s.paused { "Resume" } else { "Pause" },
                        description: "Pause or resume the deterministic simulation clock (Space)",
                        active: !s.paused,
                        onclick: move |_| send(RtsUiCmd::TogglePause),
                    }
                    ActionButton {
                        id: Some("btn-rts-speed-1x".to_string()),
                        label: "1x",
                        description: "1x simulation speed",
                        active: (s.speed - 1.0).abs() < 0.05,
                        onclick: move |_| send(RtsUiCmd::SetSpeed(1.0)),
                    }
                    ActionButton {
                        id: Some("btn-rts-speed-4x".to_string()),
                        label: "4x",
                        description: "4x simulation speed",
                        active: (s.speed - 4.0).abs() < 0.05,
                        onclick: move |_| send(RtsUiCmd::SetSpeed(4.0)),
                    }
                    span { class: "text-slate-400 pl-1", "Tick {s.tick} · {s.fps:.0} FPS" }
                }
            },
            bottom_left: rsx! {
                div { class: "flex flex-wrap items-center gap-1.5 px-3 py-2 rounded-lg bg-slate-950/80 border border-white/15 backdrop-blur-md text-xs font-mono",
                    ActionButton {
                        id: Some("btn-rts-select-all".to_string()),
                        label: format!("Units ({}/{})", s.selected_count, s.entity_count),
                        description: "Select all player mobile units (A), then Right-Click terrain to move freely",
                        onclick: move |_| send(RtsUiCmd::SelectAllUnits),
                    }
                    ActionButton {
                        id: Some("btn-rts-place-stockpile".to_string()),
                        label: "Build Stockpile (1)",
                        description: "Place a stationary Stockpile structure (Left-Click terrain)",
                        active: s.placement_label.as_deref() == Some("Stockpile"),
                        onclick: move |_| send(RtsUiCmd::StartPlacement(Some(ArchetypeId::STRUCTURE_STOCKPILE))),
                    }
                    ActionButton {
                        id: Some("btn-rts-place-house".to_string()),
                        label: "Build House (2)",
                        description: "Place a stationary Residential House structure (Left-Click terrain)",
                        active: s.placement_label.as_deref() == Some("House"),
                        onclick: move |_| send(RtsUiCmd::StartPlacement(Some(ArchetypeId::STRUCTURE_HOUSE))),
                    }
                    ActionButton {
                        id: Some("btn-rts-grid-snap".to_string()),
                        label: if s.grid_snap { "Snap: 1m Grid" } else { "Snap: Free" },
                        description: "Toggle structure placement between free and 1m grid-snapped (G)",
                        active: s.grid_snap,
                        onclick: move |_| send(RtsUiCmd::ToggleGridSnap),
                    }
                    ActionButton {
                        id: Some("btn-rts-map-mode".to_string()),
                        label: if s.open_world {
                            format!("OpenWorld ({} reg)", s.loaded_regions)
                        } else {
                            "BoundedMap".to_string()
                        },
                        description: "Switch between streamed OpenWorld terrain and BoundedMap",
                        onclick: move |_| send(RtsUiCmd::ToggleMapMode),
                    }
                }
            },
        }
    }
}
