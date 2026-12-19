//! In-game tactical HUD for `apps/strategy-rpg` built on `ui-shell`'s
//! click-through `HudOverlayLayout`, `ActionButton`, `CommandPalette`, and
//! `use_ui_state`.

use dioxus::prelude::*;
use ui_shell::{
    use_ui_state,
    ActionButton,
    CommandPalette,
    GlassPanel,
    HudOverlayLayout,
};

use crate::battlefield::{
    RpgCmd,
    TacticalCameraPreset,
    BRIDGE,
};
use crate::keymap::palette_actions;

#[component]
pub fn StrategyRpgHud() -> Element {
    let bridge = BRIDGE.get().expect("RpgBridge initialized before launch");
    let snap = use_ui_state(bridge.state.clone(), 60);
    let s = snap();
    let send = |cmd: RpgCmd| {
        bridge.cmds.send(cmd);
    };

    let active_unit = s.units.get(s.active_unit_idx);
    let can_command = active_unit.map(|u| u.is_player).unwrap_or(false);
    let hint_text = if s.camera_preset == TacticalCameraPreset::FreeCam {
        "Free-Cam: WASD+QE Fly · Shift Sprint · RMB Look · LMB Move Unit · C Cycle Camera · Ctrl+K Commands"
    } else {
        "WASD Steer Unit · LMB Click Terrain to Move · Tab Next Unit · 1 Crater · 2 Wall · RMB Orbit · C Camera"
    };

    rsx! {
        HudOverlayLayout {
            show_hint_bar: true,
            default_hint: hint_text.to_string(),
            top_left: rsx! {
                GlassPanel { title: "Strategy RPG · Real-Time".to_string(),
                    div { class: "space-y-1.5 text-xs w-64",
                        div { class: "flex justify-between font-mono text-[10px] text-slate-300",
                            span { "FPS {s.fps:.1}" }
                            span { "SVO {s.svo_nodes}" }
                            span { "TLAS {s.tlas_instances} ({s.tlas_unique_assets} slabs)" }
                        }
                        div { class: "flex justify-between text-[11px] text-slate-300",
                            span { "Cursor ({s.cursor[0]}, {s.cursor[1]})" }
                            span { class: "font-mono text-amber-300", "Elev {s.cursor_elevation}" }
                        }
                        div { class: "flex flex-wrap gap-1 pt-0.5",
                            for preset in [
                                TacticalCameraPreset::RtsOrbit,
                                TacticalCameraPreset::TopDownOrtho,
                                TacticalCameraPreset::FreeCam,
                                TacticalCameraPreset::UnitFps,
                            ] {
                                ActionButton {
                                    label: preset.label().to_string(),
                                    active: s.camera_preset == preset,
                                    description: format!("Switch camera to {}", preset.label()),
                                    onclick: move |_| send(RpgCmd::SetCameraPreset(preset)),
                                }
                            }
                        }
                    }
                }
            },
            top_right: rsx! {
                GlassPanel { title: "Squad & Hostiles".to_string(),
                    div { class: "space-y-1 w-56 text-[11px]",
                        for u in s.units.iter() {
                            {
                                let idx = u.idx;
                                let selected = s.active_unit_idx == idx;
                                let cls = if selected {
                                    "w-full flex items-center justify-between px-2 py-1 rounded bg-cyan-500/30 border border-cyan-400/70 text-white"
                                } else if u.is_player {
                                    "w-full flex items-center justify-between px-2 py-1 rounded bg-slate-800/70 hover:bg-slate-700/70 border border-white/10 text-slate-200"
                                } else {
                                    "w-full flex items-center justify-between px-2 py-1 rounded bg-red-950/50 hover:bg-red-900/50 border border-red-400/25 text-red-200"
                                };
                                rsx! {
                                    button {
                                        "data-build": option_env!("CTX_BUILD_FINGERPRINT").unwrap_or("dev"),
                                        "aria-pressed": "{selected}",
                                        class: "{cls}",
                                        onclick: move |_| send(RpgCmd::SelectUnit(idx)),
                                        span { "{u.name} ({u.role}) @({u.tile[0]},{u.tile[1]})" }
                                        span { class: "font-mono text-[10px]",
                                            "HP {u.hp}/{u.max_hp}"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            },
            bottom_center: rsx! {
                div { class: "flex items-center gap-1.5 px-3 py-2 rounded-lg bg-slate-950/85 border border-white/15 backdrop-blur-md shadow-xl",
                    ActionButton {
                        label: "Move to Cursor".to_string(),
                        shortcut: "Enter".to_string(),
                        disabled: !can_command,
                        description: "Order active unit to walk along A* path to cursor (or LMB click terrain / WASD steer)".to_string(),
                        onclick: move |_| send(RpgCmd::MoveActiveUnit),
                    }
                    ActionButton {
                        label: "Crater Blast".to_string(),
                        shortcut: "1".to_string(),
                        disabled: !can_command,
                        description: "Carve a real-time voxel crater in SVO terrain at cursor".to_string(),
                        onclick: move |_| send(RpgCmd::CraterBlast),
                    }
                    ActionButton {
                        label: "Raise Wall".to_string(),
                        shortcut: "2".to_string(),
                        disabled: !can_command,
                        description: "Raise a 2-voxel stone wall at cursor to block A* paths".to_string(),
                        onclick: move |_| send(RpgCmd::RaiseWall),
                    }
                    span { class: "text-slate-600 mx-0.5", "|" }
                    ActionButton {
                        label: "Next Unit".to_string(),
                        shortcut: "Tab".to_string(),
                        description: "Switch active control to the next squad unit".to_string(),
                        onclick: move |_| send(RpgCmd::CycleUnit),
                    }
                    ActionButton {
                        label: "Reset".to_string(),
                        shortcut: "R".to_string(),
                        description: "Regenerate battlefield terrain and units".to_string(),
                        onclick: move |_| send(RpgCmd::ResetBattle),
                    }
                    ActionButton {
                        label: "Load Scene".to_string(),
                        description: "Load a .ctxscene authored in level-editor onto the battlefield".to_string(),
                        onclick: move |_| {
                            #[cfg(target_arch = "wasm32")]
                            {
                                let cmds = bridge.cmds.clone();
                                ui_shell::file_io::pick_file_bytes(
                                    ".ctxscene",
                                    move |name, bytes| {
                                        cmds.send(RpgCmd::LoadSceneBytes {
                                            name,
                                            bytes,
                                        });
                                    },
                                );
                            }
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                send(RpgCmd::LoadSceneFromDisk);
                            }
                        },
                    }
                }
            },
            bottom_right: rsx! {
                GlassPanel { title: "Combat Log".to_string(),
                    div { class: "w-72 max-h-28 overflow-y-auto space-y-0.5 font-mono text-[10px] text-slate-300",
                        if !s.log.is_empty() {
                            div { class: "text-amber-300 pb-0.5 border-b border-white/10", "{s.log}" }
                        }
                        for line in s.combat_log.iter().rev().take(5) {
                            div { "{line}" }
                        }
                    }
                }
            },
            modal: if s.palette_open {
                Some(rsx! {
                    CommandPalette {
                        open: true,
                        actions: palette_actions(),
                        on_select: move |id: String| send(RpgCmd::DispatchPalette(id)),
                        on_close: move |_| send(RpgCmd::SetPaletteOpen(false)),
                    }
                })
            } else {
                None
            },
        }
    }
}
