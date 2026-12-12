use std::sync::OnceLock;

use bevy::prelude::*;
use diagram_render::{
    DiagramDrawBuffer,
    DiagramRenderPlugin,
};
use dioxus::prelude::*;
use editor_tools::{
    camera_rig::{
        CameraRigMode,
        CameraRigSettings,
        OrthoAxis,
    },
    core::{
        EditorState,
        EditorTool,
    },
    debug_overlay::{
        DebugOverlayState,
        DebugPanel,
    },
    EditorToolsPlugin,
    VoxelUndoStack,
};
use kernel_introspect::{
    CapturedLogLevel,
    FrameMetrics,
    InspectableRegistry,
    InspectorEdit,
    InspectorField,
    InspectorFieldKind,
    InspectorSection,
    InspectorValue,
    KernelIntrospectPlugin,
    LogRingBuffer,
};
use ui_shell::{
    launch_app,
    ui_command_channel,
    ui_state_channel,
    AppShellConfig,
    CommandPalette,
    DockLayout,
    LogConsole,
    LogEntry,
    LogLevel,
    PaletteAction,
    PropertyChange,
    PropertyField,
    PropertyGrid,
    PropertyKind,
    PropertySection,
    PropertyValue,
    ReadOnlyBadge,
    UiCommandSender,
    UiCommands,
    UiState,
    UiStateHandle,
};
use voxel_render::{
    DebugViewMode,
    VoxelRenderPlugin,
    VoxelRenderSettings,
};
use voxel_svo::{
    physics::PhysicsPlugin,
    VoxelWorld,
};

#[derive(Clone, Debug, PartialEq)]
struct LevelEditorSnapshot {
    editor_enabled: bool,
    paint_mode: bool,
    brush_size: u32,
    undo_len: usize,
    redo_len: usize,
    saved_bytes: Option<usize>,
    show_test_gizmo: bool,
    fps: f32,
    status: String,
    inspector_sections: Vec<PropertySection>,
    logs: Vec<LogEntry>,
}

