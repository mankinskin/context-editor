//! RTS world setup, terrain streaming, true 3D `PickTarget` raycasting,
//! `Possessed <-> Strategic` protagonist handoff, `MMB` orbit, `RTS_MARQUEE`
//! box-selection, `DirectSquad` retinue management, and blueprint placement.

use std::{
    collections::HashMap,
    sync::OnceLock,
};

use bevy::{
    diagnostic::FrameCount,
    ecs::system::SystemParam,
    prelude::*,
    window::PrimaryWindow,
};
use camera_rig::{
    handoff_orbit_to_third_person,
    handoff_third_person_to_orbit,
    CameraModeKind,
    CameraPose,
    CameraRigSettings,
};
use diagram_render::DiagramDrawBuffer;
use kernel_input::{
    ActionState,
    ActiveProfile,
    AxisState,
    CaptureChain,
    CaptureTargetId,
    GlobalAction,
    PointerCaptureState,
    UiInputGate,
};
use kernel_introspect::FrameMetrics;
use sim_core::{
    build_canonical_scenario,
    build_p0_lockstep_world,
    dist_sq_xz,
    fixed_math::FIXED_SCALE,
    lockstep::step_canonical_scenario_batch,
    raycast_pick_target_bevy_interpolated,
    raycast_terrain_target_bevy,
    render_vec3_to_world_pos,
    snap_to_grid,
    validate_blueprint_placement,
    world_geo::compute_sector_weather,
    world_pos_to_render_vec3,
    ArchetypeCategory,
    ArchetypeId,
    AvatarStance,
    Bam16,
    BlueprintGhostPreview,
    CanonicalScenario,
    ContractKind,
    ControlMode,
    EntityFlags,
    EntityLifecycle,
    EntitySpawnSpec,
    FactionId,
    FloatingOrigin,
    GeologyConfig,
    GeologyTerrainQuery,
    ItemKind,
    OwnerId,
    PickFilter,
    PickTarget,
    PlacementInvalidReason,
    ProceduralGeology,
    RecipeId,
    SelectedSimEntities,
    SimCommand,
    SimConfig,
    SimControl,
    SimEntityId,
    SimEntityVisual,
    SimTelemetry,
    SimVisualInterpolation,
    SimWorld,
    SimWorldRes,
    TerrainEditOp,
    TerrainQuery,
    ThemeId,
    WorkerTask,
    WorldPos,
    DEFAULT_SURFACE_VOXEL_SCALE_M,
    INTERACT_RANGE_SQ,
    P0_LOCKSTEP_TARGET_TICK,
};
#[cfg(target_arch = "wasm32")]
use sim_core::{
    entity_pick_bounds,
    world_geo::SurfaceWearMap,
    ArchetypeRegistry,
    EntityPickBounds,
    TerrainEditLog,
};
use ui_shell::{
    badges_meaningfully_changed,
    project_world_to_screen_px,
    ProjectedBadge,
    ProjectedBadgeKind,
    ProjectedTone,
    UiCommandSender,
    UiCommands,
    UiState,
    UiStateHandle,
    DEFAULT_MAX_PROJECTED_BADGES,
};
use voxel_svo::{
    RegionPager,
    VoxelWorld,
    WorldGenConfig,
    WorldMapMode,
};

use crate::keymap::{
    EconRtsAction,
    RtsAction,
    PROFILE_POSSESSED,
    PROFILE_RTS_MODAL,
    PROFILE_STRATEGIC_RTS,
};

/// Pointer capture target for `LMB` RTS marquee box-selection.
pub const RTS_MARQUEE: CaptureTargetId = CaptureTargetId("econ_rts.marquee");

/// Ordered capture chain: UI widgets > RTS marquee > Camera rig (`MMB` orbit).
pub const ECON_RTS_CAPTURE_CHAIN: CaptureChain = CaptureChain(&[
    CaptureTargetId::UI_WIDGET,
    RTS_MARQUEE,
    CaptureTargetId::CAMERA_RIG,
]);

const _: () = {
    ECON_RTS_CAPTURE_CHAIN.validate();
};

