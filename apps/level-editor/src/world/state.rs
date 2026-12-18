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
pub struct SceneEntityEntry {
    pub bits: u64,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TelemetrySnapshot {
    pub fps: f32,
    pub frame_ms: f32,
    pub svo_nodes: usize,
    pub left_badges: Vec<InspectorField>,
    pub play_hud_fields: Vec<InspectorField>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlueprintEntry {
    pub id: String,
    pub name: String,
    pub dimensions: [u32; 3],
    pub dag_nodes: usize,
    pub sockets: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimArchetypeEntry {
    pub id: u16,
    pub name: String,
    pub category: String,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LevelEditorSnapshot {
    pub editor_enabled: bool,
    pub active_tool: EditorTool,
    pub gizmo_mode: GizmoMode,
    pub camera_mode: CameraModeKind,
    pub undo_len: usize,
    pub redo_len: usize,
    pub show_test_gizmo: bool,
    pub palette_open: bool,
    pub status: String,
    pub scene_entities: Vec<SceneEntityEntry>,
    pub selected_entity_bits: Vec<u64>,
    pub selected_is_voxel_volume: bool,
    pub selected_volume_sockets: Vec<String>,
    pub voxel_region: Option<(IVec3, IVec3)>,
    pub voxel_move_delta: Option<IVec3>,
    pub clipboard_voxels: usize,
    pub blueprints: Vec<BlueprintEntry>,
    pub selected_blueprint_id: Option<String>,
    pub blueprint_spawn_as_entity: bool,
    pub inspector_sections: Vec<InspectorSection>,
    pub logs: Vec<LogEntry>,
    pub sim_active: bool,
    pub sim_paused: bool,
    pub sim_speed: f32,
    pub sim_tick: u64,
    pub sim_time_of_day: f32,
    pub sim_day_of_year: u32,
    pub sim_year: u32,
    pub sim_season: String,
    pub sim_solar_mult: f32,
    pub sim_work_mult: f32,
    pub sim_growth_mult: f32,
    pub sim_entity_count: usize,
    pub sim_seed: u64,
    pub sim_open_world: bool,
    pub sim_voxel_scale: f32,
    pub sim_state_hash: u64,
    pub sim_show_sector_grid: bool,
    pub sim_surface_readout: SurfaceReadoutSnapshot,
    pub sim_conservation_ok: bool,
    pub sim_conservation_text: String,
    pub sim_open_contracts: usize,
    pub sim_worn_sectors: usize,
    pub sim_show_trample_wear: bool,
    pub sim_show_haul_routes: bool,
    pub sim_archetypes: Vec<SimArchetypeEntry>,
    pub sim_selected_archetype_id: Option<u16>,
    pub build_fingerprint: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurfaceReadoutSnapshot {
    pub valid: bool,
    pub world_pos_m: [f32; 3],
    pub sector_face: u8,
    pub sector_gx: i32,
    pub sector_gz: i32,
    pub substrate: String,
    pub water_depth_m: f32,
    pub water_table_depth_q8: u16,
    pub soil_fertility_q8: u8,
    pub wind_dir_deg: f32,
    pub wind_speed_mps: f32,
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
            build_fingerprint: option_env!("CTX_BUILD_FINGERPRINT")
                .unwrap_or("level-editor-unfingerprinted")
                .to_string(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum LevelEditorCommand {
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
pub struct SavedSvoSlot {
    pub bytes: Option<Vec<u8>>,
    pub status: String,
    pub show_test_gizmo: bool,
    pub sim_show_sector_grid: bool,
    pub sim_show_trample_wear: bool,
    pub sim_show_haul_routes: bool,
    pub sim_selected_archetype_id: Option<u16>,
    pub palette_open: bool,
    pub blueprint_spawn_as_entity: bool,
}

/// Caches `Handle<VoxelVolumeAsset>` per blueprint ID so repeatedly spawning
/// the same blueprint as a dynamic entity shares one GPU slab (CoW).
#[derive(Resource, Default)]
pub struct BlueprintAssetCache {
    pub handles: std::collections::HashMap<
        String,
        Handle<voxel_svo::VoxelVolumeAsset>,
    >,
}

#[derive(Resource)]
pub struct EditModeCameraMemory {
    pub last_edit_mode: CameraModeKind,
    pub was_editor_enabled: bool,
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
pub struct TelemetryThrottle {
    pub timer: Timer,
    pub last_dag_node_count: usize,
    pub cached_world_dag_ratio: f32,
    pub last_terrain_edits_len: usize,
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

pub struct LevelEditorBridge {
    pub state: UiStateHandle<LevelEditorSnapshot>,
    pub telemetry: UiStateHandle<TelemetrySnapshot>,
    pub commands: UiCommandSender<LevelEditorCommand>,
}

pub(super) static EDITOR_BRIDGE: OnceLock<LevelEditorBridge> = OnceLock::new();

/// Returns `true` while `EDITOR_BRIDGE` `OnceLock` has not been initialized
/// (must remain `true` in headless integration tests).
pub fn editor_bridge_is_uninitialized() -> bool {
    EDITOR_BRIDGE.get().is_none()
}

pub(super) fn editor_bridge() -> &'static LevelEditorBridge {
    EDITOR_BRIDGE
        .get()
        .expect("LevelEditorBridge initialized before launch_app")
}

pub fn active_static_profile(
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