impl Default for LevelEditorSnapshot {
    fn default() -> Self {
        Self {
            editor_enabled: false,
            paint_mode: true,
            brush_size: 2,
            undo_len: 0,
            redo_len: 0,
            saved_bytes: None,
            show_test_gizmo: false,
            fps: 0.0,
            status: "Ready (press E to edit)".to_string(),
            inspector_sections: Vec::new(),
            logs: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
enum LevelEditorCommand {
    ToggleEditMode,
    SetPaintMode(bool),
    AdjustBrush(i32),
    Undo,
    Redo,
    SaveSvo,
    LoadSvo,
    ToggleTestGizmo,
    SetCameraMode(CameraRigMode),
    SetRenderScale(f32),
    ApplyInspectorEdit(InspectorEdit),
    ClearLogs,
}

#[derive(Resource, Default)]
struct SavedSvoSlot {
    bytes: Option<Vec<u8>>,
    status: String,
    show_test_gizmo: bool,
}

struct LevelEditorBridge {
    state: UiStateHandle<LevelEditorSnapshot>,
    commands: UiCommandSender<LevelEditorCommand>,
}

static EDITOR_BRIDGE: OnceLock<LevelEditorBridge> = OnceLock::new();

fn editor_bridge() -> &'static LevelEditorBridge {
    EDITOR_BRIDGE
        .get()
        .expect("LevelEditorBridge initialized before launch_app")
}

fn to_property_section(sec: InspectorSection) -> PropertySection {
    PropertySection {
        id: sec.id,
        title: sec.title,
        default_open: sec.default_open,
        fields: sec
            .fields
            .into_iter()
            .map(|f| PropertyField {
                id: f.id,
                label: f.label,
                kind: match f.kind {
                    InspectorFieldKind::FloatScrubber { min, max, step } => {
                        PropertyKind::FloatScrubber { min, max, step }
                    },
                    InspectorFieldKind::Slider { min, max, step } => {
                        PropertyKind::Slider { min, max, step }
                    },
                    InspectorFieldKind::Toggle => PropertyKind::Toggle,
                    InspectorFieldKind::Select { options } => {
                        PropertyKind::Select { options }
                    },
                    InspectorFieldKind::ColorSwatch => {
                        PropertyKind::ColorSwatch
                    },
                    InspectorFieldKind::ReadOnlyBadge => {
                        PropertyKind::ReadOnlyBadge
                    },
                },
                value: match f.value {
                    InspectorValue::Float(v) => PropertyValue::Float(v),
                    InspectorValue::Int(v) => PropertyValue::Int(v),
                    InspectorValue::Bool(b) => PropertyValue::Bool(b),
                    InspectorValue::Enum(s) => PropertyValue::Enum(s),
                    InspectorValue::Color(c) => PropertyValue::Color(c),
                    InspectorValue::ReadOnly(s) => PropertyValue::ReadOnly(s),
                },
            })
            .collect(),
    }
}

fn from_property_change(change: PropertyChange) -> InspectorEdit {
    InspectorEdit {
        section_id: change.section_id,
        field_id: change.field_id,
        value: match change.value {
            PropertyValue::Float(v) => InspectorValue::Float(v),
            PropertyValue::Int(v) => InspectorValue::Int(v),
            PropertyValue::Bool(b) => InspectorValue::Bool(b),
            PropertyValue::Enum(s) => InspectorValue::Enum(s),
            PropertyValue::Color(c) => InspectorValue::Color(c),
            PropertyValue::ReadOnly(s) => InspectorValue::ReadOnly(s),
        },
    }
}

fn register_level_editor_inspectors(
    mut registry: ResMut<InspectableRegistry>,
    logs: Res<LogRingBuffer>,
) {
    logs.push(
        CapturedLogLevel::Info,
        "level_editor",
        "Workbench initialized (DockLayout + PropertyGrid + CommandPalette + DiagramRender)",
    );

    registry.register_section(
        "camera_rig",
        "Camera Rig",
        true,
        |world| {
            let Some(rig) = world.get_resource::<CameraRigSettings>() else {
                return Vec::new();
            };
            vec![
                InspectorField {
                    id: "mode".into(),
                    label: "Mode".into(),
                    kind: InspectorFieldKind::Select {
                        options: vec![
                            "FreeFly".into(),
                            "FpsCharacter".into(),
                            "OrbitFocus".into(),
                            "Orthographic".into(),
                        ],
                    },
                    value: InspectorValue::Enum(rig.mode.label().into()),
                },
                InspectorField {
                    id: "fov_degrees".into(),
                    label: "FOV (deg)".into(),
                    kind: InspectorFieldKind::Slider {
                        min: 30.0,
                        max: 110.0,
                        step: 1.0,
                    },
                    value: InspectorValue::Float(rig.fov_degrees),
                },
                InspectorField {
                    id: "render_scale".into(),
                    label: "Render Scale".into(),
                    kind: InspectorFieldKind::Select {
                        options: vec![
                            "0.25".into(),
                            "0.50".into(),
                            "0.75".into(),
                            "1.00".into(),
                        ],
                    },
                    value: InspectorValue::Enum(format!(
                        "{:.2}",
                        rig.render_scale
                    )),
                },
                InspectorField {
                    id: "move_speed".into(),
                    label: "Move Speed".into(),
                    kind: InspectorFieldKind::FloatScrubber {
                        min: 1.0,
                        max: 40.0,
                        step: 1.0,
                    },
                    value: InspectorValue::Float(rig.move_speed),
                },
            ]
        },
        |world, field_id, val| {
            let Some(mut rig) = world.get_resource_mut::<CameraRigSettings>()
            else {
                return false;
            };
            match (field_id, val) {
                ("mode", InspectorValue::Enum(s)) => {
                    rig.mode = match s.as_str() {
                        "FpsCharacter" => CameraRigMode::FpsCharacter,
                        "OrbitFocus" => CameraRigMode::OrbitFocus {
                            target: Vec3::new(2048.0, 1028.0, 2060.0),
                            distance: 48.0,
                        },
                        "Orthographic" => CameraRigMode::Orthographic {
                            axis: OrthoAxis::Isometric,
                            scale: 32.0,
                        },
                        _ => CameraRigMode::FreeFly,
                    };
                    true
                },
                ("fov_degrees", InspectorValue::Float(v)) => {
                    rig.fov_degrees = *v;
                    true
                },
                ("render_scale", InspectorValue::Enum(s)) => {
                    if let Ok(scale) = s.parse::<f32>() {
                        rig.render_scale = scale.clamp(0.25, 1.0);
                        true
                    } else {
                        false
                    }
                },
                ("move_speed", InspectorValue::Float(v)) => {
                    rig.move_speed = *v;
                    true
                },
                _ => false,
            }
        },
    );

    registry.register_section(
        "voxel_render",
        "Voxel Render",
        true,
        |world| {
            let Some(rs) = world.get_resource::<VoxelRenderSettings>() else {
                return Vec::new();
            };
            vec![
                InspectorField {
                    id: "shadow_rays".into(),
                    label: "Shadow Rays".into(),
                    kind: InspectorFieldKind::Toggle,
                    value: InspectorValue::Bool(rs.shadow_rays),
                },
                InspectorField {
                    id: "reflection_rays".into(),
                    label: "Reflections".into(),
                    kind: InspectorFieldKind::Toggle,
                    value: InspectorValue::Bool(rs.reflection_rays),
                },
                InspectorField {
                    id: "lod_enabled".into(),
                    label: "LOD Enabled".into(),
                    kind: InspectorFieldKind::Toggle,
                    value: InspectorValue::Bool(rs.lod_enabled),
                },
                InspectorField {
                    id: "lod_threshold".into(),
                    label: "LOD Thresh".into(),
                    kind: InspectorFieldKind::Slider {
                        min: 1.0,
                        max: 32.0,
                        step: 0.5,
                    },
                    value: InspectorValue::Float(rs.lod_threshold),
                },
                InspectorField {
                    id: "split_screen_ratio".into(),
                    label: "Split Screen".into(),
                    kind: InspectorFieldKind::Slider {
                        min: 0.0,
                        max: 1.0,
                        step: 0.05,
                    },
                    value: InspectorValue::Float(rs.split_screen_ratio),
                },
                InspectorField {
                    id: "compact_dag".into(),
                    label: "Compact DAG".into(),
                    kind: InspectorFieldKind::Toggle,
                    value: InspectorValue::Bool(rs.compact_dag),
                },
                InspectorField {
                    id: "debug_view_mode".into(),
                    label: "Debug View".into(),
                    kind: InspectorFieldKind::Select {
                        options: DebugViewMode::ALL
                            .iter()
                            .map(|(name, _)| (*name).to_string())
                            .collect(),
                    },
                    value: InspectorValue::Enum(
                        DebugViewMode::ALL
                            .iter()
                            .find(|(_, v)| *v == rs.debug_view_mode as u32)
                            .map_or("Lit", |(name, _)| *name)
                            .to_string(),
                    ),
                },
            ]
        },
        |world, field_id, val| {
            let Some(mut rs) = world.get_resource_mut::<VoxelRenderSettings>()
            else {
                return false;
            };
            let mut applied = true;
            match (field_id, val) {
                ("shadow_rays", InspectorValue::Bool(b)) => rs.shadow_rays = *b,
                ("reflection_rays", InspectorValue::Bool(b)) => {
                    rs.reflection_rays = *b
                },
                ("lod_enabled", InspectorValue::Bool(b)) => rs.lod_enabled = *b,
                ("lod_threshold", InspectorValue::Float(v)) => {
                    rs.lod_threshold = *v
                },
                ("split_screen_ratio", InspectorValue::Float(v)) => {
                    rs.split_screen_ratio = *v
                },
                ("compact_dag", InspectorValue::Bool(b)) => rs.compact_dag = *b,
                ("debug_view_mode", InspectorValue::Enum(name)) => {
                    if let Some((_, code)) =
                        DebugViewMode::ALL.iter().find(|(n, _)| n == name)
                    {
                        rs.debug_view_mode = DebugViewMode::from_u32(*code);
                    } else {
                        applied = false;
                    }
                },
                _ => applied = false,
            }
            if applied {
                let rs_copy = *rs;
                if let Some(mut dbg) =
                    world.get_resource_mut::<DebugOverlayState>()
                {
                    dbg.shadow_rays = rs_copy.shadow_rays;
                    dbg.reflection_rays = rs_copy.reflection_rays;
                    dbg.lod_enabled = rs_copy.lod_enabled;
                    dbg.lod_threshold = rs_copy.lod_threshold;
                    dbg.debug_view_mode = rs_copy.debug_view_mode as u32;
                }
            }
            applied
        },
    );

    registry.register_section(
        "telemetry",
        "Telemetry",
        false,
        |world| {
            let metrics = world
                .get_resource::<FrameMetrics>()
                .copied()
                .unwrap_or_default();
            let nodes = world
                .get_resource::<VoxelWorld>()
                .map_or(0, |v| v.nodes.len());
            vec![
                InspectorField {
                    id: "fps".into(),
                    label: "FPS".into(),
                    kind: InspectorFieldKind::ReadOnlyBadge,
                    value: InspectorValue::ReadOnly(format!(
                        "{:.1}",
                        metrics.fps
                    )),
                },
                InspectorField {
                    id: "frame_ms".into(),
                    label: "Frame ms".into(),
                    kind: InspectorFieldKind::ReadOnlyBadge,
                    value: InspectorValue::ReadOnly(format!(
                        "{:.2} ms",
                        metrics.frame_ms
                    )),
                },
                InspectorField {
                    id: "entities".into(),
                    label: "Entities".into(),
                    kind: InspectorFieldKind::ReadOnlyBadge,
                    value: InspectorValue::ReadOnly(
                        metrics.entity_count.to_string(),
                    ),
                },
                InspectorField {
                    id: "svo_nodes".into(),
                    label: "SVO Nodes".into(),
                    kind: InspectorFieldKind::ReadOnlyBadge,
                    value: InspectorValue::ReadOnly(nodes.to_string()),
                },
            ]
        },
        |_world, _field_id, _val| false,
    );
}

fn process_editor_hud_commands(world: &mut World) {
    let drained = match world.get_resource::<UiCommands<LevelEditorCommand>>() {
        Some(cmds) => cmds.drain(),
        None => return,
    };
    if drained.is_empty() {
        return;
    }

    for cmd in drained {
        match cmd {
            LevelEditorCommand::ToggleEditMode => {
                let enabled = {
                    let mut editor = world.resource_mut::<EditorState>();
                    editor.enabled = !editor.enabled;
                    editor.enabled
                };
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "editor",
                    if enabled {
                        "Switched to EDIT mode"
                    } else {
                        "Switched to PLAY mode"
                    },
                );
            },
            LevelEditorCommand::SetPaintMode(paint) => {
                world.resource_mut::<EditorState>().active_tool = if paint {
                    EditorTool::Paint
                } else {
                    EditorTool::Carve
                };
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "editor",
                    if paint { "Tool: Paint" } else { "Tool: Carve" },
                );
            },
            LevelEditorCommand::AdjustBrush(delta) => {
                let next = {
                    let mut editor = world.resource_mut::<EditorState>();
                    editor.brush_size =
                        (editor.brush_size as i32 + delta).clamp(1, 8) as u32;
                    editor.brush_size
                };
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "editor",
                    format!("Brush size set to {next}"),
                );
            },
            LevelEditorCommand::Undo => {
                let undone = world.resource_scope(
                    |world, mut undo: Mut<VoxelUndoStack>| {
                        let mut voxel_world =
                            world.resource_mut::<VoxelWorld>();
                        undo.undo(&mut voxel_world)
                    },
                );
                if undone {
                    world.resource_mut::<SavedSvoSlot>().status =
                        "Undid last stroke".to_string();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "undo",
                        "Undid last stroke",
                    );
                }
            },
            LevelEditorCommand::Redo => {
                let redone = world.resource_scope(
                    |world, mut undo: Mut<VoxelUndoStack>| {
                        let mut voxel_world =
                            world.resource_mut::<VoxelWorld>();
                        undo.redo(&mut voxel_world)
                    },
                );
                if redone {
                    world.resource_mut::<SavedSvoSlot>().status =
                        "Redid stroke".to_string();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "undo",
                        "Redid stroke",
                    );
                }
            },
            LevelEditorCommand::SaveSvo => {
                let bytes = world.resource::<VoxelWorld>().to_bytes();
                let kb = bytes.len() as f32 / 1024.0;
                #[cfg(not(target_arch = "wasm32"))]
                let file_note = match std::fs::write("scene.svo", &bytes) {
                    Ok(()) => " + scene.svo",
                    Err(_) => "",
                };
                #[cfg(target_arch = "wasm32")]
                let file_note = "";
                let msg = format!("Saved {:.1} KB{file_note}", kb);
                {
                    let mut slot = world.resource_mut::<SavedSvoSlot>();
                    slot.status = msg.clone();
                    slot.bytes = Some(bytes);
                }
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "svo_io",
                    msg,
                );
            },
            LevelEditorCommand::LoadSvo => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let needs_disk =
                        world.resource::<SavedSvoSlot>().bytes.is_none();
                    if needs_disk {
                        if let Ok(disk) = std::fs::read("scene.svo") {
                            world.resource_mut::<SavedSvoSlot>().bytes =
                                Some(disk);
                        }
                    }
                }
                let maybe_bytes =
                    world.resource::<SavedSvoSlot>().bytes.clone();
                if let Some(bytes) = maybe_bytes {
                    match VoxelWorld::from_bytes(&bytes) {
                        Ok(loaded) => {
                            let node_count = loaded.nodes.len();
                            *world.resource_mut::<VoxelWorld>() = loaded;
                            world.resource_mut::<VoxelUndoStack>().clear();
                            let msg = format!("Loaded {node_count} nodes");
                            world.resource_mut::<SavedSvoSlot>().status =
                                msg.clone();
                            world.resource::<LogRingBuffer>().push(
                                CapturedLogLevel::Info,
                                "svo_io",
                                msg,
                            );
                        },
                        Err(e) => {
                            let msg = format!("Load error: {e}");
                            world.resource_mut::<SavedSvoSlot>().status =
                                msg.clone();
                            world.resource::<LogRingBuffer>().push(
                                CapturedLogLevel::Error,
                                "svo_io",
                                msg,
                            );
                        },
                    }
                } else {
                    world.resource_mut::<SavedSvoSlot>().status =
                        "No saved .svo snapshot yet".to_string();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Warn,
                        "svo_io",
                        "No saved .svo snapshot yet",
                    );
                }
            },
            LevelEditorCommand::ToggleTestGizmo => {
                let show = {
                    let mut slot = world.resource_mut::<SavedSvoSlot>();
                    slot.show_test_gizmo = !slot.show_test_gizmo;
                    slot.show_test_gizmo
                };
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "diagram",
                    if show {
                        "Enabled depth-tested AABB + X-ray 3-axis gizmo"
                    } else {
                        "Disabled test gizmo"
                    },
                );
            },
            LevelEditorCommand::SetCameraMode(mode) => {
                world.resource_mut::<CameraRigSettings>().mode = mode;
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "camera",
                    format!("Camera mode -> {}", mode.label()),
                );
            },
            LevelEditorCommand::SetRenderScale(scale) => {
                let clamped = scale.clamp(0.25, 1.0);
                world.resource_mut::<CameraRigSettings>().render_scale =
                    clamped;
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "render",
                    format!("Render scale -> {clamped:.2}x"),
                );
            },
            LevelEditorCommand::ApplyInspectorEdit(edit) => {
                let applied = world.resource_scope(
                    |world, registry: Mut<InspectableRegistry>| {
                        registry.apply_edit(world, &edit)
                    },
                );
                if applied {
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "inspector",
                        format!(
                            "Updated {}.{}",
                            edit.section_id, edit.field_id
                        ),
                    );
                }
            },
            LevelEditorCommand::ClearLogs => {
                world.resource::<LogRingBuffer>().clear();
            },
        }
    }
}

