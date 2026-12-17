//! RTS world setup, terrain streaming, true 3D `PickTarget` raycasting,
//! `Possessed <-> Strategic` protagonist handoff, `MMB` orbit, `RTS_MARQUEE`
//! box-selection, `DirectSquad` retinue management, and blueprint placement.

use std::sync::OnceLock;

use bevy::{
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
    raycast_pick_target_bevy,
    render_vec3_to_world_pos,
    snap_to_grid,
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
    PickTarget,
    ProceduralGeology,
    RecipeId,
    SelectedSimEntities,
    SimCommand,
    SimConfig,
    SimControl,
    SimEntityId,
    SimTelemetry,
    SimWorld,
    SimWorldRes,
    SubstrateKind,
    TerrainEditOp,
    TerrainQuery,
    ThemeId,
    WorkerTask,
    WorldPos,
    DEFAULT_SURFACE_VOXEL_SCALE_M,
    INTERACT_RANGE_SQ,
    P0_LOCKSTEP_TARGET_TICK,
};
use ui_shell::{
    badges_meaningfully_changed,
    project_world_to_screen_quantized,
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

const DEFAULT_RETINUE_CAP: usize = 5;
const MARQUEE_DRAG_THRESHOLD_PX: f32 = 6.0;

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
    pub projected_badges: Vec<ProjectedBadge>,
    pub ledger_open: bool,
    pub ledger_tab: u8,
    pub hand_craft_open: bool,
    pub has_workbench: bool,
    pub workbench_id: Option<SimEntityId>,
    pub mass_conserved: bool,
    pub stockpile_rows: Vec<StockpileRowSummary>,
    pub contract_rows: Vec<ContractRowSummary>,
    pub active_scenario: Option<String>,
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
    pub cmds: UiCommandSender<RtsUiCmd>,
}

pub static BRIDGE: OnceLock<RtsBridge> = OnceLock::new();

pub fn bridge() -> &'static RtsBridge {
    BRIDGE.get().expect("econ-rts bridge initialized")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementSuitability {
    Valid,
    BlockedWater,
    BlockedSteepSlope,
    DryAquifer,
    BarrenSoil,
}

impl PlacementSuitability {
    pub fn label(self) -> &'static str {
        match self {
            Self::Valid => "Valid",
            Self::BlockedWater => "Blocked: Water",
            Self::BlockedSteepSlope => "Blocked: Steep Slope",
            Self::DryAquifer => "Blocked: Dry Aquifer",
            Self::BarrenSoil => "Blocked: Barren Soil",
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
    pub grid_snap: bool,
    pub build_drawer_open: bool,
    pub hover_pick: PickTarget,
    pub hover_world_pos: Option<Vec3>,
    pub hover_raycast_cache: Option<(RaycastCacheKey, PickTarget, Option<Vec3>)>,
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
        }
    }
}

fn find_walkable_spawn(terrain: &dyn TerrainQuery, start_x_m: i64, start_z_m: i64) -> WorldPos {
    let radius = (FIXED_SCALE as i32) / 2;
    for ring in 0..=24i64 {
        for dz in -ring..=ring {
            for dx in -ring..=ring {
                if dx.abs() != ring && dz.abs() != ring {
                    continue;
                }
                let candidate =
                    WorldPos::from_whole_meters(start_x_m + dx * 2, 0, start_z_m + dz * 2);
                if let Some(sample) = terrain.sample_surface(candidate) {
                    if sample.water_depth() == 0 && terrain.is_walkable(candidate, radius) {
                        return WorldPos::new(candidate.x, sample.ground_y, candidate.z);
                    }
                }
            }
        }
    }
    WorldPos::from_whole_meters(start_x_m, 0, start_z_m)
}