pub const DEFAULT_RETINUE_CAP: usize = 5;
pub const MARQUEE_DRAG_THRESHOLD_PX: f32 = 6.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteProgressSummary {
    pub target_archetype: ArchetypeId,
    pub target_label: String,
    pub work_done: u32,
    pub work_total: u32,
    pub materials: Vec<(ItemKind, u32, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductionSummary {
    pub active_recipe: Option<RecipeId>,
    pub available_recipes: Vec<RecipeId>,
    pub assigned_workers: usize,
    pub max_workers: u8,
    pub progress_ticks: u32,
    pub work_ticks: u32,
    pub inputs: Vec<(ItemKind, u32)>,
    pub outputs: Vec<(ItemKind, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StockpileRowSummary {
    pub id: SimEntityId,
    pub label: String,
    pub mass_cur: u32,
    pub mass_max: u32,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContractRowSummary {
    pub id: u64,
    pub kind_label: String,
    pub target_label: String,
    pub claimed_by: Option<SimEntityId>,
    pub priority: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelectedEntitySummary {
    pub id: SimEntityId,
    pub role: String,
    pub faction: u16,
    pub control_mode: String,
    pub world_pos_m: [f32; 3],
    pub archetype: String,
    pub archetype_id: ArchetypeId,
    pub lifecycle: String,
    pub job_label: String,
    pub equipped_tool: Option<String>,
    pub tool_durability: Option<(u16, u16)>,
    pub hitched_cart: Option<SimEntityId>,
    pub carried_items: Vec<(ItemKind, u32)>,
    pub storage_items: Vec<(ItemKind, u32)>,
    pub storage_mass: (u32, u32),
    pub site_progress: Option<SiteProgressSummary>,
    pub production: Option<ProductionSummary>,
    pub deposit_yields: Vec<(ItemKind, u32)>,
    pub deposit_is_finite: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectedOverlayState {
    pub frame: u64,
    pub camera_revision: u64,
    pub badges: Vec<ProjectedBadge>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RtsSnapshot {
    pub tick: u64,
    pub paused: bool,
    pub speed: f32,
    pub time_of_day: f32,
    pub day_of_year: u32,
    pub year: u32,
    pub season: String,
    pub solar_mult: f32,
    pub work_mult: f32,
    pub growth_mult: f32,
    pub entity_count: usize,
    pub selected_count: usize,
    pub grid_snap: bool,
    pub open_world: bool,
    pub placement_label: Option<String>,
    pub fps: f32,
    pub loaded_regions: usize,
    // P0.4a extended telemetry & UX state:
    pub state_hash: u64,
    pub protagonist_id: Option<SimEntityId>,
    pub protagonist_mode: String,
    pub protagonist_stance: String,
    pub retinue_used: usize,
    pub retinue_cap: usize,
    pub selected_summary: Vec<SelectedEntitySummary>,
    pub build_drawer_open: bool,
    pub placing_archetype: Option<String>,
    pub placement_yaw_deg: f32,
    pub placement_suitability: Option<String>,
    pub placement_status: String,
    pub placement_reason: String,
    pub placement_error: Option<String>,
    pub pending_blueprint_count: usize,
    pub wind_dir_deg: f32,
    pub hovered_substrate: Option<String>,
    pub marquee_rect: Option<[f32; 4]>,
    // P0.4b modal & mode indicators:
    pub palette_open: bool,
    pub is_possessed: bool,
    pub is_first_person: bool,
    // P1.5a theme, local stocks, overlays, ledger, hand-craft & scenario state:
    pub theme: ThemeId,
    pub local_stocks: Vec<(ItemKind, u32)>,
    pub ledger_open: bool,
    pub ledger_tab: u8,
    pub hand_craft_open: bool,
    pub has_workbench: bool,
    pub workbench_id: Option<SimEntityId>,
    pub mass_conserved: bool,
    pub stockpile_rows: Vec<StockpileRowSummary>,
    pub contract_rows: Vec<ContractRowSummary>,
    pub active_scenario: Option<String>,
    // P1.7 E2E DOM attributes:
    pub selected_ids_attr: String,
    pub camera_mode_attr: String,
    // IT-2 content-addressed build fingerprint:
    pub build_fingerprint: String,
}

#[derive(Clone, Debug)]
pub enum RtsUiCmd {
    TogglePause,
    StepOnce,
    SetSpeed(f32),
    ToggleGridSnap,
    ToggleMapMode,
    SelectAllUnits,
    StartPlacement(Option<ArchetypeId>),
    PossessProtagonist,
    ExitPossession,
    CycleAvatarStance,
    ReleaseToAutonomous,
    ToggleBuildDrawer,
    RotateBlueprint(f32),
    ApplyTestCrater,
    RunP0Lockstep,
    RunCanonicalScenario(CanonicalScenario),
    ResetSandbox,
    SetPaletteOpen(bool),
    ExecutePaletteAction(String),
    ToggleTheme,
    ToggleLedger,
    SetLedgerTab(u8),
    ToggleHandCraft,
    CraftHandRecipe(RecipeId),
    CancelConstruction(SimEntityId),
    SetBuildingRecipe(SimEntityId, RecipeId),
    RepairSelectedTool(SimEntityId),
    SelectEntity(SimEntityId),
}

pub struct RtsBridge {
    pub state: UiStateHandle<RtsSnapshot>,
    pub overlays: UiStateHandle<ProjectedOverlayState>,
    pub cmds: UiCommandSender<RtsUiCmd>,
}

pub static BRIDGE: OnceLock<RtsBridge> = OnceLock::new();

pub fn bridge() -> &'static RtsBridge {
    BRIDGE.get().expect("econ-rts bridge initialized")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementSuitability {
    Valid,
    Blocked(PlacementInvalidReason),
}

impl PlacementSuitability {
    pub fn is_valid(self) -> bool {
        matches!(self, Self::Valid)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Valid => "Valid",
            Self::Blocked(reason) => reason.label(),
        }
    }
}

#[derive(Clone)]
pub struct ActiveScenarioRunner {
    pub scenario: CanonicalScenario,
    pub geology_cfg: GeologyConfig,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RaycastCacheKey {
    cursor_bits: [u32; 2],
    cam_matrix_bits: [u32; 16],
    tick: u64,
    alpha_bits: u32,
    terrain_ops_len: usize,
    entities_len: usize,
}

#[derive(Resource)]
pub struct RtsSelectionState {
    pub selected_units: Vec<SimEntityId>,
    pub protagonist_id: Option<SimEntityId>,
    pub influence_retinue_cap: usize,
    pub placement_archetype: Option<ArchetypeId>,
    pub placement_yaw_deg: f32,
    pub placement_suitability: Option<PlacementSuitability>,
    pub placement_error: Option<String>,
    pub placement_ghost_world_pos_fp: Option<WorldPos>,
    pub grid_snap: bool,
    pub build_drawer_open: bool,
    pub hover_pick: PickTarget,
    pub hover_world_pos: Option<Vec3>,
    pub hover_raycast_cache:
        Option<(RaycastCacheKey, PickTarget, Option<Vec3>)>,
    pub marquee_start: Option<Vec2>,
    pub marquee_current: Option<Vec2>,
    pub prev_camera_mode: Option<CameraModeKind>,
    pub palette_open: bool,
    // P1.5a additions:
    pub theme: ThemeId,
    pub ledger_open: bool,
    pub ledger_tab: u8,
    pub hand_craft_open: bool,
    pub control_groups: [Vec<SimEntityId>; 9],
    pub last_group_recall: Option<(usize, f64)>,
    pub subgroup_cursor: usize,
    pub active_scenario_runner: Option<ActiveScenarioRunner>,
    // P1.7 telemetry:
    pub last_enqueued_cmd: Option<String>,
    pub last_applied_tick: u64,
}

impl Default for RtsSelectionState {
    fn default() -> Self {
        Self {
            selected_units: Vec::new(),
            protagonist_id: None,
            influence_retinue_cap: DEFAULT_RETINUE_CAP,
            placement_archetype: None,
            placement_yaw_deg: 0.0,
            placement_suitability: None,
            placement_error: None,
            placement_ghost_world_pos_fp: None,
            grid_snap: false,
            build_drawer_open: false,
            hover_pick: PickTarget::None,
            hover_world_pos: None,
            hover_raycast_cache: None,
            marquee_start: None,
            marquee_current: None,
            prev_camera_mode: None,
            palette_open: false,
            theme: ThemeId::Medieval,
            ledger_open: false,
            ledger_tab: 0,
            hand_craft_open: false,
            control_groups: Default::default(),
            last_group_recall: None,
            subgroup_cursor: 0,
            active_scenario_runner: None,
            last_enqueued_cmd: None,
            last_applied_tick: 0,
        }
    }
}

pub fn find_walkable_spawn(
    terrain: &dyn TerrainQuery,
    start_x_m: i64,
    start_z_m: i64,
) -> WorldPos {
    let radius = (FIXED_SCALE as i32) / 2;
    for ring in 0..=24i64 {
        for dz in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs() != ring && dz.abs() != ring {
                    continue;
                }
                let candidate = WorldPos::from_whole_meters(
                    start_x_m + dx * 2,
                    0,
                    start_z_m + dz * 2,
                );
                if let Some(sample) = terrain.sample_surface(candidate) {
                    if sample.water_depth() == 0
                        && terrain.is_walkable(candidate, radius)
                    {
                        return WorldPos::new(
                            candidate.x,
                            sample.ground_y,
                            candidate.z,
                        );
                    }
                }
            }
        }
    }
    WorldPos::from_whole_meters(start_x_m, 0, start_z_m)
}

fn populate_sandbox_world(
    sim: &mut SimWorld,
    cfg: &WorldGenConfig,
) {
    let geology = cfg.geology();
    let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;
    let edits_snapshot = sim.terrain_edits.clone();
    let terrain = GeologyTerrainQuery::new(&geology, &edits_snapshot);

    sim.populate_valley_ecology(&terrain, 48);

    let faction = FactionId(1);
    let prot_pos = find_walkable_spawn(&terrain, river_x_m - 8, 0);
    let prot_id = sim.entities.spawn(EntitySpawnSpec {
        archetype_id: ArchetypeId::PROTAGONIST,
        faction,
        owner: OwnerId::Faction(faction),
        flags: EntityFlags::MOBILE,
        pos: prot_pos,
        yaw: Bam16::ZERO,
        max_speed_units_s: 6 * FIXED_SCALE as i32,
        radius_units: FIXED_SCALE as i32 / 2,
        sector_id: sim
            .config
            .topology
            .sector_id_of(prot_pos, sim.config.sector_size_fp),
        control_mode: ControlMode::Autonomous,
        avatar_stance: AvatarStance::SelfCareAndLocalLead,
    });
    sim.init_entity_economy_tables(prot_id, ArchetypeId::PROTAGONIST);

    for (dx, dz) in [(8i64, 2i64), (10, -2), (6, -4)] {
        let wpos = find_walkable_spawn(&terrain, river_x_m + dx, dz);
        let wid = sim.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::PIONEER,
            faction,
            owner: OwnerId::Faction(faction),
            flags: EntityFlags::MOBILE,
            pos: wpos,
            yaw: Bam16::ZERO,
            max_speed_units_s: (9 * FIXED_SCALE as i32) / 2,
            radius_units: (45 * FIXED_SCALE as i32) / 100,
            sector_id: sim
                .config
                .topology
                .sector_id_of(wpos, sim.config.sector_size_fp),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::SelfCareAndLocalLead,
        });
        sim.init_entity_economy_tables(wid, ArchetypeId::PIONEER);
    }

    let extra_offsets = [
        (4i64, 4i64),
        (12, 0),
        (8, -4),
        (4, -2),
        (12, 4),
        (6, 4),
        (10, 4),
        (14, -2),
    ];
    for idx in 0..e2e_extra_pioneers() {
        let (dx, dz) = extra_offsets[idx % extra_offsets.len()];
        let wpos = find_walkable_spawn(&terrain, river_x_m + dx, dz);
        let wid = sim.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::PIONEER,
            faction,
            owner: OwnerId::Faction(faction),
            flags: EntityFlags::MOBILE,
            pos: wpos,
            yaw: Bam16::ZERO,
            max_speed_units_s: (9 * FIXED_SCALE as i32) / 2,
            radius_units: (45 * FIXED_SCALE as i32) / 100,
            sector_id: sim
                .config
                .topology
                .sector_id_of(wpos, sim.config.sector_size_fp),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::SelfCareAndLocalLead,
        });
        sim.init_entity_economy_tables(wid, ArchetypeId::PIONEER);
    }

    sim.step(&terrain);
}

pub fn setup_econ_rts(
    mut commands: Commands,
    mut vw: ResMut<VoxelWorld>,
    mut pager: ResMut<RegionPager>,
    mut cfg: ResMut<WorldGenConfig>,
    mut origin: ResMut<FloatingOrigin>,
    mut sim: ResMut<SimWorldRes>,
    mut rig: ResMut<CameraRigSettings>,
    mut sel: ResMut<RtsSelectionState>,
) {
    *cfg = WorldGenConfig {
        seed: WorldGenConfig::default().seed,
        mode: WorldMapMode::OpenWorld {
            region_size: 32,
            active_radius_regions: 2,
        },
        voxel_scale: DEFAULT_SURFACE_VOXEL_SCALE_M,
        svo_origin: IVec3::new(128, 4, 128),
        world_origin: WorldPos::ZERO,
        ..Default::default()
    };
    origin.world_origin = cfg.world_origin;
    sim.0 = SimWorld::new(cfg.seed, SimConfig::default());

    let geology = cfg.geology();
    let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;
    pager.reset(&mut vw);
    pager.stream_around_focus_with_edits(
        &mut vw,
        &cfg,
        Vec2::new(river_x_m as f32, 0.0),
        25,
        &sim.0.terrain_edits,
    );

    populate_sandbox_world(&mut sim.0, &cfg);

    // Identify protagonist entity ID.
    sel.protagonist_id = find_protagonist_id(&sim.0);

    let edits_snapshot = sim.0.terrain_edits.clone();
    let terrain = GeologyTerrainQuery::new(&geology, &edits_snapshot);
    let prot_pos = sel
        .protagonist_id
        .and_then(|pid| sim.0.entity_position(pid))
        .unwrap_or_else(|| find_walkable_spawn(&terrain, river_x_m - 8, 0));
    let prot_render = world_pos_to_render_vec3(prot_pos, &origin, &cfg);
    let river_sample = terrain
        .sample_surface(WorldPos::from_whole_meters(river_x_m, 0, 0))
        .unwrap_or_default();
    let river_focus = world_pos_to_render_vec3(
        WorldPos::new(
            river_x_m * FIXED_SCALE,
            river_sample.water_surface_y.max(river_sample.ground_y),
            0,
        ),
        &origin,
        &cfg,
    );
    rig.mode = CameraModeKind::OrbitFocus;
    rig.orbit_allow_rmb = false;
    rig.orbit_allow_mmb = true;
    rig.orbit_target = river_focus;
    rig.orbit_distance = 56.0;
    rig.follow_target = prot_render;
    rig.follow_distance = 6.0;
    rig.possession_zoom_handoff_distance = 12.0;
    rig.protagonist_anchored = true;
    sel.prev_camera_mode = Some(rig.mode);

    let (cam_pos, cam_rot) = camera_rig::orbit_pose_clamped(
        rig.orbit_target,
        rig.orbit_distance,
        rig.max_orbit_distance,
        0.65,
        -0.78,
    );

    commands.spawn((
        Camera3d::default(),
        CameraPose {
            yaw: 0.65,
            pitch: -0.78,
        },
        Transform::from_translation(cam_pos).with_rotation(cam_rot),
    ));
}

pub fn propose_rts_marquee_capture(
    mouse: Res<ButtonInput<MouseButton>>,
    gate: Res<UiInputGate>,
    rig: Res<CameraRigSettings>,
    mut capture: ResMut<PointerCaptureState>,
) {
    if gate.pointer_over_ui || gate.pointer_dragging_ui {
        return;
    }
    if rig.mode != CameraModeKind::ThirdPersonFollow
        && mouse.just_pressed(MouseButton::Left)
    {
        capture.propose(RTS_MARQUEE, MouseButton::Left);
    }
}

#[derive(SystemParam)]
pub struct RtsSimParams<'w> {
    vw: ResMut<'w, VoxelWorld>,
    pager: ResMut<'w, RegionPager>,
    cfg: ResMut<'w, WorldGenConfig>,
    origin: ResMut<'w, FloatingOrigin>,
    sim: ResMut<'w, SimWorldRes>,
    control: ResMut<'w, SimControl>,
    selected_vis: ResMut<'w, SelectedSimEntities>,
    ghost: ResMut<'w, BlueprintGhostPreview>,
    interp: Res<'w, SimVisualInterpolation>,
}

#[allow(clippy::too_many_arguments)]
pub fn update_econ_rts(
    time: Res<Time>,
    actions: Res<ActionState<EconRtsAction>>,
    global_actions: Res<ActionState<GlobalAction>>,
    axes: Res<AxisState>,
    mut active_profile: ResMut<ActiveProfile<EconRtsAction>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut camera_q: Query<(&Camera, &Transform, &mut CameraPose), With<Camera3d>>,
    gate: Res<UiInputGate>,
    capture: Res<PointerCaptureState>,
    mut sp: RtsSimParams,
    mut rig: ResMut<CameraRigSettings>,
    mut sel: ResMut<RtsSelectionState>,
    mut diagram: ResMut<DiagramDrawBuffer>,
    ui_cmds: Res<UiCommands<RtsUiCmd>>,
    mut stream_state: Local<(Option<(IVec2, WorldMapMode, u64)>, bool)>,
) {
    let (ref mut stream_cache, ref mut stream_pending) = *stream_state;
    let vw = &mut *sp.vw;
    let pager = &mut *sp.pager;
    let cfg = &mut *sp.cfg;
    let origin = &mut *sp.origin;
    let sim = &mut *sp.sim;
    let control = &mut *sp.control;
    let interp = &*sp.interp;

    if sim.0.pending_commands().is_empty() {
        sel.last_applied_tick = sim.0.clock.tick;
    }

    if sel.protagonist_id.is_none() {
        sel.protagonist_id = find_protagonist_id(&sim.0);
    }

    // 1. Drain UI commands.
    for cmd in ui_cmds.drain() {
        match cmd {
            RtsUiCmd::TogglePause => {
                control.paused = !control.paused;
            },
            RtsUiCmd::StepOnce => {
                control.paused = true;
                control.step_once_requested = true;
            },
            RtsUiCmd::SetSpeed(s) => {
                control.speed_multiplier = s.clamp(0.25, 10.0);
            },
            RtsUiCmd::ToggleGridSnap => {
                sel.grid_snap = !sel.grid_snap;
            },
            RtsUiCmd::ToggleMapMode => {
                cfg.mode = match cfg.mode {
                    WorldMapMode::OpenWorld { .. } =>
                        WorldMapMode::BoundedMap {
                            size_x: 64,
                            size_z: 64,
                        },
                    WorldMapMode::BoundedMap { .. } =>
                        WorldMapMode::OpenWorld {
                            region_size: 32,
                            active_radius_regions: 2,
                        },
                };
                let river_x_m =
                    cfg.geology().river_center_x_fp(0) / FIXED_SCALE;
                pager.reset(vw);
                pager.stream_around_focus_with_edits(
                    vw,
                    cfg,
                    Vec2::new(river_x_m as f32, 0.0),
                    25,
                    &sim.0.terrain_edits,
                );
            },
            RtsUiCmd::SelectAllUnits => {
                sel.selected_units = collect_mobile_units(&sim.0);
            },
            RtsUiCmd::StartPlacement(arch) => {
                sel.placement_archetype = arch;
                sel.placement_error = None;
                if arch.is_some() {
                    sel.build_drawer_open = true;
                }
            },
            RtsUiCmd::PossessProtagonist => {
                possess_protagonist(&sim.0, origin, cfg, &mut rig, &sel);
            },
            RtsUiCmd::ExitPossession => {
                exit_possession(&mut sim.0, &mut rig, &sel);
            },
            RtsUiCmd::CycleAvatarStance => {
                if let Some(pid) = sel.protagonist_id {
                    if let Some(slot) = sim.0.entities.slot_of(pid) {
                        let next_stance =
                            match sim.0.entities.avatar_stances[slot] {
                                AvatarStance::SelfCareAndLocalLead =>
                                    AvatarStance::HoldAndGuard,
                                AvatarStance::HoldAndGuard =>
                                    AvatarStance::FollowActiveOrder,
                                AvatarStance::FollowActiveOrder =>
                                    AvatarStance::SelfCareAndLocalLead,
                            };
                        let tick = sim.0.clock.tick;
                        sim.0.enqueue_command(
                            tick,
                            FactionId(1),
                            SimCommand::SetAvatarStance {
                                entity_id: pid,
                                stance: next_stance,
                            },
                        );
                    }
                }
            },
            RtsUiCmd::ReleaseToAutonomous => {
                release_selected_to_autonomous(&mut sim.0, &sel.selected_units);
            },
            RtsUiCmd::ToggleBuildDrawer => {
                sel.build_drawer_open = !sel.build_drawer_open;
            },
            RtsUiCmd::RotateBlueprint(delta_deg) => {
                sel.placement_yaw_deg =
                    (sel.placement_yaw_deg + delta_deg).rem_euclid(360.0);
            },
            RtsUiCmd::ApplyTestCrater => {
                let geology = cfg.geology();
                let mut center = if !gate.pointer_over_ui {
                    sel.hover_pick.world_pos().unwrap_or_else(|| {
                        render_vec3_to_world_pos(rig.orbit_target, origin, cfg)
                    })
                } else {
                    render_vec3_to_world_pos(rig.orbit_target, origin, cfg)
                };
                if let Some(sample) =
                    geology.sample_surface(center, &sim.0.terrain_edits)
                {
                    if sample.water_depth() > 0 {
                        let river_x_fp = geology.river_center_x_fp(center.z);
                        center.x = river_x_fp + 10 * FIXED_SCALE;
                    }
                }
                if let Some(sample) =
                    geology.sample_surface(center, &sim.0.terrain_edits)
                {
                    center.y = sample.ground_y;
                }
                let tick = sim.0.clock.tick;
                sim.0.enqueue_command(
                    tick,
                    FactionId(1),
                    SimCommand::ApplyTerrainEdit(TerrainEditOp::CraterImpact {
                        center,
                        radius_fp: (13 * FIXED_SCALE) / 2,
                        depth_fp: 4 * FIXED_SCALE,
                        rim_height_fp: (3 * FIXED_SCALE) / 2,
                    }),
                );
                let river_x_fp = geology.river_center_x_fp(center.z);
                let frame_pos = WorldPos::new(
                    (center.x + river_x_fp) / 2,
                    center.y,
                    center.z,
                );
                rig.orbit_target =
                    world_pos_to_render_vec3(frame_pos, origin, cfg);
                rig.orbit_distance = rig.orbit_distance.max(52.0);
            },
            RtsUiCmd::RunP0Lockstep => {
                sel.active_scenario_runner = None;
                let (lockstep_world, geology_cfg) = build_p0_lockstep_world();
                cfg.seed = geology_cfg.world_seed;
                cfg.world_origin = WorldPos::ZERO;
                origin.world_origin = cfg.world_origin;
                sim.0 = lockstep_world;

                let geology = cfg.geology();
                let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;
                pager.reset(vw);
                pager.stream_around_focus_with_edits(
                    vw,
                    cfg,
                    Vec2::new(river_x_m as f32, 0.0),
                    25,
                    &sim.0.terrain_edits,
                );

                sel.selected_units.clear();
                sel.protagonist_id = None;
                sel.placement_archetype = None;
                sel.placement_suitability = None;
                sel.placement_error = None;
                sel.placement_ghost_world_pos_fp = None;
                sel.marquee_start = None;
                sel.marquee_current = None;
                sel.control_groups = Default::default();
                sp.selected_vis.0.clear();
                *sp.ghost = BlueprintGhostPreview::default();

                if rig.mode == CameraModeKind::ThirdPersonFollow {
                    handoff_third_person_to_orbit(&mut rig);
                }
                let river_wp = WorldPos::from_whole_meters(river_x_m, 0, 0);
                let surface_y_fp = geology
                    .sample_surface(river_wp, &sim.0.terrain_edits)
                    .map_or(0, |s| s.water_surface_y.max(s.ground_y));
                rig.orbit_target = world_pos_to_render_vec3(
                    WorldPos::new(river_x_m * FIXED_SCALE, surface_y_fp, 0),
                    origin,
                    cfg,
                );
                rig.orbit_distance = 56.0;
                if let Ok((_, _, mut pose)) = camera_q.single_mut() {
                    pose.yaw = 0.65;
                    pose.pitch = -0.78;
                }
                *stream_cache = None;
                sel.prev_camera_mode = Some(rig.mode);

                control.active = true;
                control.paused = false;
                control.speed_multiplier = 4.0;
                control.step_once_requested = false;
                control.pause_at_tick = Some(P0_LOCKSTEP_TARGET_TICK);
                control.accumulator_secs = 0.0;
            },
            RtsUiCmd::RunCanonicalScenario(scenario) => {
                let (scenario_world, geology_cfg) =
                    build_canonical_scenario(scenario);
                cfg.seed = geology_cfg.world_seed;
                cfg.world_origin = WorldPos::ZERO;
                origin.world_origin = cfg.world_origin;
                sim.0 = scenario_world;

                let geology = cfg.geology();
                let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;
                pager.reset(vw);
                pager.stream_around_focus_with_edits(
                    vw,
                    cfg,
                    Vec2::new(river_x_m as f32, 0.0),
                    25,
                    &sim.0.terrain_edits,
                );

                sel.selected_units.clear();
                sel.protagonist_id = find_protagonist_id(&sim.0);
                sel.placement_archetype = None;
                sel.placement_suitability = None;
                sel.marquee_start = None;
                sel.marquee_current = None;
                sel.control_groups = Default::default();
                sp.selected_vis.0.clear();
                *sp.ghost = BlueprintGhostPreview::default();

                if rig.mode == CameraModeKind::ThirdPersonFollow {
                    handoff_third_person_to_orbit(&mut rig);
                }
                let river_wp = WorldPos::from_whole_meters(river_x_m, 0, 0);
                let surface_y_fp = geology
                    .sample_surface(river_wp, &sim.0.terrain_edits)
                    .map_or(0, |s| s.water_surface_y.max(s.ground_y));
                rig.orbit_target = world_pos_to_render_vec3(
                    WorldPos::new(river_x_m * FIXED_SCALE, surface_y_fp, 0),
                    origin,
                    cfg,
                );
                rig.orbit_distance = 56.0;
                if let Ok((_, _, mut pose)) = camera_q.single_mut() {
                    pose.yaw = 0.65;
                    pose.pitch = -0.78;
                }
                *stream_cache = None;
                sel.prev_camera_mode = Some(rig.mode);

                control.active = true;
                control.paused = true;
                control.step_once_requested = false;
                control.pause_at_tick = None;
                control.accumulator_secs = 0.0;
                sel.active_scenario_runner = Some(ActiveScenarioRunner {
                    scenario,
                    geology_cfg,
                });
            },
            RtsUiCmd::ResetSandbox => {
                sel.active_scenario_runner = None;
                cfg.seed = WorldGenConfig::default().seed;
                cfg.world_origin = WorldPos::ZERO;
                origin.world_origin = cfg.world_origin;
                sim.0 = SimWorld::new(cfg.seed, SimConfig::default());

                let geology = cfg.geology();
                let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;
                pager.reset(vw);
                pager.stream_around_focus_with_edits(
                    vw,
                    cfg,
                    Vec2::new(river_x_m as f32, 0.0),
                    25,
                    &sim.0.terrain_edits,
                );
                populate_sandbox_world(&mut sim.0, cfg);

                sel.selected_units.clear();
                sel.protagonist_id = find_protagonist_id(&sim.0);
                sel.placement_archetype = None;
                sel.placement_suitability = None;
                sel.placement_error = None;
                sel.placement_ghost_world_pos_fp = None;
                sel.marquee_start = None;
                sel.marquee_current = None;
                sel.control_groups = Default::default();
                sp.selected_vis.0.clear();
                *sp.ghost = BlueprintGhostPreview::default();

                if rig.mode == CameraModeKind::ThirdPersonFollow {
                    handoff_third_person_to_orbit(&mut rig);
                }
                let river_wp = WorldPos::from_whole_meters(river_x_m, 0, 0);
                let surface_y_fp = geology
                    .sample_surface(river_wp, &sim.0.terrain_edits)
                    .map_or(0, |s| s.water_surface_y.max(s.ground_y));
                rig.orbit_target = world_pos_to_render_vec3(
                    WorldPos::new(river_x_m * FIXED_SCALE, surface_y_fp, 0),
                    origin,
                    cfg,
                );
                rig.orbit_distance = 56.0;
                *stream_cache = None;
                sel.prev_camera_mode = Some(rig.mode);

                control.active = true;
                control.paused = false;
                control.speed_multiplier = 1.0;
                control.step_once_requested = false;
                control.pause_at_tick = None;
                control.accumulator_secs = 0.0;
            },
            RtsUiCmd::SetPaletteOpen(open) => {
                sel.palette_open = open;
            },
            RtsUiCmd::ToggleTheme => {
                sel.theme = match sel.theme {
                    ThemeId::Medieval => ThemeId::Futuristic,
                    ThemeId::Futuristic => ThemeId::Medieval,
                };
            },
            RtsUiCmd::ToggleLedger => {
                sel.ledger_open = !sel.ledger_open;
            },
            RtsUiCmd::SetLedgerTab(tab) => {
                sel.ledger_tab = tab.min(1);
                sel.ledger_open = true;
            },
            RtsUiCmd::ToggleHandCraft => {
                sel.hand_craft_open = !sel.hand_craft_open;
            },
            RtsUiCmd::CraftHandRecipe(recipe_id) => {
                let target_unit =
                    if rig.mode == CameraModeKind::ThirdPersonFollow {
                        sel.protagonist_id
                    } else {
                        sel.selected_units
                            .iter()
                            .copied()
                            .find(|&id| {
                                sim.0.entities.slot_of(id).is_some_and(|s| {
                                    !sim.0.entities.flags[s].is_stationary()
                                        && sim.0.entities.factions[s]
                                            == FactionId(1)
                                })
                            })
                            .or(sel.protagonist_id)
                    };
                if let Some(unit_id) = target_unit {
                    let tick = sim.0.clock.tick;
                    sim.0.enqueue_command(
                        tick,
                        FactionId(1),
                        SimCommand::CraftHandRecipe { unit_id, recipe_id },
                    );
                }
            },
            RtsUiCmd::CancelConstruction(site_id) => {
                let tick = sim.0.clock.tick;
                sim.0.enqueue_command(
                    tick,
                    FactionId(1),
                    SimCommand::CancelConstruction { site_id },
                );
                sel.last_enqueued_cmd = Some("CancelConstruction".to_string());
            },
            RtsUiCmd::SetBuildingRecipe(building_id, recipe_id) => {
                let tick = sim.0.clock.tick;
                sim.0.enqueue_command(
                    tick,
                    FactionId(1),
                    SimCommand::SetBuildingRecipe {
                        building_id,
                        recipe_id,
                    },
                );
            },
            RtsUiCmd::RepairSelectedTool(unit_id) => {
                if let Some(wb_id) = find_active_workbench_id(&sim.0) {
                    let tick = sim.0.clock.tick;
                    sim.0.enqueue_command(
                        tick,
                        FactionId(1),
                        SimCommand::RepairTool {
                            unit_id,
                            workbench_id: wb_id,
                        },
                    );
                }
            },
            RtsUiCmd::SelectEntity(id) => {
                if let Some(slot) = sim.0.entities.slot_of(id) {
                    sel.selected_units.clear();
                    sel.selected_units.push(id);
                    if rig.mode != CameraModeKind::ThirdPersonFollow {
                        rig.orbit_target = world_pos_to_render_vec3(
                            sim.0.entities.positions[slot],
                            origin,
                            cfg,
                        );
                    }
                }
            },
            RtsUiCmd::ExecutePaletteAction(action_id) => {
                match action_id.as_str() {
                    "rts.toggle_pause" => control.paused = !control.paused,
                    "rts.toggle_build_drawer" =>
                        sel.build_drawer_open = !sel.build_drawer_open,
                    "rts.toggle_economy_ledger" =>
                        sel.ledger_open = !sel.ledger_open,
                    "rts.toggle_hand_craft" =>
                        sel.hand_craft_open = !sel.hand_craft_open,
                    "rts.rotate_blueprint" => {
                        sel.placement_yaw_deg =
                            (sel.placement_yaw_deg + 90.0).rem_euclid(360.0);
                    },
                    "rts.toggle_grid_snap" => sel.grid_snap = !sel.grid_snap,
                    "rts.possess_protagonist" => {
                        possess_protagonist(
                            &sim.0, origin, cfg, &mut rig, &sel,
                        );
                    },
                    "rts.toggle_first_person" => {
                        if rig.mode == CameraModeKind::ThirdPersonFollow {
                            rig.first_person = !rig.first_person;
                        }
                    },
                    "rts.release_to_autonomous" => {
                        release_selected_to_autonomous(
                            &mut sim.0,
                            &sel.selected_units,
                        );
                    },
                    "rts.select_all_units" => {
                        sel.selected_units = collect_mobile_units(&sim.0);
                    },
                    "rts.cancel_construction" => {
                        cancel_selected_construction_sites(
                            &mut sim.0,
                            &sel.selected_units,
                        );
                    },
                    _ => {},
                }
            },
        }
    }

    // 1b. Bounded batch-stepping for canonical scenarios (01_bootstrap_loop, 02_depletion_and_farming).
    if let Some(runner) = sel.active_scenario_runner.clone() {
        let batch_size = match runner.scenario {
            CanonicalScenario::P0CanonicalLockstep => 180,
            CanonicalScenario::S01BootstrapLoop => 100,
            CanonicalScenario::S02DepletionAndFarming => 200,
        };
        let geology = ProceduralGeology::new(runner.geology_cfg);
        let done = step_canonical_scenario_batch(
            &mut sim.0,
            &geology,
            runner.scenario,
            batch_size,
        );
        if done {
            sel.active_scenario_runner = None;
            control.paused = true;
            control.pause_at_tick = None;
            control.accumulator_secs = 0.0;
        }
        return;
    }

    // 2. Detect camera-rig zoom handoff transitions (`ThirdPersonFollow <-> OrbitFocus`).
    let prev_mode = sel.prev_camera_mode;
    sel.prev_camera_mode = Some(rig.mode);
    if let Some(pid) = sel.protagonist_id {
        if prev_mode != Some(CameraModeKind::ThirdPersonFollow)
            && rig.mode == CameraModeKind::ThirdPersonFollow
        {
            let tick = sim.0.clock.tick;
            sim.0.enqueue_command(
                tick,
                FactionId(1),
                SimCommand::SetControlMode {
                    entity_id: pid,
                    mode: ControlMode::Possessed,
                },
            );
        } else if prev_mode == Some(CameraModeKind::ThirdPersonFollow)
            && rig.mode != CameraModeKind::ThirdPersonFollow
        {
            let tick = sim.0.clock.tick;
            sim.0.enqueue_command(
                tick,
                FactionId(1),
                SimCommand::SetAvatarStance {
                    entity_id: pid,
                    stance: AvatarStance::SelfCareAndLocalLead,
                },
            );
            sim.0.enqueue_command(
                tick,
                FactionId(1),
                SimCommand::SetControlMode {
                    entity_id: pid,
                    mode: ControlMode::Autonomous,
                },
            );
        }
    }

    // 3. ActionState<GlobalAction> & ActionState<EconRtsAction> dispatch (zero raw KeyCode polling).
    if global_actions.just_pressed(GlobalAction::OpenCommandPalette) {
        sel.palette_open = !sel.palette_open;
    }
    if global_actions.just_pressed(GlobalAction::CloseModal) {
        if sel.palette_open {
            sel.palette_open = false;
        } else if sel.hand_craft_open {
            sel.hand_craft_open = false;
        } else if sel.ledger_open {
            sel.ledger_open = false;
        } else if sel.placement_archetype.is_some() {
            sel.placement_archetype = None;
            sel.placement_error = None;
        } else if sel.build_drawer_open {
            sel.build_drawer_open = false;
        } else if rig.mode == CameraModeKind::ThirdPersonFollow {
            exit_possession(&mut sim.0, &mut rig, &sel);
        }
    }

    let shift_held = actions.pressed(EconRtsAction::Rts(RtsAction::ShiftHold));

    if !gate.keyboard_captured && !sel.palette_open {
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::TogglePause)) {
            control.paused = !control.paused;
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::ToggleGridSnap)) {
            sel.grid_snap = !sel.grid_snap;
        }
        if actions
            .just_pressed(EconRtsAction::Rts(RtsAction::ToggleBuildDrawer))
        {
            sel.build_drawer_open = !sel.build_drawer_open;
        }
        if actions
            .just_pressed(EconRtsAction::Rts(RtsAction::ToggleEconomyLedger))
        {
            sel.ledger_open = !sel.ledger_open;
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::ToggleHandCraft))
        {
            sel.hand_craft_open = !sel.hand_craft_open;
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::RotateBlueprint))
            && sel.placement_archetype.is_some()
        {
            let step = if shift_held { 15.0 } else { 90.0 };
            sel.placement_yaw_deg =
                (sel.placement_yaw_deg + step).rem_euclid(360.0);
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::SelectAllUnits)) {
            sel.selected_units = collect_mobile_units(&sim.0);
        }
        if actions
            .just_pressed(EconRtsAction::Rts(RtsAction::ReleaseToAutonomous))
        {
            release_selected_to_autonomous(&mut sim.0, &sel.selected_units);
        }
        if actions
            .just_pressed(EconRtsAction::Rts(RtsAction::CancelConstruction))
        {
            cancel_selected_construction_sites(&mut sim.0, &sel.selected_units);
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::CycleSubgroup))
            && sel.selected_units.len() > 1
        {
            sel.subgroup_cursor =
                (sel.subgroup_cursor + 1) % sel.selected_units.len();
            let focus_id = sel.selected_units[sel.subgroup_cursor];
            if let Some(slot) = sim.0.entities.slot_of(focus_id) {
                rig.orbit_target = world_pos_to_render_vec3(
                    sim.0.entities.positions[slot],
                    origin,
                    cfg,
                );
            }
        }
        if actions
            .just_pressed(EconRtsAction::Rts(RtsAction::ToggleFirstPerson))
            && rig.mode == CameraModeKind::ThirdPersonFollow
        {
            rig.first_person = !rig.first_person;
        }
        if actions
            .just_pressed(EconRtsAction::Rts(RtsAction::PossessProtagonist))
        {
            possess_protagonist(&sim.0, origin, cfg, &mut rig, &sel);
        }

        // Possessed tap actions (`E` interact, `Q` drop).
        if rig.mode == CameraModeKind::ThirdPersonFollow {
            if let Some(pid) = sel.protagonist_id {
                let interact_act = actions.just_pressed(EconRtsAction::Rts(
                    RtsAction::ContextualInteract,
                ));
                let drop_act = actions.just_pressed(EconRtsAction::Rts(
                    RtsAction::DropCarriedItem,
                ));
                if interact_act || drop_act {
                    let tick = sim.0.clock.tick;
                    sim.0.enqueue_command(
                        tick,
                        FactionId(1),
                        SimCommand::PossessedAction {
                            entity_id: pid,
                            interact_act,
                            drop_act,
                        },
                    );
                }
            }
        }

        // Control groups 1-9 (`Ctrl+1..9` assign, `1..9` recall, double-tap centers camera).
        let assign_actions = [
            RtsAction::AssignGroup1,
            RtsAction::AssignGroup2,
            RtsAction::AssignGroup3,
            RtsAction::AssignGroup4,
            RtsAction::AssignGroup5,
            RtsAction::AssignGroup6,
            RtsAction::AssignGroup7,
            RtsAction::AssignGroup8,
            RtsAction::AssignGroup9,
        ];
        for (idx, act) in assign_actions.into_iter().enumerate() {
            if actions.just_pressed(EconRtsAction::Rts(act)) {
                sel.control_groups[idx] = sel.selected_units.clone();
            }
        }
        let recall_actions = [
            RtsAction::RecallGroup1,
            RtsAction::RecallGroup2,
            RtsAction::RecallGroup3,
            RtsAction::RecallGroup4,
            RtsAction::RecallGroup5,
            RtsAction::RecallGroup6,
            RtsAction::RecallGroup7,
            RtsAction::RecallGroup8,
            RtsAction::RecallGroup9,
        ];
        let now_secs = time.elapsed_secs_f64();
        for (idx, act) in recall_actions.into_iter().enumerate() {
            if actions.just_pressed(EconRtsAction::Rts(act)) {
                sel.control_groups[idx]
                    .retain(|id| sim.0.entities.slot_of(*id).is_some());
                if !sel.control_groups[idx].is_empty() {
                    sel.selected_units = sel.control_groups[idx].clone();
                    let is_double_tap = sel.last_group_recall.is_some_and(
                        |(prev_i, prev_t)| {
                            prev_i == idx && (now_secs - prev_t) <= 0.3
                        },
                    );
                    if is_double_tap
                        && rig.mode != CameraModeKind::ThirdPersonFollow
                    {
                        let mut sum = Vec3::ZERO;
                        let mut cnt = 0usize;
                        for &id in &sel.selected_units {
                            if let Some(slot) = sim.0.entities.slot_of(id) {
                                sum += world_pos_to_render_vec3(
                                    sim.0.entities.positions[slot],
                                    origin,
                                    cfg,
                                );
                                cnt += 1;
                            }
                        }
                        if cnt > 0 {
                            rig.orbit_target = sum / (cnt as f32);
                        }
                    }
                    sel.last_group_recall = Some((idx, now_secs));
                }
            }
        }
    }

    // Dynamically sync ActiveProfile between Modal, Possessed, and Strategic RTS.
    let target_profile = if sel.palette_open {
        &PROFILE_RTS_MODAL
    } else if rig.mode == CameraModeKind::ThirdPersonFollow {
        &PROFILE_POSSESSED
    } else {
        &PROFILE_STRATEGIC_RTS
    };
    active_profile.set_static(target_profile);

    // 4. Stream open-world regions around camera focus using canonical coordinate math.
    let focus_render = if rig.mode == CameraModeKind::ThirdPersonFollow {
        rig.follow_target
    } else {
        rig.orbit_target
    };
    let svo_origin = cfg.svo_origin.as_vec3();
    let focus_world = Vec2::new(
        (focus_render.x - svo_origin.x) * cfg.voxel_scale,
        (focus_render.z - svo_origin.z) * cfg.voxel_scale,
    );
    let region_size = match cfg.mode {
        WorldMapMode::OpenWorld { region_size, .. } =>
            region_size.max(8) as i32,
        WorldMapMode::BoundedMap { .. } => 1,
    };
    let rel_focus = cfg.world_to_rel_voxel_xz(focus_world.x, focus_world.y);
    let center_region = IVec2::new(
        (rel_focus.x.floor() as i32).div_euclid(region_size),
        (rel_focus.y.floor() as i32).div_euclid(region_size),
    );
    let cache_key = (center_region, cfg.mode, cfg.seed);
    if *stream_pending
        || pager.has_dirty_regions()
        || stream_cache.as_ref() != Some(&cache_key)
        || pager.loaded_region_count() == 0
    {
        let (generated, evicted) = pager.stream_around_focus_with_edits(
            vw,
            cfg,
            focus_world,
            4,
            &sim.0.terrain_edits,
        );
        *stream_cache = Some(cache_key);
        *stream_pending = generated > 0 || evicted > 0;
    }

    // 5. True 3D `PickTarget` raycast under cursor using current-frame camera Transform
    //    and interpolated entity positions (cached across unchanged frames, bypassed on mouse edges).
    sel.hover_pick = PickTarget::None;
    sel.hover_world_pos = None;
    let cursor_pos = windows.single().ok().and_then(|w| w.cursor_position());
    let mouse_edge = mouse.get_just_pressed().len() > 0
        || mouse.get_just_released().len() > 0;
    let cam_snapshot = camera_q.single().ok().map(|(cam, cam_tf, pose)| {
        (cam, GlobalTransform::from(*cam_tf), pose.yaw)
    });
    let mut placement_hover_wp: Option<WorldPos> = None;

    if !gate.pointer_over_ui {
        if let (Some(cursor), Some((cam, ref cam_gtf, _))) =
            (cursor_pos, &cam_snapshot)
        {
            let key = RaycastCacheKey {
                cursor_bits: [cursor.x.to_bits(), cursor.y.to_bits()],
                cam_matrix_bits: cam_gtf
                    .to_matrix()
                    .to_cols_array()
                    .map(f32::to_bits),
                tick: sim.0.clock.tick,
                alpha_bits: interp.alpha.to_bits(),
                terrain_ops_len: sim.0.terrain_edits.ops().len(),
                entities_len: sim.0.entities.active_count(),
            };
            if !mouse_edge {
                if let Some((cached_key, cached_pick, cached_wp)) =
                    sel.hover_raycast_cache
                {
                    if cached_key == key {
                        sel.hover_pick = cached_pick;
                        sel.hover_world_pos = cached_wp;
                    }
                }
            }
            if mouse_edge
                || sel.hover_raycast_cache.as_ref().map(|(k, _, _)| *k)
                    != Some(key)
            {
                if let Ok(ray) = cam.viewport_to_world(cam_gtf, cursor) {
                    let pick = raycast_pick_target_bevy_interpolated(
                        ray,
                        512.0,
                        origin,
                        cfg,
                        &sim.0,
                        &interp,
                        PickFilter::All,
                    );
                    let world_pos = pick.world_pos().map(|wp| {
                        let [wx, wy, wz] = wp.to_meters_f64();
                        Vec3::new(wx as f32, wy as f32, wz as f32)
                    });
                    sel.hover_pick = pick;
                    sel.hover_world_pos = world_pos;
                    sel.hover_raycast_cache = Some((key, pick, world_pos));
                }
            }
            if sel.placement_archetype.is_some() {
                if let Ok(ray) = cam.viewport_to_world(cam_gtf, cursor) {
                    placement_hover_wp = raycast_terrain_target_bevy(
                        ray, 512.0, origin, cfg, &sim.0,
                    )
                    .world_pos();
                }
            }
        }
    }

    // 6. Mode-specific input: Possessed (`ThirdPersonFollow`) vs Strategic (`OrbitFocus`/`Orthographic`).
    if rig.mode == CameraModeKind::ThirdPersonFollow {
        sel.marquee_start = None;
        sel.marquee_current = None;

        // Unified blueprint placement & RMB cancel in Possessed mode (intercepts before avatar actions).
        let ui_blocked = gate.pointer_over_ui
            || gate.pointer_dragging_ui
            || capture.is_owned_by(CaptureTargetId::UI_WIDGET);
        let mut placement_rmb_cancelled = false;
        let mut placement_lmb_consumed = false;
        if let Some(arch) = sel.placement_archetype {
            if !ui_blocked {
                if mouse.just_pressed(MouseButton::Right) {
                    sel.placement_archetype = None;
                    sel.placement_error = None;
                    placement_rmb_cancelled = true;
                } else if mouse.just_pressed(MouseButton::Left) {
                    try_place_blueprint(
                        &mut sim.0,
                        cfg,
                        &mut sel,
                        arch,
                        placement_hover_wp,
                        shift_held,
                    );
                    placement_lmb_consumed = true;
                }
            }
        }

        if let Some(pid) = sel.protagonist_id {
            if let Some(slot) = sim.0.entities.slot_of(pid) {
                let prot_wp = sim.0.entities.positions[slot];
                rig.follow_target =
                    world_pos_to_render_vec3(prot_wp, origin, cfg);

                let cam_yaw =
                    cam_snapshot.as_ref().map_or(0.0, |(_, _, yaw)| *yaw);

                // Compute aim yaw toward cursor 3D pick target (or fallback to camera yaw).
                let aim_yaw_rad =
                    if let Some(hover_wp) = sel.hover_pick.world_pos() {
                        let dx = (hover_wp.x - prot_wp.x) as f32;
                        let dz = (hover_wp.z - prot_wp.z) as f32;
                        if dx * dx + dz * dz > 16.0 {
                            dx.atan2(dz)
                        } else {
                            cam_yaw
                        }
                    } else {
                        cam_yaw
                    };

                let local_dir = if !gate.keyboard_captured && !sel.palette_open
                {
                    Vec2::new(axes.move_2d.x, -axes.move_2d.y)
                        .normalize_or_zero()
                } else {
                    Vec2::ZERO
                };
                let (sin_y, cos_y) = cam_yaw.sin_cos();
                let world_dir = Vec2::new(
                    local_dir.x * cos_y + local_dir.y * sin_y,
                    -local_dir.x * sin_y + local_dir.y * cos_y,
                );
                let move_dir_q15 = [
                    (world_dir.x * 32767.0).round().clamp(-32767.0, 32767.0)
                        as i16,
                    (world_dir.y * 32767.0).round().clamp(-32767.0, 32767.0)
                        as i16,
                ];
                let primary_act = !ui_blocked
                    && !placement_lmb_consumed
                    && !placement_rmb_cancelled
                    && sel.placement_archetype.is_none()
                    && mouse.pressed(MouseButton::Left);
                let secondary_act = !ui_blocked
                    && !placement_rmb_cancelled
                    && sel.placement_archetype.is_none()
                    && mouse.just_pressed(MouseButton::Right);

                let tick = sim.0.clock.tick;
                sim.0.enqueue_command(
                    tick,
                    FactionId(1),
                    SimCommand::DirectInput {
                        entity_id: pid,
                        move_dir_q15,
                        aim_yaw: Bam16::from_radians_f32(aim_yaw_rad),
                        primary_act,
                        secondary_act,
                    },
                );
            }
        }
    } else {
        // Strategic RTS mode: Marquee (`RTS_MARQUEE`), 3D click selection, blueprint placement, `RMB` orders.
        let ui_blocked = gate.pointer_over_ui
            || gate.pointer_dragging_ui
            || capture.is_owned_by(CaptureTargetId::UI_WIDGET);
        let lmb_allowed = !ui_blocked
            && (capture.is_owned_by(RTS_MARQUEE) || capture.owner.is_none());
        let rmb_cancel_placement = !ui_blocked
            && sel.placement_archetype.is_some()
            && mouse.just_pressed(MouseButton::Right);
        if rmb_cancel_placement {
            sel.placement_archetype = None;
            sel.placement_error = None;
        }

        if mouse.just_pressed(MouseButton::Left) && lmb_allowed {
            if let Some(c) = cursor_pos {
                sel.marquee_start = Some(c);
                sel.marquee_current = Some(c);
            }
        }
        if mouse.pressed(MouseButton::Left) && sel.marquee_start.is_some() {
            if let Some(c) = cursor_pos {
                sel.marquee_current = Some(c);
            }
        }

        if mouse.just_released(MouseButton::Left) {
            let (start_opt, end_opt) =
                match (sel.marquee_start.take(), sel.marquee_current.take()) {
                    (Some(s), Some(e)) =>
                        (Some(s), Some(cursor_pos.unwrap_or(e))),
                    _ if mouse.just_pressed(MouseButton::Left)
                        && lmb_allowed =>
                        (cursor_pos, cursor_pos),
                    _ => (None, None),
                };

            if !rmb_cancel_placement {
                if let (Some(start), Some(end)) = (start_opt, end_opt) {
                    let drag_px = start.distance(end);
                    if drag_px > MARQUEE_DRAG_THRESHOLD_PX
                        && sel.placement_archetype.is_none()
                    {
                        if !gate.pointer_dragging_ui
                            && !capture.is_owned_by(CaptureTargetId::UI_WIDGET)
                        {
                            // Box-select friendly mobile units via current-frame 3D -> viewport projection.
                            if let Some((cam, ref cam_gtf, _)) = cam_snapshot {
                                let min_r = start.min(end);
                                let max_r = start.max(end);
                                let mut boxed = Vec::new();
                                for i in 0..sim.0.entities.capacity_len() {
                                    let Some(id) = sim.0.entities.id_at(i)
                                    else {
                                        continue;
                                    };
                                    if sim.0.entities.flags[i].is_stationary()
                                        || sim.0.entities.factions[i]
                                            != FactionId(1)
                                    {
                                        continue;
                                    }
                                    let rpos = interp.render_pos(
                                        id,
                                        sim.0.entities.positions[i],
                                        false,
                                        origin,
                                        cfg,
                                    );
                                    if let Ok(vp) =
                                        cam.world_to_viewport(cam_gtf, rpos)
                                    {
                                        if vp.x >= min_r.x
                                            && vp.x <= max_r.x
                                            && vp.y >= min_r.y
                                            && vp.y <= max_r.y
                                        {
                                            boxed.push(id);
                                        }
                                    }
                                }
                                if shift_held {
                                    for id in boxed {
                                        if !sel.selected_units.contains(&id) {
                                            sel.selected_units.push(id);
                                        }
                                    }
                                } else {
                                    sel.selected_units = boxed;
                                }
                            }
                        }
                    } else if lmb_allowed {
                        // Single click: blueprint placement OR 3D entity/terrain selection.
                        if let Some(arch) = sel.placement_archetype {
                            try_place_blueprint(
                                &mut sim.0,
                                cfg,
                                &mut sel,
                                arch,
                                placement_hover_wp,
                                shift_held,
                            );
                        } else {
                            match sel.hover_pick {
                                PickTarget::Entity(id) =>
                                    if shift_held {
                                        if let Some(pos) = sel
                                            .selected_units
                                            .iter()
                                            .position(|&x| x == id)
                                        {
                                            sel.selected_units.remove(pos);
                                        } else {
                                            sel.selected_units.push(id);
                                        }
                                    } else {
                                        sel.selected_units.clear();
                                        sel.selected_units.push(id);
                                    },
                                PickTarget::Terrain { .. }
                                | PickTarget::Water { .. }
                                | PickTarget::None =>
                                    if !shift_held {
                                        sel.selected_units.clear();
                                    },
                            }
                        }
                    }
                }
            }
        }

        // RMB contextual orders vs ground MoveUnits (100% free because `orbit_allow_rmb == false`).
        if !rmb_cancel_placement
            && !ui_blocked
            && mouse.just_pressed(MouseButton::Right)
            && !sel.selected_units.is_empty()
        {
                let friendly_mobile: Vec<SimEntityId> = sel
                    .selected_units
                    .iter()
                    .copied()
                    .filter(|&id| {
                        sim.0.entities.slot_of(id).is_some_and(|slot| {
                            !sim.0.entities.flags[slot].is_stationary()
                                && sim.0.entities.factions[slot] == FactionId(1)
                                && sim.0.entities.control_modes[slot]
                                    != ControlMode::Possessed
                        })
                    })
                    .collect();

                if !friendly_mobile.is_empty() {
                    let contextual_target = match sel.hover_pick {
                        PickTarget::Entity(tid)
                            if !sel.selected_units.contains(&tid) =>
                            sim.0.is_economic_order_target(tid).then_some(tid),
                        _ => None,
                    };
                    let tick = sim.0.clock.tick;
                    if let Some(target_id) = contextual_target {
                        // ContextualOrder consumes 0 DirectSquad slots!
                        let target_pos = sim
                            .0
                            .entity_position(target_id)
                            .unwrap_or_default();
                        sim.0.enqueue_command(
                            tick,
                            FactionId(1),
                            SimCommand::ContextualOrder {
                                unit_ids: friendly_mobile,
                                target_entity: Some(target_id),
                                target_pos,
                            },
                        );
                        sel.last_enqueued_cmd =
                            Some("ContextualOrder".to_string());
                    } else {
                        let ground_target = sel
                            .hover_pick
                            .world_pos()
                            .or_else(|| {
                                let cursor = cursor_pos?;
                                let (cam, ref cam_gtf, _) = cam_snapshot?;
                                let ray = cam
                                    .viewport_to_world(cam_gtf, cursor)
                                    .ok()?;
                                raycast_terrain_target_bevy(
                                    ray, 512.0, origin, cfg, &sim.0,
                                )
                                .world_pos()
                            })
                            .or_else(|| {
                                sel.hover_pick
                                    .resolve_world_pos(&sim.0.entities)
                            });

                        if let Some(target_wp) = ground_target {
                            let current_direct_squad_count =
                                (0..sim.0.entities.capacity_len())
                                    .filter(|&i| {
                                        sim.0.entities.alive[i]
                                            && sim.0.entities.factions[i]
                                                == FactionId(1)
                                            && sim.0.entities.control_modes[i]
                                                == ControlMode::DirectSquad
                                    })
                                    .count();
                            let mut remaining_slots = sel
                                .influence_retinue_cap
                                .saturating_sub(current_direct_squad_count);
                            let mut squad_ids = Vec::new();
                            for &id in &friendly_mobile {
                                if let Some(slot) = sim.0.entities.slot_of(id) {
                                    if sim.0.entities.control_modes[slot]
                                        == ControlMode::DirectSquad
                                        && !squad_ids.contains(&id)
                                    {
                                        squad_ids.push(id);
                                    }
                                }
                            }
                            for &id in &friendly_mobile {
                                if let Some(slot) = sim.0.entities.slot_of(id) {
                                    if sim.0.entities.control_modes[slot]
                                        != ControlMode::DirectSquad
                                        && !squad_ids.contains(&id)
                                        && remaining_slots > 0
                                    {
                                        remaining_slots -= 1;
                                        squad_ids.push(id);
                                        sim.0.enqueue_command(
                                            tick,
                                            FactionId(1),
                                            SimCommand::SetControlMode {
                                                entity_id: id,
                                                mode: ControlMode::DirectSquad,
                                            },
                                        );
                                    }
                                }
                            }
                            if !squad_ids.is_empty() {
                                sim.0.enqueue_command(
                                    tick,
                                    FactionId(1),
                                    SimCommand::MoveUnits {
                                        entity_ids: squad_ids,
                                        target: target_wp,
                                    },
                                );
                                sel.last_enqueued_cmd =
                                    Some("MoveUnits".to_string());
                            }
                        }
                    }
                }
        }
    }

    // 7. Sync `SelectedSimEntities` & `BlueprintGhostPreview` + `diagram-render` overlays.
    sel.selected_units
        .retain(|id| sim.0.entities.slot_of(*id).is_some());
    sp.selected_vis.0.clone_from(&sel.selected_units);

    let inv_scale = 1.0 / cfg.voxel_scale.max(0.05);
    for &id in &sel.selected_units {
        if let Some(slot) = sim.0.entities.slot_of(id) {
            let p = world_pos_to_render_vec3(
                sim.0.entities.positions[slot],
                origin,
                cfg,
            ) + Vec3::new(0.0, 0.15, 0.0);
            let r = ((sim.0.entities.radii_units[slot] as f32)
                / (FIXED_SCALE as f32))
                * inv_scale
                * 1.4;
            diagram.circle(
                p,
                Vec3::Y,
                r,
                16,
                LinearRgba::new(0.25, 0.95, 0.55, 1.0),
                true,
            );
            if let Some(target) = sim.0.entities.move_targets[slot] {
                let tp = world_pos_to_render_vec3(target, origin, cfg)
                    + Vec3::new(0.0, 0.15, 0.0);
                diagram.line(
                    p,
                    tp,
                    LinearRgba::new(0.35, 0.85, 1.0, 0.9),
                    true,
                );
                diagram.circle(
                    tp,
                    Vec3::Y,
                    0.9,
                    12,
                    LinearRgba::new(0.35, 0.85, 1.0, 0.9),
                    true,
                );
            }
            if let Some(job) = sim.0.worker_jobs.get(&id) {
                let (job_target, job_color) = match job.task {
                    WorkerTask::MovingToPickup { source, .. } =>
                        (Some(source), LinearRgba::new(1.0, 0.78, 0.25, 0.9)),
                    WorkerTask::MovingToDeliver { dest, .. } =>
                        (Some(dest), LinearRgba::new(0.25, 0.95, 0.55, 0.9)),
                    WorkerTask::WorkingSite { site_id, .. } =>
                        (Some(site_id), LinearRgba::new(0.25, 0.85, 1.0, 0.9)),
                    WorkerTask::HarvestingNode { node_id, .. } =>
                        (Some(node_id), LinearRgba::new(0.65, 0.95, 0.25, 0.9)),
                    WorkerTask::OperatingBuilding { building_id, .. } => (
                        Some(building_id),
                        LinearRgba::new(0.45, 0.75, 1.0, 0.9),
                    ),
                    WorkerTask::HitchingCart { cart_id } =>
                        (Some(cart_id), LinearRgba::new(0.95, 0.65, 0.25, 0.9)),
                    WorkerTask::RepairingAtWorkbench { workbench_id } => (
                        Some(workbench_id),
                        LinearRgba::new(0.95, 0.45, 0.85, 0.9),
                    ),
                    WorkerTask::Idle => (None, LinearRgba::WHITE),
                };
                if let Some(tid) = job_target {
                    if let Some(tslot) = sim.0.entities.slot_of(tid) {
                        let tp = world_pos_to_render_vec3(
                            sim.0.entities.positions[tslot],
                            origin,
                            cfg,
                        ) + Vec3::new(0.0, 0.25, 0.0);
                        diagram.line(p, tp, job_color, true);
                        diagram.circle(tp, Vec3::Y, 0.75, 12, job_color, true);
                    }
                }
            }
        }
    }

    // Blueprint ghost preview + validity footprint (using terrain-only raycast & real archetype extents).
    sel.placement_suitability = None;
    sel.placement_ghost_world_pos_fp = None;
    if let Some(arch) = sel.placement_archetype {
        let hover_wp =
            placement_hover_wp.or_else(|| sel.hover_pick.world_pos());
        if let Some(hover_wp) = hover_wp {
            let geology = cfg.geology();
            let terrain = GeologyTerrainQuery::with_wear(
                &geology,
                &sim.0.terrain_edits,
                &sim.0.surface_wear,
            );
            let snap_fp = sel.grid_snap.then_some(FIXED_SCALE);
            let validation = validate_blueprint_placement(
                &sim.0.registry,
                &terrain,
                arch,
                hover_wp,
                snap_fp,
                sim.0.p0_compat_mode,
            );
            let (sampled_wp, suit) = match validation {
                Ok(placed) => (placed, PlacementSuitability::Valid),
                Err(reason) => {
                    let snapped = snap_to_grid(hover_wp, snap_fp);
                    let y = terrain
                        .sample_surface(snapped)
                        .map_or(snapped.y, |s| s.ground_y);
                    (
                        WorldPos::new(snapped.x, y, snapped.z),
                        PlacementSuitability::Blocked(reason),
                    )
                },
            };
            sel.placement_suitability = Some(suit);
            sel.placement_ghost_world_pos_fp = Some(sampled_wp);

            let yaw_bam =
                Bam16::from_radians_f32(sel.placement_yaw_deg.to_radians());
            *sp.ghost = BlueprintGhostPreview {
                archetype: Some(arch),
                pos: sampled_wp,
                yaw: yaw_bam,
                valid: suit.is_valid(),
            };

            let color = if suit.is_valid() {
                LinearRgba::new(0.2, 0.95, 0.4, 0.95)
            } else {
                LinearRgba::new(0.95, 0.25, 0.25, 0.95)
            };
            let center = world_pos_to_render_vec3(sampled_wp, origin, cfg)
                + Vec3::new(0.0, 0.15, 0.0);
            let (hx, hy, hz) = sim
                .0
                .registry
                .archetype(arch)
                .map(|a| {
                    (
                        ((a.footprint_half_extents_fp[0] as f32)
                            / (FIXED_SCALE as f32))
                            .max(0.5)
                            * inv_scale,
                        ((a.footprint_half_extents_fp[1] as f32)
                            / (FIXED_SCALE as f32))
                            .max(0.5)
                            * inv_scale,
                        ((a.footprint_half_extents_fp[2] as f32)
                            / (FIXED_SCALE as f32))
                            .max(0.5)
                            * inv_scale,
                    )
                })
                .unwrap_or((inv_scale, inv_scale * 0.75, inv_scale));
            diagram.aabb(
                center - Vec3::new(hx, 0.0, hz),
                center + Vec3::new(hx, hy * 2.0, hz),
                color,
                true,
            );
            let (sy, cy) = sel.placement_yaw_deg.to_radians().sin_cos();
            let fwd = Vec3::new(sy, 0.0, cy) * (hx.max(hz) * 1.4);
            diagram.line(center, center + fwd, color, true);
        } else {
            *sp.ghost = BlueprintGhostPreview::default();
        }
    } else {
        *sp.ghost = BlueprintGhostPreview::default();
    }
}