fn draw_test_diagram_gizmo(
    slot: Res<SavedSvoSlot>,
    mut diagram: ResMut<DiagramDrawBuffer>,
) {
    if !slot.show_test_gizmo {
        return;
    }
    let origin = Vec3::new(2048.0, 1028.0, 2065.0);
    // Depth-tested AABB (partially occluded by voxel floor/structures)
    diagram.aabb(
        origin + Vec3::new(-8.0, -6.0, -8.0),
        origin + Vec3::new(8.0, 8.0, 8.0),
        LinearRgba::new(0.2, 0.9, 1.0, 0.95),
        false,
    );
    // X-ray 3-axis gizmo + reference ring (always on top of voxel geometry)
    diagram.axes_gizmo(origin, 10.0, true);
    diagram.circle(
        origin,
        Vec3::Y,
        6.0,
        24,
        LinearRgba::new(1.0, 0.85, 0.2, 0.9),
        true,
    );
}

fn sync_editor_hud_state(world: &World) {
    let editor = world.resource::<EditorState>();
    let undo = world.resource::<VoxelUndoStack>();
    let slot = world.resource::<SavedSvoSlot>();
    let metrics = world.resource::<FrameMetrics>();
    let registry = world.resource::<InspectableRegistry>();
    let log_ring = world.resource::<LogRingBuffer>();
    let state = world.resource::<UiState<LevelEditorSnapshot>>();

    let inspector_sections = registry
        .snapshot(world)
        .into_iter()
        .map(to_property_section)
        .collect();
    let logs = log_ring
        .snapshot()
        .into_iter()
        .map(|r| LogEntry {
            level: match r.level {
                CapturedLogLevel::Info => LogLevel::Info,
                CapturedLogLevel::Warn => LogLevel::Warn,
                CapturedLogLevel::Error => LogLevel::Error,
            },
            target: r.target,
            message: r.message,
            timestamp: r.timestamp,
        })
        .collect();

    let next = LevelEditorSnapshot {
        editor_enabled: editor.enabled,
        paint_mode: editor.active_tool == EditorTool::Paint,
        brush_size: editor.brush_size,
        undo_len: undo.undo_len(),
        redo_len: undo.redo_len(),
        saved_bytes: slot.bytes.as_ref().map(Vec::len),
        show_test_gizmo: slot.show_test_gizmo,
        fps: (metrics.fps * 10.0).round() / 10.0,
        status: if slot.status.is_empty() {
            "Ready (press E to edit)".to_string()
        } else {
            slot.status.clone()
        },
        inspector_sections,
        logs,
    };
    let prev = editor_bridge().state.snapshot();
    if prev != next {
        state.set(next);
    }
}