fn populate_sandbox_world(sim: &mut SimWorld, cfg: &WorldGenConfig) {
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
    if rig.mode != CameraModeKind::ThirdPersonFollow && mouse.just_pressed(MouseButton::Left) {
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
    mut camera_q: Query<(&Camera, &GlobalTransform, &mut CameraPose), With<Camera3d>>,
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

    if sel.protagonist_id.is_none() {
        sel.protagonist_id = find_protagonist_id(&sim.0);
    }

    // 1. Drain UI commands.
    for cmd in ui_cmds.drain() {
        match cmd {
            RtsUiCmd::TogglePause => {
                control.paused = !control.paused;
            }
            RtsUiCmd::StepOnce => {
                control.paused = true;
                control.step_once_requested = true;
            }
            RtsUiCmd::SetSpeed(s) => {
                control.speed_multiplier = s.clamp(0.25, 10.0);
            }
            RtsUiCmd::ToggleGridSnap => {
                sel.grid_snap = !sel.grid_snap;
            }
            RtsUiCmd::ToggleMapMode => {
                cfg.mode = match cfg.mode {
                    WorldMapMode::OpenWorld { .. } => WorldMapMode::BoundedMap {
                        size_x: 64,
                        size_z: 64,
                    },
                    WorldMapMode::BoundedMap { .. } => WorldMapMode::OpenWorld {
                        region_size: 32,
                        active_radius_regions: 2,
                    },
                };
                let river_x_m = cfg.geology().river_center_x_fp(0) / FIXED_SCALE;
                pager.reset(vw);
                pager.stream_around_focus_with_edits(
                    vw,
                    cfg,
                    Vec2::new(river_x_m as f32, 0.0),
                    25,
                    &sim.0.terrain_edits,
                );
            }
            RtsUiCmd::SelectAllUnits => {
                sel.selected_units = collect_mobile_units(&sim.0);
            }
            RtsUiCmd::StartPlacement(arch) => {
                sel.placement_archetype = arch;
                if arch.is_some() {
                    sel.build_drawer_open = true;
                }
            }
            RtsUiCmd::PossessProtagonist => {
                possess_protagonist(&sim.0, origin, cfg, &mut rig, &sel);
            }
            RtsUiCmd::ExitPossession => {
                exit_possession(&mut sim.0, &mut rig, &sel);
            }
            RtsUiCmd::CycleAvatarStance => {
                if let Some(pid) = sel.protagonist_id {
                    if let Some(slot) = sim.0.entities.slot_of(pid) {
                        let next_stance = match sim.0.entities.avatar_stances[slot] {
                            AvatarStance::SelfCareAndLocalLead => AvatarStance::HoldAndGuard,
                            AvatarStance::HoldAndGuard => AvatarStance::FollowActiveOrder,
                            AvatarStance::FollowActiveOrder => AvatarStance::SelfCareAndLocalLead,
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
            }
            RtsUiCmd::ReleaseToAutonomous => {
                release_selected_to_autonomous(&mut sim.0, &sel.selected_units);
            }
            RtsUiCmd::ToggleBuildDrawer => {
                sel.build_drawer_open = !sel.build_drawer_open;
            }
            RtsUiCmd::RotateBlueprint(delta_deg) => {
                sel.placement_yaw_deg = (sel.placement_yaw_deg + delta_deg).rem_euclid(360.0);
            }
            RtsUiCmd::ApplyTestCrater => {
                let geology = cfg.geology();
                let mut center = if !gate.pointer_over_ui {
                    sel.hover_pick
                        .world_pos()
                        .unwrap_or_else(|| render_vec3_to_world_pos(rig.orbit_target, origin, cfg))
                } else {
                    render_vec3_to_world_pos(rig.orbit_target, origin, cfg)
                };
                if let Some(sample) = geology.sample_surface(center, &sim.0.terrain_edits) {
                    if sample.water_depth() > 0 {
                        let river_x_fp = geology.river_center_x_fp(center.z);
                        center.x = river_x_fp + 10 * FIXED_SCALE;
                    }
                }
                if let Some(sample) = geology.sample_surface(center, &sim.0.terrain_edits) {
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
                let frame_pos = WorldPos::new((center.x + river_x_fp) / 2, center.y, center.z);
                rig.orbit_target = world_pos_to_render_vec3(frame_pos, origin, cfg);
                rig.orbit_distance = rig.orbit_distance.max(52.0);
            }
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
            }
            RtsUiCmd::RunCanonicalScenario(scenario) => {
                let (scenario_world, geology_cfg) = build_canonical_scenario(scenario);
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
            }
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
            }
            RtsUiCmd::SetPaletteOpen(open) => {
                sel.palette_open = open;
            }
            RtsUiCmd::ToggleTheme => {
                sel.theme = match sel.theme {
                    ThemeId::Medieval => ThemeId::Futuristic,
                    ThemeId::Futuristic => ThemeId::Medieval,
                };
            }
            RtsUiCmd::ToggleLedger => {
                sel.ledger_open = !sel.ledger_open;
            }
            RtsUiCmd::SetLedgerTab(tab) => {
                sel.ledger_tab = tab.min(1);
                sel.ledger_open = true;
            }
            RtsUiCmd::ToggleHandCraft => {
                sel.hand_craft_open = !sel.hand_craft_open;
            }
            RtsUiCmd::CraftHandRecipe(recipe_id) => {
                let target_unit = if rig.mode == CameraModeKind::ThirdPersonFollow {
                    sel.protagonist_id
                } else {
                    sel.selected_units
                        .iter()
                        .copied()
                        .find(|&id| {
                            sim.0.entities.slot_of(id).is_some_and(|s| {
                                !sim.0.entities.flags[s].is_stationary()
                                    && sim.0.entities.factions[s] == FactionId(1)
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
            }
            RtsUiCmd::CancelConstruction(site_id) => {
                let tick = sim.0.clock.tick;
                sim.0.enqueue_command(
                    tick,
                    FactionId(1),
                    SimCommand::CancelConstruction { site_id },
                );
            }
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
            }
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
            }
            RtsUiCmd::SelectEntity(id) => {
                if let Some(slot) = sim.0.entities.slot_of(id) {
                    sel.selected_units.clear();
                    sel.selected_units.push(id);
                    if rig.mode != CameraModeKind::ThirdPersonFollow {
                        rig.orbit_target =
                            world_pos_to_render_vec3(sim.0.entities.positions[slot], origin, cfg);
                    }
                }
            }
            RtsUiCmd::ExecutePaletteAction(action_id) => {
                match action_id.as_str() {
                    "rts.toggle_pause" => control.paused = !control.paused,
                    "rts.toggle_build_drawer" => sel.build_drawer_open = !sel.build_drawer_open,
                    "rts.toggle_economy_ledger" => sel.ledger_open = !sel.ledger_open,
                    "rts.toggle_hand_craft" => sel.hand_craft_open = !sel.hand_craft_open,
                    "rts.rotate_blueprint" => {
                        sel.placement_yaw_deg = (sel.placement_yaw_deg + 90.0).rem_euclid(360.0);
                    }
                    "rts.toggle_grid_snap" => sel.grid_snap = !sel.grid_snap,
                    "rts.possess_protagonist" => {
                        possess_protagonist(&sim.0, origin, cfg, &mut rig, &sel);
                    }
                    "rts.toggle_first_person" => {
                        if rig.mode == CameraModeKind::ThirdPersonFollow {
                            rig.first_person = !rig.first_person;
                        }
                    }
                    "rts.release_to_autonomous" => {
                        release_selected_to_autonomous(&mut sim.0, &sel.selected_units);
                    }
                    "rts.select_all_units" => {
                        sel.selected_units = collect_mobile_units(&sim.0);
                    }
                    "rts.cancel_construction" => {
                        cancel_selected_construction_sites(&mut sim.0, &sel.selected_units);
                    }
                    _ => {}
                }
            }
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
        let done = step_canonical_scenario_batch(&mut sim.0, &geology, runner.scenario, batch_size);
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
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::ToggleBuildDrawer)) {
            sel.build_drawer_open = !sel.build_drawer_open;
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::ToggleEconomyLedger)) {
            sel.ledger_open = !sel.ledger_open;
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::ToggleHandCraft)) {
            sel.hand_craft_open = !sel.hand_craft_open;
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::RotateBlueprint))
            && sel.placement_archetype.is_some()
        {
            let step = if shift_held { 15.0 } else { 90.0 };
            sel.placement_yaw_deg = (sel.placement_yaw_deg + step).rem_euclid(360.0);
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::SelectAllUnits)) {
            sel.selected_units = collect_mobile_units(&sim.0);
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::ReleaseToAutonomous)) {
            release_selected_to_autonomous(&mut sim.0, &sel.selected_units);
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::CancelConstruction)) {
            cancel_selected_construction_sites(&mut sim.0, &sel.selected_units);
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::CycleSubgroup))
            && sel.selected_units.len() > 1
        {
            sel.subgroup_cursor = (sel.subgroup_cursor + 1) % sel.selected_units.len();
            let focus_id = sel.selected_units[sel.subgroup_cursor];
            if let Some(slot) = sim.0.entities.slot_of(focus_id) {
                rig.orbit_target =
                    world_pos_to_render_vec3(sim.0.entities.positions[slot], origin, cfg);
            }
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::ToggleFirstPerson))
            && rig.mode == CameraModeKind::ThirdPersonFollow
        {
            rig.first_person = !rig.first_person;
        }
        if actions.just_pressed(EconRtsAction::Rts(RtsAction::PossessProtagonist)) {
            possess_protagonist(&sim.0, origin, cfg, &mut rig, &sel);
        }

        // Possessed tap actions (`E` interact, `Q` drop).
        if rig.mode == CameraModeKind::ThirdPersonFollow {
            if let Some(pid) = sel.protagonist_id {
                let interact_act =
                    actions.just_pressed(EconRtsAction::Rts(RtsAction::ContextualInteract));
                let drop_act =
                    actions.just_pressed(EconRtsAction::Rts(RtsAction::DropCarriedItem));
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
                sel.control_groups[idx].retain(|id| sim.0.entities.slot_of(*id).is_some());
                if !sel.control_groups[idx].is_empty() {
                    sel.selected_units = sel.control_groups[idx].clone();
                    let is_double_tap = sel
                        .last_group_recall
                        .is_some_and(|(prev_i, prev_t)| prev_i == idx && (now_secs - prev_t) <= 0.3);
                    if is_double_tap && rig.mode != CameraModeKind::ThirdPersonFollow {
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
        WorldMapMode::OpenWorld { region_size, .. } => region_size.max(8) as i32,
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
        let (generated, evicted) =
            pager.stream_around_focus_with_edits(vw, cfg, focus_world, 4, &sim.0.terrain_edits);
        *stream_cache = Some(cache_key);
        *stream_pending = generated > 0 || evicted > 0;
    }

    // 5. True 3D `PickTarget` raycast under cursor (cached across unchanged frames).
    sel.hover_pick = PickTarget::None;
    sel.hover_world_pos = None;
    let cursor_pos = windows.single().ok().and_then(|w| w.cursor_position());
    let mouse_edge = mouse.get_just_pressed().len() > 0 || mouse.get_just_released().len() > 0;
    if !gate.pointer_over_ui {
        if let (Some(cursor), Ok((cam, cam_tf, _))) = (cursor_pos, camera_q.single()) {
            let key = RaycastCacheKey {
                cursor_bits: [cursor.x.to_bits(), cursor.y.to_bits()],
                cam_matrix_bits: cam_tf.to_matrix().to_cols_array().map(f32::to_bits),
                tick: sim.0.clock.tick,
                terrain_ops_len: sim.0.terrain_edits.ops().len(),
                entities_len: sim.0.entities.active_count(),
            };
            if !mouse_edge {
                if let Some((cached_key, cached_pick, cached_wp)) = sel.hover_raycast_cache {
                    if cached_key == key {
                        sel.hover_pick = cached_pick;
                        sel.hover_world_pos = cached_wp;
                    }
                }
            }
            if sel.hover_raycast_cache.as_ref().map(|(k, _, _)| *k) != Some(key) || mouse_edge {
                if let Ok(ray) = cam.viewport_to_world(cam_tf, cursor) {
                    let pick = raycast_pick_target_bevy(ray, 512.0, origin, cfg, &sim.0);
                    let world_pos = pick.world_pos().map(|wp| {
                        let [wx, wy, wz] = wp.to_meters_f64();
                        Vec3::new(wx as f32, wy as f32, wz as f32)
                    });
                    sel.hover_pick = pick;
                    sel.hover_world_pos = world_pos;
                    sel.hover_raycast_cache = Some((key, pick, world_pos));
                }
            }
        }
    }

    // 6. Mode-specific input: Possessed (`ThirdPersonFollow`) vs Strategic (`OrbitFocus`/`Orthographic`).
    if rig.mode == CameraModeKind::ThirdPersonFollow {
        sel.marquee_start = None;
        sel.marquee_current = None;
        if let Some(pid) = sel.protagonist_id {
            if let Some(slot) = sim.0.entities.slot_of(pid) {
                let prot_wp = sim.0.entities.positions[slot];
                rig.follow_target = world_pos_to_render_vec3(prot_wp, origin, cfg);

                let cam_yaw = camera_q
                    .single()
                    .map(|(_, _, pose)| pose.yaw)
                    .unwrap_or(0.0);

                // Compute aim yaw toward cursor 3D pick target (or fallback to camera yaw).
                let aim_yaw_rad = if let Some(hover_wp) = sel.hover_pick.world_pos() {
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

                let local_dir = if !gate.keyboard_captured && !sel.palette_open {
                    Vec2::new(axes.move_2d.x, -axes.move_2d.y).normalize_or_zero()
                } else {
                    Vec2::ZERO
                };
                let (sin_y, cos_y) = cam_yaw.sin_cos();
                let world_dir = Vec2::new(
                    local_dir.x * cos_y + local_dir.y * sin_y,
                    -local_dir.x * sin_y + local_dir.y * cos_y,
                );
                let move_dir_q15 = [
                    (world_dir.x * 32767.0).round().clamp(-32767.0, 32767.0) as i16,
                    (world_dir.y * 32767.0).round().clamp(-32767.0, 32767.0) as i16,
                ];
                let primary_act = !gate.pointer_over_ui
                    && sel.placement_archetype.is_none()
                    && mouse.pressed(MouseButton::Left);
                let secondary_act = !gate.pointer_over_ui && mouse.just_pressed(MouseButton::Right);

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
        if capture.is_owned_by(RTS_MARQUEE) && mouse.pressed(MouseButton::Left) {
            if let Some(c) = cursor_pos {
                if sel.marquee_start.is_none() {
                    sel.marquee_start = Some(c);
                }
                sel.marquee_current = Some(c);
            }
        }

        if mouse.just_released(MouseButton::Left) {
            if let (Some(start), Some(end)) = (sel.marquee_start.take(), sel.marquee_current.take())
            {
                let drag_px = start.distance(end);
                if drag_px > MARQUEE_DRAG_THRESHOLD_PX && sel.placement_archetype.is_none() {
                    // Box-select friendly mobile units via 3D -> viewport projection.
                    if let Ok((cam, cam_tf, _)) = camera_q.single() {
                        let min_r = start.min(end);
                        let max_r = start.max(end);
                        let mut boxed = Vec::new();
                        for i in 0..sim.0.entities.capacity_len() {
                            let Some(id) = sim.0.entities.id_at(i) else {
                                continue;
                            };
                            if sim.0.entities.flags[i].is_stationary()
                                || sim.0.entities.factions[i] != FactionId(1)
                            {
                                continue;
                            }
                            let rpos =
                                world_pos_to_render_vec3(sim.0.entities.positions[i], origin, cfg);
                            if let Ok(vp) = cam.world_to_viewport(cam_tf, rpos) {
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
                } else if !gate.pointer_over_ui {
                    // Single click: blueprint placement OR 3D entity/terrain selection.
                    if let Some(arch) = sel.placement_archetype {
                        if let Some(hover_wp) = sel.hover_pick.world_pos() {
                            let snapped =
                                snap_to_grid(hover_wp, sel.grid_snap.then_some(FIXED_SCALE));
                            let geology = cfg.geology();
                            let terrain = GeologyTerrainQuery::new(&geology, &sim.0.terrain_edits);
                            if evaluate_placement_suitability(&terrain, snapped, arch)
                                == PlacementSuitability::Valid
                            {
                                let tick = sim.0.clock.tick;
                                sim.0.enqueue_command(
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
                                if !shift_held {
                                    sel.placement_archetype = None;
                                }
                            }
                        }
                    } else {
                        match sel.hover_pick {
                            PickTarget::Entity(id) => {
                                if shift_held {
                                    if let Some(pos) =
                                        sel.selected_units.iter().position(|&x| x == id)
                                    {
                                        sel.selected_units.remove(pos);
                                    } else {
                                        sel.selected_units.push(id);
                                    }
                                } else {
                                    sel.selected_units.clear();
                                    sel.selected_units.push(id);
                                }
                            }
                            PickTarget::Terrain { .. }
                            | PickTarget::Water { .. }
                            | PickTarget::None => {
                                if !shift_held {
                                    sel.selected_units.clear();
                                }
                            }
                        }
                    }
                }
            }
        }

        // RMB contextual orders (100% free because `orbit_allow_rmb == false`).
        if !gate.pointer_over_ui && mouse.just_pressed(MouseButton::Right) {
            if sel.placement_archetype.is_some() {
                sel.placement_archetype = None;
            } else if !sel.selected_units.is_empty() {
                if let Some(target_wp) = sel.hover_pick.world_pos() {
                    let friendly_mobile: Vec<SimEntityId> = sel
                        .selected_units
                        .iter()
                        .copied()
                        .filter(|&id| {
                            sim.0.entities.slot_of(id).is_some_and(|slot| {
                                !sim.0.entities.flags[slot].is_stationary()
                                    && sim.0.entities.factions[slot] == FactionId(1)
                            })
                        })
                        .collect();

                    if !friendly_mobile.is_empty() {
                        let contextual_target = match sel.hover_pick {
                            PickTarget::Entity(tid) if !sel.selected_units.contains(&tid) => {
                                is_contextual_order_target(&sim.0, tid).then_some(tid)
                            }
                            _ => None,
                        };
                        let tick = sim.0.clock.tick;
                        if let Some(target_id) = contextual_target {
                            // ContextualOrder consumes 0 DirectSquad slots!
                            sim.0.enqueue_command(
                                tick,
                                FactionId(1),
                                SimCommand::ContextualOrder {
                                    unit_ids: friendly_mobile,
                                    target_entity: Some(target_id),
                                    target_pos: target_wp,
                                },
                            );
                        } else {
                            let squad_ids: Vec<SimEntityId> = friendly_mobile
                                .into_iter()
                                .take(sel.influence_retinue_cap)
                                .collect();
                            for &id in &squad_ids {
                                if let Some(slot) = sim.0.entities.slot_of(id) {
                                    if sim.0.entities.control_modes[slot] != ControlMode::DirectSquad
                                    {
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
                            sim.0.enqueue_command(
                                tick,
                                FactionId(1),
                                SimCommand::MoveUnits {
                                    entity_ids: squad_ids,
                                    target: target_wp,
                                },
                            );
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
            let p = world_pos_to_render_vec3(sim.0.entities.positions[slot], origin, cfg)
                + Vec3::new(0.0, 0.15, 0.0);
            let r = ((sim.0.entities.radii_units[slot] as f32) / (FIXED_SCALE as f32))
                * inv_scale
                * 1.4;
            diagram.circle(p, Vec3::Y, r, 16, LinearRgba::new(0.25, 0.95, 0.55, 1.0), true);
            if let Some(target) = sim.0.entities.move_targets[slot] {
                let tp = world_pos_to_render_vec3(target, origin, cfg) + Vec3::new(0.0, 0.15, 0.0);
                diagram.line(p, tp, LinearRgba::new(0.35, 0.85, 1.0, 0.9), true);
                diagram.circle(tp, Vec3::Y, 0.9, 12, LinearRgba::new(0.35, 0.85, 1.0, 0.9), true);
            }
            if let Some(job) = sim.0.worker_jobs.get(&id) {
                let (job_target, job_color) = match job.task {
                    WorkerTask::MovingToPickup { source, .. } => {
                        (Some(source), LinearRgba::new(1.0, 0.78, 0.25, 0.9))
                    }
                    WorkerTask::MovingToDeliver { dest, .. } => {
                        (Some(dest), LinearRgba::new(0.25, 0.95, 0.55, 0.9))
                    }
                    WorkerTask::WorkingSite { site_id, .. } => {
                        (Some(site_id), LinearRgba::new(0.25, 0.85, 1.0, 0.9))
                    }
                    WorkerTask::HarvestingNode { node_id, .. } => {
                        (Some(node_id), LinearRgba::new(0.65, 0.95, 0.25, 0.9))
                    }
                    WorkerTask::OperatingBuilding { building_id, .. } => {
                        (Some(building_id), LinearRgba::new(0.45, 0.75, 1.0, 0.9))
                    }
                    WorkerTask::HitchingCart { cart_id } => {
                        (Some(cart_id), LinearRgba::new(0.95, 0.65, 0.25, 0.9))
                    }
                    WorkerTask::RepairingAtWorkbench { workbench_id } => {
                        (Some(workbench_id), LinearRgba::new(0.95, 0.45, 0.85, 0.9))
                    }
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

    // Blueprint ghost preview + validity footprint.
    sel.placement_suitability = None;
    if let (Some(arch), Some(hover_wp)) = (sel.placement_archetype, sel.hover_pick.world_pos()) {
        let snapped_wp = snap_to_grid(hover_wp, sel.grid_snap.then_some(FIXED_SCALE));
        let geology = cfg.geology();
        let terrain = GeologyTerrainQuery::new(&geology, &sim.0.terrain_edits);
        let sampled_wp = if let Some(s) = terrain.sample_surface(snapped_wp) {
            WorldPos::new(snapped_wp.x, s.ground_y, snapped_wp.z)
        } else {
            snapped_wp
        };
        let suit = evaluate_placement_suitability(&terrain, sampled_wp, arch);
        sel.placement_suitability = Some(suit);

        let yaw_bam = Bam16::from_radians_f32(sel.placement_yaw_deg.to_radians());
        *sp.ghost = BlueprintGhostPreview {
            archetype: Some(arch),
            pos: sampled_wp,
            yaw: yaw_bam,
            valid: suit == PlacementSuitability::Valid,
        };

        let color = if suit == PlacementSuitability::Valid {
            LinearRgba::new(0.2, 0.95, 0.4, 0.95)
        } else {
            LinearRgba::new(0.95, 0.25, 0.25, 0.95)
        };
        let center = world_pos_to_render_vec3(sampled_wp, origin, cfg) + Vec3::new(0.0, 0.15, 0.0);
        let half = Vec3::new(inv_scale, inv_scale * 0.75, inv_scale);
        diagram.aabb(
            center - Vec3::new(half.x, 0.0, half.z),
            center + Vec3::new(half.x, half.y * 2.0, half.z),
            color,
            true,
        );
        let (sy, cy) = sel.placement_yaw_deg.to_radians().sin_cos();
        let fwd = Vec3::new(sy, 0.0, cy) * (inv_scale * 1.6);
        diagram.line(center, center + fwd, color, true);
    } else {
        *sp.ghost = BlueprintGhostPreview::default();
    }
}

/// Compute quantized 3D-to-2D projected badges (up to 32, grid = 2px).
/// Called only on snapshot flush frames in [`push_rts_snapshot`] to avoid
/// per-frame 3D-to-2D projection scans on throttled frames.
fn compute_projected_badges(
    sim: &SimWorld,
    cfg: &WorldGenConfig,
    origin: &FloatingOrigin,
    rig: &CameraRigSettings,
    sel: &RtsSelectionState,
    windows: &Query<&Window, With<PrimaryWindow>>,
    camera_q: &Query<(&Camera, &GlobalTransform), With<Camera3d>>,
) -> Vec<ProjectedBadge> {
    let mut badges = Vec::new();
    let Ok(win) = windows.single() else {
        return badges;
    };
    let Ok((cam, cam_tf)) = camera_q.single() else {
        return badges;
    };
    let viewport = Vec2::new(win.width(), win.height());

    // ConstructionSite progress badges.
    for (&site_id, site) in &sim.economy.construction_sites {
        if badges.len() >= DEFAULT_MAX_PROJECTED_BADGES {
            break;
        }
        let Some(slot) = sim.entities.slot_of(site_id) else {
            continue;
        };
        let rpos = world_pos_to_render_vec3(sim.entities.positions[slot], origin, cfg)
            + Vec3::new(0.0, 2.2, 0.0);
        if let Some((x_px, y_px)) =
            project_world_to_screen_quantized(cam, cam_tf, rpos, viewport, 2)
        {
            let req_total: u32 = site.required.iter().map(|(_, q)| *q).sum();
            let del_total: u32 = site.delivered.iter().map(|s| s.amount()).sum();
            let mats_done = del_total >= req_total;
            let (current, total, label_suffix) = if mats_done {
                (site.work_done_ticks, site.work_total_ticks.max(1), "Build")
            } else {
                (del_total, req_total.max(1), "Mats")
            };
            let arch_name = sim
                .registry
                .archetype(site.target_archetype)
                .map(|a| a.labels.label(sel.theme).to_string())
                .unwrap_or_else(|| archetype_label(site.target_archetype));
            badges.push(ProjectedBadge {
                id: format!("site-{}-{}", site_id.index, site_id.generation),
                x_px,
                y_px,
                kind: ProjectedBadgeKind::Progress {
                    label: format!("{arch_name} ({label_suffix})"),
                    current,
                    total,
                    tone: if mats_done {
                        ProjectedTone::Good
                    } else {
                        ProjectedTone::Accent
                    },
                },
            });
        }
    }

    // Possessed `[E] Interact` prompt when within 2.8m of an interactable entity.
    if rig.mode == CameraModeKind::ThirdPersonFollow {
        if let Some(pid) = sel.protagonist_id {
            if let Some(pslot) = sim.entities.slot_of(pid) {
                let prot_wp = sim.entities.positions[pslot];
                let mut best: Option<(u128, SimEntityId, WorldPos, String)> = None;
                for i in 0..sim.entities.capacity_len() {
                    let Some(eid) = sim.entities.id_at(i) else {
                        continue;
                    };
                    if eid == pid {
                        continue;
                    }
                    let arch = sim.entities.archetype_ids[i];
                    let is_interactable = sim
                        .registry
                        .archetype(arch)
                        .is_some_and(|a| {
                            matches!(
                                a.category,
                                ArchetypeCategory::Flora
                                    | ArchetypeCategory::Mineral
                                    | ArchetypeCategory::Scatter
                                    | ArchetypeCategory::Structure
                                    | ArchetypeCategory::Vehicle
                            )
                        })
                        || arch == ArchetypeId::GROUND_PILE;
                    if !is_interactable {
                        continue;
                    }
                    let pos = sim.entities.positions[i];
                    let d2 = dist_sq_xz(prot_wp, pos);
                    if d2 <= INTERACT_RANGE_SQ && best.as_ref().is_none_or(|b| d2 < b.0) {
                        let name = sim
                            .registry
                            .archetype(arch)
                            .map(|a| a.labels.label(sel.theme).to_string())
                            .unwrap_or_else(|| archetype_label(arch));
                        best = Some((d2, eid, pos, name));
                    }
                }
                if let Some((_, eid, pos, name)) = best {
                    let rpos = world_pos_to_render_vec3(pos, origin, cfg)
                        + Vec3::new(0.0, 2.0, 0.0);
                    if let Some((x_px, y_px)) =
                        project_world_to_screen_quantized(cam, cam_tf, rpos, viewport, 2)
                    {
                        badges.push(ProjectedBadge {
                            id: format!("prompt-{}-{}", eid.index, eid.generation),
                            x_px,
                            y_px,
                            kind: ProjectedBadgeKind::Prompt {
                                key_hint: "E".to_string(),
                                action_label: format!("Interact: {name}"),
                            },
                        });
                    }
                }
            }
        }
    }

    // Hovered or selected GroundPile / Handcart / worker job pills.
    let mut pill_targets: Vec<SimEntityId> = sel.selected_units.clone();
    if let PickTarget::Entity(hid) = sel.hover_pick {
        if !pill_targets.contains(&hid) {
            pill_targets.push(hid);
        }
    }
    for eid in pill_targets {
        if badges.len() >= DEFAULT_MAX_PROJECTED_BADGES {
            break;
        }
        let Some(slot) = sim.entities.slot_of(eid) else {
            continue;
        };
        if sim.economy.construction_sites.contains_key(&eid) {
            continue;
        }
        let arch = sim.entities.archetype_ids[slot];
        let pill_text = if arch == ArchetypeId::GROUND_PILE {
            let total: u32 = sim
                .economy
                .ground_piles
                .get(&eid)
                .map_or(0, |gp| gp.stacks.iter().map(|s| s.amount()).sum());
            Some((format!("Pile ({total})"), ProjectedTone::Warn))
        } else if arch == ArchetypeId::HANDCART {
            let mass = sim
                .economy
                .storage
                .get(&eid)
                .map_or(0, |inv| inv.current_mass(&sim.registry));
            Some((format!("Cart ({mass}kg)"), ProjectedTone::Accent))
        } else if let Some(job) = sim.worker_jobs.get(&eid) {
            if job.task != WorkerTask::Idle {
                Some((worker_task_label(job.task).to_string(), ProjectedTone::Neutral))
            } else {
                None
            }
        } else {
            None
        };
        if let Some((text, tone)) = pill_text {
            let rpos = world_pos_to_render_vec3(sim.entities.positions[slot], origin, cfg)
                + Vec3::new(0.0, 2.0, 0.0);
            if let Some((x_px, y_px)) =
                project_world_to_screen_quantized(cam, cam_tf, rpos, viewport, 2)
            {
                badges.push(ProjectedBadge {
                    id: format!("pill-{}-{}", eid.index, eid.generation),
                    x_px,
                    y_px,
                    kind: ProjectedBadgeKind::Pill { text, tone },
                });
            }
        }
    }

    badges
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
    windows: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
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
                control_mode_label(sim.0.entities.control_modes[slot]).to_string(),
                avatar_stance_label(sim.0.entities.avatar_stances[slot]).to_string(),
            )
        })
        .unwrap_or_else(|| ("Autonomous".to_string(), "SelfCareAndLocalLead".to_string()));

    let selected_summary = sel
        .selected_units
        .iter()
        .take(12)
        .filter_map(|&id| {
            let slot = sim.0.entities.slot_of(id)?;
            let arch = sim.0.entities.archetype_ids[slot];
            let arch_def = sim.0.registry.archetype(arch);
            let [mx, my, mz] = sim.0.entities.positions[slot].to_meters_f64();
            let lifecycle = lifecycle_label(sim.0.entities.lifecycles[slot]).to_string();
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
                storage_mass = (inv.current_mass(&sim.0.registry), inv.max_mass);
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

            let carried_items = if arch_def.is_some_and(|a| a.category == ArchetypeCategory::Unit) {
                storage_items.clone()
            } else {
                Vec::new()
            };

            let site_progress = sim.0.economy.construction_sites.get(&id).map(|site| {
                let target_label = sim
                    .0
                    .registry
                    .archetype(site.target_archetype)
                    .map(|a| a.labels.label(sel.theme).to_string())
                    .unwrap_or_else(|| archetype_label(site.target_archetype));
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
                control_mode: control_mode_label(sim.0.entities.control_modes[slot]).to_string(),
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
                if let Some((_, tot)) = local_stocks_vec.iter_mut().find(|(ik, _)| *ik == k) {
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
                .map(|a| format!("{} #{}", a.labels.label(sel.theme), eid.index))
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
                .and_then(|s| sim.0.registry.archetype(sim.0.entities.archetype_ids[s]))
                .map(|a| format!("{} #{}", a.labels.label(sel.theme), target_eid.index))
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
        PickTarget::Terrain { sample, .. } | PickTarget::Water { sample, .. } => {
            Some(format!("{:?}", sample.substrate))
        }
        _ => None,
    };

    let marquee_rect = match (sel.marquee_start, sel.marquee_current) {
        (Some(s), Some(e)) if s.distance(e) > MARQUEE_DRAG_THRESHOLD_PX => {
            let min = s.min(e);
            let max = s.max(e);
            Some([min.x, min.y, max.x - min.x, max.y - min.y])
        }
        _ => None,
    };

    let placement_label = sel.placement_archetype.map(|arch| {
        sim.0
            .registry
            .archetype(arch)
            .map(|a| a.labels.label(sel.theme).to_string())
            .unwrap_or_else(|| archetype_label(arch))
    });

    let prev = bridge().state.snapshot();
    let mut next = RtsSnapshot {
        tick: live_tick,
        paused: control.paused,
        speed: control.speed_multiplier,
        time_of_day: (telemetry.time_of_day * 1000.0).round() / 1000.0,
        day_of_year: telemetry.day_of_year,
        year: telemetry.year,
        season: telemetry
            .season
            .map_or_else(|| "Spring".to_string(), |s| s.label().to_string()),
        solar_mult: (telemetry.multipliers.diurnal_solar_mult * 100.0).round() / 100.0,
        work_mult: (telemetry.multipliers.diurnal_work_mult * 100.0).round() / 100.0,
        growth_mult: (telemetry.multipliers.seasonal_growth_mult * 100.0).round() / 100.0,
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
        wind_dir_deg: (wind_dir_deg * 10.0).round() / 10.0,
        hovered_substrate,
        marquee_rect,
        palette_open: sel.palette_open,
        is_possessed: rig.mode == CameraModeKind::ThirdPersonFollow,
        is_first_person: rig.first_person,
        theme: sel.theme,
        local_stocks: local_stocks_vec,
        projected_badges: prev.projected_badges.clone(),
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
    };
    let interactive_changed = prev.paused != next.paused
        || prev.speed != next.speed
        || prev.day_of_year != next.day_of_year
        || prev.year != next.year
        || prev.season != next.season
        || prev.solar_mult != next.solar_mult
        || prev.work_mult != next.work_mult
        || prev.growth_mult != next.growth_mult
        || prev.entity_count != next.entity_count
        || prev.selected_count != next.selected_count
        || prev.grid_snap != next.grid_snap
        || prev.open_world != next.open_world
        || prev.placement_label != next.placement_label
        || prev.loaded_regions != next.loaded_regions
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
    let flush_now = interactive_changed || *accum >= 0.125;
    if !flush_now {
        return;
    }

    *accum = 0.0;
    let badges = compute_projected_badges(&sim.0, &cfg, &origin, &rig, &sel, &windows, &camera_q);
    if badges_meaningfully_changed(&prev.projected_badges, &badges, 2) {
        next.projected_badges = badges;
    }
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
        if let Some(sample) = geology.sample_surface(eye_wp, &sim.0.terrain_edits) {
            let min_y_fp = sample.water_surface_y.max(sample.ground_y) + 2 * FIXED_SCALE;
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
            let prot_render = world_pos_to_render_vec3(sim.entities.positions[slot], origin, cfg);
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

fn release_selected_to_autonomous(sim: &mut sim_core::SimWorld, selected_units: &[SimEntityId]) {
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

fn cancel_selected_construction_sites(sim: &mut SimWorld, selected: &[SimEntityId]) {
    let tick = sim.clock.tick;
    for &id in selected {
        if sim.economy.construction_sites.contains_key(&id) {
            sim.enqueue_command(tick, FactionId(1), SimCommand::CancelConstruction { site_id: id });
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

fn is_contextual_order_target(sim: &SimWorld, target_id: SimEntityId) -> bool {
    let Some(slot) = sim.entities.slot_of(target_id) else {
        return false;
    };
    if sim.economy.construction_sites.contains_key(&target_id)
        || sim.economy.ground_piles.contains_key(&target_id)
    {
        return true;
    }
    let arch = sim.entities.archetype_ids[slot];
    if arch == ArchetypeId::GROUND_PILE || arch == ArchetypeId::HANDCART {
        return true;
    }
    sim.registry.archetype(arch).is_some_and(|a| {
        matches!(
            a.category,
            ArchetypeCategory::Flora
                | ArchetypeCategory::Mineral
                | ArchetypeCategory::Scatter
                | ArchetypeCategory::Structure
                | ArchetypeCategory::Vehicle
        )
    })
}

fn evaluate_placement_suitability(
    terrain: &dyn TerrainQuery,
    center: WorldPos,
    arch: ArchetypeId,
) -> PlacementSuitability {
    let half = WorldPos::from_whole_meters(1, 1, 1);
    let probes = [
        center,
        WorldPos::new(center.x - half.x, center.y, center.z - half.z),
        WorldPos::new(center.x + half.x, center.y, center.z - half.z),
        WorldPos::new(center.x - half.x, center.y, center.z + half.z),
        WorldPos::new(center.x + half.x, center.y, center.z + half.z),
    ];
    for p in probes {
        if let Some(s) = terrain.sample_surface(p) {
            if s.water_depth() > 0 {
                return PlacementSuitability::BlockedWater;
            }
        } else {
            return PlacementSuitability::BlockedSteepSlope;
        }
    }
    if !terrain.can_place_footprint(center, half) {
        return PlacementSuitability::BlockedSteepSlope;
    }
    if let Some(center_sample) = terrain.sample_surface(center) {
        if arch == ArchetypeId::WELL
            && (center_sample.water_table_depth_q8 > 4096
                || center_sample.substrate == SubstrateKind::Granite)
        {
            return PlacementSuitability::DryAquifer;
        }
        if arch == ArchetypeId::FARM_PLOT && center_sample.soil_depth_q8 < 96 {
            return PlacementSuitability::BarrenSoil;
        }
    }
    PlacementSuitability::Valid
}

fn find_protagonist_id(world: &sim_core::SimWorld) -> Option<SimEntityId> {
    (0..world.entities.capacity_len()).find_map(|i| {
        let id = world.entities.id_at(i)?;
        (world.entities.archetype_ids[i] == ArchetypeId::COMMAND_UNIT).then_some(id)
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
        pager.stream_around_focus_with_edits(&mut vw, &cfg, Vec2::ZERO, 32, &sim.terrain_edits);

        assert!(vw.nodes.len() > 1, "RegionPager must populate SVO nodes");

        let sample = cfg
            .geology()
            .sample_surface(WorldPos::ZERO, &sim.terrain_edits)
            .expect("surface sample at origin");
        let surface_y_fp = sample.water_surface_y.max(sample.ground_y);
        let orbit_target =
            world_pos_to_render_vec3(WorldPos::new(0, surface_y_fp, 0), &origin, &cfg);
        let (cam_pos, _) =
            camera_rig::orbit_pose_clamped(orbit_target, 36.0, 512.0, 0.65, -0.78);
        assert!(
            cam_pos.y > orbit_target.y + 10.0,
            "camera ({cam_pos:?}) must be well above surface orbit_target ({orbit_target:?})"
        );

        let svo_col = cfg.world_pos_to_svo(WorldPos::new(0, sample.ground_y, 0));
        assert!(
            vw.get_voxel(svo_col).is_some(),
            "SVO must contain surface voxel at {svo_col:?}"
        );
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
