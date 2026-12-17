use std::sync::OnceLock;

use bevy::prelude::*;
use editor_tools::{
    camera_rig::CameraModeKind,
    core::EditorTool,
    GizmoMode,
    LevelEditorAction,
    MirrorAxis,
    PROFILE_EDIT_FREEFLY,
    PROFILE_EDIT_ORBIT,
    PROFILE_EDIT_ORTHO,
    PROFILE_MODAL_UI,
    PROFILE_PLAY_FPS,
};
use kernel_input::KeymapProfile;
use kernel_introspect::{
    InspectorEdit,
    InspectorField,
    InspectorSection,
};
use ui_shell::{
    LogEntry,
    UiCommandSender,
    UiStateHandle,
};

// ---------------------------------------------------------------------------
// Bridge State & Commands
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SceneEntityEntry {
    pub(super) bits: u64,
    pub(super) name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct TelemetrySnapshot {
    pub(super) fps: f32,
    pub(super) frame_ms: f32,
    pub(super) svo_nodes: usize,
    pub(super) left_badges: Vec<InspectorField>,
    pub(super) play_hud_fields: Vec<InspectorField>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct BlueprintEntry {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) dimensions: [u32; 3],
    pub(super) dag_nodes: usize,
    pub(super) sockets: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SimArchetypeEntry {
    pub(super) id: u16,
    pub(super) name: String,
    pub(super) category: String,
    pub(super) summary: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct LevelEditorSnapshot {
    pub(super) editor_enabled: bool,
    pub(super) active_tool: EditorTool,
    pub(super) gizmo_mode: GizmoMode,
    pub(super) camera_mode: CameraModeKind,
    pub(super) undo_len: usize,
    pub(super) redo_len: usize,
    pub(super) show_test_gizmo: bool,
    pub(super) palette_open: bool,
    pub(super) status: String,
    pub(super) scene_entities: Vec<SceneEntityEntry>,
    pub(super) selected_entity_bits: Vec<u64>,
    pub(super) selected_is_voxel_volume: bool,
    pub(super) selected_volume_sockets: Vec<String>,
    pub(super) voxel_region: Option<(IVec3, IVec3)>,
    pub(super) voxel_move_delta: Option<IVec3>,
    pub(super) clipboard_voxels: usize,
    pub(super) blueprints: Vec<BlueprintEntry>,
    pub(super) selected_blueprint_id: Option<String>,
    pub(super) blueprint_spawn_as_entity: bool,
    pub(super) inspector_sections: Vec<InspectorSection>,
    pub(super) logs: Vec<LogEntry>,
    pub(super) sim_active: bool,
    pub(super) sim_paused: bool,
    pub(super) sim_speed: f32,
    pub(super) sim_tick: u64,
    pub(super) sim_time_of_day: f32,
    pub(super) sim_day_of_year: u32,
    pub(super) sim_year: u32,
    pub(super) sim_season: String,
    pub(super) sim_solar_mult: f32,
    pub(super) sim_work_mult: f32,
    pub(super) sim_growth_mult: f32,
    pub(super) sim_entity_count: usize,
    pub(super) sim_seed: u64,
    pub(super) sim_open_world: bool,
    pub(super) sim_voxel_scale: f32,
    pub(super) sim_state_hash: u64,
    pub(super) sim_show_sector_grid: bool,
    pub(super) sim_surface_readout: SurfaceReadoutSnapshot,
    pub(super) sim_conservation_ok: bool,
    pub(super) sim_conservation_text: String,
    pub(super) sim_open_contracts: usize,
    pub(super) sim_worn_sectors: usize,
    pub(super) sim_show_trample_wear: bool,
    pub(super) sim_show_haul_routes: bool,
    pub(super) sim_archetypes: Vec<SimArchetypeEntry>,
    pub(super) sim_selected_archetype_id: Option<u16>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct SurfaceReadoutSnapshot {
    pub(super) valid: bool,
    pub(super) world_pos_m: [f32; 3],
    pub(super) sector_face: u8,
    pub(super) sector_gx: i32,
    pub(super) sector_gz: i32,
    pub(super) substrate: String,
    pub(super) water_depth_m: f32,
    pub(super) water_table_depth_q8: u16,
    pub(super) soil_fertility_q8: u8,
    pub(super) wind_dir_deg: f32,
    pub(super) wind_speed_mps: f32,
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
            selected_is_voxel_volume: false,
            selected_volume_sockets: Vec::new(),
            voxel_region: None,
            voxel_move_delta: None,
            clipboard_voxels: 0,
            blueprints: Vec::new(),
            selected_blueprint_id: None,
            blueprint_spawn_as_entity: false,
            inspector_sections: Vec::new(),
            logs: Vec::new(),
            sim_active: false,
            sim_paused: true,
            sim_speed: 1.0,
            sim_tick: 0,
            sim_time_of_day: 0.30,
            sim_day_of_year: 0,
            sim_year: 1,
            sim_season: "Spring".to_string(),
            sim_solar_mult: 0.5,
            sim_work_mult: 1.0,
            sim_growth_mult: 1.0,
            sim_entity_count: 0,
            sim_seed: voxel_svo::world_gen::DEFAULT_SEED,
            sim_open_world: true,
            sim_voxel_scale: 0.5,
            sim_state_hash: 0,
            sim_show_sector_grid: false,
            sim_surface_readout: SurfaceReadoutSnapshot::default(),
            sim_conservation_ok: true,
            sim_conservation_text: "CONSERVED · 0 items tracked".to_string(),
            sim_open_contracts: 0,
            sim_worn_sectors: 0,
            sim_show_trample_wear: false,
            sim_show_haul_routes: false,
            sim_archetypes: Vec::new(),
            sim_selected_archetype_id: None,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum LevelEditorCommand {
    ToggleEditMode,
    SetTool(EditorTool),
    SetGizmoMode(GizmoMode),
    Undo,
    Redo,
    SaveSvo,
    LoadSvo,
    ExportSceneFile,
    #[allow(dead_code)]
    ImportSceneBytes {
        name: String,
        bytes: Vec<u8>,
    },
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
    DetachSelectionToEntity,
    BakeSelectedEntityToWorld,
    ExtractBlueprint,
    SelectBlueprint(String),
    StampBlueprint(String),
    SpawnBlueprintEntity(String),
    SetBlueprintSpawnMode(bool),
    AttachBlueprintToSocket {
        socket_index: usize,
        blueprint_id: String,
    },
    ExportBlueprintSvob(String),
    ImportBlueprintBytes {
        name: String,
        bytes: Vec<u8>,
    },
    DeleteBlueprint(String),
    ApplyPreset(usize),
    SetPaletteOpen(bool),
    ClearLogs,
    SimTogglePlay,
    SimStepOnce,
    SimSetSpeed(f32),
    SimSetTimeOfDay(f32),
    SimSetDayOfYear(u32),
    SimToggleMapMode,
    SimSetVoxelScale(f32),
    SimRegenerateWorld(u64),
    SimToggleSectorGrid,
    SimSpawnCrater,
    SimFlattenPad,
    SimLoadCanonicalScenario(sim_core::CanonicalScenario),
    SimToggleTrampleOverlay,
    SimToggleHaulRoutes,
    SimSelectArchetype(u16),
    SimSpawnSelectedArchetype,
}

#[derive(Resource, Default)]
pub(super) struct SavedSvoSlot {
    pub(super) bytes: Option<Vec<u8>>,
    pub(super) status: String,
    pub(super) show_test_gizmo: bool,
    pub(super) sim_show_sector_grid: bool,
    pub(super) sim_show_trample_wear: bool,
    pub(super) sim_show_haul_routes: bool,
    pub(super) sim_selected_archetype_id: Option<u16>,
    pub(super) palette_open: bool,
    pub(super) blueprint_spawn_as_entity: bool,
}

/// Caches `Handle<VoxelVolumeAsset>` per blueprint ID so repeatedly spawning
/// the same blueprint as a dynamic entity shares one GPU slab (CoW).
#[derive(Resource, Default)]
pub(super) struct BlueprintAssetCache {
    pub(super) handles: std::collections::HashMap<
        String,
        Handle<voxel_svo::VoxelVolumeAsset>,
    >,
}

#[derive(Resource)]
pub(super) struct EditModeCameraMemory {
    pub(super) last_edit_mode: CameraModeKind,
    pub(super) was_editor_enabled: bool,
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
pub(super) struct TelemetryThrottle {
    pub(super) timer: Timer,
    pub(super) last_dag_node_count: usize,
    pub(super) cached_world_dag_ratio: f32,
    pub(super) last_terrain_edits_len: usize,
}

impl Default for TelemetryThrottle {
    fn default() -> Self {
        Self {
            timer: Timer::from_seconds(0.2, TimerMode::Repeating),
            last_dag_node_count: 0,
            cached_world_dag_ratio: 1.0,
            last_terrain_edits_len: 0,
        }
    }
}

pub(super) struct LevelEditorBridge {
    pub(super) state: UiStateHandle<LevelEditorSnapshot>,
    pub(super) telemetry: UiStateHandle<TelemetrySnapshot>,
    pub(super) commands: UiCommandSender<LevelEditorCommand>,
}

pub(super) static EDITOR_BRIDGE: OnceLock<LevelEditorBridge> = OnceLock::new();

pub(super) fn editor_bridge() -> &'static LevelEditorBridge {
    EDITOR_BRIDGE
        .get()
        .expect("LevelEditorBridge initialized before launch_app")
}

pub(super) fn active_static_profile(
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
            CameraModeKind::FreeFly
            | CameraModeKind::FpsCharacter
            | CameraModeKind::ThirdPersonFollow => {
                &PROFILE_EDIT_FREEFLY
            },
        }
    }
}