fn palette_actions() -> Vec<PaletteAction> {
    vec![
        PaletteAction {
            id: "toggle-edit".into(),
            label: "Toggle Edit / Play Mode".into(),
            category: "Editor".into(),
            shortcut: Some("E".into()),
        },
        PaletteAction {
            id: "tool-paint".into(),
            label: "Select Paint Brush".into(),
            category: "Editor".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "tool-carve".into(),
            label: "Select Carve Brush".into(),
            category: "Editor".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "undo".into(),
            label: "Undo Last Voxel Stroke".into(),
            category: "Edit".into(),
            shortcut: Some("Ctrl+Z".into()),
        },
        PaletteAction {
            id: "redo".into(),
            label: "Redo Voxel Stroke".into(),
            category: "Edit".into(),
            shortcut: Some("Ctrl+Y".into()),
        },
        PaletteAction {
            id: "cam-freefly".into(),
            label: "Camera: Free-Fly".into(),
            category: "Camera".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "cam-fps".into(),
            label: "Camera: FPS Character".into(),
            category: "Camera".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "cam-orbit".into(),
            label: "Camera: Orbit Focus".into(),
            category: "Camera".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "cam-ortho".into(),
            label: "Camera: Orthographic Isometric".into(),
            category: "Camera".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "scale-050".into(),
            label: "Render Scale: 0.50x".into(),
            category: "Render".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "scale-100".into(),
            label: "Render Scale: 1.00x".into(),
            category: "Render".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "toggle-gizmo".into(),
            label: "Toggle Test AABB + X-Ray Gizmo".into(),
            category: "Debug".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "save-svo".into(),
            label: "Save Scene (.svo)".into(),
            category: "File".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "load-svo".into(),
            label: "Load Scene (.svo)".into(),
            category: "File".into(),
            shortcut: None,
        },
    ]
}

