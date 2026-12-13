mod commands;
mod overlays;
mod scene_io;
mod state;
mod ui;

use bevy::prelude::*;
use diagram_render::DiagramRenderPlugin;
use editor_tools::{
    camera_rig::{
        CameraModeKind,
        CameraRigSettings,
    },
    core::EditorState,
    EditorToolsPlugin,
    GizmoSettings,
    LevelEditorAction,
    LEVEL_EDITOR_CAPTURE_CHAIN,
    PROFILE_EDIT_FREEFLY,
};
use kernel_input::{
    ActionState,
    ActiveProfile,
    GlobalAction,
    KernelInputPlugin,
};
use kernel_introspect::{
    register_standard_bevy_inspectors,
    AppIntrospectExt,
    CapturedLogLevel,
    FrameMetrics,
    Inspectable,
    InspectableRegistry,
    KernelIntrospectPlugin,
    LogRingBuffer,
    UiSceneSpec,
    UiSlotSpec,
};
use ui_shell::{
    launch_app,
    ui_command_channel,
    ui_state_channel,
    AppShellConfig,
};
use voxel_render::{
    TlasStats,
    VoxelRenderPlugin,
    VoxelRenderSettings,
};
use voxel_svo::{
    physics::PhysicsPlugin,
    VoxelWorld,
};

use commands::{
    process_editor_hud_commands,
    sync_editor_hud_state,
};
use overlays::{
    draw_calibration_markers,
    draw_physics_drop_bodies,
    draw_player_character_marker,
    draw_svo_wireframe_overlay,
    draw_test_diagram_gizmo,
};
use state::{
    active_static_profile,
    BlueprintAssetCache,
    EditModeCameraMemory,
    LevelEditorBridge,
    LevelEditorCommand,
    LevelEditorSnapshot,
    SavedSvoSlot,
    TelemetrySnapshot,
    TelemetryThrottle,
    EDITOR_BRIDGE,
};
use ui::sandbox_root_ui;

// ---------------------------------------------------------------------------
// Compile-Time Validated UI Scenes (Zero Accidental Duplicate Controls)
// ---------------------------------------------------------------------------

pub(super) const LEVEL_EDITOR_EDIT_SCENE: UiSceneSpec = UiSceneSpec {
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
        UiSlotSpec::section("right_inspector", TlasStats::SCHEMA),
        // Explicit read-only telemetry mirror in Left panel header:
        UiSlotSpec::duplicate_fields(
            "left_badges",
            &[FrameMetrics::FIELD_FPS, FrameMetrics::FIELD_SVO_NODE_COUNT],
        ),
    ],
};

