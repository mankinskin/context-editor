use std::sync::OnceLock;

use bevy::prelude::*;
use diagram_render::{
    DiagramDrawBuffer,
    DiagramRenderPlugin,
};
use dioxus::prelude::*;
use editor_tools::{
    apply_registered_preset,
    camera_rig::{
        CameraModeKind,
        CameraRigSettings,
    },
    core::{
        EditorState,
        EditorTool,
    },
    world_preset_names,
    EditorToolAction,
    EditorToolsPlugin,
    LevelEditorAction,
    VoxelUndoStack,
    LEVEL_EDITOR_CAPTURE_CHAIN,
    PROFILE_EDIT_FREEFLY,
    PROFILE_EDIT_ORBIT,
    PROFILE_EDIT_ORTHO,
    PROFILE_MODAL_UI,
    PROFILE_PLAY_FPS,
};
use kernel_input::{
    ActionState,
    ActiveProfile,
    AppAction,
    GlobalAction,
    KernelInputPlugin,
    KeymapProfile,
};
use kernel_introspect::{
    AppIntrospectExt,
    CapturedLogLevel,
    FrameMetrics,
    Inspectable,
    InspectableRegistry,
    InspectorEdit,
    InspectorField,
    InspectorFieldKind,
    InspectorSection,
    InspectorValue,
    KernelIntrospectPlugin,
    LogRingBuffer,
    SelectedEntities,
    UiSceneSpec,
    UiSlotSpec,
};
use ui_shell::{
    launch_app,
    ui_command_channel,
    ui_state_channel,
    ActionButton,
    AppShellConfig,
    CommandPalette,
    DockLayout,
    HudOverlayLayout,
    LogConsole,
    LogEntry,
    LogLevel,
    PaletteAction,
    PropertyGrid,
    ReadOnlyBadge,
    TreeSection,
    UiCommandSender,
    UiCommands,
    UiState,
    UiStateHandle,
};
use voxel_render::{
    VoxelRenderPlugin,
    VoxelRenderSettings,
};
use voxel_svo::{
    physics::PhysicsPlugin,
    VoxelWorld,
};

// ---------------------------------------------------------------------------
// Compile-Time Validated UI Scenes (Zero Accidental Duplicate Controls)
// ---------------------------------------------------------------------------

const LEVEL_EDITOR_EDIT_SCENE: UiSceneSpec = UiSceneSpec {
    scene_id: "level_editor_edit",
    slots: &[
        // Promoted top-toolbar control (Mode toggle):
        UiSlotSpec::fields("toolbar", &[EditorState::FIELD_ENABLED]),
        // Right-hand Inspector owns all remaining EditorState fields + all global parameter structs:
        UiSlotSpec::section_except(
            "right_inspector",
            EditorState::SCHEMA,
            &[EditorState::FIELD_ENABLED],
        ),
        UiSlotSpec::section("right_inspector", VoxelRenderSettings::SCHEMA),
        UiSlotSpec::section("right_inspector", CameraRigSettings::SCHEMA),
        UiSlotSpec::section("right_inspector", FrameMetrics::SCHEMA),
        // Explicit read-only telemetry mirror in Left panel header:
        UiSlotSpec::duplicate_fields(
            "left_badges",
            &[FrameMetrics::FIELD_FPS, FrameMetrics::FIELD_SVO_NODE_COUNT],
        ),
    ],
};

const LEVEL_EDITOR_PLAY_SCENE: UiSceneSpec = UiSceneSpec {
    scene_id: "level_editor_play",
    slots: &[UiSlotSpec::fields(
        "hud_top_left",
        &[FrameMetrics::FIELD_FPS, FrameMetrics::FIELD_FRAME_MS],
    )],
};

const _: () = {
    LEVEL_EDITOR_EDIT_SCENE.validate();
    LEVEL_EDITOR_PLAY_SCENE.validate();
};

