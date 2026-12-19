//! Dioxus workbench UI for `apps/graph-editor` built on `ui-shell`'s
//! `DockLayout`, `PropertyGrid`, `CommandPalette`, `LogConsole`, and
//! `use_ui_state`.

use camera_rig::CameraModeKind;
use dioxus::prelude::*;
use kernel_introspect::InspectorEdit;
use ui_shell::{
    use_ui_state,
    ActionButton,
    CommandPalette,
    DockLayout,
    LogConsole,
    PropertyGrid,
    TreeSection,
};

use crate::graph::{
    GraphCmd,
    BRIDGE,
};
use crate::keymap::{
    palette_actions,
    GraphEditorAction,
    GraphToolAction,
    GRAPH_EDITOR_PROFILE,
};

#[component]
pub fn GraphEditorRootUi() -> Element {
    let bridge = BRIDGE.get().expect("GraphBridge initialized before launch");
    let snap = use_ui_state(bridge.state.clone(), 16);
    let s = snap();
    let send = |cmd: GraphCmd| {
        bridge.cmds.send(cmd);
    };

    let add_node_sc = GRAPH_EDITOR_PROFILE
        .shortcut_label(GraphEditorAction::Tool(GraphToolAction::AddNode))
        .unwrap_or_default();
    let add_edge_sc = GRAPH_EDITOR_PROFILE
        .shortcut_label(GraphEditorAction::Tool(GraphToolAction::AddEdge))
        .unwrap_or_default();
    let del_sc = GRAPH_EDITOR_PROFILE
        .shortcut_label(GraphEditorAction::Tool(
            GraphToolAction::DeleteSelected,
        ))
        .unwrap_or_default();
    let sim_sc = GRAPH_EDITOR_PROFILE
        .shortcut_label(GraphEditorAction::Tool(GraphToolAction::ToggleSim))
        .unwrap_or_default();

    rsx! {
        // 3D-to-2D projected node labels (click-through overlay)
        if s.show_labels {
            div { class: "fixed inset-0 pointer-events-none overflow-hidden z-[5]",
                for node in s.nodes.iter() {
                    if let Some((sx, sy)) = node.screen_pos {
                        {
                            let selected = s.selected == Some(node.id);
                            let badge_cls = if selected {
                                "absolute -translate-x-1/2 -translate-y-full px-1.5 py-0.5 rounded bg-amber-500/85 text-black font-mono text-[10px] font-semibold shadow"
                            } else {
                                "absolute -translate-x-1/2 -translate-y-full px-1.5 py-0.5 rounded bg-slate-900/75 border border-cyan-400/35 text-cyan-100 font-mono text-[10px]"
                            };
                            rsx! {
                                div {
                                    "data-build": option_env!("CTX_BUILD_FINGERPRINT").unwrap_or("dev"),
                                    "data-node": "{node.id}",
                                    "data-selected": "{selected}",
                                    "data-x": node.center_px.map(|p| p.x.to_string()),
                                    "data-y": node.center_px.map(|p| p.y.to_string()),
                                    class: "{badge_cls}",
                                    style: "left: {sx:.1}px; top: {sy:.1}px;",
                                    "{node.label}"
                                }
                            }
                        }
                    }
                }
            }
        }

        DockLayout {
            left_title: "Graph & Topology".to_string(),
            right_title: "Inspector".to_string(),
            default_hint: "Ctrl+K Command Palette · RMB Drag Orbit · Scroll Zoom · Space Pause Layout".to_string(),
            toolbar: rsx! {
                div { class: "flex items-center gap-1.5",
                    span { class: "text-xs font-semibold text-cyan-300 tracking-wide mr-1",
                        "Context Graph Editor"
                    }
                    ActionButton {
                        label: "+ Node".to_string(),
                        shortcut: add_node_sc,
                        description: "Spawn a new graph node connected to the selection".to_string(),
                        onclick: move |_| send(GraphCmd::AddNode),
                    }
                    ActionButton {
                        label: "+ Edge".to_string(),
                        shortcut: add_edge_sc,
                        description: "Connect the selected node to another node".to_string(),
                        onclick: move |_| send(GraphCmd::AddEdge),
                    }
                    ActionButton {
                        label: "Delete".to_string(),
                        shortcut: del_sc,
                        disabled: s.selected.is_none(),
                        description: "Delete the currently selected node".to_string(),
                        onclick: move |_| send(GraphCmd::DeleteSelected),
                    }
                    ActionButton {
                        label: (if s.sim_running { "Pause" } else { "Resume" }).to_string(),
                        shortcut: sim_sc,
                        active: s.sim_running,
                        description: "Pause or resume the 3D force-directed simulation".to_string(),
                        onclick: move |_| send(GraphCmd::ToggleSim),
                    }
                    span { class: "text-slate-600 mx-0.5", "|" }
                    ActionButton {
                        label: "Orbit".to_string(),
                        active: s.camera_mode == CameraModeKind::OrbitFocus,
                        description: "Switch to OrbitFocus camera mode".to_string(),
                        onclick: move |_| send(GraphCmd::SetCameraMode(CameraModeKind::OrbitFocus)),
                    }
                    ActionButton {
                        label: "Ortho".to_string(),
                        active: s.camera_mode == CameraModeKind::Orthographic,
                        description: "Switch to Orthographic projection".to_string(),
                        onclick: move |_| send(GraphCmd::SetCameraMode(CameraModeKind::Orthographic)),
                    }
                    ActionButton {
                        label: "FreeFly".to_string(),
                        active: s.camera_mode == CameraModeKind::FreeFly,
                        description: "Switch to FreeFly camera mode".to_string(),
                        onclick: move |_| send(GraphCmd::SetCameraMode(CameraModeKind::FreeFly)),
                    }
                }
                div { class: "flex items-center gap-1.5",
                    ActionButton {
                        label: "Focus".to_string(),
                        shortcut: "F".to_string(),
                        description: "Center Orbit target on the selected node".to_string(),
                        onclick: move |_| send(GraphCmd::FocusSelected),
                    }
                    ActionButton {
                        label: "Command Palette".to_string(),
                        shortcut: "Ctrl+K".to_string(),
                        description: "Open fuzzy Command Palette".to_string(),
                        onclick: move |_| send(GraphCmd::SetPaletteOpen(true)),
                    }
                }
            },
            left: rsx! {
                div { class: "space-y-2 text-xs",
                    div { class: "flex justify-between font-mono text-[10px] text-slate-400 px-1",
                        span { "FPS: {s.fps:.1}" }
                        span { "{s.node_count}N · {s.edge_count}E · E={s.energy:.1}" }
                    }
                    TreeSection { label: "Presets".to_string(), default_open: true,
                        div { class: "flex flex-wrap gap-1",
                            for (label, id) in [("Dual Clusters", 0u32), ("Ring + Chords", 1u32), ("Binary Tree", 2u32)] {
                                ActionButton {
                                    label: label.to_string(),
                                    description: format!("Load preset: {}", label),
                                    onclick: move |_| send(GraphCmd::LoadPreset(id)),
                                }
                            }
                        }
                    }
                    TreeSection { label: "Nodes".to_string(), default_open: true,
                        div { class: "max-h-72 overflow-y-auto space-y-0.5",
                            for node in s.nodes.iter() {
                                {
                                    let id = node.id;
                                    let selected = s.selected == Some(id);
                                    let cls = if selected {
                                        "w-full flex justify-between px-1.5 py-0.5 rounded bg-amber-500/30 border border-amber-400/60 text-white text-[10px]"
                                    } else {
                                        "w-full flex justify-between px-1.5 py-0.5 rounded bg-white/5 hover:bg-white/10 text-slate-300 text-[10px]"
                                    };
                                    rsx! {
                                        button {
                                            class: "{cls}",
                                            onclick: move |_| send(GraphCmd::SelectNode(id)),
                                            span { "{node.label} (C{node.cluster})" }
                                            span { class: "font-mono text-slate-400", "deg {node.degree}" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            },
            right: rsx! {
                div { class: "space-y-2",
                    PropertyGrid {
                        sections: s.inspector_sections.clone(),
                        on_change: move |edit: InspectorEdit| {
                            send(GraphCmd::ApplyInspectorEdit(edit));
                        },
                    }
                    p { class: "text-[10px] text-slate-400 font-mono px-1 pt-1",
                        "{s.status}"
                    }
                }
            },
            bottom: rsx! {
                LogConsole {
                    entries: s.logs.clone(),
                    on_clear: move |_| send(GraphCmd::ClearLogs),
                }
            },
        }

        CommandPalette {
            open: s.palette_open,
            actions: palette_actions(),
            on_select: move |id: String| send(GraphCmd::DispatchPalette(id)),
            on_close: move |_| send(GraphCmd::SetPaletteOpen(false)),
        }
    }
}