fn try_place_blueprint(
    sim: &mut SimWorld,
    cfg: &WorldGenConfig,
    sel: &mut RtsSelectionState,
    arch: ArchetypeId,
    hover_wp: Option<WorldPos>,
    shift_held: bool,
) {
    let Some(wp) = hover_wp else {
        sel.placement_error =
            Some(PlacementInvalidReason::OutOfBounds.label().to_string());
        return;
    };
    let geology = cfg.geology();
    let terrain = GeologyTerrainQuery::with_wear(
        &geology,
        &sim.terrain_edits,
        &sim.surface_wear,
    );
    match validate_blueprint_placement(
        &sim.registry,
        &terrain,
        arch,
        wp,
        sel.grid_snap.then_some(FIXED_SCALE),
        sim.p0_compat_mode,
    ) {
        Ok(snapped) => {
            let tick = sim.clock.tick;
            sim.enqueue_command(
                tick,
                FactionId(1),
                SimCommand::PlaceBlueprint {
                    archetype_id: arch,
                    pos: snapped,
                    yaw: Bam16::from_radians_f32(
                        sel.placement_yaw_deg.to_radians(),
                    ),
                    snap_grid_fp: sel.grid_snap.then_some(FIXED_SCALE),
                },
            );
            sel.last_enqueued_cmd = Some("PlaceBlueprint".to_string());
            sel.placement_error = None;
            if !shift_held {
                sel.placement_archetype = None;
            }
        },
        Err(reason) => {
            sel.placement_error = Some(reason.label().to_string());
        },
    }
}