fn dispatch_palette_action(
    id: &str,
    sender: &UiCommandSender<LevelEditorCommand>,
) {
    match id {
        "toggle-edit" => sender.send(LevelEditorCommand::ToggleEditMode),
        "tool-paint" => sender.send(LevelEditorCommand::SetPaintMode(true)),
        "tool-carve" => sender.send(LevelEditorCommand::SetPaintMode(false)),
        "undo" => sender.send(LevelEditorCommand::Undo),
        "redo" => sender.send(LevelEditorCommand::Redo),
        "cam-freefly" => {
            sender.send(LevelEditorCommand::SetCameraMode(CameraRigMode::FreeFly))
        },
        "cam-fps" => sender.send(LevelEditorCommand::SetCameraMode(
            CameraRigMode::FpsCharacter,
        )),
        "cam-orbit" => sender.send(LevelEditorCommand::SetCameraMode(
            CameraRigMode::OrbitFocus {
                target: Vec3::new(2048.0, 1028.0, 2060.0),
                distance: 48.0,
            },
        )),
        "cam-ortho" => sender.send(LevelEditorCommand::SetCameraMode(
            CameraRigMode::Orthographic {
                axis: OrthoAxis::Isometric,
                scale: 32.0,
            },
        )),
        "scale-050" => sender.send(LevelEditorCommand::SetRenderScale(0.5)),
        "scale-100" => sender.send(LevelEditorCommand::SetRenderScale(1.0)),
        "toggle-gizmo" => sender.send(LevelEditorCommand::ToggleTestGizmo),
        "save-svo" => sender.send(LevelEditorCommand::SaveSvo),
        "load-svo" => sender.send(LevelEditorCommand::LoadSvo),
        _ => {},
    }
}