pub(super) const LEVEL_EDITOR_PLAY_SCENE: UiSceneSpec = UiSceneSpec {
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

fn register_foreign_component_inspectors(
    mut registry: ResMut<InspectableRegistry>,
    logs: Res<LogRingBuffer>,
) {
    logs.push(
        CapturedLogLevel::Info,
        "level_editor",
        "Workbench initialized (Compile-time UiSceneSpec + kernel-input + DockLayout/HudOverlayLayout)",
    );
    register_standard_bevy_inspectors(&mut registry);
    register_selected_voxel_volume_inspector(&mut registry);
    register_selected_player_character_inspector(&mut registry);
}

fn register_selected_player_character_inspector(
    registry: &mut InspectableRegistry
) {
    use editor_tools::character::PlayerPawn;
    use kernel_introspect::{
        InspectorField,
        InspectorFieldKind,
        InspectorValue,
        SelectedEntities,
    };

    registry.register_section(
        "selected_player_character",
        "Player Character",
        true,
        |world| {
            let Some(entity) = world
                .get_resource::<SelectedEntities>()
                .and_then(SelectedEntities::primary)
            else {
                return Vec::new();
            };
            let Some(pawn) = world.get::<PlayerPawn>(entity) else {
                return Vec::new();
            };
            vec![
                InspectorField {
                    id: "eye_height".into(),
                    label: "Eye Height".into(),
                    tooltip: "First-person camera eye offset above character capsule center.".into(),
                    kind: InspectorFieldKind::FloatScrubber {
                        min: 0.1,
                        max: 2.0,
                        step: 0.05,
                    },
                    value: InspectorValue::Float(pawn.eye_height),
                },
                InspectorField {
                    id: "vertical_velocity".into(),
                    label: "Vertical Velocity".into(),
                    tooltip: "Current PLAY-mode vertical physics velocity (read-only).".into(),
                    kind: InspectorFieldKind::ReadOnlyBadge,
                    value: InspectorValue::ReadOnly(format!(
                        "{:.2} m/s",
                        pawn.vertical_velocity
                    )),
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
            let Some(mut pawn) = world.get_mut::<PlayerPawn>(entity) else {
                return false;
            };
            match (field_id, value) {
                ("eye_height", InspectorValue::Float(h)) => {
                    pawn.eye_height = h.clamp(0.1, 2.0);
                    true
                },
                _ => false,
            }
        },
    );
}

fn register_selected_voxel_volume_inspector(
    registry: &mut InspectableRegistry
) {
    use bevy_rapier3d::prelude::RigidBody;
    use kernel_introspect::{
        InspectorField,
        InspectorFieldKind,
        InspectorValue,
        SelectedEntities,
    };
    use voxel_svo::{
        VoxelVolumeAsset,
        VoxelVolumeInstance,
        VOLUME_FLAG_CAST_SHADOWS,
        VOLUME_FLAG_COLLIDABLE,
        VOLUME_FLAG_ENABLE_RAY_BEND,
    };

    registry.register_section(
        "selected_voxel_volume",
        "Voxel Volume Instance",
        true,
        |world| {
            let Some(entity) = world
                .get_resource::<SelectedEntities>()
                .and_then(SelectedEntities::primary)
            else {
                return Vec::new();
            };
            let Some(inst) = world.get::<VoxelVolumeInstance>(entity) else {
                return Vec::new();
            };
            let asset_id = inst.asset.id();
            let mut shared_count = 0usize;
            for arch in world.archetypes().iter() {
                for arch_e in arch.entities() {
                    if world
                        .get::<VoxelVolumeInstance>(arch_e.id())
                        .is_some_and(|v| v.asset.id() == asset_id)
                    {
                        shared_count += 1;
                    }
                }
            }
            let (dims_str, nodes_str, rev_str, sock_str) = world
                .get_resource::<Assets<VoxelVolumeAsset>>()
                .and_then(|a| a.get(asset_id))
                .map(|a| {
                    (
                        format!(
                            "{}×{}×{}",
                            a.dimensions.x, a.dimensions.y, a.dimensions.z
                        ),
                        a.svo.nodes.len().to_string(),
                        a.revision.to_string(),
                        a.sockets.len().to_string(),
                    )
                })
                .unwrap_or_else(|| {
                    ("—".into(), "0".into(), "0".into(), "0".into())
                });
            let phys_mode = if !inst.is_collidable() {
                "No Collider"
            } else if matches!(
                world.get::<RigidBody>(entity),
                Some(RigidBody::Dynamic)
            ) {
                "Dynamic RigidBody"
            } else {
                "Static"
            };
            vec![
                InspectorField {
                    id: "voxel_scale".into(),
                    label: "Voxel Scale".into(),
                    tooltip: "World meters per local voxel (e.g. 0.01 for 1 cm props, 1.0 for world grid).".into(),
                    kind: InspectorFieldKind::FloatScrubber {
                        min: 0.01,
                        max: 4.0,
                        step: 0.05,
                    },
                    value: InspectorValue::Float(inst.voxel_scale),
                },
                InspectorField {
                    id: "tint".into(),
                    label: "Tint".into(),
                    tooltip: "Per-instance RGB tint multiplier.".into(),
                    kind: InspectorFieldKind::ColorSwatch,
                    value: InspectorValue::Color(inst.tint),
                },
                InspectorField {
                    id: "cast_shadows".into(),
                    label: "Cast Shadows".into(),
                    tooltip: "Include this instance in shadow occlusion rays.".into(),
                    kind: InspectorFieldKind::Toggle,
                    value: InspectorValue::Bool(inst.casts_shadows()),
                },
                InspectorField {
                    id: "enable_ray_bend".into(),
                    label: "Ray Bend (Reserved)".into(),
                    tooltip: "Reserved flag for analytical ray bending.".into(),
                    kind: InspectorFieldKind::Toggle,
                    value: InspectorValue::Bool(inst.has_ray_bend()),
                },
                InspectorField {
                    id: "physics_mode".into(),
                    label: "Physics Mode".into(),
                    tooltip: "Static collider, Dynamic RigidBody, or No Collider.".into(),
                    kind: InspectorFieldKind::Select {
                        options: vec![
                            "Static".into(),
                            "Dynamic RigidBody".into(),
                            "No Collider".into(),
                        ],
                    },
                    value: InspectorValue::Enum(phys_mode.into()),
                },
                InspectorField {
                    id: "dimensions".into(),
                    label: "Dimensions".into(),
                    tooltip: "Local voxel extent (read-only).".into(),
                    kind: InspectorFieldKind::ReadOnlyBadge,
                    value: InspectorValue::ReadOnly(dims_str),
                },
                InspectorField {
                    id: "node_count".into(),
                    label: "DAG Nodes".into(),
                    tooltip: "Popcount-packed Block-DAG nodes in local SVO.".into(),
                    kind: InspectorFieldKind::ReadOnlyBadge,
                    value: InspectorValue::ReadOnly(nodes_str),
                },
                InspectorField {
                    id: "revision".into(),
                    label: "Revision".into(),
                    tooltip: "Asset revision counter bumped on CoW edits.".into(),
                    kind: InspectorFieldKind::ReadOnlyBadge,
                    value: InspectorValue::ReadOnly(rev_str),
                },
                InspectorField {
                    id: "shared_ref_count".into(),
                    label: "Shared Instances".into(),
                    tooltip: "Number of entities sharing this VoxelVolumeAsset GPU slab.".into(),
                    kind: InspectorFieldKind::ReadOnlyBadge,
                    value: InspectorValue::ReadOnly(shared_count.to_string()),
                },
                InspectorField {
                    id: "socket_count".into(),
                    label: "Sockets".into(),
                    tooltip: "BlueprintSocket attachment points on this asset.".into(),
                    kind: InspectorFieldKind::ReadOnlyBadge,
                    value: InspectorValue::ReadOnly(sock_str),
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
            if field_id == "physics_mode" {
                if let InspectorValue::Enum(mode) = value {
                    let mode_str = mode.as_str();
                    if let Some(mut inst) =
                        world.get_mut::<VoxelVolumeInstance>(entity)
                    {
                        if mode_str == "No Collider" {
                            inst.flags &= !VOLUME_FLAG_COLLIDABLE;
                        } else {
                            inst.flags |= VOLUME_FLAG_COLLIDABLE;
                        }
                    } else {
                        return false;
                    }
                    if let Ok(mut ec) = world.get_entity_mut(entity) {
                        match mode_str {
                            "Dynamic RigidBody" => {
                                ec.insert(RigidBody::Dynamic);
                            },
                            _ => {
                                ec.remove::<RigidBody>();
                            },
                        }
                    }
                    return true;
                }
                return false;
            }
            let Some(mut inst) = world.get_mut::<VoxelVolumeInstance>(entity)
            else {
                return false;
            };
            match (field_id, value) {
                ("voxel_scale", InspectorValue::Float(s)) => {
                    inst.voxel_scale = s.clamp(0.01, 4.0);
                    true
                },
                ("tint", InspectorValue::Color(c)) => {
                    inst.tint = *c;
                    true
                },
                ("cast_shadows", InspectorValue::Bool(b)) => {
                    if *b {
                        inst.flags |= VOLUME_FLAG_CAST_SHADOWS;
                    } else {
                        inst.flags &= !VOLUME_FLAG_CAST_SHADOWS;
                    }
                    true
                },
                ("enable_ray_bend", InspectorValue::Bool(b)) => {
                    if *b {
                        inst.flags |= VOLUME_FLAG_ENABLE_RAY_BEND;
                    } else {
                        inst.flags &= !VOLUME_FLAG_ENABLE_RAY_BEND;
                    }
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

pub fn run() {
    editor_tools::register_world_presets([
        (
            "Default Scene",
            crate::bootstrap::paint_default_scene
                as fn(&mut bevy::prelude::World),
        ),
        (
            "Terrain",
            crate::presets::paint_terrain as fn(&mut bevy::prelude::World),
        ),
        (
            "Flat",
            crate::presets::paint_flat as fn(&mut bevy::prelude::World),
        ),
        (
            "Caves",
            crate::presets::paint_caves as fn(&mut bevy::prelude::World),
        ),
        (
            "Empty",
            crate::presets::paint_empty as fn(&mut bevy::prelude::World),
        ),
        (
            "Physics Drop",
            crate::presets::paint_physics_drop as fn(&mut bevy::prelude::World),
        ),
        (
            "Calibration Grid",
            crate::presets::paint_calibration_grid
                as fn(&mut bevy::prelude::World),
        ),
        (
            "Dynamic Entities",
            crate::presets::paint_dynamic_entities
                as fn(&mut bevy::prelude::World),
        ),
        (
            "LOD Showcase",
            crate::presets::paint_lod_showcase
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
        app.init_resource::<BlueprintAssetCache>();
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
            crate::bootstrap::BootstrapPlugin,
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
            .register_inspectable_resource::<FrameMetrics>()
            .register_inspectable_resource::<TlasStats>();
        app.add_systems(Startup, register_foreign_component_inspectors);
        app.add_systems(
            Update,
            (
                process_editor_hud_commands,
                sync_active_input_profile,
                draw_test_diagram_gizmo,
                draw_physics_drop_bodies,
                draw_calibration_markers,
                draw_player_character_marker,
                draw_svo_wireframe_overlay,
                sync_editor_hud_state,
            )
                .chain(),
        );
    });
}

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