pub const E2E_BUILD_ID: &str = concat!(
    env!("CARGO_PKG_NAME"),
    "-",
    env!("CARGO_PKG_VERSION"),
    "-p1.7"
);

pub const E2E_BUILD_FINGERPRINT: &str = match option_env!("CTX_BUILD_FINGERPRINT") {
    Some(fp) if !fp.is_empty() => fp,
    _ => E2E_BUILD_ID,
};

#[cfg(target_arch = "wasm32")]
static E2E_SNAPSHOT_JSON: std::sync::Mutex<String> =
    std::sync::Mutex::new(String::new());

#[cfg(target_arch = "wasm32")]
#[derive(Clone)]
struct E2eTerrainOracle {
    geology: ProceduralGeology,
    edits: TerrainEditLog,
    wear: SurfaceWearMap,
    registry: ArchetypeRegistry,
    cfg: WorldGenConfig,
    origin: FloatingOrigin,
    p0_compat_mode: bool,
    grid_snap: bool,
}

#[cfg(target_arch = "wasm32")]
static E2E_TERRAIN_ORACLE: std::sync::Mutex<Option<E2eTerrainOracle>> =
    std::sync::Mutex::new(None);

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = "
export function econ_rts_location_search() {
    return (typeof window !== 'undefined' && window.location && window.location.search) ? window.location.search : '';
}
export function econ_rts_install_e2e_hook(reader, terrainSampler) {
    if (typeof window !== 'undefined') {
        window.__econRtsE2E = {
            readSnapshot: function () {
                var raw = reader();
                return raw ? JSON.parse(raw) : null;
            },
            sampleTerrain: function (rx, rz) {
                var raw = terrainSampler(Number(rx), Number(rz));
                return raw ? JSON.parse(raw) : null;
            }
        };
    }
}
")]
extern "C" {
    fn econ_rts_location_search() -> String;
    fn econ_rts_install_e2e_hook(
        reader: &wasm_bindgen::JsValue,
        terrain_sampler: &wasm_bindgen::JsValue,
    );
}

#[cfg(target_arch = "wasm32")]
fn e2e_query_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        econ_rts_location_search()
            .trim_start_matches('?')
            .split('&')
            .any(|kv| kv == "e2e=1" || kv.eq_ignore_ascii_case("e2e=true"))
    })
}

/// Apply lightweight startup overrides parsed from a URL query string (e.g.
/// `?e2e=1`, `?render_scale=0.25&shadows=0&reflections=0`) so automated
/// behavioral tests avoid full-resolution software-WebGPU ray-marching from
/// frame 1.
pub fn apply_query_render_overrides(
    query: &str,
    settings: &mut voxel_render::VoxelRenderSettings,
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
pub fn apply_url_render_overrides(app: &mut App) {
    let search = econ_rts_location_search();
    if search.is_empty() {
        return;
    }
    if let Some(mut settings) =
        app.world_mut().get_resource_mut::<voxel_render::VoxelRenderSettings>()
    {
        apply_query_render_overrides(&search, &mut settings);
    }
}

#[cfg(target_arch = "wasm32")]
fn e2e_extra_pioneers() -> usize {
    static EXTRA: OnceLock<usize> = OnceLock::new();
    *EXTRA.get_or_init(|| {
        if !e2e_query_enabled() {
            return 0;
        }
        econ_rts_location_search()
            .trim_start_matches('?')
            .split('&')
            .find_map(|kv| kv.strip_prefix("e2e_extra_pioneers="))
            .and_then(|v| v.parse::<usize>().ok())
            .map(|n| n.min(16))
            .unwrap_or(0)
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn e2e_extra_pioneers() -> usize {
    0
}

#[cfg(target_arch = "wasm32")]
fn sample_e2e_terrain_json(
    rx: f32,
    rz: f32,
) -> String {
    use std::fmt::Write;

    let oracle = match E2E_TERRAIN_ORACLE.lock() {
        Ok(guard) => guard.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    };
    let Some(oracle) = oracle else {
        return String::new();
    };

    if !rx.is_finite() || !rz.is_finite() {
        return format!(
            "{{\"in_bounds\":false,\"ground_ry\":0,\"water_depth_m\":0,\"water_surface_ry\":0,\"world_pos_fp\":[0,0,0],\"substrate\":\"Topsoil\",\"water_table_depth_q8\":0,\"soil_depth_q8\":0,\"can_place_archetype\":{{}}}}"
        );
    }

    let wp = render_vec3_to_world_pos(
        Vec3::new(rx, 0.0, rz),
        &oracle.origin,
        &oracle.cfg,
    );
    let rel = oracle.cfg.world_pos_to_rel_voxel(wp);
    let in_bounds = oracle.cfg.in_map_bounds_rel(rel.x, rel.z);
    let terrain = GeologyTerrainQuery::with_wear(
        &oracle.geology,
        &oracle.edits,
        &oracle.wear,
    );
    let snap_fp = oracle.grid_snap.then_some(FIXED_SCALE);

    let sample_opt = if in_bounds {
        terrain.sample_surface(wp)
    } else {
        None
    };

    let (
        in_bounds,
        ground_ry,
        water_depth_m,
        water_surface_ry,
        world_pos_fp,
        substrate,
        water_table_depth_q8,
        soil_depth_q8,
    ) = if let Some(sample) = sample_opt {
        let ground_wp = WorldPos::new(wp.x, sample.ground_y, wp.z);
        let water_wp = WorldPos::new(wp.x, sample.water_surface_y, wp.z);
        let ground_rpos =
            world_pos_to_render_vec3(ground_wp, &oracle.origin, &oracle.cfg);
        let water_rpos =
            world_pos_to_render_vec3(water_wp, &oracle.origin, &oracle.cfg);
        (
            true,
            ground_rpos.y,
            (sample.water_depth() as f32) / (FIXED_SCALE as f32),
            water_rpos.y,
            [wp.x, sample.ground_y, wp.z],
            format!("{:?}", sample.substrate),
            sample.water_table_depth_q8,
            sample.soil_depth_q8,
        )
    } else {
        (
            false,
            0.0,
            0.0,
            0.0,
            [wp.x, 0, wp.z],
            "Topsoil".to_string(),
            0,
            0,
        )
    };

    let mut out = String::with_capacity(1024);
    let _ = write!(
        out,
        "{{\"in_bounds\":{},\"ground_ry\":{},\"water_depth_m\":{},\"water_surface_ry\":{},\"world_pos_fp\":[{},{},{}],\"substrate\":{},\"water_table_depth_q8\":{},\"soil_depth_q8\":{},\"can_place_archetype\":{{",
        in_bounds,
        json_f32(ground_ry),
        json_f32(water_depth_m),
        json_f32(water_surface_ry),
        world_pos_fp[0],
        world_pos_fp[1],
        world_pos_fp[2],
        json_escape(&substrate),
        water_table_depth_q8,
        soil_depth_q8,
    );

    let base_wp =
        WorldPos::new(world_pos_fp[0], world_pos_fp[1], world_pos_fp[2]);
    let mut first = true;
    for (&aid, arch) in oracle.registry.archetypes() {
        if arch.build_spec.is_none() {
            continue;
        }
        if !first {
            out.push(',');
        }
        first = false;

        let (valid, reason, snapped_rpos) = if !in_bounds {
            (
                false,
                PlacementInvalidReason::OutOfBounds.label().to_string(),
                [rx, ground_ry, rz],
            )
        } else {
            let mut validation = validate_blueprint_placement(
                &oracle.registry,
                &terrain,
                aid,
                base_wp,
                snap_fp,
                oracle.p0_compat_mode,
            );
            if let Ok(placed_wp) = validation {
                let hx = arch.footprint_half_extents_fp[0].abs();
                let hz = arch.footprint_half_extents_fp[2].abs();
                let corners = [
                    placed_wp,
                    WorldPos::new(
                        placed_wp.x - hx,
                        placed_wp.y,
                        placed_wp.z - hz,
                    ),
                    WorldPos::new(
                        placed_wp.x + hx,
                        placed_wp.y,
                        placed_wp.z - hz,
                    ),
                    WorldPos::new(
                        placed_wp.x - hx,
                        placed_wp.y,
                        placed_wp.z + hz,
                    ),
                    WorldPos::new(
                        placed_wp.x + hx,
                        placed_wp.y,
                        placed_wp.z + hz,
                    ),
                ];
                if corners.into_iter().any(|c| {
                    let crel = oracle.cfg.world_pos_to_rel_voxel(c);
                    !oracle.cfg.in_map_bounds_rel(crel.x, crel.z)
                }) {
                    validation = Err(PlacementInvalidReason::OutOfBounds);
                }
            }
            match validation {
                Ok(placed_wp) => {
                    let rpos = world_pos_to_render_vec3(
                        placed_wp,
                        &oracle.origin,
                        &oracle.cfg,
                    );
                    (true, String::new(), [rpos.x, rpos.y, rpos.z])
                },
                Err(err_reason) => {
                    let snapped = snap_to_grid(base_wp, snap_fp);
                    let y = terrain
                        .sample_surface(snapped)
                        .map_or(snapped.y, |s| s.ground_y);
                    let rpos = world_pos_to_render_vec3(
                        WorldPos::new(snapped.x, y, snapped.z),
                        &oracle.origin,
                        &oracle.cfg,
                    );
                    (
                        false,
                        err_reason.label().to_string(),
                        [rpos.x, rpos.y, rpos.z],
                    )
                },
            }
        };

        let key = aid.0.to_string();
        let _ = write!(
            out,
            "{}:{{\"valid\":{},\"reason\":{},\"snapped_render_pos\":{}}}",
            json_escape(&key),
            valid,
            json_escape(&reason),
            json_vec3(snapped_rpos),
        );
    }

    out.push_str("}}");
    out
}

#[cfg(target_arch = "wasm32")]
fn ensure_e2e_js_hook() {
    use std::sync::Once;
    use wasm_bindgen::prelude::*;

    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let read_fn = Closure::<dyn Fn() -> String>::new(|| {
            E2E_SNAPSHOT_JSON
                .lock()
                .map(|g| g.clone())
                .unwrap_or_else(|e| e.into_inner().clone())
        });
        let terrain_fn =
            Closure::<dyn Fn(f32, f32) -> String>::new(|rx, rz| {
                sample_e2e_terrain_json(rx, rz)
            });
        econ_rts_install_e2e_hook(read_fn.as_ref(), terrain_fn.as_ref());
        read_fn.forget();
        terrain_fn.forget();
    });
}

fn json_escape(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            },
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(target_arch = "wasm32")]
fn json_opt_str(opt: Option<&str>) -> String {
    match opt {
        Some(s) => json_escape(s),
        None => "null".to_string(),
    }
}

#[cfg(target_arch = "wasm32")]
fn json_opt_u32(opt: Option<u32>) -> String {
    match opt {
        Some(v) => v.to_string(),
        None => "null".to_string(),
    }
}

#[cfg(target_arch = "wasm32")]
fn json_f32(v: f32) -> String {
    if v.is_finite() {
        format!("{v}")
    } else {
        "0".to_string()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn json_f64(v: f64) -> String {
    if v.is_finite() {
        format!("{v}")
    } else {
        "0".to_string()
    }
}

#[cfg(target_arch = "wasm32")]
fn json_vec3(v: [f32; 3]) -> String {
    format!("[{},{},{}]", json_f32(v[0]), json_f32(v[1]), json_f32(v[2]))
}

#[cfg(target_arch = "wasm32")]
fn json_mat4(m: [[f32; 4]; 4]) -> String {
    format!(
        "[[{},{},{},{}],[{},{},{},{}],[{},{},{},{}],[{},{},{},{}]]",
        json_f32(m[0][0]),
        json_f32(m[0][1]),
        json_f32(m[0][2]),
        json_f32(m[0][3]),
        json_f32(m[1][0]),
        json_f32(m[1][1]),
        json_f32(m[1][2]),
        json_f32(m[1][3]),
        json_f32(m[2][0]),
        json_f32(m[2][1]),
        json_f32(m[2][2]),
        json_f32(m[2][3]),
        json_f32(m[3][0]),
        json_f32(m[3][1]),
        json_f32(m[3][2]),
        json_f32(m[3][3]),
    )
}

#[cfg(target_arch = "wasm32")]
struct E2eEntityRef {
    index: u32,
    generation: u32,
}

#[cfg(target_arch = "wasm32")]
struct E2eSelectedUnit {
    index: u32,
    generation: u32,
    archetype_id: u32,
    control_mode: String,
    task: String,
    inventory_total: u32,
    pos_m: [f32; 3],
}

#[cfg(target_arch = "wasm32")]
struct E2eHoverPick {
    kind: &'static str,
    entity: Option<E2eEntityRef>,
    world_pos_fp: Option<[i64; 3]>,
}

#[cfg(target_arch = "wasm32")]
struct E2ePlacementState {
    active_archetype_id: Option<u32>,
    status: String,
    reason: String,
    ghost_world_pos_fp: Option<[i64; 3]>,
}

#[cfg(target_arch = "wasm32")]
struct E2ePickBounds {
    kind: &'static str,
    half_x: f32,
    height: f32,
    half_z: f32,
    radius: f32,
}

#[cfg(target_arch = "wasm32")]
struct E2eEntityInfo {
    index: u32,
    generation: u32,
    archetype_id: u32,
    slug: String,
    lifecycle: String,
    is_stationary: bool,
    is_economic_target: bool,
    render_pos: [f32; 3],
    yaw_rad: f32,
    pick_bounds: E2ePickBounds,
    pick_bounds_render: E2ePickBounds,
    screen_center_px: Option<[i32; 2]>,
    remaining_yield: Option<u32>,
    site_work_done: Option<u32>,
    site_work_total: Option<u32>,
}

#[cfg(target_arch = "wasm32")]
struct E2eBadgeInfo {
    id: String,
    anchor_world: [f32; 3],
    x_px: i32,
    y_px: i32,
    label: String,
    frame: u64,
}

#[cfg(target_arch = "wasm32")]
struct E2eConstructionSiteInfo {
    index: u32,
    generation: u32,
    archetype_id: u32,
    render_pos: [f32; 3],
    lifecycle: String,
    work_done: u32,
    work_total: u32,
    delivered_items_total: u32,
}

#[cfg(target_arch = "wasm32")]
struct E2eSnapshot {
    build_id: &'static str,
    build_fingerprint: &'static str,
    frame: u64,
    tick: u64,
    state_hash: String,
    paused: bool,
    camera_mode: &'static str,
    camera_revision: u64,
    viewport: [f32; 2],
    camera_world_pos: [f32; 3],
    camera_forward: [f32; 3],
    camera_right: [f32; 3],
    camera_up: [f32; 3],
    clip_from_view: [[f32; 4]; 4],
    world_from_view: [[f32; 4]; 4],
    ndc_from_world: [[f32; 4]; 4],
    camera_view_proj: [[f32; 4]; 4],
    max_pick_dist_m: f32,
    world_origin_fp: [i64; 3],
    voxel_scale: f32,
    svo_origin: [i32; 3],
    direct_squad_ids: Vec<[u32; 2]>,
    retinue_cap: usize,
    selected_units: Vec<E2eSelectedUnit>,
    hover_pick: E2eHoverPick,
    last_enqueued_cmd: Option<String>,
    last_applied_tick: u64,
    pending_commands_count: usize,
    pending_blueprint_count: usize,
    placement: E2ePlacementState,
    construction_sites: Vec<E2eConstructionSiteInfo>,
    entities: Vec<E2eEntityInfo>,
    badges: Vec<E2eBadgeInfo>,
}

#[cfg(target_arch = "wasm32")]
impl E2eSnapshot {
    fn to_json(&self) -> String {
        use std::fmt::Write;
        let mut s = String::with_capacity(4096);
        let _ = write!(
            s,
            "{{\"build_id\":{},\"build_fingerprint\":{},\"frame\":{},\"tick\":{},\"state_hash\":{},\"paused\":{},\"camera_mode\":{},\"camera_revision\":{},\"viewport\":[{},{}],\"camera_world_pos\":{},\"camera_forward\":{},\"camera_right\":{},\"camera_up\":{},",
            json_escape(self.build_id),
            json_escape(self.build_fingerprint),
            self.frame,
            self.tick,
            json_escape(&self.state_hash),
            self.paused,
            json_escape(self.camera_mode),
            self.camera_revision,
            json_f32(self.viewport[0]),
            json_f32(self.viewport[1]),
            json_vec3(self.camera_world_pos),
            json_vec3(self.camera_forward),
            json_vec3(self.camera_right),
            json_vec3(self.camera_up),
        );
        let _ = write!(
            s,
            "\"clip_from_view\":{},\"world_from_view\":{},\"ndc_from_world\":{},\"camera_view_proj\":{},\"max_pick_dist_m\":{},",
            json_mat4(self.clip_from_view),
            json_mat4(self.world_from_view),
            json_mat4(self.ndc_from_world),
            json_mat4(self.camera_view_proj),
            json_f32(self.max_pick_dist_m),
        );
        let _ = write!(
            s,
            "\"world_origin_fp\":[{},{},{}],\"voxel_scale\":{},\"svo_origin\":[{},{},{}],",
            self.world_origin_fp[0],
            self.world_origin_fp[1],
            self.world_origin_fp[2],
            json_f32(self.voxel_scale),
            self.svo_origin[0],
            self.svo_origin[1],
            self.svo_origin[2]
        );

        s.push_str("\"direct_squad_ids\":[");
        for (i, id) in self.direct_squad_ids.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(s, "[{},{}]", id[0], id[1]);
        }
        let _ = write!(s, "],\"retinue_cap\":{},", self.retinue_cap);

        s.push_str("\"selected_units\":[");
        for (i, u) in self.selected_units.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"index\":{},\"generation\":{},\"archetype_id\":{},\"control_mode\":{},\"task\":{},\"inventory_total\":{},\"pos_m\":{}}}",
                u.index,
                u.generation,
                u.archetype_id,
                json_escape(&u.control_mode),
                json_escape(&u.task),
                u.inventory_total,
                json_vec3(u.pos_m),
            );
        }
        s.push_str("],");

        let hp_ent = match &self.hover_pick.entity {
            Some(e) => format!(
                "{{\"index\":{},\"generation\":{}}}",
                e.index, e.generation
            ),
            None => "null".to_string(),
        };
        let hp_wp = match self.hover_pick.world_pos_fp {
            Some(p) => format!("[{},{},{}]", p[0], p[1], p[2]),
            None => "null".to_string(),
        };
        let _ = write!(
            s,
            "\"hover_pick\":{{\"kind\":{},\"entity\":{hp_ent},\"world_pos_fp\":{hp_wp}}},",
            json_escape(self.hover_pick.kind),
        );

        let _ = write!(
            s,
            "\"last_enqueued_cmd\":{},\"last_applied_tick\":{},\"pending_commands_count\":{},\"pending_blueprint_count\":{},",
            json_opt_str(self.last_enqueued_cmd.as_deref()),
            self.last_applied_tick,
            self.pending_commands_count,
            self.pending_blueprint_count,
        );

        let ghost_wp = match self.placement.ghost_world_pos_fp {
            Some(p) => format!("[{},{},{}]", p[0], p[1], p[2]),
            None => "null".to_string(),
        };
        let _ = write!(
            s,
            "\"placement\":{{\"active_archetype_id\":{},\"status\":{},\"reason\":{},\"ghost_world_pos_fp\":{ghost_wp}}},",
            json_opt_u32(self.placement.active_archetype_id),
            json_escape(&self.placement.status),
            json_escape(&self.placement.reason),
        );

        s.push_str("\"construction_sites\":[");
        for (i, cs) in self.construction_sites.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"index\":{},\"generation\":{},\"archetype_id\":{},\"render_pos\":{},\"lifecycle\":{},\"work_done\":{},\"work_total\":{},\"delivered_items_total\":{}}}",
                cs.index,
                cs.generation,
                cs.archetype_id,
                json_vec3(cs.render_pos),
                json_escape(&cs.lifecycle),
                cs.work_done,
                cs.work_total,
                cs.delivered_items_total,
            );
        }
        s.push_str("],");

        s.push_str("\"entities\":[");
        for (i, e) in self.entities.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let sc = match e.screen_center_px {
                Some([x, y]) => format!("[{x},{y}]"),
                None => "null".to_string(),
            };
            let _ = write!(
                s,
                "{{\"index\":{},\"generation\":{},\"archetype_id\":{},\"slug\":{},\"lifecycle\":{},\"is_stationary\":{},\"is_economic_target\":{},\"render_pos\":{},\"yaw_rad\":{},\"pick_bounds\":{{\"kind\":{},\"half_x\":{},\"height\":{},\"half_z\":{},\"radius\":{}}},\"pick_bounds_render\":{{\"kind\":{},\"half_x\":{},\"height\":{},\"half_z\":{},\"radius\":{}}},\"screen_center_px\":{sc},\"remaining_yield\":{},\"site_work_done\":{},\"site_work_total\":{}}}",
                e.index,
                e.generation,
                e.archetype_id,
                json_escape(&e.slug),
                json_escape(&e.lifecycle),
                e.is_stationary,
                e.is_economic_target,
                json_vec3(e.render_pos),
                json_f32(e.yaw_rad),
                json_escape(e.pick_bounds.kind),
                json_f32(e.pick_bounds.half_x),
                json_f32(e.pick_bounds.height),
                json_f32(e.pick_bounds.half_z),
                json_f32(e.pick_bounds.radius),
                json_escape(e.pick_bounds_render.kind),
                json_f32(e.pick_bounds_render.half_x),
                json_f32(e.pick_bounds_render.height),
                json_f32(e.pick_bounds_render.half_z),
                json_f32(e.pick_bounds_render.radius),
                json_opt_u32(e.remaining_yield),
                json_opt_u32(e.site_work_done),
                json_opt_u32(e.site_work_total),
            );
        }
        s.push_str("],");

        s.push_str("\"badges\":[");
        for (i, b) in self.badges.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"id\":{},\"anchor_world\":{},\"x_px\":{},\"y_px\":{},\"label\":{},\"frame\":{}}}",
                json_escape(&b.id),
                json_vec3(b.anchor_world),
                b.x_px,
                b.y_px,
                json_escape(&b.label),
                b.frame,
            );
        }
        s.push_str("]}");
        s
    }
}