#[component]
fn sandbox_root_ui() -> Element {
    let bridge = editor_bridge();
    let mut snap = use_signal(|| bridge.state.snapshot());
    let mut palette_open = use_signal(|| false);

    use_future(move || async move {
        let mut last_ver = bridge.state.version();
        loop {
            futures_timer::Delay::new(std::time::Duration::from_millis(100))
                .await;
            let ver = bridge.state.version();
            if ver != last_ver {
                last_ver = ver;
                snap.set(bridge.state.snapshot());
            }
        }
    });

    let s = snap();
    let send = |cmd: LevelEditorCommand| {
        bridge.commands.send(cmd);
    };

    rsx! {
        DockLayout {
            left_title: "Scene & Debug".to_string(),
            right_title: "Inspector".to_string(),
            bottom_title: "Console".to_string(),
            default_left_open: true,
            default_right_open: true,
            default_bottom_open: false,
            toolbar: Some(rsx! {
                div { class: "flex items-center gap-2 text-xs font-mono",
                    span { class: "font-bold text-slate-100 mr-1", "Level Editor" }
                    button {
                        id: "btn-toggle-mode",
                        class: if s.editor_enabled {
                            "px-2 py-0.5 rounded bg-emerald-500/40 border border-emerald-400/60"
                        } else {
                            "px-2 py-0.5 rounded bg-white/10 border border-white/20"
                        },
                        onclick: move |_| send(LevelEditorCommand::ToggleEditMode),
                        if s.editor_enabled { "EDIT" } else { "PLAY" }
                    }
                    button {
                        class: if s.paint_mode {
                            "px-2 py-0.5 rounded bg-sky-500/40 border border-sky-400/60"
                        } else {
                            "px-2 py-0.5 rounded bg-white/10 border border-white/20"
                        },
                        onclick: move |_| send(LevelEditorCommand::SetPaintMode(true)),
                        "Paint"
                    }
                    button {
                        class: if !s.paint_mode {
                            "px-2 py-0.5 rounded bg-rose-500/40 border border-rose-400/60"
                        } else {
                            "px-2 py-0.5 rounded bg-white/10 border border-white/20"
                        },
                        onclick: move |_| send(LevelEditorCommand::SetPaintMode(false)),
                        "Carve"
                    }
                    span { class: "text-slate-300 ml-1", "Brush:{s.brush_size}" }
                    button {
                        class: "px-1.5 py-0.5 rounded bg-white/10",
                        onclick: move |_| send(LevelEditorCommand::AdjustBrush(-1)),
                        "-"
                    }
                    button {
                        class: "px-1.5 py-0.5 rounded bg-white/10",
                        onclick: move |_| send(LevelEditorCommand::AdjustBrush(1)),
                        "+"
                    }
                    button {
                        class: "px-2 py-0.5 rounded bg-white/10 disabled:opacity-40",
                        disabled: s.undo_len == 0,
                        onclick: move |_| send(LevelEditorCommand::Undo),
                        "Undo({s.undo_len})"
                    }
                    button {
                        class: "px-2 py-0.5 rounded bg-white/10 disabled:opacity-40",
                        disabled: s.redo_len == 0,
                        onclick: move |_| send(LevelEditorCommand::Redo),
                        "Redo({s.redo_len})"
                    }
                }
                div { class: "flex items-center gap-2 text-xs font-mono",
                    button {
                        id: "btn-toggle-gizmo",
                        class: if s.show_test_gizmo {
                            "px-2 py-0.5 rounded bg-cyan-500/40 border border-cyan-400/60"
                        } else {
                            "px-2 py-0.5 rounded bg-white/10 border border-white/20"
                        },
                        onclick: move |_| send(LevelEditorCommand::ToggleTestGizmo),
                        "Gizmo"
                    }
                    button {
                        class: "px-2 py-0.5 rounded bg-indigo-500/30 border border-indigo-400/50",
                        onclick: move |_| send(LevelEditorCommand::SaveSvo),
                        "Save .svo"
                    }
                    button {
                        class: "px-2 py-0.5 rounded bg-amber-500/30 border border-amber-400/50",
                        onclick: move |_| send(LevelEditorCommand::LoadSvo),
                        "Load .svo"
                    }
                    button {
                        id: "btn-open-palette",
                        class: "px-2 py-0.5 rounded bg-sky-500/30 border border-sky-400/50 text-sky-100",
                        onclick: move |_| palette_open.set(true),
                        "Commands"
                    }
                    ReadOnlyBadge { text: format!("{:.0} FPS", s.fps) }
                }
            }),
            left: Some(rsx! {
                DebugPanel {}
            }),
            right: Some(rsx! {
                div { class: "space-y-3",
                    PropertyGrid {
                        sections: s.inspector_sections.clone(),
                        on_change: move |change: PropertyChange| {
                            send(LevelEditorCommand::ApplyInspectorEdit(
                                from_property_change(change),
                            ));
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
            open: *palette_open.read(),
            actions: palette_actions(),
            on_select: move |id: String| {
                dispatch_palette_action(&id, &bridge.commands);
                palette_open.set(false);
            },
            on_close: move |_| palette_open.set(false),
        }
    }
}

pub fn run() {
    editor_tools::register_world_presets([
        (
            "Default Scene",
            super::bootstrap::paint_default_scene
                as fn(&mut bevy::prelude::World),
        ),
        (
            "Terrain",
            super::presets::paint_terrain as fn(&mut bevy::prelude::World),
        ),
        (
            "Flat",
            super::presets::paint_flat as fn(&mut bevy::prelude::World),
        ),
        (
            "Caves",
            super::presets::paint_caves as fn(&mut bevy::prelude::World),
        ),
        (
            "Empty",
            super::presets::paint_empty as fn(&mut bevy::prelude::World),
        ),
    ]);

    let (ui_state, state_handle) =
        ui_state_channel(LevelEditorSnapshot::default());
    let (ui_commands, cmd_sender) = ui_command_channel::<LevelEditorCommand>();
    let _ = EDITOR_BRIDGE.set(LevelEditorBridge {
        state: state_handle,
        commands: cmd_sender,
    });

    let config = AppShellConfig {
        title: "Context Editor — Level Editor & Graphics Debugger".to_string(),
        ..Default::default()
    };

    launch_app(config, sandbox_root_ui, |app| {
        app.insert_resource(VoxelWorld::new(12));
        app.insert_resource(ui_state);
        app.insert_resource(ui_commands);
        app.init_resource::<SavedSvoSlot>();
        app.add_plugins((
            VoxelRenderPlugin,
            DiagramRenderPlugin,
            KernelIntrospectPlugin,
            PhysicsPlugin,
            EditorToolsPlugin,
            super::bootstrap::BootstrapPlugin,
        ));
        app.add_systems(Startup, register_level_editor_inspectors);
        app.add_systems(
            Update,
            (
                process_editor_hud_commands,
                draw_test_diagram_gizmo,
                sync_editor_hud_state,
            )
                .chain(),
        );
    });
}
