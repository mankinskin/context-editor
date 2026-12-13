mod commands;
mod overlays;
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
    draw_test_diagram_gizmo,
};
use state::{
    active_static_profile,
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