#[derive(Clone)]
struct ProjectedBadgeRecord {
    badge: ProjectedBadge,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    anchor_world: Vec3,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    label: String,
}

#[derive(Default)]
pub struct ProjectOverlaysCache {
    prev_badges: Vec<ProjectedBadge>,
    cam_bits: Option<[u32; 16]>,
    vp_bits: Option<[u32; 2]>,
    camera_revision: u64,
    #[cfg(target_arch = "wasm32")]
    oracle_key: Option<(
        u64,
        u64,
        usize,
        FloatingOrigin,
        bool,
        bool,
        WorldMapMode,
        IVec3,
        u32,
    )>,
}

/// Same-frame 3D-to-2D overlay projection in `PostUpdate` (`.after(TransformSystems::Propagate).after(CameraUpdateSystems).before(NativeUiSet::Paint)`).
#[allow(clippy::too_many_arguments)]
pub fn project_rts_overlays(
    frame_count: Res<FrameCount>,
    sim: Res<SimWorldRes>,
    control: Res<SimControl>,
    telemetry: Res<SimTelemetry>,
    cfg: Res<WorldGenConfig>,
    origin: Res<FloatingOrigin>,
    rig: Res<CameraRigSettings>,
    sel: Res<RtsSelectionState>,
    interp: Res<SimVisualInterpolation>,
    ui_overlays: Res<UiState<ProjectedOverlayState>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    visual_q: Query<(&SimEntityVisual, &GlobalTransform)>,
    mut cache: Local<ProjectOverlaysCache>,
) {
    let Ok(win) = windows.single() else {
        return;
    };
    let Ok((cam, cam_tf)) = camera_q.single() else {
        return;
    };
    let viewport = Vec2::new(win.width(), win.height());
    let frame = frame_count.0 as u64;

    let cam_bits = cam_tf.to_matrix().to_cols_array().map(f32::to_bits);
    let vp_bits = [viewport.x.to_bits(), viewport.y.to_bits()];
    let camera_revision_changed =
        cache.cam_bits != Some(cam_bits) || cache.vp_bits != Some(vp_bits);
    if camera_revision_changed {
        cache.cam_bits = Some(cam_bits);
        cache.vp_bits = Some(vp_bits);
        cache.camera_revision = cache.camera_revision.saturating_add(1);
    }
    let camera_revision = cache.camera_revision;

    let mut visual_positions: HashMap<SimEntityId, Vec3> = HashMap::new();
    for (vis, gtf) in &visual_q {
        visual_positions.insert(vis.sim_id, gtf.translation());
    }

    let entity_render_pos = |eid: SimEntityId, slot: usize| -> Vec3 {
        if let Some(&p) = visual_positions.get(&eid) {
            p
        } else {
            let is_stationary = sim.0.entities.flags[slot].is_stationary();
            interp.render_pos(
                eid,
                sim.0.entities.positions[slot],
                is_stationary,
                &origin,
                &cfg,
            )
        }
    };

    let mut records: Vec<ProjectedBadgeRecord> = Vec::new();

    // 1. Pending `PlaceBlueprint` commands queued while paused -> `"Pending (Paused)"` pills.
    for sc in sim.0.pending_commands() {
        if records.len() >= DEFAULT_MAX_PROJECTED_BADGES {
            break;
        }
        if let SimCommand::PlaceBlueprint {
            archetype_id,
            pos,
            snap_grid_fp,
            ..
        } = sc.command
        {
            let geology = cfg.geology();
            let terrain = GeologyTerrainQuery::with_wear(
                &geology,
                &sim.0.terrain_edits,
                &sim.0.surface_wear,
            );
            let placed = validate_blueprint_placement(
                &sim.0.registry,
                &terrain,
                archetype_id,
                pos,
                snap_grid_fp,
                sim.0.p0_compat_mode,
            )
            .unwrap_or_else(|_| snap_to_grid(pos, snap_grid_fp));
            let anchor_world = world_pos_to_render_vec3(placed, &origin, &cfg)
                + Vec3::new(0.0, 1.5, 0.0);
            if let Some((x_px, y_px)) =
                project_world_to_screen_px(cam, cam_tf, anchor_world, viewport)
            {
                let arch_name = sim
                    .0
                    .registry
                    .archetype(archetype_id)
                    .map(|a| a.labels.label(sel.theme).to_string())
                    .unwrap_or_else(|| archetype_label(archetype_id));
                let text = format!("{arch_name} · Pending (Paused)");
                records.push(ProjectedBadgeRecord {
                    badge: ProjectedBadge {
                        id: format!("pending-bp-{}", sc.sequence),
                        x_px,
                        y_px,
                        kind: ProjectedBadgeKind::Pill {
                            text: text.clone(),
                            tone: ProjectedTone::Accent,
                        },
                    },
                    anchor_world,
                    label: text,
                });
            }
        }
    }

    // 2. ConstructionSite progress badges.
    for (&site_id, site) in &sim.0.economy.construction_sites {
        if records.len() >= DEFAULT_MAX_PROJECTED_BADGES {
            break;
        }
        let Some(slot) = sim.0.entities.slot_of(site_id) else {
            continue;
        };
        let anchor_world =
            entity_render_pos(site_id, slot) + Vec3::new(0.0, 2.2, 0.0);
        if let Some((x_px, y_px)) =
            project_world_to_screen_px(cam, cam_tf, anchor_world, viewport)
        {
            let req_total: u32 = site.required.iter().map(|(_, q)| *q).sum();
            let del_total: u32 =
                site.delivered.iter().map(|s| s.amount()).sum();
            let mats_done = del_total >= req_total;
            let (current, total, label_suffix) = if mats_done {
                (site.work_done_ticks, site.work_total_ticks.max(1), "Build")
            } else {
                (del_total, req_total.max(1), "Mats")
            };
            let arch_name = sim
                .0
                .registry
                .archetype(site.target_archetype)
                .map(|a| a.labels.label(sel.theme).to_string())
                .unwrap_or_else(|| archetype_label(site.target_archetype));
            let label = format!("{arch_name} ({label_suffix})");
            records.push(ProjectedBadgeRecord {
                badge: ProjectedBadge {
                    id: format!(
                        "site-{}-{}",
                        site_id.index, site_id.generation
                    ),
                    x_px,
                    y_px,
                    kind: ProjectedBadgeKind::Progress {
                        label: label.clone(),
                        current,
                        total,
                        tone: if mats_done {
                            ProjectedTone::Good
                        } else {
                            ProjectedTone::Accent
                        },
                    },
                },
                anchor_world,
                label,
            });
        }
    }

    // 3. Possessed `[E] Interact` prompt when within 2.8m of an interactable entity.
    if rig.mode == CameraModeKind::ThirdPersonFollow
        && records.len() < DEFAULT_MAX_PROJECTED_BADGES
    {
        if let Some(pid) = sel.protagonist_id {
            if let Some(pslot) = sim.0.entities.slot_of(pid) {
                let prot_wp = sim.0.entities.positions[pslot];
                let mut best: Option<(u128, SimEntityId, usize, String)> = None;
                for i in 0..sim.0.entities.capacity_len() {
                    let Some(eid) = sim.0.entities.id_at(i) else {
                        continue;
                    };
                    if eid == pid {
                        continue;
                    }
                    let arch = sim.0.entities.archetype_ids[i];
                    let is_interactable =
                        sim.0.registry.archetype(arch).is_some_and(|a| {
                            matches!(
                                a.category,
                                ArchetypeCategory::Flora
                                    | ArchetypeCategory::Mineral
                                    | ArchetypeCategory::Scatter
                                    | ArchetypeCategory::Structure
                                    | ArchetypeCategory::Vehicle
                            )
                        }) || arch == ArchetypeId::GROUND_PILE;
                    if !is_interactable {
                        continue;
                    }
                    let pos = sim.0.entities.positions[i];
                    let d2 = dist_sq_xz(prot_wp, pos);
                    if d2 <= INTERACT_RANGE_SQ
                        && best.as_ref().is_none_or(|b| d2 < b.0)
                    {
                        let name = sim
                            .0
                            .registry
                            .archetype(arch)
                            .map(|a| a.labels.label(sel.theme).to_string())
                            .unwrap_or_else(|| archetype_label(arch));
                        best = Some((d2, eid, i, name));
                    }
                }
                if let Some((_, eid, slot, name)) = best {
                    let anchor_world =
                        entity_render_pos(eid, slot) + Vec3::new(0.0, 2.0, 0.0);
                    if let Some((x_px, y_px)) = project_world_to_screen_px(
                        cam,
                        cam_tf,
                        anchor_world,
                        viewport,
                    ) {
                        let action_label = format!("Interact: {name}");
                        records.push(ProjectedBadgeRecord {
                            badge: ProjectedBadge {
                                id: format!(
                                    "prompt-{}-{}",
                                    eid.index, eid.generation
                                ),
                                x_px,
                                y_px,
                                kind: ProjectedBadgeKind::Prompt {
                                    key_hint: "E".to_string(),
                                    action_label: action_label.clone(),
                                },
                            },
                            anchor_world,
                            label: action_label,
                        });
                    }
                }
            }
        }
    }

    // 4. Hovered or selected GroundPile / Handcart / worker job pills.
    let mut pill_targets: Vec<SimEntityId> = sel.selected_units.clone();
    if let PickTarget::Entity(hid) = sel.hover_pick {
        if !pill_targets.contains(&hid) {
            pill_targets.push(hid);
        }
    }
    for eid in pill_targets {
        if records.len() >= DEFAULT_MAX_PROJECTED_BADGES {
            break;
        }
        let Some(slot) = sim.0.entities.slot_of(eid) else {
            continue;
        };
        if sim.0.economy.construction_sites.contains_key(&eid) {
            continue;
        }
        let arch = sim.0.entities.archetype_ids[slot];
        let pill_text =
            if arch == ArchetypeId::GROUND_PILE {
                let total: u32 =
                    sim.0.economy.ground_piles.get(&eid).map_or(0, |gp| {
                        gp.stacks.iter().map(|s| s.amount()).sum()
                    });
                Some((format!("Pile ({total})"), ProjectedTone::Warn))
            } else if arch == ArchetypeId::HANDCART {
                let mass = sim
                    .0
                    .economy
                    .storage
                    .get(&eid)
                    .map_or(0, |inv| inv.current_mass(&sim.0.registry));
                Some((format!("Cart ({mass}kg)"), ProjectedTone::Accent))
            } else if let Some(job) = sim.0.worker_jobs.get(&eid) {
                if job.task != WorkerTask::Idle {
                    Some((
                        worker_task_label(job.task).to_string(),
                        ProjectedTone::Neutral,
                    ))
                } else {
                    None
                }
            } else {
                None
            };
        if let Some((text, tone)) = pill_text {
            let anchor_world =
                entity_render_pos(eid, slot) + Vec3::new(0.0, 2.0, 0.0);
            if let Some((x_px, y_px)) =
                project_world_to_screen_px(cam, cam_tf, anchor_world, viewport)
            {
                records.push(ProjectedBadgeRecord {
                    badge: ProjectedBadge {
                        id: format!("pill-{}-{}", eid.index, eid.generation),
                        x_px,
                        y_px,
                        kind: ProjectedBadgeKind::Pill {
                            text: text.clone(),
                            tone,
                        },
                    },
                    anchor_world,
                    label: text,
                });
            }
        }
    }

    let badges: Vec<ProjectedBadge> =
        records.iter().map(|r| r.badge.clone()).collect();
    let current_overlay_rev = ui_overlays.handle().snapshot().camera_revision;
    if camera_revision_changed
        || current_overlay_rev != camera_revision
        || (!(badges.is_empty() && cache.prev_badges.is_empty())
            && badges_meaningfully_changed(&cache.prev_badges, &badges, 1))
    {
        cache.prev_badges = badges.clone();
        ui_overlays.set(ProjectedOverlayState {
            frame,
            camera_revision,
            badges,
        });
    }

    #[cfg(target_arch = "wasm32")]
    if e2e_query_enabled() {
        ensure_e2e_js_hook();
        let next_oracle_key = (
            sim.0.clock.tick,
            cfg.seed,
            sim.0.terrain_edits.ops().len(),
            *origin,
            sel.grid_snap,
            sim.0.p0_compat_mode,
            cfg.mode,
            cfg.svo_origin,
            cfg.voxel_scale.to_bits(),
        );
        if cache.oracle_key != Some(next_oracle_key) {
            cache.oracle_key = Some(next_oracle_key);
            let next_oracle = E2eTerrainOracle {
                geology: cfg.geology(),
                edits: sim.0.terrain_edits.clone(),
                wear: sim.0.surface_wear.clone(),
                registry: sim.0.registry.clone(),
                cfg: *cfg,
                origin: *origin,
                p0_compat_mode: sim.0.p0_compat_mode,
                grid_snap: sel.grid_snap,
            };
            match E2E_TERRAIN_ORACLE.lock() {
                Ok(mut guard) => *guard = Some(next_oracle),
                Err(poisoned) => *poisoned.into_inner() = Some(next_oracle),
            }
        }

        let pending_commands_count = sim.0.pending_commands().len();
        let pending_blueprint_count = sim
            .0
            .pending_commands()
            .iter()
            .filter(|sc| {
                matches!(sc.command, SimCommand::PlaceBlueprint { .. })
            })
            .count();
        let (placement_status, placement_reason) = placement_status_and_reason(
            &sel,
            control.paused,
            pending_blueprint_count,
        );
        let live_tick = sim.0.clock.tick;
        let live_hash = if live_tick == telemetry.tick {
            telemetry.state_hash
        } else {
            sim.0.state_hash()
        };
        let clip_from_view = cam.clip_from_view().to_cols_array_2d();
        let world_from_view = cam_tf.to_matrix().to_cols_array_2d();
        let ndc_from_world = (cam.clip_from_view()
            * cam_tf.to_matrix().inverse())
        .to_cols_array_2d();
        let cam_pos = cam_tf.translation();
        let cam_fwd = *cam_tf.forward();
        let cam_right = *cam_tf.right();
        let cam_up = *cam_tf.up();

        let (direct_squad_ids, retinue_cap) = sim
            .0
            .economy
            .faction_influence
            .get(&FactionId(1))
            .map(|fi| {
                (
                    fi.direct_squad_members
                        .iter()
                        .map(|id| [id.index, id.generation])
                        .collect(),
                    fi.retinue_cap as usize,
                )
            })
            .unwrap_or_else(|| (Vec::new(), sel.influence_retinue_cap));

        let construction_sites: Vec<E2eConstructionSiteInfo> = sim
            .0
            .economy
            .construction_sites
            .iter()
            .filter_map(|(&site_id, site)| {
                let slot = sim.0.entities.slot_of(site_id)?;
                let rpos = entity_render_pos(site_id, slot);
                let delivered_items_total =
                    site.delivered.iter().map(|s| s.amount()).sum();
                Some(E2eConstructionSiteInfo {
                    index: site_id.index,
                    generation: site_id.generation,
                    archetype_id: site.target_archetype.0,
                    render_pos: [rpos.x, rpos.y, rpos.z],
                    lifecycle: lifecycle_label(sim.0.entities.lifecycles[slot])
                        .to_string(),
                    work_done: site.work_done_ticks,
                    work_total: site.work_total_ticks,
                    delivered_items_total,
                })
            })
            .collect();

        let selected_units: Vec<E2eSelectedUnit> = sel
            .selected_units
            .iter()
            .filter_map(|&id| {
                let slot = sim.0.entities.slot_of(id)?;
                let [mx, my, mz] =
                    sim.0.entities.positions[slot].to_meters_f64();
                let task = sim
                    .0
                    .worker_jobs
                    .get(&id)
                    .map(|j| worker_task_label(j.task).to_string())
                    .unwrap_or_else(|| "Idle".to_string());
                let inventory_total =
                    sim.0.economy.storage.get(&id).map_or(0, |inv| {
                        inv.slots.iter().map(|s| s.amount()).sum()
                    });
                Some(E2eSelectedUnit {
                    index: id.index,
                    generation: id.generation,
                    archetype_id: sim.0.entities.archetype_ids[slot].0,
                    control_mode: control_mode_label(
                        sim.0.entities.control_modes[slot],
                    )
                    .to_string(),
                    task,
                    inventory_total,
                    pos_m: [mx as f32, my as f32, mz as f32],
                })
            })
            .collect();

        let hover_pick = match sel.hover_pick {
            PickTarget::Entity(id) => E2eHoverPick {
                kind: "entity",
                entity: Some(E2eEntityRef {
                    index: id.index,
                    generation: id.generation,
                }),
                world_pos_fp: sim
                    .0
                    .entity_position(id)
                    .map(|p| [p.x, p.y, p.z]),
            },
            PickTarget::Terrain { pos, .. } => E2eHoverPick {
                kind: "terrain",
                entity: None,
                world_pos_fp: Some([pos.x, pos.y, pos.z]),
            },
            PickTarget::Water { pos, .. } => E2eHoverPick {
                kind: "water",
                entity: None,
                world_pos_fp: Some([pos.x, pos.y, pos.z]),
            },
            PickTarget::None => E2eHoverPick {
                kind: "none",
                entity: None,
                world_pos_fp: None,
            },
        };

        let voxel_scale = cfg.voxel_scale.max(1e-4);
        let inv_voxel_scale = 1.0 / voxel_scale;
        let mut entities = Vec::new();
        for i in 0..sim.0.entities.capacity_len() {
            let Some(eid) = sim.0.entities.id_at(i) else {
                continue;
            };
            let arch = sim.0.entities.archetype_ids[i];
            let lifecycle = sim.0.entities.lifecycles[i];
            let is_stationary = sim.0.entities.flags[i].is_stationary();
            let rpos = entity_render_pos(eid, i);
            let bounds = entity_pick_bounds(
                arch,
                lifecycle,
                sim.0.entities.radii_units[i],
                is_stationary,
                Some(&sim.0.registry),
            );
            let (pick_bounds, pick_bounds_render, center_y_offset) =
                match bounds {
                    EntityPickBounds::Obb {
                        half_x,
                        height,
                        half_z,
                    } => (
                        E2ePickBounds {
                            kind: "obb",
                            half_x,
                            height,
                            half_z,
                            radius: 0.0,
                        },
                        E2ePickBounds {
                            kind: "obb",
                            half_x: half_x * inv_voxel_scale,
                            height: height * inv_voxel_scale,
                            half_z: half_z * inv_voxel_scale,
                            radius: 0.0,
                        },
                        (height * 0.5) / voxel_scale,
                    ),
                    EntityPickBounds::Cylinder { radius, height } => (
                        E2ePickBounds {
                            kind: "cylinder",
                            half_x: 0.0,
                            height,
                            half_z: 0.0,
                            radius,
                        },
                        E2ePickBounds {
                            kind: "cylinder",
                            half_x: 0.0,
                            height: height * inv_voxel_scale,
                            half_z: 0.0,
                            radius: radius * inv_voxel_scale,
                        },
                        (height * 0.5) / voxel_scale,
                    ),
                };
            let center_world = rpos + Vec3::new(0.0, center_y_offset, 0.0);
            let screen_center_px =
                project_world_to_screen_px(cam, cam_tf, center_world, viewport)
                    .map(|(x, y)| [x, y]);
            let remaining_yield =
                sim.0.economy.deposit_ecology.get(&eid).map(|d| {
                    d.remaining_yields.iter().map(|&(_, amt)| amt).sum()
                });
            let (site_work_done, site_work_total) = sim
                .0
                .economy
                .construction_sites
                .get(&eid)
                .map_or((None, None), |s| {
                    (Some(s.work_done_ticks), Some(s.work_total_ticks))
                });
            let slug = sim
                .0
                .registry
                .archetype(arch)
                .map(|a| {
                    a.labels
                        .label(ThemeId::Medieval)
                        .to_ascii_lowercase()
                        .replace(' ', "_")
                })
                .unwrap_or_else(|| format!("archetype_{}", arch.0));
            entities.push(E2eEntityInfo {
                index: eid.index,
                generation: eid.generation,
                archetype_id: arch.0,
                slug,
                lifecycle: lifecycle_label(lifecycle).to_string(),
                is_stationary,
                is_economic_target: sim.0.is_economic_order_target(eid),
                render_pos: [rpos.x, rpos.y, rpos.z],
                yaw_rad: sim.0.entities.yaws[i].to_radians_f32(),
                pick_bounds,
                pick_bounds_render,
                screen_center_px,
                remaining_yield,
                site_work_done,
                site_work_total,
            });
        }

        let badge_infos: Vec<E2eBadgeInfo> = records
            .iter()
            .map(|r| E2eBadgeInfo {
                id: r.badge.id.clone(),
                anchor_world: [
                    r.anchor_world.x,
                    r.anchor_world.y,
                    r.anchor_world.z,
                ],
                x_px: r.badge.x_px,
                y_px: r.badge.y_px,
                label: r.label.clone(),
                frame,
            })
            .collect();

        let snap = E2eSnapshot {
            build_id: E2E_BUILD_ID,
            build_fingerprint: E2E_BUILD_FINGERPRINT,
            frame,
            tick: live_tick,
            state_hash: format!("0x{live_hash:016x}"),
            paused: control.paused,
            camera_mode: if rig.mode == CameraModeKind::ThirdPersonFollow {
                "possessed"
            } else {
                "strategic"
            },
            camera_revision,
            viewport: [viewport.x, viewport.y],
            camera_world_pos: [cam_pos.x, cam_pos.y, cam_pos.z],
            camera_forward: [cam_fwd.x, cam_fwd.y, cam_fwd.z],
            camera_right: [cam_right.x, cam_right.y, cam_right.z],
            camera_up: [cam_up.x, cam_up.y, cam_up.z],
            clip_from_view,
            world_from_view,
            ndc_from_world,
            camera_view_proj: ndc_from_world,
            max_pick_dist_m: 512.0 * cfg.voxel_scale,
            world_origin_fp: [
                origin.world_origin.x,
                origin.world_origin.y,
                origin.world_origin.z,
            ],
            voxel_scale: cfg.voxel_scale,
            svo_origin: [cfg.svo_origin.x, cfg.svo_origin.y, cfg.svo_origin.z],
            direct_squad_ids,
            retinue_cap,
            selected_units,
            hover_pick,
            last_enqueued_cmd: sel.last_enqueued_cmd.clone(),
            last_applied_tick: sel.last_applied_tick,
            pending_commands_count,
            pending_blueprint_count,
            placement: E2ePlacementState {
                active_archetype_id: sel.placement_archetype.map(|a| a.0),
                status: placement_status,
                reason: placement_reason,
                ghost_world_pos_fp: sel
                    .placement_ghost_world_pos_fp
                    .map(|p| [p.x, p.y, p.z]),
            },
            construction_sites,
            entities,
            badges: badge_infos,
        };
        let json = snap.to_json();
        if let Ok(mut guard) = E2E_SNAPSHOT_JSON.lock() {
            *guard = json;
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (control, telemetry, camera_revision);
}

#[cfg(not(target_arch = "wasm32"))]
fn perf_bench_config() -> Option<(usize, usize)> {
    static CFG: OnceLock<Option<(usize, usize)>> = OnceLock::new();
    *CFG.get_or_init(|| {
        let frames = std::env::var("ECON_RTS_PERF_BENCH_FRAMES")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&n| n > 0)?;
        let warmup = std::env::var("ECON_RTS_PERF_WARMUP_FRAMES")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(60);
        Some((warmup, frames))
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn perf_bench_setup_window_system(
    mut windows: Query<&mut Window, With<PrimaryWindow>>
) {
    if perf_bench_config().is_none() {
        return;
    }
    if let Ok(mut win) = windows.single_mut() {
        win.present_mode = bevy::window::PresentMode::AutoNoVsync;
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn perf_bench_orbit_system(
    mut rig: ResMut<CameraRigSettings>,
    mut cam_q: Query<&mut CameraPose, With<Camera3d>>,
    mut step: Local<u64>,
) {
    if perf_bench_config().is_none() {
        return;
    }
    *step += 1;
    // Realistic valley workload: 75% steady valley view with active workers + 25% smooth pan bursts.
    let phase = (*step - 1) % 40;
    if phase >= 30 {
        let t = (*step as f32) * 0.03;
        if let Ok(mut pose) = cam_q.single_mut() {
            pose.yaw += 0.008;
        }
        rig.orbit_target.x += t.sin() * 0.03;
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct N1TelemetryPayload {
    adapter_name: String,
    backend: String,
    device_type: String,
    driver: String,
    driver_info: String,
    present_mode: String,
    warmup_frames: usize,
    sample_frames: usize,
    mean_fps: f64,
    mean_ms: f64,
    p50_ms: f64,
    p95_ms: f64,
    p99_ms: f64,
}

#[cfg(not(target_arch = "wasm32"))]
impl N1TelemetryPayload {
    fn to_json(&self) -> String {
        format!(
            "{{\"adapter_name\":{},\"backend\":{},\"device_type\":{},\"driver\":{},\"driver_info\":{},\"present_mode\":{},\"warmup_frames\":{},\"sample_frames\":{},\"mean_fps\":{},\"mean_ms\":{},\"p50_ms\":{},\"p95_ms\":{},\"p99_ms\":{}}}",
            json_escape(&self.adapter_name),
            json_escape(&self.backend),
            json_escape(&self.device_type),
            json_escape(&self.driver),
            json_escape(&self.driver_info),
            json_escape(&self.present_mode),
            self.warmup_frames,
            self.sample_frames,
            json_f64(self.mean_fps),
            json_f64(self.mean_ms),
            json_f64(self.p50_ms),
            json_f64(self.p95_ms),
            json_f64(self.p99_ms),
        )
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn perf_bench_telemetry_system(
    adapter_info: Option<Res<bevy::render::renderer::RenderAdapterInfo>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut app_exit: MessageWriter<AppExit>,
    mut seen_frames: Local<usize>,
    mut last_instant: Local<Option<std::time::Instant>>,
    mut samples_ms: Local<Vec<f64>>,
    mut done: Local<bool>,
) {
    let Some((warmup, target_samples)) = perf_bench_config() else {
        return;
    };
    if *done {
        return;
    }
    let now = std::time::Instant::now();
    if *seen_frames >= warmup {
        if let Some(prev) = *last_instant {
            samples_ms.push(now.duration_since(prev).as_secs_f64() * 1000.0);
        }
    }
    *last_instant = Some(now);
    *seen_frames += 1;

    if samples_ms.len() >= target_samples {
        *done = true;
        let sum_ms: f64 = samples_ms.iter().sum();
        let n = samples_ms.len() as f64;
        let mean_ms = sum_ms / n;
        let mean_fps = if mean_ms > 0.0 { 1000.0 / mean_ms } else { 0.0 };
        let mut sorted = samples_ms.clone();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let pct = |p: f64| -> f64 {
            let idx = ((sorted.len() as f64 * p).ceil() as usize)
                .saturating_sub(1)
                .min(sorted.len() - 1);
            sorted[idx]
        };
        let (adapter_name, backend, device_type, driver, driver_info) =
            if let Some(info) = adapter_info {
                (
                    info.name.clone(),
                    format!("{:?}", info.backend),
                    format!("{:?}", info.device_type),
                    info.driver.clone(),
                    info.driver_info.clone(),
                )
            } else {
                (
                    "Unknown".to_string(),
                    "Unknown".to_string(),
                    "Unknown".to_string(),
                    String::new(),
                    String::new(),
                )
            };
        let present_mode = windows
            .single()
            .map(|w| format!("{:?}", w.present_mode))
            .unwrap_or_else(|_| "Unknown".to_string());
        let payload = N1TelemetryPayload {
            adapter_name,
            backend,
            device_type,
            driver,
            driver_info,
            present_mode,
            warmup_frames: warmup,
            sample_frames: samples_ms.len(),
            mean_fps,
            mean_ms,
            p50_ms: pct(0.50),
            p95_ms: pct(0.95),
            p99_ms: pct(0.99),
        };
        println!("ECON_RTS_N1_TELEMETRY_JSON: {}", payload.to_json());
        app_exit.write(AppExit::Success);
    }
}

fn placement_status_and_reason(
    sel: &RtsSelectionState,
    paused: bool,
    pending_blueprint_count: usize,
) -> (String, String) {
    if sel.placement_archetype.is_some() {
        match sel.placement_suitability {
            Some(PlacementSuitability::Valid) =>
                ("valid".to_string(), String::new()),
            Some(PlacementSuitability::Blocked(reason)) =>
                ("invalid".to_string(), reason.label().to_string()),
            None => (
                "invalid".to_string(),
                sel.placement_error.clone().unwrap_or_else(|| {
                    PlacementInvalidReason::OutOfBounds.label().to_string()
                }),
            ),
        }
    } else if paused && pending_blueprint_count > 0 {
        ("pending_paused".to_string(), String::new())
    } else {
        ("inactive".to_string(), String::new())
    }
}

#[allow(clippy::too_many_arguments)]
pub fn push_rts_snapshot(
    time: Res<Time>,
    sim: Res<SimWorldRes>,
    control: Res<SimControl>,
    telemetry: Res<SimTelemetry>,
    cfg: Res<WorldGenConfig>,
    origin: Res<FloatingOrigin>,
    pager: Res<RegionPager>,
    metrics: Res<FrameMetrics>,
    rig: Res<CameraRigSettings>,
    sel: Res<RtsSelectionState>,
    ui_state: Res<UiState<RtsSnapshot>>,
    mut accum: Local<f32>,
) {
    let mut retinue_used = 0usize;
    for i in 0..sim.0.entities.capacity_len() {
        if sim.0.entities.alive[i]
            && sim.0.entities.factions[i] == FactionId(1)
            && sim.0.entities.control_modes[i] == ControlMode::DirectSquad
        {
            retinue_used += 1;
        }
    }

    let (protagonist_mode, protagonist_stance) = sel
        .protagonist_id
        .and_then(|pid| sim.0.entities.slot_of(pid))
        .map(|slot| {
            (
                control_mode_label(sim.0.entities.control_modes[slot])
                    .to_string(),
                avatar_stance_label(sim.0.entities.avatar_stances[slot])
                    .to_string(),
            )
        })
        .unwrap_or_else(|| {
            ("Autonomous".to_string(), "SelfCareAndLocalLead".to_string())
        });

    let selected_summary = sel
        .selected_units
        .iter()
        .take(12)
        .filter_map(|&id| {
            let slot = sim.0.entities.slot_of(id)?;
            let arch = sim.0.entities.archetype_ids[slot];
            let arch_def = sim.0.registry.archetype(arch);
            let [mx, my, mz] = sim.0.entities.positions[slot].to_meters_f64();
            let lifecycle =
                lifecycle_label(sim.0.entities.lifecycles[slot]).to_string();
            let job_label = sim
                .0
                .worker_jobs
                .get(&id)
                .map(|j| worker_task_label(j.task).to_string())
                .unwrap_or_else(|| "Idle".to_string());

            let (equipped_tool, tool_durability, hitched_cart) = sim
                .0
                .economy
                .equipment
                .get(&id)
                .map(|eq| {
                    let tool_name = eq.equipped_tool.map(|t| {
                        sim.0
                            .registry
                            .item(t.item())
                            .map(|d| d.labels.label(sel.theme).to_string())
                            .unwrap_or_else(|| format!("{:?}", t.item()))
                    });
                    let dur = eq.equipped_tool.and_then(|t| {
                        let cur = t.durability()?;
                        let max = sim
                            .0
                            .registry
                            .item(t.item())
                            .and_then(|d| d.max_durability)
                            .unwrap_or(cur);
                        Some((cur, max))
                    });
                    (tool_name, dur, eq.hitched_cart)
                })
                .unwrap_or((None, None, None));

            let mut storage_items = Vec::new();
            let mut storage_mass = (0u32, 0u32);
            if let Some(inv) = sim.0.economy.storage.get(&id) {
                storage_mass =
                    (inv.current_mass(&sim.0.registry), inv.max_mass);
                for &k in &ItemKind::ALL {
                    let c = inv.count_of(k);
                    if c > 0 {
                        storage_items.push((k, c));
                    }
                }
            } else if let Some(gp) = sim.0.economy.ground_piles.get(&id) {
                for &k in &ItemKind::ALL {
                    let c: u32 = gp
                        .stacks
                        .iter()
                        .filter(|s| s.item() == k)
                        .map(|s| s.amount())
                        .sum();
                    if c > 0 {
                        storage_items.push((k, c));
                    }
                }
            }

            let carried_items = if arch_def
                .is_some_and(|a| a.category == ArchetypeCategory::Unit)
            {
                storage_items.clone()
            } else {
                Vec::new()
            };

            let site_progress =
                sim.0.economy.construction_sites.get(&id).map(|site| {
                    let target_label = sim
                        .0
                        .registry
                        .archetype(site.target_archetype)
                        .map(|a| a.labels.label(sel.theme).to_string())
                        .unwrap_or_else(|| {
                            archetype_label(site.target_archetype)
                        });
                    let materials = site
                        .required
                        .iter()
                        .map(|&(k, req)| {
                            let del: u32 = site
                                .delivered
                                .iter()
                                .filter(|s| s.item() == k)
                                .map(|s| s.amount())
                                .sum();
                            (k, del, req)
                        })
                        .collect();
                    SiteProgressSummary {
                        target_archetype: site.target_archetype,
                        target_label,
                        work_done: site.work_done_ticks,
                        work_total: site.work_total_ticks,
                        materials,
                    }
                });

            let production = sim.0.economy.production.get(&id).map(|prod| {
                let available_recipes = arch_def
                    .and_then(|a| a.production_spec.as_ref())
                    .map(|p| p.recipes.clone())
                    .unwrap_or_default();
                let max_workers = arch_def
                    .and_then(|a| a.production_spec.as_ref())
                    .map_or(1, |p| p.max_workers);
                let work_ticks = prod
                    .active_recipe
                    .and_then(|rid| sim.0.registry.recipe(rid))
                    .map_or(1, |r| r.work_ticks.max(1));
                let inputs = prod
                    .input_buffer
                    .iter()
                    .map(|s| (s.item(), s.amount()))
                    .collect();
                let outputs = prod
                    .output_buffer
                    .iter()
                    .map(|s| (s.item(), s.amount()))
                    .collect();
                ProductionSummary {
                    active_recipe: prod.active_recipe,
                    available_recipes,
                    assigned_workers: prod.assigned_workers.len(),
                    max_workers,
                    progress_ticks: prod.progress_ticks,
                    work_ticks,
                    inputs,
                    outputs,
                }
            });

            let deposit_yields = sim
                .0
                .economy
                .deposit_ecology
                .get(&id)
                .map(|d| d.remaining_yields.clone())
                .unwrap_or_default();
            let deposit_is_finite = arch_def
                .and_then(|a| a.ecology_spec)
                .is_some_and(|e| e.is_finite);

            let display_name = arch_def
                .map(|a| a.labels.label(sel.theme).to_string())
                .unwrap_or_else(|| archetype_label(arch));

            Some(SelectedEntitySummary {
                id,
                role: archetype_role_label(arch).to_string(),
                faction: sim.0.entities.factions[slot].0,
                control_mode: control_mode_label(
                    sim.0.entities.control_modes[slot],
                )
                .to_string(),
                world_pos_m: [mx as f32, my as f32, mz as f32],
                archetype: display_name,
                archetype_id: arch,
                lifecycle,
                job_label,
                equipped_tool,
                tool_durability,
                hitched_cart,
                carried_items,
                storage_items,
                storage_mass,
                site_progress,
                production,
                deposit_yields,
                deposit_is_finite,
            })
        })
        .collect();

    // Aggregate local stocks from public stockpiles + hitched handcarts (no magic global bank!).
    let mut local_stocks_vec: Vec<(ItemKind, u32)> = Vec::new();
    let mut stockpile_rows: Vec<StockpileRowSummary> = Vec::new();
    for (&eid, inv) in &sim.0.economy.storage {
        let Some(slot) = sim.0.entities.slot_of(eid) else {
            continue;
        };
        if sim.0.entities.factions[slot] != FactionId(1) {
            continue;
        }
        let arch = sim.0.entities.archetype_ids[slot];
        let is_public = sim
            .0
            .registry
            .archetype(arch)
            .and_then(|a| a.storage_spec)
            .is_some_and(|s| s.is_public_stockpile);
        let is_hitched_cart = arch == ArchetypeId::HANDCART
            && sim
                .0
                .economy
                .equipment
                .get(&eid)
                .is_some_and(|eq| eq.hitch_owner.is_some());
        if !is_public && !is_hitched_cart {
            continue;
        }
        let mut parts = Vec::new();
        for &k in &ItemKind::ALL {
            let c = inv.count_of(k);
            if c > 0 {
                if let Some((_, tot)) =
                    local_stocks_vec.iter_mut().find(|(ik, _)| *ik == k)
                {
                    *tot += c;
                } else {
                    local_stocks_vec.push((k, c));
                }
                let lbl = sim
                    .0
                    .registry
                    .item(k)
                    .map(|d| d.labels.label(sel.theme))
                    .unwrap_or("Item");
                parts.push(format!("{c} {lbl}"));
            }
        }
        if is_public && stockpile_rows.len() < 32 {
            let label = sim
                .0
                .registry
                .archetype(arch)
                .map(|a| {
                    format!("{} #{}", a.labels.label(sel.theme), eid.index)
                })
                .unwrap_or_else(|| format!("Stockpile #{}", eid.index));
            stockpile_rows.push(StockpileRowSummary {
                id: eid,
                label,
                mass_cur: inv.current_mass(&sim.0.registry),
                mass_max: inv.max_mass,
                summary: if parts.is_empty() {
                    "Empty".to_string()
                } else {
                    parts.join(", ")
                },
            });
        }
    }

    let contract_rows: Vec<ContractRowSummary> = sim
        .0
        .contracts
        .entries
        .values()
        .take(32)
        .map(|c| {
            let target_eid = c.kind.target_entity();
            let target_label = sim
                .0
                .entities
                .slot_of(target_eid)
                .and_then(|s| {
                    sim.0.registry.archetype(sim.0.entities.archetype_ids[s])
                })
                .map(|a| {
                    format!(
                        "{} #{}",
                        a.labels.label(sel.theme),
                        target_eid.index
                    )
                })
                .unwrap_or_else(|| format!("#{}", target_eid.index));
            ContractRowSummary {
                id: c.id.0,
                kind_label: contract_kind_label(c.kind).to_string(),
                target_label,
                claimed_by: c.claimed_by,
                priority: c.priority,
            }
        })
        .collect();

    let workbench_id = find_active_workbench_id(&sim.0);
    let mass_conserved = sim.0.verify_mass_conservation().is_ok();
    let live_tick = sim.0.clock.tick;
    let live_hash = if live_tick == telemetry.tick {
        telemetry.state_hash
    } else {
        sim.0.state_hash()
    };

    let sector = sim
        .0
        .config
        .topology
        .sector_id_of(origin.world_origin, sim.0.config.sector_size_fp);
    let weather = compute_sector_weather(
        sim.0.seed,
        sim.0.clock.tick,
        sector,
        sim.0.multipliers.diurnal_solar_q15,
        16 * 256,
    );
    let wind_dir_deg = ((weather.wind_dir_bam.0 as f32) / 65536.0) * 360.0;

    let hovered_substrate = match sel.hover_pick {
        PickTarget::Terrain { sample, .. }
        | PickTarget::Water { sample, .. } =>
            Some(format!("{:?}", sample.substrate)),
        _ => None,
    };

    let marquee_rect = match (sel.marquee_start, sel.marquee_current) {
        (Some(s), Some(e)) if s.distance(e) > MARQUEE_DRAG_THRESHOLD_PX => {
            let min = s.min(e);
            let max = s.max(e);
            Some([min.x, min.y, max.x - min.x, max.y - min.y])
        },
        _ => None,
    };

    let placement_label = sel.placement_archetype.map(|arch| {
        sim.0
            .registry
            .archetype(arch)
            .map(|a| a.labels.label(sel.theme).to_string())
            .unwrap_or_else(|| archetype_label(arch))
    });

    let pending_blueprint_count = sim
        .0
        .pending_commands()
        .iter()
        .filter(|sc| matches!(sc.command, SimCommand::PlaceBlueprint { .. }))
        .count();
    let (placement_status, placement_reason) = placement_status_and_reason(
        &sel,
        control.paused,
        pending_blueprint_count,
    );
    let selected_ids_attr = sel
        .selected_units
        .iter()
        .map(|id| format!("{}:{}", id.index, id.generation))
        .collect::<Vec<_>>()
        .join(",");
    let camera_mode_attr = if rig.mode == CameraModeKind::ThirdPersonFollow {
        "possessed"
    } else {
        "strategic"
    }
    .to_string();

    let prev = ui_state.handle().snapshot();
    let next = RtsSnapshot {
        tick: live_tick,
        paused: control.paused,
        speed: control.speed_multiplier,
        time_of_day: (telemetry.time_of_day * 1000.0).round() / 1000.0,
        day_of_year: telemetry.day_of_year,
        year: telemetry.year,
        season: telemetry
            .season
            .map_or_else(|| "Spring".to_string(), |s| s.label().to_string()),
        solar_mult: (telemetry.multipliers.diurnal_solar_mult * 100.0).round()
            / 100.0,
        work_mult: (telemetry.multipliers.diurnal_work_mult * 100.0).round()
            / 100.0,
        growth_mult: (telemetry.multipliers.seasonal_growth_mult * 100.0)
            .round()
            / 100.0,
        entity_count: sim.0.entities.active_count(),
        selected_count: sel.selected_units.len(),
        grid_snap: sel.grid_snap,
        open_world: matches!(cfg.mode, WorldMapMode::OpenWorld { .. }),
        placement_label: placement_label.clone(),
        fps: (metrics.fps * 10.0).round() / 10.0,
        loaded_regions: pager.loaded_region_count(),
        state_hash: live_hash,
        protagonist_id: sel.protagonist_id,
        protagonist_mode,
        protagonist_stance,
        retinue_used,
        retinue_cap: sel.influence_retinue_cap,
        selected_summary,
        build_drawer_open: sel.build_drawer_open,
        placing_archetype: placement_label,
        placement_yaw_deg: sel.placement_yaw_deg,
        placement_suitability: sel
            .placement_suitability
            .map(|s| s.label().to_string()),
        placement_status,
        placement_reason,
        placement_error: sel.placement_error.clone(),
        pending_blueprint_count,
        wind_dir_deg: (wind_dir_deg * 10.0).round() / 10.0,
        hovered_substrate,
        marquee_rect,
        palette_open: sel.palette_open,
        is_possessed: rig.mode == CameraModeKind::ThirdPersonFollow,
        is_first_person: rig.first_person,
        theme: sel.theme,
        local_stocks: local_stocks_vec,
        ledger_open: sel.ledger_open,
        ledger_tab: sel.ledger_tab,
        hand_craft_open: sel.hand_craft_open,
        has_workbench: workbench_id.is_some(),
        workbench_id,
        mass_conserved,
        stockpile_rows,
        contract_rows,
        active_scenario: sel
            .active_scenario_runner
            .as_ref()
            .map(|r| r.scenario.name().to_string()),
        selected_ids_attr,
        camera_mode_attr,
        build_fingerprint: E2E_BUILD_FINGERPRINT.to_string(),
    };
    let interactive_changed = prev.paused != next.paused
        || prev.speed != next.speed
        || prev.selected_count != next.selected_count
        || prev.selected_ids_attr != next.selected_ids_attr
        || prev.camera_mode_attr != next.camera_mode_attr
        || prev.grid_snap != next.grid_snap
        || prev.open_world != next.open_world
        || prev.placement_label != next.placement_label
        || prev.protagonist_id != next.protagonist_id
        || prev.protagonist_mode != next.protagonist_mode
        || prev.protagonist_stance != next.protagonist_stance
        || prev.retinue_used != next.retinue_used
        || prev.retinue_cap != next.retinue_cap
        || prev.selected_summary != next.selected_summary
        || prev.build_drawer_open != next.build_drawer_open
        || prev.placing_archetype != next.placing_archetype
        || prev.placement_yaw_deg != next.placement_yaw_deg
        || prev.placement_suitability != next.placement_suitability
        || prev.placement_status != next.placement_status
        || prev.placement_reason != next.placement_reason
        || prev.placement_error != next.placement_error
        || prev.pending_blueprint_count != next.pending_blueprint_count
        || prev.marquee_rect != next.marquee_rect
        || prev.palette_open != next.palette_open
        || prev.is_possessed != next.is_possessed
        || prev.is_first_person != next.is_first_person
        || prev.theme != next.theme
        || prev.ledger_open != next.ledger_open
        || prev.ledger_tab != next.ledger_tab
        || prev.hand_craft_open != next.hand_craft_open
        || prev.active_scenario != next.active_scenario
        || (prev.tick != next.tick && next.paused)
        || next.tick == 0;

    *accum += time.delta_secs();
    let flush_now = interactive_changed || *accum >= 0.25;
    if !flush_now {
        return;
    }

    *accum = 0.0;
    if prev == next {
        return;
    }
    ui_state.set(next);
}

/// Presentation-only camera clearance guard: keeps `OrbitFocus` pitch looking
/// downward (`<= -0.35 rad`) and clamps the `Camera3d` eye at least `2.0m` above
/// local terrain/water so the camera never clips underground or behind valley hills.
pub fn enforce_rts_camera_clearance(
    rig: Res<CameraRigSettings>,
    cfg: Res<WorldGenConfig>,
    origin: Res<FloatingOrigin>,
    sim: Res<SimWorldRes>,
    mut cam_q: Query<(&mut Transform, &mut CameraPose), With<Camera3d>>,
) {
    let geology = cfg.geology();
    for (mut tf, mut pose) in &mut cam_q {
        if rig.mode == CameraModeKind::OrbitFocus && pose.pitch > -0.35 {
            pose.pitch = -0.35;
            let (pos, rot) = camera_rig::orbit_pose_clamped(
                rig.orbit_target,
                rig.orbit_distance,
                rig.max_orbit_distance,
                pose.yaw,
                pose.pitch,
            );
            tf.translation = pos;
            tf.rotation = rot;
        }
        if rig.mode == CameraModeKind::ThirdPersonFollow && rig.first_person {
            continue;
        }
        let eye_wp = render_vec3_to_world_pos(tf.translation, &origin, &cfg);
        if let Some(sample) =
            geology.sample_surface(eye_wp, &sim.0.terrain_edits)
        {
            let min_y_fp =
                sample.water_surface_y.max(sample.ground_y) + 2 * FIXED_SCALE;
            let min_render_y = world_pos_to_render_vec3(
                WorldPos::new(eye_wp.x, min_y_fp, eye_wp.z),
                &origin,
                &cfg,
            )
            .y;
            if tf.translation.y < min_render_y {
                tf.translation.y = min_render_y;
                if rig.mode == CameraModeKind::OrbitFocus {
                    tf.look_at(rig.orbit_target, Vec3::Y);
                }
            }
        }
    }
}

fn possess_protagonist(
    sim: &sim_core::SimWorld,
    origin: &FloatingOrigin,
    cfg: &WorldGenConfig,
    rig: &mut CameraRigSettings,
    sel: &RtsSelectionState,
) {
    if let Some(pid) = sel.protagonist_id {
        if let Some(slot) = sim.entities.slot_of(pid) {
            let prot_render = world_pos_to_render_vec3(
                sim.entities.positions[slot],
                origin,
                cfg,
            );
            rig.orbit_target = prot_render + rig.follow_eye_offset;
            handoff_orbit_to_third_person(rig);
            rig.follow_distance = 6.0;
        }
    }
}

fn exit_possession(
    sim: &mut sim_core::SimWorld,
    rig: &mut CameraRigSettings,
    sel: &RtsSelectionState,
) {
    if rig.mode == CameraModeKind::ThirdPersonFollow {
        handoff_third_person_to_orbit(rig);
    }
    if let Some(pid) = sel.protagonist_id {
        let tick = sim.clock.tick;
        sim.enqueue_command(
            tick,
            FactionId(1),
            SimCommand::SetAvatarStance {
                entity_id: pid,
                stance: AvatarStance::SelfCareAndLocalLead,
            },
        );
        sim.enqueue_command(
            tick,
            FactionId(1),
            SimCommand::SetControlMode {
                entity_id: pid,
                mode: ControlMode::Autonomous,
            },
        );
    }
}

fn release_selected_to_autonomous(
    sim: &mut sim_core::SimWorld,
    selected_units: &[SimEntityId],
) {
    let tick = sim.clock.tick;
    for &id in selected_units {
        if let Some(slot) = sim.entities.slot_of(id) {
            if sim.entities.control_modes[slot] == ControlMode::DirectSquad {
                sim.enqueue_command(
                    tick,
                    FactionId(1),
                    SimCommand::SetControlMode {
                        entity_id: id,
                        mode: ControlMode::Autonomous,
                    },
                );
            }
        }
    }
}

fn cancel_selected_construction_sites(
    sim: &mut SimWorld,
    selected: &[SimEntityId],
) {
    let tick = sim.clock.tick;
    for &id in selected {
        if sim.economy.construction_sites.contains_key(&id) {
            sim.enqueue_command(
                tick,
                FactionId(1),
                SimCommand::CancelConstruction { site_id: id },
            );
        }
    }
}

fn find_active_workbench_id(sim: &SimWorld) -> Option<SimEntityId> {
    (0..sim.entities.capacity_len()).find_map(|i| {
        let id = sim.entities.id_at(i)?;
        (sim.entities.archetype_ids[i] == ArchetypeId::WORKBENCH
            && sim.entities.lifecycles[i] == EntityLifecycle::Active
            && sim.entities.factions[i] == FactionId(1))
        .then_some(id)
    })
}

fn find_protagonist_id(world: &sim_core::SimWorld) -> Option<SimEntityId> {
    (0..world.entities.capacity_len()).find_map(|i| {
        let id = world.entities.id_at(i)?;
        (world.entities.archetype_ids[i] == ArchetypeId::COMMAND_UNIT)
            .then_some(id)
    })
}

fn collect_mobile_units(world: &sim_core::SimWorld) -> Vec<SimEntityId> {
    (0..world.entities.capacity_len())
        .filter_map(|i| {
            let id = world.entities.id_at(i)?;
            (!world.entities.flags[i].is_stationary()
                && world.entities.factions[i] == FactionId(1))
            .then_some(id)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel_input::{
        InputSet,
        KernelInputPlugin,
    };
    use ui_shell::ui_command_channel;

    #[test]
    fn econ_rts_region_pager_populates_svo_column_at_orbit_target() {
        let cfg = WorldGenConfig {
            seed: WorldGenConfig::default().seed,
            mode: WorldMapMode::OpenWorld {
                region_size: 32,
                active_radius_regions: 2,
            },
            voxel_scale: DEFAULT_SURFACE_VOXEL_SCALE_M,
            svo_origin: IVec3::new(128, 4, 128),
            world_origin: WorldPos::ZERO,
            ..Default::default()
        };
        let origin = FloatingOrigin {
            world_origin: cfg.world_origin,
        };
        let (sim, _) = build_p0_lockstep_world();
        let mut vw = VoxelWorld::new(8);
        let mut pager = RegionPager::default();
        pager.stream_around_focus_with_edits(
            &mut vw,
            &cfg,
            Vec2::ZERO,
            32,
            &sim.terrain_edits,
        );

        assert!(vw.nodes.len() > 1, "RegionPager must populate SVO nodes");

        let sample = cfg
            .geology()
            .sample_surface(WorldPos::ZERO, &sim.terrain_edits)
            .expect("surface sample at origin");
        let surface_y_fp = sample.water_surface_y.max(sample.ground_y);
        let orbit_target = world_pos_to_render_vec3(
            WorldPos::new(0, surface_y_fp, 0),
            &origin,
            &cfg,
        );
        let (cam_pos, _) = camera_rig::orbit_pose_clamped(
            orbit_target,
            36.0,
            512.0,
            0.65,
            -0.78,
        );
        assert!(
            cam_pos.y > orbit_target.y + 10.0,
            "camera ({cam_pos:?}) must be well above surface orbit_target ({orbit_target:?})"
        );

        let svo_col =
            cfg.world_pos_to_svo(WorldPos::new(0, sample.ground_y, 0));
        assert!(
            vw.get_voxel(svo_col).is_some(),
            "SVO must contain surface voxel at {svo_col:?}"
        );
    }

    #[test]
    fn placement_status_and_reason_cover_all_states() {
        let mut sel = RtsSelectionState::default();
        assert_eq!(
            placement_status_and_reason(&sel, false, 0),
            ("inactive".to_string(), String::new())
        );
        assert_eq!(
            placement_status_and_reason(&sel, true, 1),
            ("pending_paused".to_string(), String::new())
        );

        sel.placement_archetype = Some(ArchetypeId::STOCKPILE);
        sel.placement_suitability = Some(PlacementSuitability::Valid);
        assert_eq!(
            placement_status_and_reason(&sel, true, 1),
            ("valid".to_string(), String::new())
        );

        sel.placement_suitability = Some(PlacementSuitability::Blocked(
            PlacementInvalidReason::BlockedWater,
        ));
        assert_eq!(
            placement_status_and_reason(&sel, false, 0),
            ("invalid".to_string(), "Blocked: Water".to_string())
        );
    }

    #[test]
    fn try_place_blueprint_enqueues_when_valid_and_sets_error_when_invalid() {
        let cfg = WorldGenConfig::default();
        let geology = cfg.geology();
        let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;
        let mut sim = SimWorld::new(cfg.seed, SimConfig::default());
        let mut sel = RtsSelectionState::default();
        sel.placement_archetype = Some(ArchetypeId::STOCKPILE);

        // Placing right in the river must fail with Blocked: Water and enqueue 0 commands.
        let water_pos = WorldPos::from_whole_meters(river_x_m, 0, 0);
        try_place_blueprint(
            &mut sim,
            &cfg,
            &mut sel,
            ArchetypeId::STOCKPILE,
            Some(water_pos),
            false,
        );
        assert_eq!(sim.pending_commands().len(), 0);
        assert_eq!(sel.placement_archetype, Some(ArchetypeId::STOCKPILE));
        assert_eq!(sel.placement_error.as_deref(), Some("Blocked: Water"));

        // Placing on walkable dry bank succeeds and clears placement_error + exits placement mode.
        let terrain = GeologyTerrainQuery::new(&geology, &sim.terrain_edits);
        let dry_pos = find_walkable_spawn(&terrain, river_x_m + 12, 0);
        try_place_blueprint(
            &mut sim,
            &cfg,
            &mut sel,
            ArchetypeId::STOCKPILE,
            Some(dry_pos),
            false,
        );
        assert_eq!(sim.pending_commands().len(), 1);
        assert_eq!(sel.placement_archetype, None);
        assert_eq!(sel.placement_error, None);
    }

    struct InteractionTestHarness {
        app: App,
        cam_entity: Entity,
        win_entity: Entity,
        dry_center: WorldPos,
    }

    impl InteractionTestHarness {
        fn new() -> Self {
            use bevy::camera::CameraProjection;

            let cfg = WorldGenConfig {
                seed: WorldGenConfig::default().seed,
                mode: WorldMapMode::OpenWorld {
                    region_size: 32,
                    active_radius_regions: 1,
                },
                voxel_scale: DEFAULT_SURFACE_VOXEL_SCALE_M,
                svo_origin: IVec3::new(128, 4, 128),
                world_origin: WorldPos::ZERO,
                ..Default::default()
            };
            let origin = FloatingOrigin {
                world_origin: cfg.world_origin,
            };
            let geology = cfg.geology();
            let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;
            let mut sim = SimWorld::new(cfg.seed, SimConfig::default());
            let edits_snapshot = sim.terrain_edits.clone();
            let terrain =
                GeologyTerrainQuery::new(&geology, &edits_snapshot);
            let dry_center = find_walkable_spawn(&terrain, river_x_m + 14, 0);

            let mut vw = VoxelWorld::new(8);
            let mut pager = RegionPager::default();
            let [cx, _, cz] = dry_center.to_meters_f64();
            pager.stream_around_focus_with_edits(
                &mut vw,
                &cfg,
                Vec2::new(cx as f32, cz as f32),
                16,
                &edits_snapshot,
            );
            // Advance 1 tick so clock.tick == 1 and initial state is clean.
            sim.step(&terrain);

            let focus_render =
                world_pos_to_render_vec3(dry_center, &origin, &cfg);
            let (cam_pos, cam_rot) = camera_rig::orbit_pose_clamped(
                focus_render,
                32.0,
                512.0,
                0.65,
                -0.85,
            );
            let mut proj = PerspectiveProjection::default();
            proj.update(1280.0, 720.0);
            let mut camera = Camera::default();
            camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
                physical_size: UVec2::new(1280, 720),
                scale_factor: 1.0,
            });
            camera.computed.clip_from_view = proj.get_clip_from_view();

            let (ui_cmds, _cmd_sender) = ui_command_channel::<RtsUiCmd>();

            let mut app = App::new();
            app.add_plugins(MinimalPlugins);
            app.init_resource::<ButtonInput<KeyCode>>();
            app.init_resource::<ButtonInput<MouseButton>>();
            app.init_resource::<bevy::input::mouse::AccumulatedMouseMotion>();
            app.add_message::<bevy::input::mouse::MouseWheel>();
            app.add_message::<bevy::window::WindowFocused>();
            app.add_plugins(KernelInputPlugin::new(
                &PROFILE_STRATEGIC_RTS,
                ECON_RTS_CAPTURE_CHAIN,
            ));
            app.insert_resource(vw);
            app.insert_resource(pager);
            app.insert_resource(cfg);
            app.insert_resource(origin);
            app.insert_resource(SimWorldRes(sim));
            app.insert_resource(SimControl {
                active: true,
                ..Default::default()
            });
            app.init_resource::<SelectedSimEntities>();
            app.init_resource::<BlueprintGhostPreview>();
            app.init_resource::<SimVisualInterpolation>();
            app.insert_resource(CameraRigSettings {
                mode: CameraModeKind::OrbitFocus,
                orbit_allow_rmb: false,
                orbit_allow_mmb: true,
                orbit_target: focus_render,
                orbit_distance: 32.0,
                follow_target: focus_render,
                follow_distance: 6.0,
                ..Default::default()
            });
            app.init_resource::<RtsSelectionState>();
            app.init_resource::<DiagramDrawBuffer>();
            app.insert_resource(ui_cmds);
            app.add_systems(
                PreUpdate,
                propose_rts_marquee_capture.in_set(InputSet::ProposeCapture),
            );
            app.add_systems(Update, update_econ_rts);

            let win_entity = app
                .world_mut()
                .spawn((
                    Window {
                        resolution: (1280, 720).into(),
                        ..Default::default()
                    },
                    PrimaryWindow,
                ))
                .id();
            let cam_entity = app
                .world_mut()
                .spawn((
                    Camera3d::default(),
                    camera,
                    CameraPose {
                        yaw: 0.65,
                        pitch: -0.85,
                    },
                    Transform::from_translation(cam_pos).with_rotation(cam_rot),
                ))
                .id();

            Self {
                app,
                cam_entity,
                win_entity,
                dry_center,
            }
        }

        fn ground_pos_offset(
            &self,
            dx_m: i64,
            dz_m: i64,
        ) -> WorldPos {
            let cfg = self.app.world().resource::<WorldGenConfig>();
            let geology = cfg.geology();
            let sim = &self.app.world().resource::<SimWorldRes>().0;
            let terrain =
                GeologyTerrainQuery::new(&geology, &sim.terrain_edits);
            let probe = WorldPos::new(
                self.dry_center.x + dx_m * FIXED_SCALE,
                0,
                self.dry_center.z + dz_m * FIXED_SCALE,
            );
            let y = terrain
                .sample_surface(probe)
                .map_or(self.dry_center.y, |s| s.ground_y);
            WorldPos::new(probe.x, y, probe.z)
        }

        fn spawn_pioneer(
            &mut self,
            pos: WorldPos,
            control_mode: ControlMode,
        ) -> SimEntityId {
            let cfg = *self.app.world().resource::<WorldGenConfig>();
            let geology = cfg.geology();
            let id = {
                let mut sim_res =
                    self.app.world_mut().resource_mut::<SimWorldRes>();
                let sim = &mut sim_res.0;
                let sector_id = sim
                    .config
                    .topology
                    .sector_id_of(pos, sim.config.sector_size_fp);
                let id = sim.entities.spawn(EntitySpawnSpec {
                    archetype_id: ArchetypeId::PIONEER,
                    faction: FactionId(1),
                    owner: OwnerId::Faction(FactionId(1)),
                    flags: EntityFlags::MOBILE,
                    pos,
                    yaw: Bam16::ZERO,
                    max_speed_units_s: (9 * FIXED_SCALE as i32) / 2,
                    radius_units: (45 * FIXED_SCALE as i32) / 100,
                    sector_id,
                    control_mode: ControlMode::Autonomous,
                    avatar_stance: AvatarStance::SelfCareAndLocalLead,
                });
                sim.init_entity_economy_tables(id, ArchetypeId::PIONEER);
                if control_mode != ControlMode::Autonomous {
                    let tick = sim.clock.tick;
                    sim.enqueue_command(
                        tick,
                        FactionId(1),
                        SimCommand::SetControlMode {
                            entity_id: id,
                            mode: control_mode,
                        },
                    );
                }
                id
            };
            if control_mode != ControlMode::Autonomous {
                let mut sim_res =
                    self.app.world_mut().resource_mut::<SimWorldRes>();
                let edits = sim_res.0.terrain_edits.clone();
                let terrain = GeologyTerrainQuery::new(&geology, &edits);
                sim_res.0.step(&terrain);
            }
            id
        }

        fn spawn_recycled_tree(
            &mut self,
            pos: WorldPos,
        ) -> SimEntityId {
            let mut sim_res =
                self.app.world_mut().resource_mut::<SimWorldRes>();
            let sim = &mut sim_res.0;
            let sector_id = sim
                .config
                .topology
                .sector_id_of(pos, sim.config.sector_size_fp);
            let dummy = sim.entities.spawn(EntitySpawnSpec {
                archetype_id: ArchetypeId::LOOSE_STONE,
                faction: FactionId(0),
                owner: OwnerId::None,
                flags: EntityFlags::STATIONARY,
                pos,
                yaw: Bam16::ZERO,
                max_speed_units_s: 0,
                radius_units: FIXED_SCALE as i32 / 3,
                sector_id,
                control_mode: ControlMode::Autonomous,
                avatar_stance: AvatarStance::HoldAndGuard,
            });
            assert!(sim.entities.despawn(dummy));
            let dummy2 = sim.entities.spawn(EntitySpawnSpec {
                archetype_id: ArchetypeId::LOOSE_STONE,
                faction: FactionId(0),
                owner: OwnerId::None,
                flags: EntityFlags::STATIONARY,
                pos,
                yaw: Bam16::ZERO,
                max_speed_units_s: 0,
                radius_units: FIXED_SCALE as i32 / 3,
                sector_id,
                control_mode: ControlMode::Autonomous,
                avatar_stance: AvatarStance::HoldAndGuard,
            });
            assert!(sim.entities.despawn(dummy2));
            let tree = sim.entities.spawn(EntitySpawnSpec {
                archetype_id: ArchetypeId::TIMBER_TREE,
                faction: FactionId(0),
                owner: OwnerId::None,
                flags: EntityFlags::STATIONARY,
                pos,
                yaw: Bam16::ZERO,
                max_speed_units_s: 0,
                radius_units: FIXED_SCALE as i32,
                sector_id,
                control_mode: ControlMode::Autonomous,
                avatar_stance: AvatarStance::HoldAndGuard,
            });
            assert_eq!(tree.index, dummy.index);
            assert!(tree.generation >= 2);
            sim.init_entity_economy_tables(tree, ArchetypeId::TIMBER_TREE);
            tree
        }

        fn project_world(
            &self,
            wp: WorldPos,
            y_offset_m: f32,
        ) -> Vec2 {
            let cfg = self.app.world().resource::<WorldGenConfig>();
            let origin = self.app.world().resource::<FloatingOrigin>();
            let rpos = world_pos_to_render_vec3(wp, origin, cfg)
                + Vec3::new(0.0, y_offset_m / cfg.voxel_scale, 0.0);
            let cam = self
                .app
                .world()
                .get::<Camera>(self.cam_entity)
                .expect("camera");
            let tf = self
                .app
                .world()
                .get::<Transform>(self.cam_entity)
                .expect("camera transform");
            cam.world_to_viewport(&GlobalTransform::from(*tf), rpos)
                .expect("projected point inside viewport")
        }

        fn set_cursor(
            &mut self,
            px: Vec2,
        ) {
            let mut win = self
                .app
                .world_mut()
                .get_mut::<Window>(self.win_entity)
                .expect("primary window");
            win.set_cursor_position(Some(px));
        }

        fn step_input_frame(&mut self) {
            self.app.update();
            self.app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>()
                .clear();
            self.app
                .world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
        }

        fn step_sim_once(&mut self) {
            let cfg = *self.app.world().resource::<WorldGenConfig>();
            let geology = cfg.geology();
            let mut sim_res =
                self.app.world_mut().resource_mut::<SimWorldRes>();
            let edits = sim_res.0.terrain_edits.clone();
            let terrain = GeologyTerrainQuery::new(&geology, &edits);
            sim_res.0.step(&terrain);
        }
    }

    #[test]
    fn strategic_same_frame_lmb_click_vs_marquee_drag_and_ui_capture_exclusion()
    {
        let mut h = InteractionTestHarness::new();
        let p1 = h.ground_pos_offset(-3, -2);
        let p2 = h.ground_pos_offset(3, 2);
        let u1 = h.spawn_pioneer(p1, ControlMode::Autonomous);
        let u2 = h.spawn_pioneer(p2, ControlMode::Autonomous);
        let px1 = h.project_world(p1, 0.9);
        let px2 = h.project_world(p2, 0.9);
        let bare_ground_px = h.project_world(h.ground_pos_offset(-8, 6), 0.0);

        // 1. UI hover exclusion on same-frame LMB press+release.
        h.set_cursor(px1);
        h.app
            .world_mut()
            .resource_mut::<UiInputGate>()
            .pointer_over_ui = true;
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            mouse.release(MouseButton::Left);
        }
        h.step_input_frame();
        assert!(h
            .app
            .world()
            .resource::<RtsSelectionState>()
            .selected_units
            .is_empty());
        assert!(h
            .app
            .world()
            .resource::<RtsSelectionState>()
            .marquee_start
            .is_none());
        h.app
            .world_mut()
            .resource_mut::<UiInputGate>()
            .pointer_over_ui = false;

        // 2. Active CAMERA_RIG capture excludes same-frame LMB click.
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Middle);
        }
        h.app
            .world_mut()
            .resource_mut::<PointerCaptureState>()
            .propose(CaptureTargetId::CAMERA_RIG, MouseButton::Middle);
        h.step_input_frame();
        assert!(h
            .app
            .world()
            .resource::<PointerCaptureState>()
            .is_owned_by(CaptureTargetId::CAMERA_RIG));

        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            mouse.release(MouseButton::Left);
        }
        h.step_input_frame();
        assert!(
            h.app
                .world()
                .resource::<RtsSelectionState>()
                .selected_units
                .is_empty(),
            "CAMERA_RIG capture must block same-frame LMB click"
        );
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.release(MouseButton::Middle);
        }
        h.step_input_frame();
        assert_eq!(
            h.app.world().resource::<PointerCaptureState>().owner,
            None
        );

        // 3. UI_WIDGET drag capture excludes same-frame LMB click even when pointer_over_ui is false.
        h.app
            .world_mut()
            .resource_mut::<UiInputGate>()
            .pointer_dragging_ui = true;
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            mouse.release(MouseButton::Left);
        }
        h.step_input_frame();
        assert!(h
            .app
            .world()
            .resource::<PointerCaptureState>()
            .is_owned_by(CaptureTargetId::UI_WIDGET));
        assert!(h
            .app
            .world()
            .resource::<RtsSelectionState>()
            .selected_units
            .is_empty());
        h.app
            .world_mut()
            .resource_mut::<UiInputGate>()
            .pointer_dragging_ui = false;
        h.step_input_frame();

        // 4. Same-frame LMB press+release over unit u1 selects u1 via actual raycast.
        h.set_cursor(px1);
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            mouse.release(MouseButton::Left);
        }
        h.step_input_frame();
        assert_eq!(
            h.app.world().resource::<RtsSelectionState>().selected_units,
            vec![u1]
        );

        // 5. Same-frame LMB click on bare ground clears selection.
        h.set_cursor(bare_ground_px);
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            mouse.release(MouseButton::Left);
        }
        h.step_input_frame();
        assert!(h
            .app
            .world()
            .resource::<RtsSelectionState>()
            .selected_units
            .is_empty());

        // 6. Multi-frame LMB marquee drag (> 6px) box-selects both u1 and u2.
        let feet_px1 = h.project_world(p1, 0.0);
        let feet_px2 = h.project_world(p2, 0.0);
        let min_px = feet_px1.min(feet_px2) - Vec2::splat(20.0);
        let max_px = feet_px1.max(feet_px2) + Vec2::splat(20.0);
        assert!(min_px.distance(max_px) > MARQUEE_DRAG_THRESHOLD_PX);
        h.set_cursor(min_px);
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
        }
        h.step_input_frame();
        assert!(h
            .app
            .world()
            .resource::<PointerCaptureState>()
            .is_owned_by(RTS_MARQUEE));
        assert!(h
            .app
            .world()
            .resource::<RtsSelectionState>()
            .marquee_start
            .is_some());

        h.set_cursor(max_px);
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.release(MouseButton::Left);
        }
        h.step_input_frame();
        let selected =
            &h.app.world().resource::<RtsSelectionState>().selected_units;
        assert_eq!(selected.len(), 2);
        assert!(selected.contains(&u1));
        assert!(selected.contains(&u2));
    }

    #[test]
    fn strategic_entity_rmb_emits_exact_contextual_target_with_generation_even_when_world_pos_none(
    ) {
        let mut h = InteractionTestHarness::new();
        let worker_pos = h.ground_pos_offset(-4, 0);
        let worker_id = h.spawn_pioneer(worker_pos, ControlMode::DirectSquad);
        let tree_pos = h.ground_pos_offset(2, 0);
        let tree_id = h.spawn_recycled_tree(tree_pos);
        assert!(tree_id.generation >= 2);

        h.app
            .world_mut()
            .resource_mut::<RtsSelectionState>()
            .selected_units = vec![worker_id];
        h.set_cursor(h.project_world(tree_pos, 2.0));
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Right);
            mouse.release(MouseButton::Right);
        }
        h.step_input_frame();

        let sel = h.app.world().resource::<RtsSelectionState>();
        assert_eq!(sel.hover_pick, PickTarget::Entity(tree_id));
        assert_eq!(
            sel.hover_pick.world_pos(),
            None,
            "PickTarget::Entity must yield world_pos() == None"
        );
        assert_eq!(sel.last_enqueued_cmd.as_deref(), Some("ContextualOrder"));

        let sim = &h.app.world().resource::<SimWorldRes>().0;
        let cmds = sim.pending_commands();
        assert_eq!(cmds.len(), 1);
        match &cmds[0].command {
            SimCommand::ContextualOrder {
                unit_ids,
                target_entity,
                target_pos,
            } => {
                assert_eq!(unit_ids, &vec![worker_id]);
                assert_eq!(*target_entity, Some(tree_id));
                assert_eq!(target_target_gen(*target_entity), Some(tree_id.generation));
                assert_eq!(*target_pos, sim.entity_position(tree_id).unwrap());
            },
            other => panic!("expected ContextualOrder, got {other:?}"),
        }

        // Stepping sim applies the order and returns the DirectSquad worker to Autonomous.
        h.step_sim_once();
        let sim = &h.app.world().resource::<SimWorldRes>().0;
        let wslot = sim.entities.slot_of(worker_id).unwrap();
        assert_eq!(sim.entities.control_modes[wslot], ControlMode::Autonomous);
        assert!(sim.economy.faction_influence[&FactionId(1)]
            .direct_squad_members
            .is_empty());
    }

    fn target_target_gen(target: Option<SimEntityId>) -> Option<u32> {
        target.map(|id| id.generation)
    }

    #[test]
    fn strategic_ground_rmb_move_units_enforces_direct_squad_cap_and_retains_existing_members(
    ) {
        let mut h = InteractionTestHarness::new();
        // Preoccupy 2 DirectSquad slots: u0 (unselected) and u1 (selected).
        let u0 = h.spawn_pioneer(
            h.ground_pos_offset(-6, -4),
            ControlMode::DirectSquad,
        );
        let u1 = h.spawn_pioneer(
            h.ground_pos_offset(-5, -2),
            ControlMode::DirectSquad,
        );
        // 6 Autonomous candidates (total 7 selected candidates > 5 retinue cap).
        let mut candidates = vec![u1];
        for i in 0..6i64 {
            candidates.push(h.spawn_pioneer(
                h.ground_pos_offset(-4 + i, -4),
                ControlMode::Autonomous,
            ));
        }

        let target_ground = h.ground_pos_offset(1, 2);
        h.app
            .world_mut()
            .resource_mut::<RtsSelectionState>()
            .selected_units = candidates.clone();
        h.set_cursor(h.project_world(target_ground, 0.0));
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Right);
            mouse.release(MouseButton::Right);
        }
        h.step_input_frame();

        let sel = h.app.world().resource::<RtsSelectionState>();
        assert!(
            matches!(sel.hover_pick, PickTarget::Terrain { .. }),
            "expected Terrain hover_pick, got {:?}",
            sel.hover_pick
        );
        assert_eq!(sel.last_enqueued_cmd.as_deref(), Some("MoveUnits"));

        let pending = h
            .app
            .world()
            .resource::<SimWorldRes>()
            .0
            .pending_commands()
            .to_vec();
        let promoted: Vec<SimEntityId> = pending
            .iter()
            .filter_map(|sc| match sc.command {
                SimCommand::SetControlMode {
                    entity_id,
                    mode: ControlMode::DirectSquad,
                } => Some(entity_id),
                _ => None,
            })
            .collect();
        assert_eq!(
            promoted,
            vec![candidates[1], candidates[2], candidates[3]],
            "only 3 remaining slots of 5-cap should be promoted"
        );

        let moved_ids = pending
            .iter()
            .find_map(|sc| match &sc.command {
                SimCommand::MoveUnits { entity_ids, .. } => {
                    Some(entity_ids.clone())
                },
                _ => None,
            })
            .expect("MoveUnits command");
        assert_eq!(
            moved_ids,
            vec![u1, candidates[1], candidates[2], candidates[3]],
            "existing DirectSquad member u1 must be retained alongside newly promoted slots"
        );

        h.step_sim_once();
        let sim = &h.app.world().resource::<SimWorldRes>().0;
        let ds_count = (0..sim.entities.capacity_len())
            .filter(|&i| {
                sim.entities.alive[i]
                    && sim.entities.factions[i] == FactionId(1)
                    && sim.entities.control_modes[i] == ControlMode::DirectSquad
            })
            .count();
        assert_eq!(ds_count, DEFAULT_RETINUE_CAP);
        assert_eq!(
            sim.entities.control_modes[sim.entities.slot_of(u0).unwrap()],
            ControlMode::DirectSquad
        );
        for &id in &moved_ids {
            let s = sim.entities.slot_of(id).unwrap();
            assert_eq!(sim.entities.control_modes[s], ControlMode::DirectSquad);
            assert!(sim.entities.move_targets[s].is_some());
        }
        for &id in &candidates[4..] {
            let s = sim.entities.slot_of(id).unwrap();
            assert_eq!(sim.entities.control_modes[s], ControlMode::Autonomous);
            assert_eq!(sim.entities.move_targets[s], None);
        }

        // With all 5 slots occupied, ground RMB retains u1 in MoveUnits and promotes 0 new units.
        h.app
            .world_mut()
            .resource_mut::<RtsSelectionState>()
            .selected_units = vec![u1, candidates[4], candidates[5]];
        h.set_cursor(h.project_world(h.ground_pos_offset(3, -1), 0.0));
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Right);
            mouse.release(MouseButton::Right);
        }
        h.step_input_frame();
        let pending2 = h
            .app
            .world()
            .resource::<SimWorldRes>()
            .0
            .pending_commands();
        assert_eq!(pending2.len(), 1);
        match &pending2[0].command {
            SimCommand::MoveUnits { entity_ids, .. } => {
                assert_eq!(entity_ids, &vec![u1]);
            },
            other => panic!("expected MoveUnits for retained member, got {other:?}"),
        }
    }

    #[test]
    fn strategic_and_possessed_placement_cancel_precedence() {
        let mut h = InteractionTestHarness::new();
        let prot_pos = h.ground_pos_offset(-3, 0);
        let prot_id = h.spawn_pioneer(prot_pos, ControlMode::Autonomous);
        let place_pos = h.ground_pos_offset(2, 0);
        let place_px = h.project_world(place_pos, 0.0);
        h.set_cursor(place_px);

        // 1. Strategic: RMB cancels placement without emitting MoveUnits.
        {
            let mut sel = h.app.world_mut().resource_mut::<RtsSelectionState>();
            sel.selected_units = vec![prot_id];
            sel.placement_archetype = Some(ArchetypeId::STOCKPILE);
        }
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Right);
            mouse.release(MouseButton::Right);
        }
        h.step_input_frame();
        assert_eq!(
            h.app
                .world()
                .resource::<RtsSelectionState>()
                .placement_archetype,
            None
        );
        assert!(h
            .app
            .world()
            .resource::<SimWorldRes>()
            .0
            .pending_commands()
            .is_empty());

        // 2. Strategic: Same-frame LMB + RMB while placing prioritizes RMB cancel over placement and orders.
        h.app
            .world_mut()
            .resource_mut::<RtsSelectionState>()
            .placement_archetype = Some(ArchetypeId::STOCKPILE);
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            mouse.release(MouseButton::Left);
            mouse.press(MouseButton::Right);
            mouse.release(MouseButton::Right);
        }
        h.step_input_frame();
        assert_eq!(
            h.app
                .world()
                .resource::<RtsSelectionState>()
                .placement_archetype,
            None
        );
        assert!(h
            .app
            .world()
            .resource::<SimWorldRes>()
            .0
            .pending_commands()
            .is_empty());

        // 3. Strategic: Same-frame LMB alone places blueprint.
        h.app
            .world_mut()
            .resource_mut::<RtsSelectionState>()
            .placement_archetype = Some(ArchetypeId::STOCKPILE);
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            mouse.release(MouseButton::Left);
        }
        h.step_input_frame();
        assert_eq!(
            h.app
                .world()
                .resource::<RtsSelectionState>()
                .placement_archetype,
            None
        );
        assert!(h
            .app
            .world()
            .resource::<SimWorldRes>()
            .0
            .pending_commands()
            .iter()
            .any(|sc| matches!(sc.command, SimCommand::PlaceBlueprint { archetype_id: ArchetypeId::STOCKPILE, .. })));
        h.step_sim_once();

        // 4. Possessed: Same-frame LMB + RMB while placing cancels and suppresses both PlaceBlueprint and DirectInput actions.
        h.app
            .world_mut()
            .resource_mut::<CameraRigSettings>()
            .mode = CameraModeKind::ThirdPersonFollow;
        {
            let mut sel = h.app.world_mut().resource_mut::<RtsSelectionState>();
            sel.protagonist_id = Some(prot_id);
            sel.prev_camera_mode = Some(CameraModeKind::ThirdPersonFollow);
            sel.placement_archetype = Some(ArchetypeId::CAMPFIRE);
        }
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            mouse.press(MouseButton::Right);
        }
        h.step_input_frame();
        assert_eq!(
            h.app
                .world()
                .resource::<RtsSelectionState>()
                .placement_archetype,
            None
        );
        {
            let sim = &h.app.world().resource::<SimWorldRes>().0;
            let cmds = sim.pending_commands();
            assert!(!cmds.iter().any(|sc| matches!(
                sc.command,
                SimCommand::PlaceBlueprint { .. }
            )));
            assert!(cmds.iter().any(|sc| matches!(
                sc.command,
                SimCommand::DirectInput {
                    primary_act: false,
                    secondary_act: false,
                    ..
                }
            )));
        }
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.release(MouseButton::Left);
            mouse.release(MouseButton::Right);
        }
        h.step_sim_once();

        // 5. Possessed: LMB while placing emits PlaceBlueprint and suppresses primary_act.
        h.app
            .world_mut()
            .resource_mut::<RtsSelectionState>()
            .placement_archetype = Some(ArchetypeId::CAMPFIRE);
        {
            let mut mouse = h
                .app
                .world_mut()
                .resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            mouse.release(MouseButton::Left);
        }
        h.step_input_frame();
        let sim = &h.app.world().resource::<SimWorldRes>().0;
        let cmds = sim.pending_commands();
        assert!(cmds.iter().any(|sc| matches!(
            sc.command,
            SimCommand::PlaceBlueprint {
                archetype_id: ArchetypeId::CAMPFIRE,
                ..
            }
        )));
        assert!(cmds.iter().any(|sc| matches!(
            sc.command,
            SimCommand::DirectInput {
                primary_act: false,
                ..
            }
        )));
    }

    #[test]
    fn e2e_query_render_overrides_apply_left_to_right() {
        let mut s = voxel_render::VoxelRenderSettings {
            render_scale: 0.65,
            ..Default::default()
        };
        apply_query_render_overrides("?e2e=1", &mut s);
        assert_eq!(s.render_scale, 0.25);
        assert!(!s.shadow_rays);
        assert!(!s.reflection_rays);

        let mut s2 = voxel_render::VoxelRenderSettings {
            render_scale: 0.65,
            ..Default::default()
        };
        apply_query_render_overrides(
            "?e2e=true&render_scale=0.8&shadows=1&reflections=true",
            &mut s2,
        );
        assert!((s2.render_scale - 0.8).abs() < 1e-6);
        assert!(s2.shadow_rays);
        assert!(s2.reflection_rays);

        let mut s3 = voxel_render::VoxelRenderSettings {
            render_scale: 0.65,
            ..Default::default()
        };
        apply_query_render_overrides(
            "?render_scale=1.0&shadows=true&reflections=1&e2e=1",
            &mut s3,
        );
        assert_eq!(s3.render_scale, 0.25);
        assert!(!s3.shadow_rays);
        assert!(!s3.reflection_rays);
    }
}

