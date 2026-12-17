//! Theme-agnostic `HudOverlayLayout` HUD & stable E2E DOM contract for `apps/econ-rts` (`P0.4b`).

use std::collections::BTreeMap;

use dioxus::prelude::*;
use sim_core::ArchetypeId;
use ui_shell::{
    use_ui_state,
    ActionButton,
    CommandPalette,
    HudOverlayLayout,
};

use crate::{
    interaction::{
        bridge,
        RtsUiCmd,
    },
    keymap::{
        palette_actions,
        PROFILE_POSSESSED,
        PROFILE_STRATEGIC_RTS,
    },
};

#[component]
pub fn EconRtsHud() -> Element {
    let b = bridge();
    let snap = use_ui_state(b.state.clone(), 60);
    let s = snap();
    let send = |cmd: RtsUiCmd| b.cmds.send(cmd);

    let hour = (s.time_of_day * 24.0).floor() as u32;
    let minute = ((s.time_of_day * 24.0).fract() * 60.0).floor() as u32;
    let state_hash_hex = format!("0x{:016x}", s.state_hash);
    let active_profile = if s.is_possessed {
        &PROFILE_POSSESSED
    } else {
        &PROFILE_STRATEGIC_RTS
    };

    let default_hint = if s.is_possessed {
        let view_label = if s.is_first_person { "1st-Person" } else { "3rd-Person" };
        format!(
            "POSSESSED ({view_label}) · WASD Move · Cursor Aim · LMB Primary · RMB Secondary · MMB Free-Look · V Toggle 1st/3rd · Scroll Out Strategic · B Build · Ctrl+K Palette"
        )
    } else {
        "STRATEGIC RTS · LMB Select / Marquee · RMB Move / Order · MMB Orbit · WASD Pan · B Build Drawer · R Rotate · G Snap · U Release Auto · F1 Possess · Ctrl+K Palette".to_string()
    };

    let mut role_counts: BTreeMap<String, usize> = BTreeMap::new();
    for item in &s.selected_summary {
        *role_counts.entry(item.role.clone()).or_insert(0) += 1;
    }

    rsx! {
        HudOverlayLayout {
            show_hint_bar: true,
            default_hint: default_hint,
            top_left: rsx! {
                div { class: "glass-panel ui-interactive flex flex-wrap items-center gap-2 px-3 py-1.5 rounded-xl bg-slate-950/80 border border-white/15 backdrop-blur-md text-xs font-mono shadow-lg",
                    span { class: "text-cyan-300 font-semibold", "ECON-RTS" }
                    span { class: "text-slate-600", "|" }
                    span { id: "rts-clock", "{hour:02}:{minute:02} · Y{s.year} D{s.day_of_year + 1} ({s.season})" }
                    span { class: "text-slate-600", "|" }
                    span { id: "rts-wind-compass", class: "text-sky-300", "Wind {s.wind_dir_deg:.0}°" }
                    span { class: "text-slate-600", "|" }
                    span { class: "text-amber-300", "Solar {s.solar_mult:.2}" }
                    span { class: "text-emerald-300", "Work {s.work_mult:.2}" }
                    span { class: "text-lime-300", "Growth {s.growth_mult:.2}" }
                    if let Some(sub) = s.hovered_substrate.as_ref() {
                        span { class: "text-slate-600", "|" }
                        span { id: "rts-hovered-substrate", class: "text-slate-200", "{sub}" }
                    }
                }
            },
            top_center: rsx! {
                div {
                    id: "pill-protagonist",
                    class: "glass-panel ui-interactive flex flex-wrap items-center gap-2 px-3 py-1.5 rounded-xl bg-slate-950/80 border border-white/15 backdrop-blur-md text-xs font-mono shadow-lg",
                    span {
                        id: "badge-protagonist-mode",
                        class: if s.protagonist_mode == "Possessed" {
                            "px-2 py-0.5 rounded bg-cyan-500/25 text-cyan-200 border border-cyan-400/40 font-semibold"
                        } else {
                            "px-2 py-0.5 rounded bg-slate-800 text-slate-200 border border-white/10"
                        },
                        "{s.protagonist_mode}"
                    }
                    ActionButton {
                        id: Some("badge-avatar-stance".to_string()),
                        label: format!("Stance: {}", s.protagonist_stance),
                        description: "Cycle autonomous protagonist stance (SelfCareAndLocalLead / HoldAndGuard / FollowActiveOrder)",
                        onclick: move |_| send(RtsUiCmd::CycleAvatarStance),
                    }
                    span {
                        id: "badge-retinue-cap",
                        class: "px-2 py-0.5 rounded bg-indigo-500/20 text-indigo-200 border border-indigo-400/30",
                        "Retinue: {s.retinue_used}/{s.retinue_cap}"
                    }
                    ActionButton {
                        id: Some("btn-rts-possess".to_string()),
                        label: if s.is_possessed { "Exit Possessed" } else { "Possess (F1)" },
                        description: "1-click camera swoop into 3rd-person Possessed mode (or exit back to Strategic RTS)",
                        shortcut: Some("F1".to_string()),
                        active: s.is_possessed,
                        onclick: move |_| {
                            if s.is_possessed {
                                send(RtsUiCmd::ExitPossession);
                            } else {
                                send(RtsUiCmd::PossessProtagonist);
                            }
                        },
                    }
                }
            },
            top_right: rsx! {
                div { class: "glass-panel ui-interactive flex flex-col items-end gap-1.5 px-2.5 py-1.5 rounded-xl bg-slate-950/80 border border-white/15 backdrop-blur-md text-xs font-mono shadow-lg",
                    div { class: "flex items-center gap-1.5",
                        ActionButton {
                            id: Some("btn-rts-pause".to_string()),
                            label: if s.paused { "Resume" } else { "Pause" },
                            description: "Pause or resume the deterministic simulation clock (Space)",
                            shortcut: Some("Space".to_string()),
                            active: !s.paused,
                            onclick: move |_| send(RtsUiCmd::TogglePause),
                        }
                        ActionButton {
                            id: Some("btn-rts-step".to_string()),
                            label: "Step",
                            description: "Pause and advance the deterministic simulation by exactly 1 tick",
                            onclick: move |_| send(RtsUiCmd::StepOnce),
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
                        ActionButton {
                            id: Some("btn-rts-lockstep-p0".to_string()),
                            label: "Lockstep",
                            description: "Run 180-tick P0 deterministic lockstep trace",
                            onclick: move |_| send(RtsUiCmd::RunP0Lockstep),
                        }
                    }
                    div {
                        class: "flex items-center gap-2",
                        style: "font-variant-numeric: tabular-nums;",
                        span {
                            id: "rts-tick-badge",
                            class: "text-slate-300 min-w-[132px] text-right",
                            "Tick {s.tick} · {s.fps:.0} FPS"
                        }
                        span {
                            id: "rts-state-hash",
                            "data-state-hash": "{state_hash_hex}",
                            class: "px-1.5 py-0.5 rounded bg-black/40 border border-white/10 text-emerald-300",
                            "{state_hash_hex}"
                        }
                    }
                }
            },
            center: rsx! {
                if let Some([mx, my, mw, mh]) = s.marquee_rect {
                    div {
                        id: "rts-marquee-box",
                        style: "position: fixed; left: {mx}px; top: {my}px; width: {mw}px; height: {mh}px; pointer-events: none;",
                        class: "border-2 border-emerald-400 bg-emerald-400/15 rounded-sm",
                    }
                }
            },
            bottom_left: rsx! {
                div {
                    id: "drawer-commands",
                    class: "glass-panel ui-interactive flex flex-wrap items-center gap-1.5 px-3 py-2 rounded-xl bg-slate-950/80 border border-white/15 backdrop-blur-md text-xs font-mono shadow-lg",
                    ActionButton {
                        id: Some("btn-rts-select-all".to_string()),
                        label: format!("Units ({}/{})", s.selected_count, s.entity_count),
                        description: "Select all player mobile units (Ctrl+A), then Right-Click terrain to move",
                        shortcut: Some("Ctrl+A".to_string()),
                        onclick: move |_| send(RtsUiCmd::SelectAllUnits),
                    }
                    ActionButton {
                        id: Some("btn-rts-build-drawer".to_string()),
                        label: "Build",
                        description: "Toggle categorized structure Build Drawer (B)",
                        shortcut: Some("B".to_string()),
                        active: s.build_drawer_open,
                        onclick: move |_| send(RtsUiCmd::ToggleBuildDrawer),
                    }
                    ActionButton {
                        id: Some("btn-rts-crater".to_string()),
                        label: "Test Crater",
                        description: "Apply a deterministic CraterImpact terrain edit at the hovered location",
                        onclick: move |_| send(RtsUiCmd::ApplyTestCrater),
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
            bottom_center: if s.selected_count > 0 {
                Some(rsx! {
                    div {
                        id: "card-selection",
                        class: "glass-panel ui-interactive flex flex-col gap-1.5 px-3 py-2 rounded-xl bg-slate-950/85 border border-white/15 backdrop-blur-md text-xs font-mono shadow-lg max-w-md",
                        if s.selected_count == 1 {
                            if let Some(unit) = s.selected_summary.first() {
                                div { class: "flex flex-wrap items-center gap-2",
                                    span { class: "text-cyan-300 font-semibold", "{unit.archetype} ({unit.role})" }
                                    span { class: "px-1.5 py-0.5 rounded bg-white/10 text-slate-200", "F{unit.faction}" }
                                    span { class: "px-1.5 py-0.5 rounded bg-sky-500/20 text-sky-200", "{unit.control_mode}" }
                                    span { class: "text-slate-400", "({unit.world_pos_m[0]:.1}m, {unit.world_pos_m[1]:.1}m, {unit.world_pos_m[2]:.1}m)" }
                                }
                            }
                        } else {
                            div { class: "flex flex-wrap items-center gap-2",
                                span { class: "text-cyan-300 font-semibold", "Selected: {s.selected_count}" }
                                for (role, count) in role_counts {
                                    span { class: "px-1.5 py-0.5 rounded bg-white/10 text-slate-200", "{count}× {role}" }
                                }
                            }
                        }
                        div { class: "flex items-center justify-end gap-1.5",
                            ActionButton {
                                id: Some("btn-rts-release-auto".to_string()),
                                label: "Release to Autonomous",
                                description: "Release selected DirectSquad units back to Autonomous mode (U)",
                                shortcut: Some("U".to_string()),
                                onclick: move |_| send(RtsUiCmd::ReleaseToAutonomous),
                            }
                        }
                    }
                })
            } else {
                None
            },
            bottom_right: if s.build_drawer_open {
                Some(rsx! {
                    div {
                        id: "drawer-build",
                        class: "glass-panel ui-interactive flex flex-col gap-1.5 px-3 py-2 rounded-xl bg-slate-950/85 border border-white/15 backdrop-blur-md text-xs font-mono shadow-lg",
                        div { class: "flex items-center justify-between gap-2 text-[11px] uppercase tracking-wide text-slate-400",
                            span { "Build Drawer · Economy & Housing" }
                            if let Some(suit) = s.placement_suitability.as_ref() {
                                span {
                                    id: "badge-build-suitability",
                                    class: if suit == "Valid" {
                                        "px-1.5 py-0.5 rounded bg-emerald-500/20 text-emerald-300"
                                    } else {
                                        "px-1.5 py-0.5 rounded bg-rose-500/20 text-rose-300"
                                    },
                                    "{suit} ({s.placement_yaw_deg:.0}°)"
                                }
                            } else {
                                span { id: "badge-build-suitability", class: "text-slate-500", "Idle" }
                            }
                        }
                        div { class: "flex flex-wrap items-center gap-1.5",
                            ActionButton {
                                id: Some("btn-build-stockpile".to_string()),
                                label: "Stockpile",
                                description: "Place a stationary Stockpile structure (Left-Click terrain)",
                                active: s.placing_archetype.as_deref() == Some("Stockpile"),
                                onclick: move |_| send(RtsUiCmd::StartPlacement(Some(ArchetypeId::STRUCTURE_STOCKPILE))),
                            }
                            ActionButton {
                                id: Some("btn-build-house".to_string()),
                                label: "House",
                                description: "Place a stationary Residential House structure (Left-Click terrain)",
                                active: s.placing_archetype.as_deref() == Some("House"),
                                onclick: move |_| send(RtsUiCmd::StartPlacement(Some(ArchetypeId::STRUCTURE_HOUSE))),
                            }
                            ActionButton {
                                id: Some("btn-rts-rotate".to_string()),
                                label: "Rotate 90°",
                                description: "Rotate active blueprint by 90° (R, or Shift+R for 15°)",
                                shortcut: Some("R".to_string()),
                                onclick: move |_| send(RtsUiCmd::RotateBlueprint(90.0)),
                            }
                            ActionButton {
                                id: Some("btn-rts-snap".to_string()),
                                label: if s.grid_snap { "Snap: 1m" } else { "Snap: Free" },
                                description: "Toggle structure placement between free and 1m grid-snapped (G)",
                                shortcut: Some("G".to_string()),
                                active: s.grid_snap,
                                onclick: move |_| send(RtsUiCmd::ToggleGridSnap),
                            }
                            ActionButton {
                                id: Some("btn-rts-cancel-build".to_string()),
                                label: "Cancel",
                                description: "Cancel active blueprint placement (Esc)",
                                shortcut: Some("Esc".to_string()),
                                onclick: move |_| send(RtsUiCmd::StartPlacement(None)),
                            }
                        }
                    }
                })
            } else {
                None
            },
            modal: if s.palette_open {
                Some(rsx! {
                    CommandPalette {
                        open: true,
                        actions: palette_actions(active_profile),
                        on_select: move |id: String| {
                            send(RtsUiCmd::ExecutePaletteAction(id));
                            send(RtsUiCmd::SetPaletteOpen(false));
                        },
                        on_close: move |_| send(RtsUiCmd::SetPaletteOpen(false)),
                    }
                })
            } else {
                None
            },
        }
    }
}
