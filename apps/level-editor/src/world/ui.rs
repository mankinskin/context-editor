use bevy::prelude::IVec3;
use dioxus::prelude::*;
use editor_tools::{
    camera_rig::CameraModeKind,
    core::EditorTool,
    world_preset_names,
    EditorToolAction,
    GizmoMode,
    LevelEditorAction,
    MirrorAxis,
};
use kernel_input::{
    AppAction,
    GlobalAction,
};
use kernel_introspect::{
    InspectorEdit,
    InspectorValue,
};
use ui_shell::{
    use_ui_state,
    ActionButton,
    CommandPalette,
    DataTable,
    DockLayout,
    HudOverlayLayout,
    LogConsole,
    PropertyGrid,
    ReadOnlyBadge,
    TableAlign,
    TableCell,
    TableColumn,
    TableRow,
    TreeSection,
};

use super::commands::{
    dispatch_palette_action,
    palette_actions,
};
use super::state::{
    active_static_profile,
    editor_bridge,
    LevelEditorCommand,
};

pub(super) fn sandbox_root_ui() -> Element {
    let bridge = editor_bridge();
    let snap = use_ui_state(bridge.state.clone(), 60);
    let tel = use_ui_state(bridge.telemetry.clone(), 60);

    let s = snap();
    let t = tel();
    let send = |cmd: LevelEditorCommand| {
        bridge.commands.send(cmd);
    };

    let profile = active_static_profile(
        s.editor_enabled,
        s.camera_mode,
        s.palette_open,
    );
    let toggle_action = LevelEditorAction::Global(GlobalAction::ToggleMode);
    let undo_action = LevelEditorAction::Global(GlobalAction::Undo);
    let redo_action = LevelEditorAction::Global(GlobalAction::Redo);
    let palette_action =
        LevelEditorAction::Global(GlobalAction::OpenCommandPalette);
    let select_action = LevelEditorAction::Editor(EditorToolAction::ToolSelect);
    let box_select_action =
        LevelEditorAction::Editor(EditorToolAction::ToolBoxSelect);
    let paint_action = LevelEditorAction::Editor(EditorToolAction::ToolPaint);
    let carve_action = LevelEditorAction::Editor(EditorToolAction::ToolCarve);
    let gizmo_t_action =
        LevelEditorAction::Editor(EditorToolAction::GizmoTranslate);
    let gizmo_r_action =
        LevelEditorAction::Editor(EditorToolAction::GizmoRotate);
    let gizmo_s_action =
        LevelEditorAction::Editor(EditorToolAction::GizmoScale);
    let copy_action =
        LevelEditorAction::Editor(EditorToolAction::SelectionCopy);
    let cut_action = LevelEditorAction::Editor(EditorToolAction::SelectionCut);
    let paste_action =
        LevelEditorAction::Editor(EditorToolAction::SelectionPaste);
    let fill_action =
        LevelEditorAction::Editor(EditorToolAction::SelectionFill);
    let rotate_action =
        LevelEditorAction::Editor(EditorToolAction::SelectionRotateY);
    let mirror_x_action =
        LevelEditorAction::Editor(EditorToolAction::SelectionMirrorX);
    let clear_sel_action =
        LevelEditorAction::Editor(EditorToolAction::SelectionClear);

    let preset_names = world_preset_names();

    if !s.editor_enabled {
        // PLAY MODE — First-class in-game UI scene (`HudOverlayLayout`)
        return rsx! {
            HudOverlayLayout {
                top_left: Some(rsx! {
                    div { class: "flex items-center gap-2 px-2.5 py-1 rounded-lg bg-slate-950/75 border border-white/15 backdrop-blur-md text-xs font-mono",
                        for field in t.play_hud_fields.clone() {
                            if let InspectorValue::ReadOnly(val) = field.value {
                                span { class: "text-emerald-300", "{field.label}: {val}" }
                            }
                        }
                        if t.play_hud_fields.is_empty() {
                            span { class: "text-emerald-300", "{t.fps:.0} FPS" }
                        }
                    }
                }),
                top_right: Some(rsx! {
                    ActionButton {
                        id: Some("btn-toggle-mode".to_string()),
                        label: "Edit Mode",
                        description: toggle_action.meta().description,
                        shortcut: profile.shortcut_label(toggle_action),
                        onclick: move |_| send(LevelEditorCommand::ToggleEditMode),
                    }
                }),
                center: Some(rsx! {
                    div { class: "w-4 h-4 flex items-center justify-center text-white/75 font-mono text-sm pointer-events-none",
                        "+"
                    }
                }),
                bottom_center: Some(rsx! {
                    div { class: "px-3 py-1 rounded-full bg-slate-950/75 border border-white/15 backdrop-blur-md text-[11px] font-mono text-slate-300",
                        "[LMB] Lock Look · [WASD] Move · [Space] Jump · [Esc] Unlock · [Tab] Edit Mode"
                    }
                }),
                modal: if s.palette_open {
                    Some(rsx! {
                        CommandPalette {
                            open: true,
                            actions: palette_actions(profile),
                            on_select: move |id: String| {
                                dispatch_palette_action(&id, &bridge.commands);
                                send(LevelEditorCommand::SetPaletteOpen(false));
                            },
                            on_close: move |_| send(LevelEditorCommand::SetPaletteOpen(false)),
                        }
                    })
                } else {
                    None
                },
                show_hint_bar: false,
            }
        };
    }

    // EDIT MODE — Compile-time-deduplicated Workbench (`DockLayout`)
    rsx! {
        DockLayout {
            left_title: "Scene & World".to_string(),
            right_title: "Inspector".to_string(),
            bottom_title: "Console".to_string(),
            default_left_open: true,
            default_right_open: true,
            default_bottom_open: false,
            toolbar: Some(rsx! {
                div { class: "flex flex-wrap items-center gap-1 text-xs",
                    span { class: "font-bold font-mono text-slate-100 mr-1", "Level Editor" }
                    ActionButton {
                        id: Some("btn-toggle-mode".to_string()),
                        label: "EDIT",
                        description: toggle_action.meta().description,
                        shortcut: profile.shortcut_label(toggle_action),
                        active: true,
                        onclick: move |_| send(LevelEditorCommand::ToggleEditMode),
                    }
                    span { class: "text-white/20 px-0.5", "|" }
                    ActionButton {
                        id: Some("btn-tool-select".to_string()),
                        label: "Select",
                        description: select_action.meta().description,
                        shortcut: profile.shortcut_label(select_action),
                        active: s.active_tool == EditorTool::Select,
                        onclick: move |_| send(LevelEditorCommand::SetTool(EditorTool::Select)),
                    }
                    ActionButton {
                        id: Some("btn-tool-box-select".to_string()),
                        label: "Box",
                        description: box_select_action.meta().description,
                        shortcut: profile.shortcut_label(box_select_action),
                        active: s.active_tool == EditorTool::BoxSelect,
                        onclick: move |_| send(LevelEditorCommand::SetTool(EditorTool::BoxSelect)),
                    }
                    ActionButton {
                        id: Some("btn-tool-paint".to_string()),
                        label: "Paint",
                        description: paint_action.meta().description,
                        shortcut: profile.shortcut_label(paint_action),
                        active: s.active_tool == EditorTool::Paint,
                        onclick: move |_| send(LevelEditorCommand::SetTool(EditorTool::Paint)),
                    }
                    ActionButton {
                        id: Some("btn-tool-carve".to_string()),
                        label: "Carve",
                        description: carve_action.meta().description,
                        shortcut: profile.shortcut_label(carve_action),
                        active: s.active_tool == EditorTool::Carve,
                        onclick: move |_| send(LevelEditorCommand::SetTool(EditorTool::Carve)),
                    }
                    span { class: "text-white/20 px-0.5", "|" }
                    ActionButton {
                        label: "FreeFly",
                        description: "Unconstrained 6-DoF fly camera (WASD + Q/E + RMB)",
                        active: s.camera_mode == CameraModeKind::FreeFly,
                        onclick: move |_| send(LevelEditorCommand::SetCameraMode(CameraModeKind::FreeFly)),
                    }
                    ActionButton {
                        label: "Orbit",
                        description: "Spherical orbit camera around focus target (RMB Orbit · MMB Pan · Scroll Zoom)",
                        active: s.camera_mode == CameraModeKind::OrbitFocus,
                        onclick: move |_| send(LevelEditorCommand::SetCameraMode(CameraModeKind::OrbitFocus)),
                    }
                    ActionButton {
                        label: "Ortho",
                        description: "Orthographic projection aligned to ortho_axis",
                        active: s.camera_mode == CameraModeKind::Orthographic,
                        onclick: move |_| send(LevelEditorCommand::SetCameraMode(CameraModeKind::Orthographic)),
                    }
                    ActionButton {
                        label: format!("Undo ({})", s.undo_len),
                        description: undo_action.meta().description,
                        shortcut: profile.shortcut_label(undo_action),
                        disabled: s.undo_len == 0,
                        onclick: move |_| send(LevelEditorCommand::Undo),
                    }
                    ActionButton {
                        label: format!("Redo ({})", s.redo_len),
                        description: redo_action.meta().description,
                        shortcut: profile.shortcut_label(redo_action),
                        disabled: s.redo_len == 0,
                        onclick: move |_| send(LevelEditorCommand::Redo),
                    }
                }
                div { class: "flex items-center gap-1.5 text-xs",
                    ActionButton {
                        id: Some("btn-gizmo-translate".to_string()),
                        label: "Move",
                        description: gizmo_t_action.meta().description,
                        shortcut: profile.shortcut_label(gizmo_t_action),
                        active: s.gizmo_mode == GizmoMode::Translate,
                        onclick: move |_| send(LevelEditorCommand::SetGizmoMode(GizmoMode::Translate)),
                    }
                    ActionButton {
                        id: Some("btn-gizmo-rotate".to_string()),
                        label: "Rot",
                        description: gizmo_r_action.meta().description,
                        shortcut: profile.shortcut_label(gizmo_r_action),
                        active: s.gizmo_mode == GizmoMode::Rotate,
                        onclick: move |_| send(LevelEditorCommand::SetGizmoMode(GizmoMode::Rotate)),
                    }
                    ActionButton {
                        id: Some("btn-gizmo-scale".to_string()),
                        label: "Scale",
                        description: gizmo_s_action.meta().description,
                        shortcut: profile.shortcut_label(gizmo_s_action),
                        active: s.gizmo_mode == GizmoMode::Scale,
                        onclick: move |_| send(LevelEditorCommand::SetGizmoMode(GizmoMode::Scale)),
                    }
                    span { class: "text-white/20 px-0.5", "|" }
                    ActionButton {
                        id: Some("btn-save-scene".to_string()),
                        label: "Save",
                        description: "Save full SceneManifest (.ctxscene: terrain, instances, lights, bookmarks, player spawn)",
                        onclick: move |_| send(LevelEditorCommand::SaveSvo),
                    }
                    ActionButton {
                        id: Some("btn-load-scene".to_string()),
                        label: "Load",
                        description: "Restore the last saved .ctxscene snapshot",
                        onclick: move |_| send(LevelEditorCommand::LoadSvo),
                    }
                    ActionButton {
                        id: Some("btn-open-palette".to_string()),
                        label: palette_action.meta().label,
                        description: palette_action.meta().description,
                        shortcut: profile.shortcut_label(palette_action),
                        onclick: move |_| send(LevelEditorCommand::SetPaletteOpen(true)),
                    }
                }
            }),
            left: Some(rsx! {
                div { class: "space-y-3 text-xs",
                    // Explicit duplicate_fields telemetry mirror
                    div { class: "flex flex-wrap items-center gap-1.5 pb-2 border-b border-white/10",
                        for badge in t.left_badges.clone() {
                            if let InspectorValue::ReadOnly(val) = badge.value {
                                ReadOnlyBadge { text: format!("{}: {val}", badge.label) }
                            }
                        }
                        if t.left_badges.is_empty() {
                            ReadOnlyBadge { text: format!("FPS: {:.1}", t.fps) }
                            ReadOnlyBadge { text: format!("SVO Nodes: {}", t.svo_nodes) }
                        }
                    }

                    // Scene Persistence (.ctxscene)
                    TreeSection {
                        label: "Scene File (.ctxscene)".to_string(),
                        default_open: false,
                        div { class: "flex flex-wrap gap-1 pt-1",
                            ActionButton {
                                label: "Export .ctxscene",
                                description: "Download/write scene.ctxscene file for cross-app loading (e.g. econ-rts, turnbased-rpg)",
                                onclick: move |_| send(LevelEditorCommand::ExportSceneFile),
                            }
                            ActionButton {
                                label: "Import .ctxscene",
                                description: "Open a .ctxscene v2 file from disk (all referenced .svob assets must resolve)",
                                onclick: move |_| {
                                    #[cfg(target_arch = "wasm32")]
                                    {
                                        let cmds = editor_bridge().commands.clone();
                                        ui_shell::file_io::pick_file_bytes(
                                            ".ctxscene",
                                            move |name, bytes| {
                                                cmds.send(LevelEditorCommand::ImportSceneBytes {
                                                    name,
                                                    bytes,
                                                });
                                            },
                                        );
                                    }
                                    #[cfg(not(target_arch = "wasm32"))]
                                    {
                                        send(LevelEditorCommand::LoadSvo);
                                    }
                                },
                            }
                        }
                    }

                    // Scene Tree wired to SelectedEntities
                    TreeSection {
                        label: "Scene Entities".to_string(),
                        default_open: true,
                        for ent in s.scene_entities.clone() {
                            {
                                let is_sel = s.selected_entity_bits.contains(&ent.bits);
                                let bits = ent.bits;
                                rsx! {
                                    button {
                                        key: "{ent.bits}",
                                        class: if is_sel {
                                            "w-full text-left px-2 py-1 rounded bg-sky-500/30 border border-sky-400/50 text-sky-100 text-xs"
                                        } else {
                                            "w-full text-left px-2 py-1 rounded hover:bg-white/10 text-slate-300 text-xs"
                                        },
                                        onclick: move |_| {
                                            if is_sel {
                                                send(LevelEditorCommand::SelectEntity(None));
                                            } else {
                                                send(LevelEditorCommand::SelectEntity(Some(bits)));
                                            }
                                        },
                                        "{ent.name}"
                                    }
                                }
                            }
                        }
                    }

                    // Simulation (P0) · P1 — Live Deterministic Clock, Tick, Conservation, Scenarios & Archetype Browser
                    TreeSection {
                        label: "Simulation (P0) · P1".to_string(),
                        default_open: s.sim_active,
                        div { class: "space-y-2 pt-1",
                            div { class: "flex flex-wrap items-center gap-1 text-[11px] font-mono text-slate-300",
                                span { id: "sim-tick-badge", "Tick: {s.sim_tick}" }
                                span { class: "text-slate-500", "·" }
                                {
                                    let sim_hash_hex = format!("0x{:016x}", s.sim_state_hash);
                                    rsx! {
                                        span {
                                            id: "sim-state-hash",
                                            "data-state-hash": "{sim_hash_hex}",
                                            class: "px-1 py-0.5 rounded bg-black/40 border border-white/10 text-emerald-300",
                                            "{sim_hash_hex}"
                                        }
                                    }
                                }
                                span { class: "text-slate-500", "·" }
                                span { "Y{s.sim_year} D{s.sim_day_of_year + 1} ({s.sim_season})" }
                                span { class: "text-slate-500", "·" }
                                span { "Ents: {s.sim_entity_count}" }
                            }
                            div { class: "flex flex-wrap gap-1",
                                ActionButton {
                                    id: Some("btn-sim-play".to_string()),
                                    label: if s.sim_paused { "Play Sim" } else { "Pause Sim" },
                                    description: "Play or pause the deterministic sim-core tick loop",
                                    active: s.sim_active && !s.sim_paused,
                                    onclick: move |_| send(LevelEditorCommand::SimTogglePlay),
                                }
                                ActionButton {
                                    id: Some("btn-sim-step".to_string()),
                                    label: "Step +1",
                                    description: "Advance sim-core by exactly one deterministic fixed tick",
                                    onclick: move |_| send(LevelEditorCommand::SimStepOnce),
                                }
                                ActionButton {
                                    id: Some("btn-sim-speed-1x".to_string()),
                                    label: "1x",
                                    description: "Set simulation speed to 1.0x",
                                    active: (s.sim_speed - 1.0).abs() < 0.05,
                                    onclick: move |_| send(LevelEditorCommand::SimSetSpeed(1.0)),
                                }
                                ActionButton {
                                    id: Some("btn-sim-speed-4x".to_string()),
                                    label: "4x",
                                    description: "Set simulation speed to 4.0x",
                                    active: (s.sim_speed - 4.0).abs() < 0.05,
                                    onclick: move |_| send(LevelEditorCommand::SimSetSpeed(4.0)),
                                }
                            }
                            div { class: "space-y-1",
                                label { class: "block text-[10px] font-mono text-slate-400",
                                    {format!("Time of Day: {:02.0}:{:02.0} (Solar {:.2} · Work {:.2} · Growth {:.2})",
                                        (s.sim_time_of_day * 24.0).floor(),
                                        ((s.sim_time_of_day * 24.0).fract() * 60.0).floor(),
                                        s.sim_solar_mult,
                                        s.sim_work_mult,
                                        s.sim_growth_mult)}
                                }
                                input {
                                    id: "sim-tod-slider",
                                    r#type: "range",
                                    min: "0",
                                    max: "1",
                                    step: "0.01",
                                    value: "{s.sim_time_of_day}",
                                    class: "w-full accent-cyan-400",
                                    oninput: move |evt| {
                                        if let Ok(v) = evt.value().parse::<f32>() {
                                            send(LevelEditorCommand::SimSetTimeOfDay(v));
                                        }
                                    },
                                }
                            }
                            div { class: "flex flex-wrap gap-1",
                                ActionButton {
                                    id: Some("btn-sim-map-mode".to_string()),
                                    label: if s.sim_open_world { "Map: OpenWorld" } else { "Map: Bounded" },
                                    description: "Toggle between streamed OpenWorld regions and BoundedMap skirmish terrain",
                                    onclick: move |_| send(LevelEditorCommand::SimToggleMapMode),
                                }
                                ActionButton {
                                    id: Some("btn-sim-scale".to_string()),
                                    label: if (s.sim_voxel_scale - 0.25).abs() < 0.05 { "Scale: 0.25m" } else { "Scale: 0.50m" },
                                    description: "Toggle voxel scale between 0.25m and 0.50m per voxel",
                                    onclick: move |_| {
                                        let next_scale = if (s.sim_voxel_scale - 0.25).abs() < 0.05 { 0.5 } else { 0.25 };
                                        send(LevelEditorCommand::SimSetVoxelScale(next_scale));
                                    },
                                }
                                ActionButton {
                                    id: Some("btn-sim-next-season".to_string()),
                                    label: "Next Season",
                                    description: "Advance calendar by 4 days to inspect the next season's economic multipliers",
                                    onclick: move |_| send(LevelEditorCommand::SimSetDayOfYear((s.sim_day_of_year + 4) % 16)),
                                }
                                ActionButton {
                                    id: Some("btn-sim-regen".to_string()),
                                    label: "Next Seed",
                                    description: "Regenerate procedural terrain with the next deterministic seed",
                                    onclick: move |_| send(LevelEditorCommand::SimRegenerateWorld(s.sim_seed.wrapping_add(1))),
                                }
                            }
                            div { class: "flex flex-wrap gap-1",
                                ActionButton {
                                    id: Some("btn-sim-sector-grid".to_string()),
                                    label: "Sector Grid",
                                    description: "Toggle 64m × 64m SectorId boundaries around camera focus",
                                    active: s.sim_show_sector_grid,
                                    onclick: move |_| send(LevelEditorCommand::SimToggleSectorGrid),
                                }
                                ActionButton {
                                    id: Some("btn-sim-crater".to_string()),
                                    label: "Test Crater",
                                    description: "Enqueue deterministic CraterImpact TerrainEditOp at camera focus",
                                    onclick: move |_| send(LevelEditorCommand::SimSpawnCrater),
                                }
                                ActionButton {
                                    id: Some("btn-sim-flatten-pad".to_string()),
                                    label: "Test Pad",
                                    description: "Enqueue deterministic FlattenPad TerrainEditOp at camera focus",
                                    onclick: move |_| send(LevelEditorCommand::SimFlattenPad),
                                }
                            }
                            div {
                                id: "sim-conservation-status",
                                class: if s.sim_conservation_ok {
                                    "px-1.5 py-1 rounded bg-emerald-950/60 border border-emerald-500/40 text-[10px] font-mono text-emerald-300"
                                } else {
                                    "px-1.5 py-1 rounded bg-rose-950/70 border border-rose-500/50 text-[10px] font-mono text-rose-300"
                                },
                                {format!("{} · Contracts: {} · Worn Sectors: {}", s.sim_conservation_text, s.sim_open_contracts, s.sim_worn_sectors)}
                            }
                            div { class: "flex flex-wrap gap-1",
                                ActionButton {
                                    id: Some("btn-sim-scenario-01".to_string()),
                                    label: "01_bootstrap_loop",
                                    description: "Load canonical P1 scenario 01_bootstrap_loop into SimWorldRes",
                                    onclick: move |_| send(LevelEditorCommand::SimLoadCanonicalScenario(sim_core::CanonicalScenario::S01BootstrapLoop)),
                                }
                                ActionButton {
                                    id: Some("btn-sim-scenario-02".to_string()),
                                    label: "02_depletion_and_farming",
                                    description: "Load canonical P1 scenario 02_depletion_and_farming into SimWorldRes",
                                    onclick: move |_| send(LevelEditorCommand::SimLoadCanonicalScenario(sim_core::CanonicalScenario::S02DepletionAndFarming)),
                                }
                            }
                            div { class: "flex flex-wrap gap-1",
                                ActionButton {
                                    id: Some("btn-sim-trample-overlay".to_string()),
                                    label: "Trample Wear",
                                    description: "Toggle SurfaceWearMap 2m desire-path overlay",
                                    active: s.sim_show_trample_wear,
                                    onclick: move |_| send(LevelEditorCommand::SimToggleTrampleOverlay),
                                }
                                ActionButton {
                                    id: Some("btn-sim-haul-routes".to_string()),
                                    label: "Haul Routes",
                                    description: "Toggle active worker haul/build/harvest route arrows",
                                    active: s.sim_show_haul_routes,
                                    onclick: move |_| send(LevelEditorCommand::SimToggleHaulRoutes),
                                }
                            }
                            div {
                                id: "sim-surface-readout",
                                class: "p-1.5 rounded bg-black/35 border border-white/10 text-[10px] font-mono text-slate-300 space-y-0.5",
                                if s.sim_surface_readout.valid {
                                    {
                                        let r = &s.sim_surface_readout;
                                        rsx! {
                                            div {
                                                {format!("Pos: ({:.1}, {:.1}, {:.1})m · Sector ({}, {}, {})",
                                                    r.world_pos_m[0], r.world_pos_m[1], r.world_pos_m[2],
                                                    r.sector_face, r.sector_gx, r.sector_gz)}
                                            }
                                            div {
                                                {format!("Sub: {} · Water: {:.2}m · TableQ8: {} · FertQ8: {}",
                                                    r.substrate, r.water_depth_m, r.water_table_depth_q8, r.soil_fertility_q8)}
                                            }
                                            div {
                                                {format!("Wind: {:.0}° @ {:.1} m/s", r.wind_dir_deg, r.wind_speed_mps)}
                                            }
                                        }
                                    }
                                } else {
                                    span { class: "text-slate-500", "Surface readout inactive (load Preset 9)" }
                                }
                            }
                            div { class: "space-y-1 pt-1",
                                div { class: "flex items-center justify-between gap-1",
                                    span { class: "text-[10px] font-mono uppercase text-slate-400",
                                        "Archetype Registry"
                                    }
                                    ActionButton {
                                        id: Some("btn-sim-spawn-archetype".to_string()),
                                        label: "Spawn Selected",
                                        description: "Spawn selected P1 archetype at camera focus",
                                        disabled: s.sim_selected_archetype_id.is_none(),
                                        onclick: move |_| send(LevelEditorCommand::SimSpawnSelectedArchetype),
                                    }
                                }
                                DataTable {
                                    id: Some("sim-archetype-table".to_string()),
                                    columns: vec![
                                        TableColumn {
                                            id: "id".to_string(),
                                            label: "ID".to_string(),
                                            align: TableAlign::Right,
                                            sortable: true,
                                        },
                                        TableColumn {
                                            id: "name".to_string(),
                                            label: "Name".to_string(),
                                            align: TableAlign::Left,
                                            sortable: true,
                                        },
                                        TableColumn {
                                            id: "category".to_string(),
                                            label: "Cat".to_string(),
                                            align: TableAlign::Left,
                                            sortable: true,
                                        },
                                        TableColumn {
                                            id: "summary".to_string(),
                                            label: "Cost/Yield".to_string(),
                                            align: TableAlign::Left,
                                            sortable: false,
                                        },
                                    ],
                                    rows: s
                                        .sim_archetypes
                                        .iter()
                                        .map(|a| TableRow {
                                            key: a.id.to_string(),
                                            cells: vec![
                                                TableCell::num(a.id.to_string(), a.id as i64),
                                                TableCell::text(a.name.clone()),
                                                TableCell::text(a.category.clone()),
                                                TableCell::text(a.summary.clone()),
                                            ],
                                            selected: s.sim_selected_archetype_id == Some(a.id),
                                        })
                                        .collect(),
                                    max_rows: 8,
                                    empty_label: Some("No archetypes loaded.".to_string()),
                                    on_row_click: move |key: String| {
                                        if let Ok(id) = key.parse::<u16>() {
                                            send(LevelEditorCommand::SimSelectArchetype(id));
                                        }
                                    },
                                }
                            }
                        }
                    }

                    // Voxel Region Selection & Group Operations
                    TreeSection {
                        label: "Voxel Selection".to_string(),
                        default_open: true,
                        div { class: "space-y-2 pt-1",
                            if let Some((min, max)) = s.voxel_region {
                                {
                                    let dims = (max - min) + IVec3::ONE;
                                    rsx! {
                                        p { class: "text-[11px] font-mono text-cyan-300",
                                            "Region: {dims.x}×{dims.y}×{dims.z} ({min.x},{min.y},{min.z})"
                                        }
                                        if let Some(d) = s.voxel_move_delta {
                                            p { class: "text-[11px] font-mono text-amber-300",
                                                "Moving: ({d.x:+}, {d.y:+}, {d.z:+})"
                                            }
                                        }
                                    }
                                }
                            } else {
                                p { class: "text-[11px] font-mono text-slate-400",
                                    "No voxel region (use Select or Box tool)"
                                }
                            }
                            div { class: "flex flex-wrap gap-1",
                                ActionButton {
                                    id: Some("btn-sel-copy".to_string()),
                                    label: "Copy",
                                    description: copy_action.meta().description,
                                    shortcut: profile.shortcut_label(copy_action),
                                    disabled: s.voxel_region.is_none(),
                                    onclick: move |_| send(LevelEditorCommand::SelectionCopy),
                                }
                                ActionButton {
                                    id: Some("btn-sel-cut".to_string()),
                                    label: "Cut",
                                    description: cut_action.meta().description,
                                    shortcut: profile.shortcut_label(cut_action),
                                    disabled: s.voxel_region.is_none(),
                                    onclick: move |_| send(LevelEditorCommand::SelectionCut),
                                }
                                ActionButton {
                                    id: Some("btn-sel-paste".to_string()),
                                    label: format!("Paste ({})", s.clipboard_voxels),
                                    description: paste_action.meta().description,
                                    shortcut: profile.shortcut_label(paste_action),
                                    disabled: s.clipboard_voxels == 0,
                                    onclick: move |_| send(LevelEditorCommand::SelectionPaste),
                                }
                                ActionButton {
                                    id: Some("btn-sel-fill".to_string()),
                                    label: "Fill",
                                    description: fill_action.meta().description,
                                    shortcut: profile.shortcut_label(fill_action),
                                    disabled: s.voxel_region.is_none(),
                                    onclick: move |_| send(LevelEditorCommand::SelectionFill),
                                }
                                ActionButton {
                                    id: Some("btn-sel-rotate".to_string()),
                                    label: "Rot 90°",
                                    description: rotate_action.meta().description,
                                    shortcut: profile.shortcut_label(rotate_action),
                                    disabled: s.voxel_region.is_none(),
                                    onclick: move |_| send(LevelEditorCommand::SelectionRotateY),
                                }
                                ActionButton {
                                    id: Some("btn-sel-mirror-x".to_string()),
                                    label: "Mirror X",
                                    description: mirror_x_action.meta().description,
                                    shortcut: profile.shortcut_label(mirror_x_action),
                                    disabled: s.voxel_region.is_none(),
                                    onclick: move |_| send(LevelEditorCommand::SelectionMirror(MirrorAxis::X)),
                                }
                                ActionButton {
                                    id: Some("btn-sel-clear".to_string()),
                                    label: "Clear",
                                    description: clear_sel_action.meta().description,
                                    shortcut: profile.shortcut_label(clear_sel_action),
                                    disabled: s.voxel_region.is_none() && s.selected_entity_bits.is_empty(),
                                    onclick: move |_| send(LevelEditorCommand::SelectionClear),
                                }
                                ActionButton {
                                    id: Some("btn-sel-detach".to_string()),
                                    label: "Detach → Entity",
                                    description: "Extract selected static voxels into a movable/rotatable dynamic VoxelVolumeInstance entity",
                                    disabled: s.voxel_region.is_none(),
                                    onclick: move |_| send(LevelEditorCommand::DetachSelectionToEntity),
                                }
                                ActionButton {
                                    id: Some("btn-sel-bake".to_string()),
                                    label: "Bake → World",
                                    description: "Bake selected VoxelVolumeInstance back into the static world SVO",
                                    disabled: !s.selected_is_voxel_volume,
                                    onclick: move |_| send(LevelEditorCommand::BakeSelectedEntityToWorld),
                                }
                            }
                        }
                    }

                    // Asset Browser (.svob Blueprints)
                    TreeSection {
                        label: "Asset Browser (.svob)".to_string(),
                        default_open: true,
                        div { class: "space-y-2 pt-1",
                            div { class: "flex flex-wrap gap-1",
                                ActionButton {
                                    id: Some("btn-bp-extract".to_string()),
                                    label: "Extract Selection",
                                    description: "Extract the active voxel region as a reusable .svob AssetBlueprint",
                                    disabled: s.voxel_region.is_none(),
                                    onclick: move |_| send(LevelEditorCommand::ExtractBlueprint),
                                }
                                ActionButton {
                                    id: Some("btn-bp-import".to_string()),
                                    label: "Import .svob",
                                    description: "Import a standalone .svob blueprint file into the Asset Browser",
                                    onclick: move |_| {
                                        #[cfg(target_arch = "wasm32")]
                                        {
                                            let cmds = editor_bridge().commands.clone();
                                            ui_shell::file_io::pick_file_bytes(
                                                ".svob",
                                                move |name, bytes| {
                                                    cmds.send(LevelEditorCommand::ImportBlueprintBytes {
                                                        name,
                                                        bytes,
                                                    });
                                                },
                                            );
                                        }
                                    },
                                }
                                ActionButton {
                                    id: Some("btn-bp-spawn-mode".to_string()),
                                    label: if s.blueprint_spawn_as_entity { "Mode: Spawn Entity" } else { "Mode: Stamp World" },
                                    description: "Toggle between stamping blueprints into static world SVO or spawning shared dynamic VoxelVolumeInstance entities",
                                    active: s.blueprint_spawn_as_entity,
                                    onclick: move |_| send(LevelEditorCommand::SetBlueprintSpawnMode(!s.blueprint_spawn_as_entity)),
                                }
                            }
                            if s.selected_is_voxel_volume && !s.selected_volume_sockets.is_empty() {
                                if let Some(sel_bp_id) = s.selected_blueprint_id.clone() {
                                    div { class: "space-y-1 p-1.5 rounded bg-cyan-500/10 border border-cyan-400/25",
                                        p { class: "text-[10px] font-mono text-cyan-200", "Attach Blueprint to Socket:" }
                                        div { class: "flex flex-wrap gap-1",
                                            for (sock_idx, sock_name) in s.selected_volume_sockets.iter().enumerate() {
                                                {
                                                    let bp_id_attach = sel_bp_id.clone();
                                                    let sock_label = sock_name.clone();
                                                    rsx! {
                                                        button {
                                                            key: "{sock_idx}",
                                                            id: "btn-attach-socket-{sock_idx}",
                                                            class: "px-1.5 py-0.5 rounded text-[10px] font-medium bg-cyan-500/20 hover:bg-cyan-500/35 text-cyan-100 border border-cyan-400/35",
                                                            onclick: move |_| send(LevelEditorCommand::AttachBlueprintToSocket {
                                                                socket_index: sock_idx,
                                                                blueprint_id: bp_id_attach.clone(),
                                                            }),
                                                            "+ {sock_label}"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if s.blueprints.is_empty() {
                                p { class: "text-[11px] font-mono text-slate-400",
                                    "No blueprints saved yet"
                                }
                            } else {
                                div { class: "space-y-1",
                                    for bp in s.blueprints.iter() {
                                        {
                                            let bp_id = bp.id.clone();
                                            let bp_id_sel = bp.id.clone();
                                            let bp_id_exp = bp.id.clone();
                                            let bp_id_del = bp.id.clone();
                                            let is_sel = s.selected_blueprint_id.as_deref() == Some(bp.id.as_str());
                                            let row_cls = if is_sel {
                                                "flex items-center justify-between gap-1 px-1.5 py-1 rounded bg-sky-500/20 border border-sky-400/40"
                                            } else {
                                                "flex items-center justify-between gap-1 px-1.5 py-1 rounded bg-white/5 border border-white/10"
                                            };
                                            let dims = bp.dimensions;
                                            let nodes = bp.dag_nodes;
                                            let name = bp.name.clone();
                                            rsx! {
                                                div {
                                                    key: "{bp.id}",
                                                    class: "{row_cls}",
                                                    button {
                                                        class: "text-left flex-1 min-w-0",
                                                        onclick: move |_| send(LevelEditorCommand::SelectBlueprint(bp_id_sel.clone())),
                                                        div { class: "text-[11px] font-medium text-slate-100 truncate", "{name}" }
                                                        div { class: "text-[10px] font-mono text-slate-400",
                                                            "{dims[0]}×{dims[1]}×{dims[2]} · {nodes} DAG"
                                                        }
                                                    }
                                                    button {
                                                        id: "btn-bp-stamp-{bp.id}",
                                                        class: "px-1.5 py-0.5 rounded text-[10px] font-medium bg-emerald-500/20 hover:bg-emerald-500/35 text-emerald-200 border border-emerald-400/30",
                                                        onclick: move |_| {
                                                            if s.blueprint_spawn_as_entity {
                                                                send(LevelEditorCommand::SpawnBlueprintEntity(bp_id.clone()));
                                                            } else {
                                                                send(LevelEditorCommand::StampBlueprint(bp_id.clone()));
                                                            }
                                                        },
                                                        if s.blueprint_spawn_as_entity { "Spawn" } else { "Stamp" }
                                                    }
                                                    button {
                                                        class: "px-1 py-0.5 rounded text-[10px] text-slate-300 hover:text-sky-200",
                                                        title: "Export standalone .svob file",
                                                        onclick: move |_| send(LevelEditorCommand::ExportBlueprintSvob(bp_id_exp.clone())),
                                                        "↓"
                                                    }
                                                    button {
                                                        class: "px-1 py-0.5 rounded text-[10px] text-slate-400 hover:text-rose-300",
                                                        title: "Remove blueprint",
                                                        onclick: move |_| send(LevelEditorCommand::DeleteBlueprint(bp_id_del.clone())),
                                                        "×"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // World Presets
                    TreeSection {
                        label: "World Presets".to_string(),
                        default_open: true,
                        div { class: "flex flex-wrap gap-1.5 pt-1",
                            for (idx, preset_name) in preset_names.iter().enumerate() {
                                ActionButton {
                                    key: "{preset_name}",
                                    label: preset_name.clone(),
                                    description: format!("Replace voxel world with the {preset_name} preset"),
                                    onclick: move |_| send(LevelEditorCommand::ApplyPreset(idx)),
                                }
                            }
                        }
                    }
                }
            }),
            right: Some(rsx! {
                div { class: "space-y-3",
                    PropertyGrid {
                        sections: s.inspector_sections.clone(),
                        on_change: move |edit: InspectorEdit| {
                            send(LevelEditorCommand::ApplyInspectorEdit(edit));
                        },
                    }
                    p { class: "text-[11px] font-mono text-slate-400 border-t border-white/10 pt-2",
                        "{s.status}"
                    }
                }
            }),
            bottom: Some(rsx! {
                LogConsole {
                    entries: s.logs.clone(),
                    on_clear: move |_| send(LevelEditorCommand::ClearLogs),
                }
            }),
            center_overlay: Some(rsx! {
                div {
                    id: "bevy-loading-spinner",
                    class: "w-4 h-4 rounded-full border-2 border-white/50 transition-all duration-300"
                }
            }),
        }
        CommandPalette {
            open: s.palette_open,
            actions: palette_actions(profile),
            on_select: move |id: String| {
                dispatch_palette_action(&id, &bridge.commands);
                send(LevelEditorCommand::SetPaletteOpen(false));
            },
            on_close: move |_| send(LevelEditorCommand::SetPaletteOpen(false)),
        }
    }
}