fn control_mode_label(mode: ControlMode) -> &'static str {
    match mode {
        ControlMode::Autonomous => "Autonomous",
        ControlMode::DirectSquad => "DirectSquad",
        ControlMode::Possessed => "Possessed",
    }
}

fn avatar_stance_label(stance: AvatarStance) -> &'static str {
    match stance {
        AvatarStance::SelfCareAndLocalLead => "SelfCareAndLocalLead",
        AvatarStance::HoldAndGuard => "HoldAndGuard",
        AvatarStance::FollowActiveOrder => "FollowActiveOrder",
    }
}

fn lifecycle_label(lc: EntityLifecycle) -> &'static str {
    match lc {
        EntityLifecycle::Blueprint => "Blueprint",
        EntityLifecycle::UnderConstruction => "Building",
        EntityLifecycle::Active => "Active",
        EntityLifecycle::Exhausted => "Exhausted",
        EntityLifecycle::Destroyed => "Destroyed",
    }
}

fn worker_task_label(task: WorkerTask) -> &'static str {
    match task {
        WorkerTask::Idle => "Idle",
        WorkerTask::MovingToPickup { .. } => "Fetching",
        WorkerTask::MovingToDeliver { .. } => "Hauling",
        WorkerTask::WorkingSite { .. } => "Building",
        WorkerTask::HarvestingNode { .. } => "Harvesting",
        WorkerTask::OperatingBuilding { .. } => "Operating",
        WorkerTask::HitchingCart { .. } => "Hitching",
        WorkerTask::RepairingAtWorkbench { .. } => "Repairing",
    }
}