// ---------------------------------------------------------------------------
// Bridge State & Commands
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct SceneEntityEntry {
    bits: u64,
    name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct TelemetrySnapshot {
    fps: f32,
    frame_ms: f32,
    svo_nodes: usize,
    left_badges: Vec<InspectorField>,
    play_hud_fields: Vec<InspectorField>,
}

#[derive(Clone, Debug, PartialEq)]
struct LevelEditorSnapshot {
    editor_enabled: bool,
    camera_mode: CameraModeKind,
    undo_len: usize,
    redo_len: usize,
    show_test_gizmo: bool,
    palette_open: bool,
    status: String,
    scene_entities: Vec<SceneEntityEntry>,
    selected_entity_bits: Option<u64>,
    inspector_sections: Vec<InspectorSection>,
    logs: Vec<LogEntry>,
}

impl Default for LevelEditorSnapshot {
    fn default() -> Self {
        Self {
            editor_enabled: true,
            camera_mode: CameraModeKind::FreeFly,
            undo_len: 0,
            redo_len: 0,
            show_test_gizmo: false,
            palette_open: false,
            status: "EDIT mode (Tab: Play · RMB: Look · Ctrl+K: Commands)"
                .to_string(),
            scene_entities: Vec::new(),
            selected_entity_bits: None,
            inspector_sections: Vec::new(),
            logs: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
enum LevelEditorCommand {
    ToggleEditMode,
    SetPaintMode(bool),
    Undo,
    Redo,
    SaveSvo,
    LoadSvo,
    ToggleTestGizmo,
    SetCameraMode(CameraModeKind),
    SetRenderScale(f32),
    ApplyInspectorEdit(InspectorEdit),
    SelectEntity(Option<u64>),
    ApplyPreset(usize),
    SetPaletteOpen(bool),
    ClearLogs,
}

#[derive(Resource, Default)]
struct SavedSvoSlot {
    bytes: Option<Vec<u8>>,
    status: String,
    show_test_gizmo: bool,
    palette_open: bool,
}

#[derive(Resource)]
struct EditModeCameraMemory {
    last_edit_mode: CameraModeKind,
    was_editor_enabled: bool,
}

impl Default for EditModeCameraMemory {
    fn default() -> Self {
        Self {
            last_edit_mode: CameraModeKind::FreeFly,
            was_editor_enabled: true,
        }
    }
}

#[derive(Resource)]
struct TelemetryThrottle {
    timer: Timer,
}

impl Default for TelemetryThrottle {
    fn default() -> Self {
        Self {
            timer: Timer::from_seconds(0.2, TimerMode::Repeating),
        }
    }
}

struct LevelEditorBridge {
    state: UiStateHandle<LevelEditorSnapshot>,
    telemetry: UiStateHandle<TelemetrySnapshot>,
    commands: UiCommandSender<LevelEditorCommand>,
}

static EDITOR_BRIDGE: OnceLock<LevelEditorBridge> = OnceLock::new();

fn editor_bridge() -> &'static LevelEditorBridge {
    EDITOR_BRIDGE
        .get()
        .expect("LevelEditorBridge initialized before launch_app")
}

fn active_static_profile(
    editor_enabled: bool,
    camera_mode: CameraModeKind,
    palette_open: bool,
) -> &'static KeymapProfile<LevelEditorAction> {
    if palette_open {
        &PROFILE_MODAL_UI
    } else if !editor_enabled {
        &PROFILE_PLAY_FPS
    } else {
        match camera_mode {
            CameraModeKind::OrbitFocus => &PROFILE_EDIT_ORBIT,
            CameraModeKind::Orthographic => &PROFILE_EDIT_ORTHO,
            CameraModeKind::FreeFly | CameraModeKind::FpsCharacter => {
                &PROFILE_EDIT_FREEFLY
            },
        }
    }
}

fn register_foreign_component_inspectors(
    mut registry: ResMut<InspectableRegistry>,
    logs: Res<LogRingBuffer>,
) {
    logs.push(
        CapturedLogLevel::Info,
        "level_editor",
        "Workbench initialized (Compile-time UiSceneSpec + kernel-input + DockLayout/HudOverlayLayout)",
    );

    // Foreign Bevy component adapter: Transform (for selected entity)
    registry.register_section(
        "selected_transform",
        "Selected Transform",
        true,
        |world| {
            let Some(entity) = world
                .get_resource::<SelectedEntities>()
                .and_then(SelectedEntities::primary)
            else {
                return Vec::new();
            };
            let Some(tf) = world.get::<Transform>(entity) else {
                return Vec::new();
            };
            vec![
                InspectorField {
                    id: "translation".into(),
                    label: "Position".into(),
                    tooltip: "World-space XYZ translation of the selected entity."
                        .into(),
                    kind: InspectorFieldKind::Vec3 { step: 0.5 },
                    value: InspectorValue::Vec3([
                        tf.translation.x,
                        tf.translation.y,
                        tf.translation.z,
                    ]),
                },
                InspectorField {
                    id: "scale".into(),
                    label: "Scale".into(),
                    tooltip: "Local XYZ scale multiplier of the selected entity."
                        .into(),
                    kind: InspectorFieldKind::Vec3 { step: 0.1 },
                    value: InspectorValue::Vec3([
                        tf.scale.x, tf.scale.y, tf.scale.z,
                    ]),
                },
            ]
        },
        |world, field_id, value| {
            let Some(entity) = world
                .get_resource::<SelectedEntities>()
                .and_then(SelectedEntities::primary)
            else {
                return false;
            };
            let Some(mut tf) = world.get_mut::<Transform>(entity) else {
                return false;
            };
            match (field_id, value) {
                ("translation", InspectorValue::Vec3([x, y, z])) => {
                    tf.translation = Vec3::new(*x, *y, *z);
                    true
                },
                ("scale", InspectorValue::Vec3([x, y, z])) => {
                    tf.scale = Vec3::new(x.max(0.01), y.max(0.01), z.max(0.01));
                    true
                },
                _ => false,
            }
        },
    );

    // Foreign Bevy component adapter: DirectionalLight (for selected entity)
    registry.register_section(
        "selected_directional_light",
        "Directional Light",
        true,
        |world| {
            let Some(entity) = world
                .get_resource::<SelectedEntities>()
                .and_then(SelectedEntities::primary)
            else {
                return Vec::new();
            };
            let Some(light) = world.get::<DirectionalLight>(entity) else {
                return Vec::new();
            };
            vec![
                InspectorField {
                    id: "illuminance".into(),
                    label: "Illuminance".into(),
                    tooltip: "Directional sun illuminance in lux.".into(),
                    kind: InspectorFieldKind::FloatScrubber {
                        min: 0.0,
                        max: 100_000.0,
                        step: 500.0,
                    },
                    value: InspectorValue::Float(light.illuminance),
                },
                InspectorField {
                    id: "shadows_enabled".into(),
                    label: "Shadows".into(),
                    tooltip: "Enable shadow map casting for this directional light."
                        .into(),
                    kind: InspectorFieldKind::Toggle,
                    value: InspectorValue::Bool(light.shadows_enabled),
                },
            ]
        },
        |world, field_id, value| {
            let Some(entity) = world
                .get_resource::<SelectedEntities>()
                .and_then(SelectedEntities::primary)
            else {
                return false;
            };
            let Some(mut light) = world.get_mut::<DirectionalLight>(entity)
            else {
                return false;
            };
            match (field_id, value) {
                ("illuminance", InspectorValue::Float(v)) => {
                    light.illuminance = *v;
                    true
                },
                ("shadows_enabled", InspectorValue::Bool(b)) => {
                    light.shadows_enabled = *b;
                    true
                },
                _ => false,
            }
        },
    );
}

fn sync_active_input_profile(
    global_actions: Res<ActionState<GlobalAction>>,
    editor: Res<EditorState>,
    mut rig: ResMut<CameraRigSettings>,
    mut slot: ResMut<SavedSvoSlot>,
    mut cam_mem: ResMut<EditModeCameraMemory>,
    mut active_profile: ResMut<ActiveProfile<LevelEditorAction>>,
) {
    if global_actions.just_pressed(GlobalAction::OpenCommandPalette) {
        slot.palette_open = !slot.palette_open;
    } else if global_actions.just_pressed(GlobalAction::CloseModal)
        && slot.palette_open
    {
        slot.palette_open = false;
    }

    // Switching EDIT <-> PLAY automatically switches between FPS Character and
    // the remembered EDIT camera mode (FreeFly / Orbit / Ortho).
    if editor.enabled != cam_mem.was_editor_enabled {
        if editor.enabled {
            rig.mode = cam_mem.last_edit_mode;
            slot.status =
                "EDIT mode (Tab: Play · RMB: Look · Ctrl+K: Commands)".into();
        } else {
            if rig.mode != CameraModeKind::FpsCharacter {
                cam_mem.last_edit_mode = rig.mode;
            }
            rig.mode = CameraModeKind::FpsCharacter;
            slot.status =
                "PLAY mode (LMB: Lock Look · WASD: Move · Tab: Edit)".into();
        }
        cam_mem.was_editor_enabled = editor.enabled;
    } else if editor.enabled && rig.mode != CameraModeKind::FpsCharacter {
        cam_mem.last_edit_mode = rig.mode;
    }

    let desired =
        active_static_profile(editor.enabled, rig.mode, slot.palette_open);
    active_profile.set_static(desired);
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
                world.resource_mut::<VoxelRenderSettings>().render_scale =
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
            LevelEditorCommand::SelectEntity(maybe_bits) => {
                let valid_entity = maybe_bits
                    .map(Entity::from_bits)
                    .filter(|&e| world.get_entity(e).is_ok());
                let mut selected = world.resource_mut::<SelectedEntities>();
                selected.clear_entities();
                if let Some(entity) = valid_entity {
                    selected.select_single(entity);
                }
            },
            LevelEditorCommand::ApplyPreset(index) => {
                if let Some(name) = world_preset_names().get(index).cloned() {
                    apply_registered_preset(index as u32, world);
                    world.resource_mut::<VoxelUndoStack>().clear();
                    let msg = format!("Loaded preset: {name}");
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "preset",
                        msg,
                    );
                }
            },
            LevelEditorCommand::SetPaletteOpen(open) => {
                world.resource_mut::<SavedSvoSlot>().palette_open = open;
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

fn sync_editor_hud_state(world: &mut World) {
    // Keep FrameMetrics::svo_node_count synced with VoxelWorld.
    let node_count = world
        .get_resource::<VoxelWorld>()
        .map_or(0, |v| v.nodes.len());
    if let Some(mut metrics) = world.get_resource_mut::<FrameMetrics>() {
        metrics.svo_node_count = node_count;
    }

    // Throttle high-frequency telemetry (FPS / frame_ms / FrameMetrics) to ~5 Hz
    // so Dioxus never re-renders PropertyGrid dropdowns/sliders at 60 FPS.
    let dt = world
        .get_resource::<Time>()
        .map(|t| t.delta())
        .unwrap_or_default();
    let telemetry_tick = world
        .resource_mut::<TelemetryThrottle>()
        .timer
        .tick(dt)
        .just_finished();

    if telemetry_tick {
        let metrics = *world.resource::<FrameMetrics>();
        let registry = world.resource::<InspectableRegistry>();
        let left_badges: Vec<InspectorField> = registry
            .snapshot_for_slot(world, &LEVEL_EDITOR_EDIT_SCENE, "left_badges")
            .into_iter()
            .flat_map(|s| s.fields)
            .collect();
        let play_hud_fields: Vec<InspectorField> = registry
            .snapshot_for_slot(world, &LEVEL_EDITOR_PLAY_SCENE, "hud_top_left")
            .into_iter()
            .flat_map(|s| s.fields)
            .collect();

        let next_tel = TelemetrySnapshot {
            fps: (metrics.fps * 10.0).round() / 10.0,
            frame_ms: (metrics.frame_ms * 100.0).round() / 100.0,
            svo_nodes: node_count,
            left_badges,
            play_hud_fields,
        };
        if editor_bridge().telemetry.snapshot() != next_tel {
            world
                .resource::<UiState<TelemetrySnapshot>>()
                .set(next_tel);
        }
    }

    // Collect named scene entities for the Left Scene Tree.
    let mut scene_entities = {
        let mut q = world.query::<(Entity, &Name)>();
        q.iter(world)
            .map(|(e, name)| SceneEntityEntry {
                bits: e.to_bits(),
                name: name.as_str().to_string(),
            })
            .collect::<Vec<_>>()
    };
    scene_entities.sort_by(|a, b| a.name.cmp(&b.name));

    let editor = world.resource::<EditorState>();
    let rig = world.resource::<CameraRigSettings>();
    let undo = world.resource::<VoxelUndoStack>();
    let slot = world.resource::<SavedSvoSlot>();
    let selected = world.resource::<SelectedEntities>();
    let registry = world.resource::<InspectableRegistry>();
    let log_ring = world.resource::<LogRingBuffer>();

    let mut inspector_sections = registry.snapshot_for_slot(
        world,
        &LEVEL_EDITOR_EDIT_SCENE,
        "right_inspector",
    );

    // Avoid 60 FPS PropertyGrid churn from FrameMetrics: keep previous
    // FrameMetrics values between 200ms telemetry ticks.
    if !telemetry_tick {
        let prev_snap = editor_bridge().state.snapshot();
        if let Some(prev_fm) = prev_snap
            .inspector_sections
            .iter()
            .find(|s| s.id == FrameMetrics::SCHEMA.id)
        {
            if let Some(cur_fm) = inspector_sections
                .iter_mut()
                .find(|s| s.id == FrameMetrics::SCHEMA.id)
            {
                cur_fm.fields = prev_fm.fields.clone();
            }
        }
    }

    // Append selected entity foreign component sections (Transform / DirectionalLight).
    for extra_id in ["selected_transform", "selected_directional_light"] {
        if let Some(sec) = registry
            .snapshot(world)
            .into_iter()
            .find(|s| s.id == extra_id)
        {
            inspector_sections.push(sec);
        }
    }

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
        camera_mode: rig.mode,
        undo_len: undo.undo_len(),
        redo_len: undo.redo_len(),
        show_test_gizmo: slot.show_test_gizmo,
        palette_open: slot.palette_open,
        status: if slot.status.is_empty() {
            "EDIT mode (Tab: Play · RMB: Look · Ctrl+K: Commands)".to_string()
        } else {
            slot.status.clone()
        },
        scene_entities,
        selected_entity_bits: selected.primary().map(Entity::to_bits),
        inspector_sections,
        logs,
    };

    if editor_bridge().state.snapshot() != next {
        world.resource::<UiState<LevelEditorSnapshot>>().set(next);
    }
}

fn palette_actions(
    profile: &KeymapProfile<LevelEditorAction>
) -> Vec<PaletteAction> {
    let from_action = |id: &str, category: &str, action: LevelEditorAction| {
        let meta = action.meta();
        PaletteAction {
            id: id.into(),
            label: meta.label.into(),
            description: Some(meta.description.into()),
            category: category.into(),
            shortcut: profile.shortcut_label(action),
        }
    };
    vec![
        from_action(
            "toggle-edit",
            "Editor",
            LevelEditorAction::Global(GlobalAction::ToggleMode),
        ),
        from_action(
            "tool-paint",
            "Editor",
            LevelEditorAction::Editor(EditorToolAction::ToolPaint),
        ),
        from_action(
            "tool-carve",
            "Editor",
            LevelEditorAction::Editor(EditorToolAction::ToolCarve),
        ),
        from_action(
            "undo",
            "Edit",
            LevelEditorAction::Global(GlobalAction::Undo),
        ),
        from_action(
            "redo",
            "Edit",
            LevelEditorAction::Global(GlobalAction::Redo),
        ),
        PaletteAction {
            id: "cam-freefly".into(),
            label: "Camera: Free-Fly".into(),
            description: Some("Unconstrained 6-DoF fly camera (WASD + Q/E + RMB)".into()),
            category: "Camera".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "cam-fps".into(),
            label: "Camera: FPS Character".into(),
            description: Some("Physics-grounded first-person character controller".into()),
            category: "Camera".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "cam-orbit".into(),
            label: "Camera: Orbit Focus".into(),
            description: Some("Spherical orbit camera around focus target".into()),
            category: "Camera".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "cam-ortho".into(),
            label: "Camera: Orthographic Isometric".into(),
            description: Some("Orthographic projection aligned to ortho_axis".into()),
            category: "Camera".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "scale-050".into(),
            label: "Render Scale: 0.50x".into(),
            description: Some("Half-resolution internal ray-march for high FPS".into()),
            category: "Render".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "scale-100".into(),
            label: "Render Scale: 1.00x".into(),
            description: Some("Native full-resolution internal ray-march".into()),
            category: "Render".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "toggle-gizmo".into(),
            label: "Toggle Test AABB + X-Ray Gizmo".into(),
            description: Some("Draw depth-tested AABB and X-ray 3-axis gizmo".into()),
            category: "Debug".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "save-svo".into(),
            label: "Save Scene (.svo)".into(),
            description: Some("Serialize the live SVO voxel world to .svo bytes".into()),
            category: "File".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "load-svo".into(),
            label: "Load Scene (.svo)".into(),
            description: Some("Restore the last saved .svo voxel snapshot".into()),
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
            sender.send(LevelEditorCommand::SetCameraMode(CameraModeKind::FreeFly))
        },
        "cam-fps" => sender.send(LevelEditorCommand::SetCameraMode(
            CameraModeKind::FpsCharacter,
        )),
        "cam-orbit" => sender.send(LevelEditorCommand::SetCameraMode(
            CameraModeKind::OrbitFocus,
        )),
        "cam-ortho" => sender.send(LevelEditorCommand::SetCameraMode(
            CameraModeKind::Orthographic,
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
    let mut tel = use_signal(|| bridge.telemetry.snapshot());

    use_future(move || async move {
        let mut last_ver = bridge.state.version();
        let mut last_tel_ver = bridge.telemetry.version();
        loop {
            futures_timer::Delay::new(std::time::Duration::from_millis(60))
                .await;
            let ver = bridge.state.version();
            if ver != last_ver {
                last_ver = ver;
                snap.set(bridge.state.snapshot());
            }
            let tel_ver = bridge.telemetry.version();
            if tel_ver != last_tel_ver {
                last_tel_ver = tel_ver;
                tel.set(bridge.telemetry.snapshot());
            }
        }
    });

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
                div { class: "flex items-center gap-1.5 text-xs",
                    span { class: "font-bold font-mono text-slate-100 mr-1", "Level Editor" }
                    ActionButton {
                        id: Some("btn-toggle-mode".to_string()),
                        label: "EDIT",
                        description: toggle_action.meta().description,
                        shortcut: profile.shortcut_label(toggle_action),
                        active: true,
                        onclick: move |_| send(LevelEditorCommand::ToggleEditMode),
                    }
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
                        id: Some("btn-toggle-gizmo".to_string()),
                        label: "Gizmo",
                        description: "Toggle depth-tested AABB and X-ray 3-axis reference gizmo",
                        active: s.show_test_gizmo,
                        onclick: move |_| send(LevelEditorCommand::ToggleTestGizmo),
                    }
                    ActionButton {
                        label: "Save .svo",
                        description: "Serialize live SVO voxel world to binary .svo snapshot",
                        onclick: move |_| send(LevelEditorCommand::SaveSvo),
                    }
                    ActionButton {
                        label: "Load .svo",
                        description: "Restore the last saved .svo voxel snapshot",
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

                    // Scene Tree wired to SelectedEntities
                    TreeSection {
                        label: "Scene Entities".to_string(),
                        default_open: true,
                        for ent in s.scene_entities.clone() {
                            {
                                let is_sel = s.selected_entity_bits == Some(ent.bits);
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
    let (ui_telemetry, telemetry_handle) =
        ui_state_channel(TelemetrySnapshot::default());
    let (ui_commands, cmd_sender) = ui_command_channel::<LevelEditorCommand>();
    let _ = EDITOR_BRIDGE.set(LevelEditorBridge {
        state: state_handle,
        telemetry: telemetry_handle,
        commands: cmd_sender,
    });

    let config = AppShellConfig {
        title: "Context Editor — Level Editor & Graphics Debugger".to_string(),
        ..Default::default()
    };

    launch_app(config, sandbox_root_ui, |app| {
        app.insert_resource(VoxelWorld::new(12));
        app.insert_resource(ui_state);
        app.insert_resource(ui_telemetry);
        app.insert_resource(ui_commands);
        app.init_resource::<SavedSvoSlot>();
        app.init_resource::<EditModeCameraMemory>();
        app.init_resource::<TelemetryThrottle>();
        app.add_plugins((
            KernelInputPlugin::new(
                &PROFILE_EDIT_FREEFLY,
                LEVEL_EDITOR_CAPTURE_CHAIN,
            ),
            VoxelRenderPlugin,
            DiagramRenderPlugin,
            KernelIntrospectPlugin,
            PhysicsPlugin,
            EditorToolsPlugin,
            super::bootstrap::BootstrapPlugin,
        ));
        // Start Level Editor in EDIT mode so the workbench DockLayout is immediately active.
        app.insert_resource(EditorState {
            enabled: true,
            ..Default::default()
        });
        app.register_inspectable_resource::<CameraRigSettings>()
            .register_inspectable_resource::<VoxelRenderSettings>()
            .register_inspectable_resource::<EditorState>()
            .register_inspectable_resource::<FrameMetrics>();
        app.add_systems(Startup, register_foreign_component_inspectors);
        app.add_systems(
            Update,
            (
                process_editor_hud_commands,
                sync_active_input_profile,
                draw_test_diagram_gizmo,
                sync_editor_hud_state,
            )
                .chain(),
        );
    });
}
