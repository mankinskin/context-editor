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
        VoxelHit,
    },
    cut_voxel_region,
    fill_voxel_region,
    mirror_voxel_region,
    rotate_voxel_region_y90,
    world_preset_names,
    EditorToolAction,
    EditorToolsPlugin,
    GizmoMode,
    GizmoSettings,
    LevelEditorAction,
    MirrorAxis,
    TransformUndoStack,
    VoxelClipboard,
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
        // Promoted top-toolbar controls (Mode toggle + Active Tool + Gizmo Mode):
        UiSlotSpec::fields(
            "toolbar",
            &[
                EditorState::FIELD_ENABLED,
                EditorState::FIELD_ACTIVE_TOOL,
                GizmoSettings::FIELD_MODE,
            ],
        ),
        // Right-hand Inspector owns all remaining EditorState fields + all global parameter structs:
        UiSlotSpec::section_except(
            "right_inspector",
            EditorState::SCHEMA,
            &[EditorState::FIELD_ENABLED, EditorState::FIELD_ACTIVE_TOOL],
        ),
        UiSlotSpec::section_except(
            "right_inspector",
            GizmoSettings::SCHEMA,
            &[GizmoSettings::FIELD_MODE],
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
struct BlueprintEntry {
    id: String,
    name: String,
    dimensions: [u32; 3],
    dag_nodes: usize,
    sockets: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct LevelEditorSnapshot {
    editor_enabled: bool,
    active_tool: EditorTool,
    gizmo_mode: GizmoMode,
    camera_mode: CameraModeKind,
    undo_len: usize,
    redo_len: usize,
    show_test_gizmo: bool,
    palette_open: bool,
    status: String,
    scene_entities: Vec<SceneEntityEntry>,
    selected_entity_bits: Vec<u64>,
    voxel_region: Option<(IVec3, IVec3)>,
    voxel_move_delta: Option<IVec3>,
    clipboard_voxels: usize,
    blueprints: Vec<BlueprintEntry>,
    selected_blueprint_id: Option<String>,
    inspector_sections: Vec<InspectorSection>,
    logs: Vec<LogEntry>,
}

impl Default for LevelEditorSnapshot {
    fn default() -> Self {
        Self {
            editor_enabled: true,
            active_tool: EditorTool::Paint,
            gizmo_mode: GizmoMode::Translate,
            camera_mode: CameraModeKind::FreeFly,
            undo_len: 0,
            redo_len: 0,
            show_test_gizmo: false,
            palette_open: false,
            status: "EDIT mode (Tab: Play · RMB: Look · Ctrl+K: Commands)"
                .to_string(),
            scene_entities: Vec::new(),
            selected_entity_bits: Vec::new(),
            voxel_region: None,
            voxel_move_delta: None,
            clipboard_voxels: 0,
            blueprints: Vec::new(),
            selected_blueprint_id: None,
            inspector_sections: Vec::new(),
            logs: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
enum LevelEditorCommand {
    ToggleEditMode,
    SetTool(EditorTool),
    SetGizmoMode(GizmoMode),
    Undo,
    Redo,
    SaveSvo,
    LoadSvo,
    ToggleTestGizmo,
    SetCameraMode(CameraModeKind),
    SetRenderScale(f32),
    ApplyInspectorEdit(InspectorEdit),
    SelectEntity(Option<u64>),
    SelectionCopy,
    SelectionCut,
    SelectionPaste,
    SelectionFill,
    SelectionRotateY,
    SelectionMirror(MirrorAxis),
    SelectionClear,
    ExtractBlueprint,
    SelectBlueprint(String),
    StampBlueprint(String),
    DeleteBlueprint(String),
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
            let (rx, ry, rz) = tf.rotation.to_euler(EulerRot::XYZ);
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
                    id: "rotation_deg".into(),
                    label: "Rotation (deg)".into(),
                    tooltip: "Local XYZ Euler rotation in degrees of the selected entity."
                        .into(),
                    kind: InspectorFieldKind::Vec3 { step: 5.0 },
                    value: InspectorValue::Vec3([
                        (rx.to_degrees() * 10.0).round() / 10.0,
                        (ry.to_degrees() * 10.0).round() / 10.0,
                        (rz.to_degrees() * 10.0).round() / 10.0,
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
                ("rotation_deg", InspectorValue::Vec3([x, y, z])) => {
                    tf.rotation = Quat::from_euler(
                        EulerRot::XYZ,
                        x.to_radians(),
                        y.to_radians(),
                        z.to_radians(),
                    );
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
            LevelEditorCommand::SetTool(tool) => {
                world.resource_mut::<EditorState>().active_tool = tool;
                let label = match tool {
                    EditorTool::Select => "Select",
                    EditorTool::BoxSelect => "Box Select",
                    EditorTool::Paint => "Paint",
                    EditorTool::Carve => "Carve",
                };
                world.resource_mut::<SavedSvoSlot>().status =
                    format!("Tool: {label}");
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "editor",
                    format!("Tool: {label}"),
                );
            },
            LevelEditorCommand::SetGizmoMode(mode) => {
                world.resource_mut::<GizmoSettings>().mode = mode;
                let msg = format!("Gizmo: {}", mode.label());
                world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "gizmo",
                    msg,
                );
            },
            LevelEditorCommand::Undo => {
                let prefer_transform = world
                    .resource::<SelectedEntities>()
                    .primary()
                    .is_some()
                    || world.resource::<VoxelUndoStack>().undo_len() == 0;
                let t_undone = if prefer_transform {
                    world.resource_scope(
                        |world, mut t_undo: Mut<TransformUndoStack>| {
                            t_undo.undo_world(world)
                        },
                    )
                } else {
                    false
                };
                if t_undone {
                    world.resource_mut::<SavedSvoSlot>().status =
                        "Undid transform".to_string();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "undo",
                        "Undid transform",
                    );
                } else {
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
                }
            },
            LevelEditorCommand::Redo => {
                let prefer_transform = world
                    .resource::<SelectedEntities>()
                    .primary()
                    .is_some()
                    || world.resource::<VoxelUndoStack>().redo_len() == 0;
                let t_redone = if prefer_transform {
                    world.resource_scope(
                        |world, mut t_undo: Mut<TransformUndoStack>| {
                            t_undo.redo_world(world)
                        },
                    )
                } else {
                    false
                };
                if t_redone {
                    world.resource_mut::<SavedSvoSlot>().status =
                        "Redid transform".to_string();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "undo",
                        "Redid transform",
                    );
                } else {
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
                            if let Some(mut chunk_map) = world.get_resource_mut::<voxel_svo::physics::ChunkColliderMap>() {
                                chunk_map.request_reset();
                            }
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
            LevelEditorCommand::SelectionCopy => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                if let Some((min, max)) = region {
                    let clip = VoxelClipboard::copy_from_world(
                        world.resource::<VoxelWorld>(),
                        min,
                        max,
                    );
                    let count = clip.voxel_count();
                    *world.resource_mut::<VoxelClipboard>() = clip;
                    let msg = format!("Copied {count} voxels");
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "selection",
                        msg,
                    );
                }
            },
            LevelEditorCommand::SelectionCut => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                if let Some((min, max)) = region {
                    let clip = world.resource_scope(
                        |world, mut undo: Mut<VoxelUndoStack>| {
                            let mut svo = world.resource_mut::<VoxelWorld>();
                            cut_voxel_region(&mut svo, &mut undo, min, max)
                        },
                    );
                    let count = clip.voxel_count();
                    *world.resource_mut::<VoxelClipboard>() = clip;
                    let msg = format!("Cut {count} voxels");
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "selection",
                        msg,
                    );
                }
            },
            LevelEditorCommand::SelectionPaste => {
                let clip = world.resource::<VoxelClipboard>().clone();
                if !clip.is_empty() {
                    let origin = world
                        .resource::<VoxelHit>()
                        .hit
                        .as_ref()
                        .map(|h| h.cell + h.normal.round().as_ivec3())
                        .or_else(|| {
                            world
                                .resource::<SelectedEntities>()
                                .voxel_region
                                .map(|(min, _)| min)
                        });
                    if let Some(origin) = origin {
                        let count = world.resource_scope(
                            |world, mut undo: Mut<VoxelUndoStack>| {
                                let mut svo =
                                    world.resource_mut::<VoxelWorld>();
                                clip.paste_into_world(
                                    &mut svo,
                                    &mut undo,
                                    origin,
                                    "Paste Region",
                                )
                            },
                        );
                        world
                            .resource_mut::<SelectedEntities>()
                            .set_voxel_region(
                                origin,
                                origin + clip.size - IVec3::ONE,
                            );
                        let msg = format!("Pasted {count} voxels at {origin}");
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "selection",
                            msg,
                        );
                    }
                }
            },
            LevelEditorCommand::SelectionFill => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                let mat = world.resource::<EditorState>().current_material;
                if let Some((min, max)) = region {
                    let count = world.resource_scope(
                        |world, mut undo: Mut<VoxelUndoStack>| {
                            let mut svo = world.resource_mut::<VoxelWorld>();
                            fill_voxel_region(
                                &mut svo, &mut undo, min, max, mat,
                            )
                        },
                    );
                    if count > 0 {
                        let msg = format!("Filled {count} voxels");
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "selection",
                            msg,
                        );
                    }
                }
            },
            LevelEditorCommand::SelectionRotateY => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                if let Some((min, max)) = region {
                    let (new_min, new_max) = world.resource_scope(
                        |world, mut undo: Mut<VoxelUndoStack>| {
                            let mut svo = world.resource_mut::<VoxelWorld>();
                            rotate_voxel_region_y90(
                                &mut svo, &mut undo, min, max,
                            )
                        },
                    );
                    world
                        .resource_mut::<SelectedEntities>()
                        .set_voxel_region(new_min, new_max);
                    let msg = "Rotated voxel region 90° Y".to_string();
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "selection",
                        msg,
                    );
                }
            },
            LevelEditorCommand::SelectionMirror(axis) => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                if let Some((min, max)) = region {
                    world.resource_scope(
                        |world, mut undo: Mut<VoxelUndoStack>| {
                            let mut svo = world.resource_mut::<VoxelWorld>();
                            mirror_voxel_region(
                                &mut svo, &mut undo, min, max, axis,
                            );
                        },
                    );
                    let msg = match axis {
                        MirrorAxis::X => "Mirrored voxel region X".to_string(),
                        MirrorAxis::Z => "Mirrored voxel region Z".to_string(),
                    };
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "selection",
                        msg,
                    );
                }
            },
            LevelEditorCommand::SelectionClear => {
                world.resource_mut::<SelectedEntities>().clear_all();
                let msg = "Cleared selection".to_string();
                world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "selection",
                    msg,
                );
            },
            LevelEditorCommand::ExtractBlueprint => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                if let Some((min, max)) = region {
                    let (id, name) = world
                        .resource_mut::<editor_tools::BlueprintLibrary>()
                        .next_generated_identity();
                    let bp = {
                        let svo = world.resource::<VoxelWorld>();
                        editor_tools::extract_blueprint_from_region(
                            &svo,
                            min,
                            max,
                            id,
                            name,
                            vec!["extracted".to_string()],
                            Vec::new(),
                        )
                    };
                    if let Some(bp) = bp {
                        let msg = format!(
                            "Extracted {} ({}×{}×{}, {} DAG nodes)",
                            bp.name,
                            bp.dimensions[0],
                            bp.dimensions[1],
                            bp.dimensions[2],
                            bp.svo.nodes.len()
                        );
                        world
                            .resource_mut::<editor_tools::BlueprintLibrary>()
                            .insert(bp);
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "blueprint",
                            msg,
                        );
                    }
                }
            },
            LevelEditorCommand::SelectBlueprint(id) => {
                world
                    .resource_mut::<editor_tools::BlueprintLibrary>()
                    .selected_id = Some(id);
            },
            LevelEditorCommand::StampBlueprint(id) => {
                let bp = world
                    .resource::<editor_tools::BlueprintLibrary>()
                    .get(&id)
                    .cloned();
                if let Some(bp) = bp {
                    let origin = world
                        .resource::<SelectedEntities>()
                        .voxel_region
                        .map(|(min, max)| {
                            let lo = min.min(max);
                            let hi = min.max(max);
                            IVec3::new(hi.x + 2, lo.y, lo.z)
                        })
                        .or_else(|| {
                            world
                                .resource::<VoxelHit>()
                                .hit
                                .as_ref()
                                .map(|h| h.cell + h.normal.round().as_ivec3())
                        })
                        .unwrap_or_else(|| {
                            IVec3::new(
                                super::bootstrap::SCENE_X as i32,
                                super::bootstrap::FLOOR_Y as i32,
                                super::bootstrap::SCENE_Z as i32 + 12,
                            )
                        });
                    let stamped = world.resource_scope(
                        |world, mut undo: Mut<VoxelUndoStack>| {
                            let mut svo = world.resource_mut::<VoxelWorld>();
                            editor_tools::stamp_blueprint_into_world(
                                &mut svo, &mut undo, &bp, origin,
                            )
                        },
                    );
                    let dims = IVec3::new(
                        bp.dimensions[0] as i32,
                        bp.dimensions[1] as i32,
                        bp.dimensions[2] as i32,
                    );
                    world
                        .resource_mut::<SelectedEntities>()
                        .set_voxel_region(origin, origin + dims - IVec3::ONE);
                    let msg = format!(
                        "Stamped {} ({stamped} voxels) at {origin}",
                        bp.name
                    );
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "blueprint",
                        msg,
                    );
                }
            },
            LevelEditorCommand::DeleteBlueprint(id) => {
                if world
                    .resource_mut::<editor_tools::BlueprintLibrary>()
                    .remove(&id)
                {
                    let msg = format!("Removed blueprint {id}");
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "blueprint",
                        msg,
                    );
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
    let gizmo = world.resource::<GizmoSettings>();
    let rig = world.resource::<CameraRigSettings>();
    let undo = world.resource::<VoxelUndoStack>();
    let t_undo = world.resource::<TransformUndoStack>();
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
        active_tool: editor.active_tool,
        gizmo_mode: gizmo.mode,
        camera_mode: rig.mode,
        undo_len: undo.undo_len() + t_undo.undo_len(),
        redo_len: undo.redo_len() + t_undo.redo_len(),
        show_test_gizmo: slot.show_test_gizmo,
        palette_open: slot.palette_open,
        status: if slot.status.is_empty() {
            "EDIT mode (Tab: Play · RMB: Look · Ctrl+K: Commands)".to_string()
        } else {
            slot.status.clone()
        },
        scene_entities,
        selected_entity_bits: selected
            .entities
            .iter()
            .copied()
            .map(Entity::to_bits)
            .collect(),
        voxel_region: selected.voxel_region,
        voxel_move_delta: world
            .get_resource::<editor_tools::GizmoDragState>()
            .and_then(editor_tools::GizmoDragState::voxel_move_delta),
        clipboard_voxels: world
            .get_resource::<VoxelClipboard>()
            .map_or(0, VoxelClipboard::voxel_count),
        blueprints: world
            .get_resource::<editor_tools::BlueprintLibrary>()
            .map(|lib| {
                lib.items
                    .iter()
                    .map(|bp| BlueprintEntry {
                        id: bp.id.clone(),
                        name: bp.name.clone(),
                        dimensions: bp.dimensions,
                        dag_nodes: bp.svo.nodes.len(),
                        sockets: bp.sockets.len(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        selected_blueprint_id: world
            .get_resource::<editor_tools::BlueprintLibrary>()
            .and_then(|lib| lib.selected_id.clone()),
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
            "tool-select",
            "Editor",
            LevelEditorAction::Editor(EditorToolAction::ToolSelect),
        ),
        from_action(
            "tool-box-select",
            "Editor",
            LevelEditorAction::Editor(EditorToolAction::ToolBoxSelect),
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
            "gizmo-translate",
            "Gizmo",
            LevelEditorAction::Editor(EditorToolAction::GizmoTranslate),
        ),
        from_action(
            "gizmo-rotate",
            "Gizmo",
            LevelEditorAction::Editor(EditorToolAction::GizmoRotate),
        ),
        from_action(
            "gizmo-scale",
            "Gizmo",
            LevelEditorAction::Editor(EditorToolAction::GizmoScale),
        ),
        from_action(
            "selection-copy",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionCopy),
        ),
        from_action(
            "selection-cut",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionCut),
        ),
        from_action(
            "selection-paste",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionPaste),
        ),
        from_action(
            "selection-fill",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionFill),
        ),
        from_action(
            "selection-rotate-y",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionRotateY),
        ),
        from_action(
            "selection-mirror-x",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionMirrorX),
        ),
        PaletteAction {
            id: "selection-mirror-z".into(),
            label: "Mirror Region Z".into(),
            description: Some(
                "Mirror the active voxel selection region along the Z axis (undoable)".into(),
            ),
            category: "Selection".into(),
            shortcut: None,
        },
        from_action(
            "selection-clear",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionClear),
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
            id: "extract-blueprint".into(),
            label: "Extract Blueprint from Selection".into(),
            description: Some("Save the active voxel region as a reusable .svo AssetBlueprint".into()),
            category: "Assets".into(),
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
        "tool-select" => {
            sender.send(LevelEditorCommand::SetTool(EditorTool::Select))
        },
        "tool-box-select" => {
            sender.send(LevelEditorCommand::SetTool(EditorTool::BoxSelect))
        },
        "tool-paint" => {
            sender.send(LevelEditorCommand::SetTool(EditorTool::Paint))
        },
        "tool-carve" => {
            sender.send(LevelEditorCommand::SetTool(EditorTool::Carve))
        },
        "gizmo-translate" => {
            sender.send(LevelEditorCommand::SetGizmoMode(GizmoMode::Translate))
        },
        "gizmo-rotate" => {
            sender.send(LevelEditorCommand::SetGizmoMode(GizmoMode::Rotate))
        },
        "gizmo-scale" => {
            sender.send(LevelEditorCommand::SetGizmoMode(GizmoMode::Scale))
        },
        "selection-copy" => sender.send(LevelEditorCommand::SelectionCopy),
        "selection-cut" => sender.send(LevelEditorCommand::SelectionCut),
        "selection-paste" => sender.send(LevelEditorCommand::SelectionPaste),
        "selection-fill" => sender.send(LevelEditorCommand::SelectionFill),
        "selection-rotate-y" => {
            sender.send(LevelEditorCommand::SelectionRotateY)
        },
        "selection-mirror-x" => {
            sender.send(LevelEditorCommand::SelectionMirror(MirrorAxis::X))
        },
        "selection-mirror-z" => {
            sender.send(LevelEditorCommand::SelectionMirror(MirrorAxis::Z))
        },
        "selection-clear" => sender.send(LevelEditorCommand::SelectionClear),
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
        "extract-blueprint" => {
            sender.send(LevelEditorCommand::ExtractBlueprint)
        },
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
                            }
                        }
                    }

                    // Asset Browser (.svo Blueprints)
                    TreeSection {
                        label: "Asset Browser".to_string(),
                        default_open: true,
                        div { class: "space-y-2 pt-1",
                            div { class: "flex flex-wrap gap-1",
                                ActionButton {
                                    id: Some("btn-bp-extract".to_string()),
                                    label: "Extract Selection",
                                    description: "Extract the active voxel region as a reusable .svo AssetBlueprint",
                                    disabled: s.voxel_region.is_none(),
                                    onclick: move |_| send(LevelEditorCommand::ExtractBlueprint),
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
                                                        onclick: move |_| send(LevelEditorCommand::StampBlueprint(bp_id.clone())),
                                                        "Stamp"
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
        (
            "Physics Drop",
            super::presets::paint_physics_drop as fn(&mut bevy::prelude::World),
        ),
        (
            "Calibration Grid",
            super::presets::paint_calibration_grid
                as fn(&mut bevy::prelude::World),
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
        app.insert_resource(seed_starter_blueprints());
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
        #[cfg(target_arch = "wasm32")]
        apply_url_render_overrides(app);
        // Start Level Editor in EDIT mode so the workbench DockLayout is immediately active.
        app.insert_resource(EditorState {
            enabled: true,
            ..Default::default()
        });
        app.register_inspectable_resource::<CameraRigSettings>()
            .register_inspectable_resource::<VoxelRenderSettings>()
            .register_inspectable_resource::<EditorState>()
            .register_inspectable_resource::<GizmoSettings>()
            .register_inspectable_resource::<FrameMetrics>();
        app.add_systems(Startup, register_foreign_component_inspectors);
        app.add_systems(
            Update,
            (
                process_editor_hud_commands,
                sync_active_input_profile,
                draw_test_diagram_gizmo,
                draw_physics_drop_bodies,
                draw_calibration_markers,
                sync_editor_hud_state,
            )
                .chain(),
        );
    });
}

/// Render oriented wireframe boxes for [`super::presets::PhysicsDropBody`]
/// dynamic rigid bodies via [`DiagramDrawBuffer`] so physics motion against
/// mutable SVO chunk colliders is clearly visible in the viewport.
fn draw_physics_drop_bodies(
    bodies: Query<(&Transform, &super::presets::PhysicsDropBody)>,
    diagram: Option<ResMut<DiagramDrawBuffer>>,
) {
    let Some(mut diagram) = diagram else {
        return;
    };
    const EDGES: [(usize, usize); 12] = [
        (0, 1),
        (1, 3),
        (3, 2),
        (2, 0),
        (4, 5),
        (5, 7),
        (7, 6),
        (6, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (tf, body) in &bodies {
        let h = body.half_extents;
        let corners = [
            tf.transform_point(Vec3::new(-h.x, -h.y, -h.z)),
            tf.transform_point(Vec3::new(h.x, -h.y, -h.z)),
            tf.transform_point(Vec3::new(-h.x, h.y, -h.z)),
            tf.transform_point(Vec3::new(h.x, h.y, -h.z)),
            tf.transform_point(Vec3::new(-h.x, -h.y, h.z)),
            tf.transform_point(Vec3::new(h.x, -h.y, h.z)),
            tf.transform_point(Vec3::new(-h.x, h.y, h.z)),
            tf.transform_point(Vec3::new(h.x, h.y, h.z)),
        ];
        for (a, b) in EDGES {
            diagram.line(corners[a], corners[b], body.color, false);
        }
        // Subtle X-ray cross at center so fallen bodies remain easy to spot.
        let c = tf.translation;
        diagram.line(c - Vec3::X * 0.4, c + Vec3::X * 0.4, body.color, true);
        diagram.line(c - Vec3::Y * 0.4, c + Vec3::Y * 0.4, body.color, true);
        diagram.line(c - Vec3::Z * 0.4, c + Vec3::Z * 0.4, body.color, true);
    }
}

/// Render exact integer-corner depth-tested AABBs, corner crosshairs, and
/// origin axis arrows for the `Calibration Grid` preset.
fn draw_calibration_markers(
    markers: Query<&super::presets::CalibrationMarker>,
    diagram: Option<ResMut<DiagramDrawBuffer>>,
) {
    let Some(mut diagram) = diagram else {
        return;
    };
    let eps = Vec3::splat(0.015);
    for m in &markers {
        if m.show_axes {
            diagram.axes_gizmo(m.min, 6.0, false);
            diagram.axes_gizmo(m.min, 6.0, true);
            continue;
        }
        // Depth-tested AABB hugging the exact integer voxel pillar bounds.
        diagram.aabb(m.min - eps, m.max + eps, m.color, false);
        // X-ray crosshair tick at the top-center of each pillar.
        let top_center = Vec3::new(
            (m.min.x + m.max.x) * 0.5,
            m.max.y,
            (m.min.z + m.max.z) * 0.5,
        );
        diagram.line(
            top_center - Vec3::X * 0.6,
            top_center + Vec3::X * 0.6,
            m.color,
            true,
        );
        diagram.line(
            top_center - Vec3::Z * 0.6,
            top_center + Vec3::Z * 0.6,
            m.color,
            true,
        );
        diagram.line(
            top_center,
            top_center + Vec3::Y * 0.8,
            m.color,
            true,
        );
    }
}

/// Seed two starter `.svo` blueprints (`Stone Pillar` and `Wood Crate`) so the
/// Asset Browser is immediately populated for stamping and testing.
fn seed_starter_blueprints() -> editor_tools::BlueprintLibrary {
    use voxel_svo::{
        AssetBlueprint,
        BlueprintSocket,
        VoxelMaterial,
    };

    let mut lib = editor_tools::BlueprintLibrary::default();

    // 1. Stone Pillar (3×6×3 with a top turret/torch mount socket)
    let mut pillar_world = VoxelWorld::new(4);
    let stone = VoxelMaterial::new(135, 138, 145, 24);
    let trim = VoxelMaterial::new(175, 165, 140, 20);
    for x in 0..3 {
        for z in 0..3 {
            pillar_world.set_voxel(IVec3::new(x, 0, z), trim);
            pillar_world.set_voxel(IVec3::new(x, 5, z), trim);
        }
    }
    for y in 1..5 {
        pillar_world.set_voxel(IVec3::new(1, y, 1), stone);
        pillar_world.set_voxel(IVec3::new(0, y, 1), stone);
        pillar_world.set_voxel(IVec3::new(2, y, 1), stone);
        pillar_world.set_voxel(IVec3::new(1, y, 0), stone);
        pillar_world.set_voxel(IVec3::new(1, y, 2), stone);
    }
    if let Some(bp) = AssetBlueprint::from_world_region(
        &pillar_world,
        IVec3::ZERO,
        IVec3::new(2, 5, 2),
        "starter-stone-pillar",
        "Stone Pillar",
        vec!["structure".into(), "starter".into()],
        vec![BlueprintSocket {
            name: "top_mount".into(),
            kind: "turret".into(),
            local_pos: [1.5, 6.0, 1.5],
            local_forward: [0.0, 0.0, -1.0],
        }],
    ) {
        lib.insert(bp);
    }

    // 2. Wood Crate (3×3×3 reinforced cube)
    let mut crate_world = VoxelWorld::new(3);
    let wood = VoxelMaterial::new(170, 125, 75, 20);
    let iron = VoxelMaterial::new_metallic(95, 100, 110, 10, true);
    for x in 0..3 {
        for y in 0..3 {
            for z in 0..3 {
                let edges = (x == 0 || x == 2) as u8
                    + (y == 0 || y == 2) as u8
                    + (z == 0 || z == 2) as u8;
                let mat = if edges >= 2 { iron } else { wood };
                crate_world.set_voxel(IVec3::new(x, y, z), mat);
            }
        }
    }
    if let Some(bp) = AssetBlueprint::from_world_region(
        &crate_world,
        IVec3::ZERO,
        IVec3::new(2, 2, 2),
        "starter-wood-crate",
        "Wood Crate",
        vec!["prop".into(), "starter".into()],
        Vec::new(),
    ) {
        lib.insert(bp);
    }

    lib
}

/// Apply lightweight startup overrides parsed from a URL query string (e.g.
/// `?e2e=1`, `?render_scale=0.25&shadows=0&reflections=0`) so automated
/// behavioral tests avoid full-resolution software-WebGPU ray-marching from
/// frame 1.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn apply_query_render_overrides(
    query: &str,
    settings: &mut VoxelRenderSettings,
) {
    let trimmed = query.strip_prefix('?').unwrap_or(query);
    for pair in trimmed.split('&') {
        let Some((key, val)) = pair.split_once('=') else {
            continue;
        };
        match key {
            "e2e" if val == "1" || val.eq_ignore_ascii_case("true") => {
                settings.render_scale = 0.25;
                settings.shadow_rays = false;
                settings.reflection_rays = false;
                settings.neighbor_blend = false;
            },
            "render_scale" => {
                if let Ok(scale) = val.parse::<f32>() {
                    if scale.is_finite() {
                        settings.render_scale = scale.clamp(0.25, 1.0);
                    }
                }
            },
            "shadows" => {
                if val == "0" || val.eq_ignore_ascii_case("false") {
                    settings.shadow_rays = false;
                } else if val == "1" || val.eq_ignore_ascii_case("true") {
                    settings.shadow_rays = true;
                }
            },
            "reflections" => {
                if val == "0" || val.eq_ignore_ascii_case("false") {
                    settings.reflection_rays = false;
                } else if val == "1" || val.eq_ignore_ascii_case("true") {
                    settings.reflection_rays = true;
                }
            },
            _ => {},
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn apply_url_render_overrides(app: &mut App) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Ok(search) = window.location().search() else {
        return;
    };
    if search.is_empty() {
        return;
    }
    if let Some(mut settings) =
        app.world_mut().get_resource_mut::<VoxelRenderSettings>()
    {
        apply_query_render_overrides(&search, &mut settings);
    }
}