fn contract_kind_label(kind: ContractKind) -> &'static str {
    match kind {
        ContractKind::HaulToConstruction { .. } => "Haul (Site)",
        ContractKind::BuildStructure { .. } => "Build",
        ContractKind::HaulToProduction { .. } => "Haul (Prod)",
        ContractKind::OperateProduction { .. } => "Operate",
        ContractKind::ClearGroundPile { .. } => "Clear Pile",
        ContractKind::HarvestTarget { .. } => "Harvest",
    }
}

fn archetype_role_label(arch: ArchetypeId) -> &'static str {
    match arch {
        ArchetypeId::COMMAND_UNIT => "Protagonist",
        ArchetypeId::WORKER_UNIT => "Pioneer",
        ArchetypeId::STOCKPILE
        | ArchetypeId::SHELTER
        | ArchetypeId::WELL
        | ArchetypeId::CAMPFIRE
        | ArchetypeId::WORKBENCH
        | ArchetypeId::FARM_PLOT => "Structure",
        ArchetypeId::HANDCART => "Vehicle",
        ArchetypeId::GROUND_PILE => "Pile",
        ArchetypeId::TIMBER_TREE
        | ArchetypeId::BERRY_BUSH
        | ArchetypeId::REEDS
        | ArchetypeId::TREE_SAPLING
        | ArchetypeId::TREE_STUMP => "Flora",
        ArchetypeId::STONE_OUTCROP
        | ArchetypeId::IRON_OUTCROP
        | ArchetypeId::EXHAUSTED_VEIN => "Mineral",
        ArchetypeId::LOOSE_STONE | ArchetypeId::FALLEN_BRANCH => "Scatter",
        _ => "Entity",
    }
}

fn archetype_label(arch: ArchetypeId) -> String {
    match arch {
        ArchetypeId::COMMAND_UNIT => "Protagonist".to_string(),
        ArchetypeId::WORKER_UNIT => "Pioneer".to_string(),
        ArchetypeId::STRUCTURE_STOCKPILE => "Stockpile".to_string(),
        ArchetypeId::STRUCTURE_HOUSE => "Shelter".to_string(),
        ArchetypeId::WELL => "Well".to_string(),
        ArchetypeId::CAMPFIRE => "Campfire".to_string(),
        ArchetypeId::WORKBENCH => "Workbench".to_string(),
        ArchetypeId::FARM_PLOT => "Farm Plot".to_string(),
        ArchetypeId::HANDCART => "Handcart".to_string(),
        ArchetypeId::GROUND_PILE => "Ground Pile".to_string(),
        _ => format!("Archetype #{}", arch.0),
    }
}
