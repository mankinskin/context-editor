//! Slice `IT-1b`: `econ_rts.valley_pointer_suite` — Full Worked Flow A Scenario Catalog,
//! Independent CPU Oracle, DPR `1.0` & `2.0` Parity, `A-B-A` Reset Isolation (`0 / 3`),
//! and 5-Ordering Shuffle Verification (`0 / 5`, `retries = 0`, `0` wall-clock sleeps).

use std::{
    collections::{
        BTreeMap,
        BTreeSet,
    },
    time::Duration,
};

use bevy::{
    camera::{
        Camera,
        Camera3d,
        Projection,
    },
    ecs::message::Messages,
    input::{
        keyboard::{
            Key,
            KeyCode,
            KeyboardInput,
        },
        mouse::{
            MouseButton,
            MouseButtonInput,
            MouseWheel,
        },
        ButtonInput,
    },
    prelude::*,
    window::{
        CursorMoved,
        PrimaryWindow,
        Window,
    },
};
use camera_rig::{
    CameraModeKind,
    CameraPose,
    CameraRigSettings,
};
use diagram_render::DiagramDrawBuffer;
use econ_rts::{
    configure_econ_rts_core,
    interaction::{
        find_walkable_spawn,
        ProjectedOverlayState,
        RtsSelectionState,
        RtsSnapshot,
        RtsUiCmd,
        DEFAULT_RETINUE_CAP,
        MARQUEE_DRAG_THRESHOLD_PX,
    },
    keymap::{
        EconRtsAction,
        PROFILE_STRATEGIC_RTS,
    },
    EconRtsChannelHandles,
    EconRtsChannels,
};
use kernel_input::{
    ActionState,
    ActiveProfile,
    AxisState,
    CaptureTargetId,
    GlobalAction,
    PointerCaptureState,
    UiInputGate,
};
use kernel_test_support::{
    lock_global_state,
    oracle::{
        pick_nearest_with_surface,
        project_marquee_selection,
        project_point_to_viewport,
        ray_vs_vertical_cylinder,
        viewport_ray_from_matrices,
        OracleBounds,
        OracleCandidate,
        OraclePick,
        OracleSurfaceSample,
    },
    serde_json,
    verify_aba_equivalence,
    verify_ordering_independence,
    DiagnosticChannel,
    FailureDiagnosticBundle,
    GenerationSafeId,
    HeadlessAppHarness,
    HeadlessCorePlugins,
    InteractionLevel,
    InteractionStep,
    MouseButtonKind,
    ScenarioDescriptor,
    StepDiagnostic,
    TargetRef,
    TraceRecord,
    ViewportSpec,
    WaitPolicy,
    WorldProbeProvider,
};
use sim_core::{
    fixed_math::FIXED_SCALE,
    snap_to_grid,
    world_geo::SurfaceWearMap,
    world_pos_to_render_vec3,
    ArchetypeId,
    ArchetypeRegistry,
    AvatarStance,
    Bam16,
    BlueprintGhostPreview,
    ControlMode,
    EntityFlags,
    EntityLifecycle,
    EntitySpawnSpec,
    FactionId,
    FloatingOrigin,
    GeologyTerrainQuery,
    ItemKind,
    OwnerId,
    PickTarget,
    ProceduralGeology,
    SelectedSimEntities,
    SimCommand,
    SimConfig,
    SimControl,
    SimEntityId,
    SimTelemetry,
    SimVisualInterpolation,
    SimWorld,
    SimWorldRes,
    SubstrateKind,
    TerrainEditLog,
    TerrainEditOp,
    TerrainQuery,
    WorkerTask,
    WorldPos,
    DEFAULT_SURFACE_VOXEL_SCALE_M,
};
use ui_shell::{
    UiCommands,
    UiState,
};
use voxel_svo::{
    RegionPager,
    VoxelWorld,
    WorldGenConfig,
    WorldMapMode,
};

const SCENARIO_SEED: u64 = 0x17C0_FFEE;
const VIEWPORT_W: u32 = 1280;
const VIEWPORT_H: u32 = 720;
const ORDERING_SEEDS: [u64; 3] = [0xA11CE, 0xB0B0, 0xCAFE];

fn to_gen_id(id: SimEntityId) -> GenerationSafeId {
    GenerationSafeId::new(id.index, id.generation)
}

fn wp_to_meters(
    wp: WorldPos,
    origin: WorldPos,
) -> Vec3 {
    Vec3::new(
        (wp.x - origin.x) as f32 / (FIXED_SCALE as f32),
        (wp.y - origin.y) as f32 / (FIXED_SCALE as f32),
        (wp.z - origin.z) as f32 / (FIXED_SCALE as f32),
    )
}

fn meters_to_wp(
    p: Vec3,
    origin: WorldPos,
) -> WorldPos {
    WorldPos::new(
        origin.x + (p.x as f64 * FIXED_SCALE as f64).round() as i64,
        origin.y + (p.y as f64 * FIXED_SCALE as f64).round() as i64,
        origin.z + (p.z as f64 * FIXED_SCALE as f64).round() as i64,
    )
}

// ============================================================================
// Independent CPU Test Oracle (01 §5.1, 03 IT-1b)
// Strictly FORBIDDEN here:
//   - reading `RtsSelectionState.hover_pick`
//   - reading `RtsSelectionState.placement_suitability`
//   - calling `validate_blueprint_placement` or `raycast_pick_target*`
// ============================================================================
mod cpu_oracle {
    use super::*;

    pub fn raw_entity_bounds(
        arch_id: ArchetypeId,
        lifecycle: EntityLifecycle,
        radius_units: i32,
        is_stationary: bool,
        registry: &ArchetypeRegistry,
    ) -> OracleBounds {
        match lifecycle {
            EntityLifecycle::Blueprint | EntityLifecycle::UnderConstruction => {
                let height = match lifecycle {
                    EntityLifecycle::Blueprint => 1.00,
                    EntityLifecycle::UnderConstruction => 1.75,
                    _ => unreachable!(),
                };
                let (half_x, half_z) = if let Some(arch) = registry.archetype(arch_id) {
                    (
                        (arch.footprint_half_extents_fp[0].abs() as f32 / FIXED_SCALE as f32)
                            .max(0.25),
                        (arch.footprint_half_extents_fp[2].abs() as f32 / FIXED_SCALE as f32)
                            .max(0.25),
                    )
                } else {
                    let r = (radius_units as f32 / FIXED_SCALE as f32).max(0.25);
                    (r, r)
                };
                return OracleBounds::Obb {
                    half_x,
                    height,
                    half_z,
                };
            }
            EntityLifecycle::Active
            | EntityLifecycle::Exhausted
            | EntityLifecycle::Destroyed => {}
        }

        match arch_id {
            ArchetypeId::PIONEER | ArchetypeId::PROTAGONIST => OracleBounds::Cylinder {
                radius: 0.45,
                height: 1.80,
            },
            ArchetypeId::TIMBER_TREE => OracleBounds::Obb {
                half_x: 1.00,
                height: 4.00,
                half_z: 1.00,
            },
            ArchetypeId::STONE_OUTCROP | ArchetypeId::IRON_OUTCROP => OracleBounds::Obb {
                half_x: 0.80,
                height: 1.40,
                half_z: 0.80,
            },
            ArchetypeId::TREE_STUMP => OracleBounds::Obb {
                half_x: 0.45,
                height: 0.45,
                half_z: 0.45,
            },
            ArchetypeId::LOOSE_STONE => OracleBounds::Obb {
                half_x: 0.45,
                height: 0.30,
                half_z: 0.45,
            },
            ArchetypeId::STOCKPILE => OracleBounds::Obb {
                half_x: 2.00,
                height: 1.25,
                half_z: 2.00,
            },
            _ => {
                if let Some(arch) = registry.archetype(arch_id) {
                    if is_stationary {
                        OracleBounds::Obb {
                            half_x: (arch.footprint_half_extents_fp[0].abs() as f32
                                / FIXED_SCALE as f32)
                                .max(0.25),
                            height: ((arch.footprint_half_extents_fp[1].abs() as f32
                                / FIXED_SCALE as f32)
                                * 2.0)
                                .max(0.5),
                            half_z: (arch.footprint_half_extents_fp[2].abs() as f32
                                / FIXED_SCALE as f32)
                                .max(0.25),
                        }
                    } else {
                        let r = (arch.radius_fp as f32 / FIXED_SCALE as f32).max(0.35);
                        OracleBounds::Cylinder {
                            radius: r,
                            height: (r * 3.2).max(1.2),
                        }
                    }
                } else {
                    OracleBounds::Cylinder {
                        radius: 0.45,
                        height: 1.80,
                    }
                }
            }
        }
    }

    pub fn collect_candidates(
        sim: &SimWorld,
        origin: WorldPos,
    ) -> Vec<OracleCandidate> {
        let mut out = Vec::new();
        for i in 0..sim.entities.capacity_len() {
            let Some(id) = sim.entities.id_at(i) else {
                continue;
            };
            out.push(OracleCandidate {
                id: to_gen_id(id),
                base_center_m: wp_to_meters(sim.entities.positions[i], origin),
                bounds: raw_entity_bounds(
                    sim.entities.archetype_ids[i],
                    sim.entities.lifecycles[i],
                    sim.entities.radii_units[i],
                    sim.entities.flags[i].is_stationary(),
                    &sim.registry,
                ),
                yaw_rad: sim.entities.yaws[i].to_radians_f32(),
            });
        }
        out
    }

    pub fn clip_from_projection(
        proj: &Projection,
        viewport: ViewportSpec,
    ) -> Mat4 {
        let mut p = proj.clone();
        let (lw, lh) = viewport.logical_size_f32();
        p.update(lw, lh);
        p.get_clip_from_view()
    }

    pub fn project_render_point(
        world_render_pos: Vec3,
        viewport: ViewportSpec,
        proj: &Projection,
        cam_gtf: &GlobalTransform,
    ) -> Option<Vec2> {
        let (lw, lh) = viewport.logical_size_f32();
        let clip_from_view = clip_from_projection(proj, viewport);
        let view_from_world = cam_gtf.to_matrix().inverse();
        project_point_to_viewport(
            world_render_pos,
            Vec2::new(lw, lh),
            clip_from_view,
            view_from_world,
        )
    }

    pub fn ray_m_at_logical_px(
        logical_px: Vec2,
        viewport: ViewportSpec,
        proj: &Projection,
        cam_gtf: &GlobalTransform,
        cfg: &WorldGenConfig,
    ) -> Option<(Vec3, Vec3)> {
        let (lw, lh) = viewport.logical_size_f32();
        let clip_from_view = clip_from_projection(proj, viewport);
        let world_from_view = cam_gtf.to_matrix();
        let ray = viewport_ray_from_matrices(
            logical_px,
            Vec2::new(lw, lh),
            clip_from_view,
            world_from_view,
        )?;
        let scale = cfg.voxel_scale.max(0.05);
        let svo_origin = cfg.svo_origin.as_vec3();
        Some(((ray.origin - svo_origin) * scale, ray.dir))
    }

    pub fn surface_sampler<'a>(
        geology: &'a ProceduralGeology,
        edits: &'a TerrainEditLog,
        wear: &'a SurfaceWearMap,
        origin: WorldPos,
    ) -> impl Fn(Vec3) -> Option<OracleSurfaceSample> + 'a {
        move |p_m: Vec3| {
            let wp = meters_to_wp(p_m, origin);
            let s = geology.sample_surface_with_wear(wp, edits, wear);
            Some(OracleSurfaceSample {
                ground_y_m: (s.ground_y - origin.y) as f32 / (FIXED_SCALE as f32),
                water_surface_y_m: (s.water_surface_y - origin.y) as f32
                    / (FIXED_SCALE as f32),
                has_water: s.water_depth() > 0,
            })
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn pick_at_px(
        logical_px: Vec2,
        viewport: ViewportSpec,
        proj: &Projection,
        cam_gtf: &GlobalTransform,
        cfg: &WorldGenConfig,
        origin: WorldPos,
        sim: &SimWorld,
        max_dist_render: f32,
    ) -> OraclePick {
        let Some((ray_origin_m, ray_dir_m)) =
            ray_m_at_logical_px(logical_px, viewport, proj, cam_gtf, cfg)
        else {
            return OraclePick::None;
        };
        let candidates = collect_candidates(sim, origin);
        let geology = cfg.geology();
        let sampler = surface_sampler(
            &geology,
            &sim.terrain_edits,
            &sim.surface_wear,
            origin,
        );
        pick_nearest_with_surface(
            ray_origin_m,
            ray_dir_m,
            &candidates,
            max_dist_render * cfg.voxel_scale.max(0.05),
            sampler,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn intersect_pair_cylinders_at_px(
        logical_px: Vec2,
        viewport: ViewportSpec,
        proj: &Projection,
        cam_gtf: &GlobalTransform,
        cfg: &WorldGenConfig,
        origin: WorldPos,
        front_wp: WorldPos,
        back_wp: WorldPos,
    ) -> (Option<f32>, Option<f32>) {
        let Some((ray_origin_m, ray_dir_m)) =
            ray_m_at_logical_px(logical_px, viewport, proj, cam_gtf, cfg)
        else {
            return (None, None);
        };
        let t_front = ray_vs_vertical_cylinder(
            ray_origin_m,
            ray_dir_m,
            wp_to_meters(front_wp, origin),
            0.45,
            1.80,
        );
        let t_back = ray_vs_vertical_cylinder(
            ray_origin_m,
            ray_dir_m,
            wp_to_meters(back_wp, origin),
            0.45,
            1.80,
        );
        (t_front, t_back)
    }

    /// Documented marquee projection oracle: projects ground `WorldPos` of each candidate
    /// into logical viewport pixels and checks containment in `[min, max]`.
    pub fn marquee_friendly_mobiles(
        sim: &SimWorld,
        origin: &FloatingOrigin,
        cfg: &WorldGenConfig,
        marquee_a_px: Vec2,
        marquee_b_px: Vec2,
        viewport: ViewportSpec,
        proj: &Projection,
        cam_gtf: &GlobalTransform,
    ) -> Vec<GenerationSafeId> {
        let mut candidates = Vec::new();
        for i in 0..sim.entities.capacity_len() {
            let Some(id) = sim.entities.id_at(i) else {
                continue;
            };
            if sim.entities.flags[i].is_stationary()
                || sim.entities.factions[i] != FactionId(1)
            {
                continue;
            }
            let rpos = world_pos_to_render_vec3(sim.entities.positions[i], origin, cfg);
            candidates.push((to_gen_id(id), rpos));
        }
        let (lw, lh) = viewport.logical_size_f32();
        let clip_from_view = clip_from_projection(proj, viewport);
        let view_from_world = cam_gtf.to_matrix().inverse();
        project_marquee_selection(
            &candidates,
            marquee_a_px,
            marquee_b_px,
            Vec2::new(lw, lh),
            clip_from_view,
            view_from_world,
        )
    }

    /// Independent blueprint terrain/water suitability oracle derived strictly from raw
    /// `ArchetypeRegistry` footprint extents and raw `ProceduralGeology` elevation/water queries.
    #[allow(clippy::too_many_arguments)]
    pub fn blueprint_suitability(
        registry: &ArchetypeRegistry,
        geology: &ProceduralGeology,
        edits: &TerrainEditLog,
        wear: &SurfaceWearMap,
        arch_id: ArchetypeId,
        pos: WorldPos,
        snap_grid_fp: Option<i64>,
        p0_compat_mode: bool,
    ) -> Result<WorldPos, &'static str> {
        let Some(arch) = registry.archetype(arch_id) else {
            return Err("Not buildable");
        };
        let Some(spec) = arch.build_spec.as_ref() else {
            return Err("Not buildable");
        };
        let mut placed = snap_to_grid(pos, snap_grid_fp);
        let center_sample = geology.sample_surface_with_wear(placed, edits, wear);
        placed.y = center_sample.ground_y;

        let hx = arch.footprint_half_extents_fp[0].abs();
        let hz = arch.footprint_half_extents_fp[2].abs();
        let probes = [
            placed,
            WorldPos::new(placed.x - hx, placed.y, placed.z - hz),
            WorldPos::new(placed.x + hx, placed.y, placed.z - hz),
            WorldPos::new(placed.x - hx, placed.y, placed.z + hz),
            WorldPos::new(placed.x + hx, placed.y, placed.z + hz),
        ];

        let mut min_y = i64::MAX;
        let mut max_y = i64::MIN;
        for p in probes {
            let s = geology.sample_surface_with_wear(p, edits, wear);
            if s.water_depth() > 0 {
                return Err("Blocked: Water");
            }
            min_y = min_y.min(s.ground_y);
            max_y = max_y.max(s.ground_y);
        }
        if max_y - min_y > 2 * FIXED_SCALE {
            return Err("Terrain too steep");
        }
        if !p0_compat_mode {
            if arch_id == ArchetypeId::WELL || spec.requires_water_table_max_q8.is_some() {
                if center_sample.substrate == SubstrateKind::Granite
                    || center_sample.water_table_depth_q8 > 4096
                {
                    return Err("Water table too deep or granite");
                }
            }
            if let Some(min_soil) = spec.requires_min_soil_depth_q8 {
                if center_sample.soil_depth_q8 < min_soil {
                    return Err("Insufficient soil depth");
                }
            }
        }
        Ok(placed)
    }
}

// ============================================================================
// Probe Provider & Failure Helper
// ============================================================================
struct ValleySuiteProbe {
    worker_0: SimEntityId,
    tree_near: SimEntityId,
}

impl WorldProbeProvider for ValleySuiteProbe {
    fn sample_world_diagnostic(
        &self,
        world: &World,
        index: usize,
        op: &str,
        level: Option<InteractionLevel>,
        frame: u64,
    ) -> StepDiagnostic {
        let sim = &world.resource::<SimWorldRes>().0;
        let sel = world.resource::<RtsSelectionState>();
        let capture = world.resource::<PointerCaptureState>();

        let pointer_capture = capture
            .owner
            .map(|id| id.0.to_string())
            .or_else(|| Some("WORLD_3D".to_string()));

        let raycast_target = match sel.hover_pick {
            PickTarget::Entity(id) => Some(format!("Entity({}:{})", id.index, id.generation)),
            PickTarget::Terrain { pos, .. } => {
                Some(format!("Terrain({},{},{})", pos.x, pos.y, pos.z))
            }
            PickTarget::Water { pos, .. } => {
                Some(format!("Water({},{},{})", pos.x, pos.y, pos.z))
            }
            PickTarget::None => Some("None".to_string()),
        };

        let selected = sel.selected_units.iter().copied().map(to_gen_id).collect();
        let worker_task = sim
            .worker_jobs
            .get(&self.worker_0)
            .map(|j| format!("{:?}", j.task));

        let worker_inv_total: u32 = sim
            .economy
            .storage
            .get(&self.worker_0)
            .map_or(0, |inv| inv.slots.iter().map(|s| s.amount()).sum());
        let tree_remaining_yield: u32 = sim
            .economy
            .deposit_ecology
            .get(&self.tree_near)
            .map_or(0, |d| d.remaining_yields.iter().map(|&(_, amt)| amt).sum());
        let direct_squad_count = sim
            .economy
            .faction_influence
            .get(&FactionId(1))
            .map_or(0, |fi| fi.direct_squad_members.len());

        let mut extra = BTreeMap::new();
        extra.insert(
            "direct_squad_count".to_string(),
            serde_json::json!(direct_squad_count),
        );
        extra.insert(
            "worker_0_inventory".to_string(),
            serde_json::json!(worker_inv_total),
        );
        extra.insert(
            "tree_near_remaining_yield".to_string(),
            serde_json::json!(tree_remaining_yield),
        );
        extra.insert(
            "construction_sites".to_string(),
            serde_json::json!(sim.economy.construction_sites.len()),
        );

        StepDiagnostic {
            index,
            op: op.to_string(),
            level,
            frame,
            tick: sim.clock.tick,
            pointer_capture,
            raycast_target,
            selected,
            command_enqueued: sel.last_enqueued_cmd.clone(),
            worker_task,
            extra,
        }
    }

    fn sim_tick(
        &self,
        world: &World,
    ) -> u64 {
        world.resource::<SimWorldRes>().0.clock.tick
    }

    fn state_hash(
        &self,
        world: &World,
    ) -> u64 {
        world.resource::<SimWorldRes>().0.state_hash()
    }
}

fn fail_with_bundle(
    harness: &HeadlessAppHarness,
    probe: &ValleySuiteProbe,
    reason: String,
) -> ! {
    let bundle: FailureDiagnosticBundle = harness.failure_bundle(reason, probe);
    panic!("{bundle}");
}

// ============================================================================
// Fixture `econ_rts.valley_pointer_suite` (Build + In-App Reset)
// ============================================================================
#[derive(Clone, Copy, Debug)]
struct ValleyAliases {
    protagonist: SimEntityId,
    worker_0: SimEntityId,
    worker_1: SimEntityId,
    worker_2: SimEntityId,
    worker_3: SimEntityId,
    worker_4: SimEntityId,
    tree_near: SimEntityId,
    worker_front: SimEntityId,
    worker_back: SimEntityId,
    tree_behind_ridge: SimEntityId,
}

impl ValleyAliases {
    fn friendly_six(&self) -> [SimEntityId; 6] {
        [
            self.protagonist,
            self.worker_0,
            self.worker_1,
            self.worker_2,
            self.worker_3,
            self.worker_4,
        ]
    }
}

#[derive(Clone, Copy, Debug)]
struct ValleyWaypoints {
    focus_render: Vec3,
    cam_pos: Vec3,
    cam_rot: Quat,
    cam_yaw: f32,
    cam_pitch: f32,
    orbit_distance: f32,
    move_ground_wp: WorldPos,
    dry_pad_wp: WorldPos,
    possessed_pad_wp: WorldPos,
    river_water_wp: WorldPos,
}

struct ValleySuiteFixture {
    harness: HeadlessAppHarness,
    handles: EconRtsChannelHandles,
    cam_entity: Entity,
    aliases: ValleyAliases,
    waypoints: ValleyWaypoints,
    probe: ValleySuiteProbe,
}

fn spawn_recycled_timber_tree(
    sim: &mut SimWorld,
    pos: WorldPos,
) -> SimEntityId {
    let sector_id = sim
        .config
        .topology
        .sector_id_of(pos, sim.config.sector_size_fp);
    for _ in 0..2 {
        let dummy = sim.entities.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::LOOSE_STONE,
            faction: FactionId(0),
            owner: OwnerId::None,
            flags: EntityFlags::STATIONARY,
            pos,
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: (FIXED_SCALE as i32) / 3,
            sector_id,
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });
        assert!(sim.entities.despawn(dummy));
    }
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
    assert!(
        tree.generation >= 2,
        "recycled tree_near must have generation >= 2, got {}",
        tree.generation
    );
    sim.init_entity_economy_tables(tree, ArchetypeId::TIMBER_TREE);
    tree
}

fn spawn_valley_pioneer(
    sim: &mut SimWorld,
    archetype_id: ArchetypeId,
    faction: FactionId,
    pos: WorldPos,
    max_speed_units_s: i32,
    radius_units: i32,
    stance: AvatarStance,
) -> SimEntityId {
    let sector_id = sim
        .config
        .topology
        .sector_id_of(pos, sim.config.sector_size_fp);
    let id = sim.entities.spawn(EntitySpawnSpec {
        archetype_id,
        faction,
        owner: OwnerId::Faction(faction),
        flags: EntityFlags::MOBILE,
        pos,
        yaw: Bam16::ZERO,
        max_speed_units_s,
        radius_units,
        sector_id,
        control_mode: ControlMode::Autonomous,
        avatar_stance: stance,
    });
    sim.init_entity_economy_tables(id, archetype_id);
    id
}

fn populate_valley_pointer_world(
    cfg: &WorldGenConfig,
    origin: &FloatingOrigin,
) -> (SimWorld, ValleyAliases, ValleyWaypoints) {
    let geology = cfg.geology();
    let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;
    let mut sim = SimWorld::new(cfg.seed, SimConfig::default());

    let base_terrain = GeologyTerrainQuery::new(&geology, &sim.terrain_edits);
    let dry_center = find_walkable_spawn(&base_terrain, river_x_m + 14, 0);

    // Elevate a deterministic terrain ridge/mound east-northeast of dry_center so
    // `tree_behind_ridge` sits strictly behind it along the camera ray.
    let ridge_center_probe = WorldPos::new(
        dry_center.x + 12 * FIXED_SCALE,
        0,
        dry_center.z - 8 * FIXED_SCALE,
    );
    let ridge_base_y = base_terrain
        .sample_surface(ridge_center_probe)
        .map_or(dry_center.y, |s| s.ground_y);
    let ridge_center =
        WorldPos::new(ridge_center_probe.x, ridge_base_y, ridge_center_probe.z);
    sim.terrain_edits.push(TerrainEditOp::FlattenPad {
        center: ridge_center,
        half_extents_fp: [3 * FIXED_SCALE, 3 * FIXED_SCALE],
        target_y: ridge_base_y + 8 * FIXED_SCALE,
        yaw: Bam16::ZERO,
    });

    // Camera setup: shallow enough pitch (-0.48) so overlapping cylinders align cleanly along one ray
    // and well within enforce_rts_camera_clearance (-0.35 max pitch, >= 2m ground clearance).
    let focus_render = world_pos_to_render_vec3(dry_center, origin, cfg);
    let cam_yaw = 0.65f32;
    let cam_pitch = -0.48f32;
    let orbit_distance = 44.0f32;
    let (cam_pos, cam_rot) = camera_rig::orbit_pose_clamped(
        focus_render,
        orbit_distance,
        512.0,
        cam_yaw,
        cam_pitch,
    );

    let edits_snapshot = sim.terrain_edits.clone();
    let terrain = GeologyTerrainQuery::new(&geology, &edits_snapshot);
    let snap_wp = |dx_m: i64, dz_m: i64| -> WorldPos {
        let p = WorldPos::new(
            dry_center.x + dx_m * FIXED_SCALE,
            0,
            dry_center.z + dz_m * FIXED_SCALE,
        );
        let y = terrain.sample_surface(p).map_or(dry_center.y, |s| s.ground_y);
        WorldPos::new(p.x, y, p.z)
    };

    // 6 friendly mobile units (protagonist + worker_0..worker_4), exceeding DEFAULT_RETINUE_CAP = 5.
    // Spawned in tight walkable cluster with HoldAndGuard so autonomous jobs do not scatter them
    // before marquee & cap=5 checks.
    let prot_pos = snap_wp(-6, 3);
    let w0_pos = snap_wp(-1, 3);
    let w1_pos = snap_wp(-1, -2);
    let w2_pos = snap_wp(1, 3);
    let w3_pos = snap_wp(1, -2);
    let w4_pos = snap_wp(3, 3);

    let protagonist = spawn_valley_pioneer(
        &mut sim,
        ArchetypeId::PROTAGONIST,
        FactionId(1),
        prot_pos,
        6 * FIXED_SCALE as i32,
        FIXED_SCALE as i32 / 2,
        AvatarStance::HoldAndGuard,
    );
    let worker_0 = spawn_valley_pioneer(
        &mut sim,
        ArchetypeId::PIONEER,
        FactionId(1),
        w0_pos,
        (9 * FIXED_SCALE as i32) / 2,
        (45 * FIXED_SCALE as i32) / 100,
        AvatarStance::HoldAndGuard,
    );
    sim.economy
        .seed_tool_into_equipment(&sim.registry, worker_0, ItemKind::StoneAxe)
        .expect("seed StoneAxe on worker_0");
    let worker_1 = spawn_valley_pioneer(
        &mut sim,
        ArchetypeId::PIONEER,
        FactionId(1),
        w1_pos,
        (9 * FIXED_SCALE as i32) / 2,
        (45 * FIXED_SCALE as i32) / 100,
        AvatarStance::HoldAndGuard,
    );
    let worker_2 = spawn_valley_pioneer(
        &mut sim,
        ArchetypeId::PIONEER,
        FactionId(1),
        w2_pos,
        (9 * FIXED_SCALE as i32) / 2,
        (45 * FIXED_SCALE as i32) / 100,
        AvatarStance::HoldAndGuard,
    );
    let worker_3 = spawn_valley_pioneer(
        &mut sim,
        ArchetypeId::PIONEER,
        FactionId(1),
        w3_pos,
        (9 * FIXED_SCALE as i32) / 2,
        (45 * FIXED_SCALE as i32) / 100,
        AvatarStance::HoldAndGuard,
    );
    let worker_4 = spawn_valley_pioneer(
        &mut sim,
        ArchetypeId::PIONEER,
        FactionId(1),
        w4_pos,
        (9 * FIXED_SCALE as i32) / 2,
        (45 * FIXED_SCALE as i32) / 100,
        AvatarStance::HoldAndGuard,
    );

    // Recycled-generation tree_near (generation >= 2) 2.0m west (-X) of worker_0 so it never
    // occludes worker_0 from the (+X, +Z) orbit camera.
    let tree_near_pos = WorldPos::new(
        w0_pos.x - 2 * FIXED_SCALE,
        terrain
            .sample_surface(WorldPos::new(w0_pos.x - 2 * FIXED_SCALE, 0, w0_pos.z))
            .map_or(w0_pos.y, |s| s.ground_y),
        w0_pos.z,
    );
    let tree_near = spawn_recycled_timber_tree(&mut sim, tree_near_pos);

    // Overlapping worker_front / worker_back pair aligned along one camera ray, well outside
    // the 6-unit marquee box (placed in the west/north-west dry zone or south-east zone).
    let cam_pos_m = (cam_pos - cfg.svo_origin.as_vec3()) * cfg.voxel_scale;
    let front_wp = snap_wp(-8, -10);
    let front_aim_m = wp_to_meters(front_wp, origin.world_origin) + Vec3::new(0.0, 1.50, 0.0);
    let ray_dir_pair = (front_aim_m - cam_pos_m).normalize();
    let horiz_len = Vec2::new(ray_dir_pair.x, ray_dir_pair.z).length().max(1e-4);
    let t_front = (front_aim_m - cam_pos_m).length();
    let t_back = t_front + 1.55 / horiz_len;
    let back_ray_m = cam_pos_m + ray_dir_pair * t_back;
    let back_probe = meters_to_wp(back_ray_m, origin.world_origin);
    let back_ground_y = terrain
        .sample_surface(back_probe)
        .map_or(front_wp.y, |s| s.ground_y);
    let back_wp = WorldPos::new(back_probe.x, back_ground_y, back_probe.z);
    let worker_front = spawn_valley_pioneer(
        &mut sim,
        ArchetypeId::PIONEER,
        FactionId(2),
        front_wp,
        0,
        (45 * FIXED_SCALE as i32) / 100,
        AvatarStance::HoldAndGuard,
    );
    let worker_back = spawn_valley_pioneer(
        &mut sim,
        ArchetypeId::PIONEER,
        FactionId(2),
        back_wp,
        0,
        (45 * FIXED_SCALE as i32) / 100,
        AvatarStance::HoldAndGuard,
    );

    // Terrain-occluded tree_behind_ridge placed behind the +8m ridge along the camera-to-ridge ray.
    let ridge_top_m = wp_to_meters(
        WorldPos::new(ridge_center.x, ridge_base_y + 6 * FIXED_SCALE, ridge_center.z),
        origin.world_origin,
    );
    let ridge_dir = (ridge_top_m - cam_pos_m).normalize();
    let ridge_horiz = Vec2::new(ridge_dir.x, ridge_dir.z).length().max(1e-4);
    let t_ridge = (ridge_top_m - cam_pos_m).length();
    let behind_m = cam_pos_m + ridge_dir * (t_ridge + 5.0 / ridge_horiz);
    let behind_probe = meters_to_wp(behind_m, origin.world_origin);
    let behind_y = terrain
        .sample_surface(behind_probe)
        .map_or(ridge_base_y, |s| s.ground_y);
    let behind_wp = WorldPos::new(behind_probe.x, behind_y, behind_probe.z);
    let tree_behind_ridge_sector = sim
        .config
        .topology
        .sector_id_of(behind_wp, sim.config.sector_size_fp);
    let tree_behind_ridge = sim.entities.spawn(EntitySpawnSpec {
        archetype_id: ArchetypeId::TIMBER_TREE,
        faction: FactionId(0),
        owner: OwnerId::None,
        flags: EntityFlags::STATIONARY,
        pos: behind_wp,
        yaw: Bam16::ZERO,
        max_speed_units_s: 0,
        radius_units: FIXED_SCALE as i32,
        sector_id: tree_behind_ridge_sector,
        control_mode: ControlMode::Autonomous,
        avatar_stance: AvatarStance::HoldAndGuard,
    });
    sim.init_entity_economy_tables(tree_behind_ridge, ArchetypeId::TIMBER_TREE);

    // Find bare dry terrain move target, dry valid Stockpile pad, possessed Stockpile pad, and river water cell.
    let move_ground_wp = snap_wp(4, -4);
    let dry_pad_wp = snap_wp(8, 5);
    let possessed_pad_wp = snap_wp(-6, -3);

    let mut river_water_wp = None;
    for dz in -8..=8i64 {
        for dx in -6..=6i64 {
            let p = WorldPos::from_whole_meters(river_x_m + dx, 0, dz);
            if let Some(s) = terrain.sample_surface(p) {
                if s.water_depth() > FIXED_SCALE / 2 {
                    river_water_wp = Some(WorldPos::new(p.x, s.water_surface_y, p.z));
                    break;
                }
            }
        }
        if river_water_wp.is_some() {
            break;
        }
    }
    let river_water_wp = river_water_wp.expect("expected river water cell in valley");

    let aliases = ValleyAliases {
        protagonist,
        worker_0,
        worker_1,
        worker_2,
        worker_3,
        worker_4,
        tree_near,
        worker_front,
        worker_back,
        tree_behind_ridge,
    };
    let waypoints = ValleyWaypoints {
        focus_render,
        cam_pos,
        cam_rot,
        cam_yaw,
        cam_pitch,
        orbit_distance,
        move_ground_wp,
        dry_pad_wp,
        possessed_pad_wp,
        river_water_wp,
    };
    (sim, aliases, waypoints)
}

fn bind_valley_aliases(
    harness: &mut HeadlessAppHarness,
    aliases: &ValleyAliases,
) {
    harness
        .aliases
        .bind_domain("protagonist", to_gen_id(aliases.protagonist))
        .expect("bind protagonist");
    harness
        .aliases
        .bind_domain("worker_0", to_gen_id(aliases.worker_0))
        .expect("bind worker_0");
    harness
        .aliases
        .bind_domain("worker_1", to_gen_id(aliases.worker_1))
        .expect("bind worker_1");
    harness
        .aliases
        .bind_domain("worker_2", to_gen_id(aliases.worker_2))
        .expect("bind worker_2");
    harness
        .aliases
        .bind_domain("worker_3", to_gen_id(aliases.worker_3))
        .expect("bind worker_3");
    harness
        .aliases
        .bind_domain("worker_4", to_gen_id(aliases.worker_4))
        .expect("bind worker_4");
    harness
        .aliases
        .bind_domain("tree_near", to_gen_id(aliases.tree_near))
        .expect("bind tree_near");
    harness
        .aliases
        .bind_domain("worker_front", to_gen_id(aliases.worker_front))
        .expect("bind worker_front");
    harness
        .aliases
        .bind_domain("worker_back", to_gen_id(aliases.worker_back))
        .expect("bind worker_back");
    harness
        .aliases
        .bind_domain("tree_behind_ridge", to_gen_id(aliases.tree_behind_ridge))
        .expect("bind tree_behind_ridge");
}

fn make_scenario_descriptor(
    id: &str,
    viewport: ViewportSpec,
) -> ScenarioDescriptor {
    ScenarioDescriptor {
        id: id.to_string(),
        app: "econ-rts".to_string(),
        fixture: "econ_rts.valley_pointer_suite".to_string(),
        seed: SCENARIO_SEED,
        viewport,
        required_capabilities: vec!["in_process".to_string()],
        diagnostic_channels: vec![
            DiagnosticChannel::InputCapture,
            DiagnosticChannel::Raycast,
            DiagnosticChannel::Selection,
            DiagnosticChannel::Commands,
            DiagnosticChannel::WorkerTask,
            DiagnosticChannel::Inventory,
        ],
    }
}

fn default_world_gen_config() -> WorldGenConfig {
    WorldGenConfig {
        seed: SCENARIO_SEED,
        mode: WorldMapMode::OpenWorld {
            region_size: 32,
            active_radius_regions: 2,
        },
        voxel_scale: DEFAULT_SURFACE_VOXEL_SCALE_M,
        svo_origin: IVec3::new(128, 4, 128),
        world_origin: WorldPos::ZERO,
        ..Default::default()
    }
}

fn build_valley_pointer_suite(
    scenario_id: &str,
    dpr: f32,
) -> ValleySuiteFixture {
    let viewport = ViewportSpec::new(VIEWPORT_W, VIEWPORT_H, dpr);
    let scenario = make_scenario_descriptor(scenario_id, viewport);

    let mut app = App::new();
    app.add_plugins(HeadlessCorePlugins {
        viewport,
        fixed_frame_dt: Duration::from_millis(50),
    });
    let (channels, handles) = EconRtsChannels::new_headless();
    configure_econ_rts_core(&mut app, channels, false);

    let cfg = default_world_gen_config();
    let origin = FloatingOrigin {
        world_origin: cfg.world_origin,
    };
    let (sim, aliases, waypoints) = populate_valley_pointer_world(&cfg, &origin);

    {
        let mut vw = app.world_mut().resource_mut::<VoxelWorld>();
        let mut pager = RegionPager::default();
        let svo = cfg.svo_origin.as_vec3();
        let focus_world = Vec2::new(
            (waypoints.focus_render.x - svo.x) * cfg.voxel_scale,
            (waypoints.focus_render.z - svo.z) * cfg.voxel_scale,
        );
        pager.stream_around_focus_with_edits(
            &mut vw,
            &cfg,
            focus_world,
            16,
            &sim.terrain_edits,
        );
        *app.world_mut().resource_mut::<RegionPager>() = pager;
    }

    app.insert_resource(cfg);
    app.insert_resource(origin);
    app.insert_resource(SimWorldRes(sim));
    // Run 1 paused boot frame so CameraUpdateSystems, TransformSystems, and overlays settle at tick=0,
    // matching `reset_valley_pointer_suite` bit-identically regardless of Bevy's frame-0 Time delta.
    app.world_mut().resource_mut::<SimControl>().paused = true;
    {
        let mut rig = app.world_mut().resource_mut::<CameraRigSettings>();
        rig.mode = CameraModeKind::OrbitFocus;
        rig.orbit_allow_rmb = false;
        rig.orbit_allow_mmb = true;
        rig.orbit_target = waypoints.focus_render;
        rig.orbit_distance = waypoints.orbit_distance;
        rig.follow_target = waypoints.focus_render;
        rig.follow_distance = 6.0;
        rig.first_person = false;
        rig.protagonist_anchored = true;
    }
    let cam_entity = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            CameraPose {
                yaw: waypoints.cam_yaw,
                pitch: waypoints.cam_pitch,
            },
            Transform::from_translation(waypoints.cam_pos).with_rotation(waypoints.cam_rot),
        ))
        .id();

    // Boot frame: settle CameraUpdateSystems, TransformSystems::Propagate, project_rts_overlays, push_rts_snapshot.
    app.update();
    app.world_mut().resource_mut::<SimControl>().paused = false;

    let initial_hash = app.world().resource::<SimWorldRes>().0.state_hash();
    let mut harness = HeadlessAppHarness::new(app, scenario, initial_hash);
    bind_valley_aliases(&mut harness, &aliases);

    let probe = ValleySuiteProbe {
        worker_0: aliases.worker_0,
        tree_near: aliases.tree_near,
    };

    ValleySuiteFixture {
        harness,
        handles,
        cam_entity,
        aliases,
        waypoints,
        probe,
    }
}

/// Reset an existing `ValleySuiteFixture` in place (same `App` + `HeadlessAppHarness`)
/// so `A-B-A` and 5-ordering shuffle proofs verify zero cross-run state bleed.
fn reset_valley_pointer_suite(
    fx: &mut ValleySuiteFixture,
    scenario_id: &str,
    dpr: f32,
) {
    let viewport = ViewportSpec::new(VIEWPORT_W, VIEWPORT_H, dpr);
    fx.harness
        .set_viewport(viewport)
        .expect("reset PrimaryWindow viewport");

    let cfg = default_world_gen_config();
    let origin = FloatingOrigin {
        world_origin: cfg.world_origin,
    };
    let (sim, aliases, waypoints) = populate_valley_pointer_world(&cfg, &origin);

    {
        let world = fx.harness.app.world_mut();

        // Drain any stale UI commands and reset UI channels.
        {
            let ui_cmds = world.resource::<UiCommands<RtsUiCmd>>();
            let _ = ui_cmds.drain();
        }
        world
            .resource::<UiState<RtsSnapshot>>()
            .set(RtsSnapshot::default());
        world
            .resource::<UiState<ProjectedOverlayState>>()
            .set(ProjectedOverlayState::default());

        // Reset VoxelWorld & RegionPager.
        let mut vw = VoxelWorld::new(8);
        let mut pager = RegionPager::default();
        let svo = cfg.svo_origin.as_vec3();
        let focus_world = Vec2::new(
            (waypoints.focus_render.x - svo.x) * cfg.voxel_scale,
            (waypoints.focus_render.z - svo.z) * cfg.voxel_scale,
        );
        pager.stream_around_focus_with_edits(
            &mut vw,
            &cfg,
            focus_world,
            16,
            &sim.terrain_edits,
        );
        *world.resource_mut::<VoxelWorld>() = vw;
        *world.resource_mut::<RegionPager>() = pager;

        // Reset simulation & presentation state.
        *world.resource_mut::<WorldGenConfig>() = cfg;
        *world.resource_mut::<FloatingOrigin>() = origin;
        *world.resource_mut::<SimWorldRes>() = SimWorldRes(sim);
        *world.resource_mut::<SimControl>() = SimControl {
            active: true,
            paused: true,
            speed_multiplier: 1.0,
            step_once_requested: false,
            pause_at_tick: None,
            accumulator_secs: 0.0,
        };
        *world.resource_mut::<SimVisualInterpolation>() = SimVisualInterpolation::default();
        *world.resource_mut::<SimTelemetry>() = SimTelemetry::default();
        *world.resource_mut::<RtsSelectionState>() = RtsSelectionState::default();
        *world.resource_mut::<SelectedSimEntities>() = SelectedSimEntities::default();
        *world.resource_mut::<BlueprintGhostPreview>() = BlueprintGhostPreview::default();
        *world.resource_mut::<DiagramDrawBuffer>() = DiagramDrawBuffer::default();

        // Reset camera rig & Camera3d transform/pose.
        {
            let mut rig = world.resource_mut::<CameraRigSettings>();
            rig.mode = CameraModeKind::OrbitFocus;
            rig.orbit_allow_rmb = false;
            rig.orbit_allow_mmb = true;
            rig.orbit_target = waypoints.focus_render;
            rig.orbit_distance = waypoints.orbit_distance;
            rig.follow_target = waypoints.focus_render;
            rig.follow_distance = 6.0;
            rig.first_person = false;
            rig.protagonist_anchored = true;
        }
        if let Some(mut tf) = world.get_mut::<Transform>(fx.cam_entity) {
            tf.translation = waypoints.cam_pos;
            tf.rotation = waypoints.cam_rot;
        }
        if let Some(mut pose) = world.get_mut::<CameraPose>(fx.cam_entity) {
            pose.yaw = waypoints.cam_yaw;
            pose.pitch = waypoints.cam_pitch;
        }

        // Reset kernel-input & raw Bevy input resources/messages.
        *world.resource_mut::<UiInputGate>() = UiInputGate::default();
        *world.resource_mut::<PointerCaptureState>() = PointerCaptureState::default();
        *world.resource_mut::<ActionState<EconRtsAction>>() = ActionState::default();
        *world.resource_mut::<ActionState<GlobalAction>>() = ActionState::default();
        *world.resource_mut::<AxisState>() = AxisState::default();
        world
            .resource_mut::<ActiveProfile<EconRtsAction>>()
            .set_static(&PROFILE_STRATEGIC_RTS);
        world.resource_mut::<ButtonInput<MouseButton>>().reset_all();
        world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
        world.resource_mut::<Messages<CursorMoved>>().clear();
        world.resource_mut::<Messages<MouseButtonInput>>().clear();
        world.resource_mut::<Messages<MouseWheel>>().clear();
        world.resource_mut::<Messages<KeyboardInput>>().clear();
    }

    // Boot frame to settle CameraUpdateSystems, TransformSystems, and overlays at tick=0.
    fx.harness.app.update();
    fx.harness.app.world_mut().resource_mut::<SimControl>().paused = false;

    let initial_hash = fx.harness.app.world().resource::<SimWorldRes>().0.state_hash();
    let scenario = make_scenario_descriptor(scenario_id, viewport);
    fx.harness.reset_harness_recording(scenario, initial_hash);
    bind_valley_aliases(&mut fx.harness, &aliases);
    fx.aliases = aliases;
    fx.waypoints = waypoints;
    fx.probe = ValleySuiteProbe {
        worker_0: aliases.worker_0,
        tree_near: aliases.tree_near,
    };
}

// ============================================================================
// Camera / Projection Helpers
// ============================================================================
fn live_camera_params(fx: &ValleySuiteFixture) -> (ViewportSpec, Projection, GlobalTransform) {
    let world = fx.harness.app.world();
    let proj = world
        .get::<Projection>(fx.cam_entity)
        .expect("Camera3d Projection")
        .clone();
    let gtf = *world
        .get::<GlobalTransform>(fx.cam_entity)
        .expect("Camera3d GlobalTransform");
    (fx.harness.scenario.viewport, proj, gtf)
}

fn live_entity_aim_render(
    fx: &ValleySuiteFixture,
    id: SimEntityId,
    height_offset_m: f32,
) -> Vec3 {
    let world = fx.harness.app.world();
    let sim = &world.resource::<SimWorldRes>().0;
    let origin = world.resource::<FloatingOrigin>();
    let cfg = world.resource::<WorldGenConfig>();
    let wp = sim.entity_position(id).expect("live entity position");
    world_pos_to_render_vec3(wp, origin, cfg)
        + Vec3::new(0.0, height_offset_m / cfg.voxel_scale, 0.0)
}

fn assert_in_viewport(
    px: Vec2,
    vp: ViewportSpec,
    label: &str,
) {
    let (lw, lh) = vp.logical_size_f32();
    assert!(
        px.x >= 4.0 && px.x <= lw - 4.0 && px.y >= 4.0 && px.y <= lh - 4.0,
        "{label} projected outside viewport ({lw}x{lh}): {px:?}"
    );
}

// ============================================================================
// Worked Flow A — Modular Step Implementations
// ============================================================================

/// Step 1 — Ready Barrier: `camera_revision >= 1`, DPR/window checks, deterministic `state_hash`,
/// `DirectSquad` == 0, `retinue_cap == 5`.
fn step1_ready_barrier(fx: &ValleySuiteFixture) -> u64 {
    let world = fx.harness.app.world();
    let vp = fx.harness.scenario.viewport;
    let (exp_pw, exp_ph) = vp.physical_size();

    let mut wq = fx.harness.app.world().try_query_filtered::<&Window, With<PrimaryWindow>>();
    if let Some(mut q) = wq {
        let win = q.single(world).expect("PrimaryWindow");
        assert_eq!(win.physical_size(), UVec2::new(exp_pw, exp_ph));
        assert!((win.scale_factor() - vp.dpr).abs() < 1e-5);
        assert!((win.width() - vp.logical_width as f32).abs() < 1e-3);
        assert!((win.height() - vp.logical_height as f32).abs() < 1e-3);
    }

    let cam = world.get::<Camera>(fx.cam_entity).expect("Camera");
    let target_info = cam
        .computed
        .target_info
        .as_ref()
        .expect("Camera target_info populated");
    assert_eq!(target_info.physical_size, UVec2::new(exp_pw, exp_ph));
    assert!((target_info.scale_factor - vp.dpr).abs() < 1e-5);

    let ov = fx.handles.overlays.snapshot();
    assert!(
        ov.camera_revision >= 1,
        "ready barrier requires camera_revision >= 1, got {}",
        ov.camera_revision
    );

    let sim = &world.resource::<SimWorldRes>().0;
    let sel = world.resource::<RtsSelectionState>();
    let snap = fx.handles.state.snapshot();
    assert_eq!(sel.influence_retinue_cap, DEFAULT_RETINUE_CAP);
    assert_eq!(DEFAULT_RETINUE_CAP, 5);
    assert_eq!(snap.retinue_cap, 5);
    assert_eq!(snap.retinue_used, 0);
    let ds_count = sim
        .economy
        .faction_influence
        .get(&FactionId(1))
        .map_or(0, |fi| fi.direct_squad_members.len());
    assert_eq!(ds_count, 0, "DirectSquad must start empty");
    assert!(sel.selected_units.is_empty());
    assert!(sel.placement_archetype.is_none());

    sim.state_hash()
}

/// Step 2 — UI Click-Through Negative Check:
/// `UiInputGate.pointer_over_ui = true` -> real `LMB` click at projected `worker_0` ->
/// assert `selected_units.is_empty()` and `PointerCaptureState` respected; clear afterward.
fn step2_ui_click_through_negative(fx: &mut ValleySuiteFixture) {
    let (vp, proj, cam_gtf) = live_camera_params(fx);
    let w0_aim = live_entity_aim_render(fx, fx.aliases.worker_0, 0.90);
    let w0_px = cpu_oracle::project_render_point(w0_aim, vp, &proj, &cam_gtf)
        .expect("oracle projects worker_0");
    assert_in_viewport(w0_px, vp, "worker_0");

    fx.harness
        .app
        .world_mut()
        .resource_mut::<UiInputGate>()
        .pointer_over_ui = true;

    let step = InteractionStep::Click {
        level: InteractionLevel::PhysicalInput,
        target: TargetRef::ViewportPx([w0_px.x, w0_px.y]),
        button: MouseButtonKind::Left,
        shift: false,
    };
    step.validate().expect("valid click step");
    let tick = fx.probe.sim_tick(fx.harness.app.world());
    let ack = fx
        .harness
        .click_viewport(w0_px, MouseButtonKind::Left, tick)
        .expect("click_viewport under UI gate");
    fx.harness.record_step(step, Some(ack), &fx.probe);

    {
        let world = fx.harness.app.world();
        let sel = world.resource::<RtsSelectionState>();
        let capture = world.resource::<PointerCaptureState>();
        if !sel.selected_units.is_empty() {
            fail_with_bundle(
                &fx.harness,
                &fx.probe,
                format!(
                    "Step 2 UI click-through leaked selection: {:?}",
                    sel.selected_units
                ),
            );
        }
        assert!(
            !capture.is_owned_by(econ_rts::interaction::RTS_MARQUEE),
            "RTS_MARQUEE must not acquire capture while pointer_over_ui=true"
        );
        assert_eq!(
            sel.hover_pick,
            PickTarget::None,
            "hover_pick must remain None while pointer_over_ui=true"
        );
        assert!(sel.marquee_start.is_none());
    }

    fx.harness
        .app
        .world_mut()
        .resource_mut::<UiInputGate>()
        .pointer_over_ui = false;
}

/// Step 3 — Nearest-Occluder & Terrain Occlusion Selection:
/// - LMB click on shared ray of `worker_front` & `worker_back` -> `selected_units == vec![worker_front]`
/// - LMB click on projected `tree_behind_ridge` -> terrain occludes (`t_terrain < t_tree`),
///   `tree_behind_ridge` is NOT selected.
fn step3_overlap_and_terrain_occlusion(fx: &mut ValleySuiteFixture) {
    let (vp, proj, cam_gtf) = live_camera_params(fx);

    // 3a. Overlapping worker_front / worker_back along one camera ray.
    let front_aim = live_entity_aim_render(fx, fx.aliases.worker_front, 1.50);
    let shared_px = cpu_oracle::project_render_point(front_aim, vp, &proj, &cam_gtf)
        .expect("oracle projects worker_front");
    assert_in_viewport(shared_px, vp, "worker_front/back shared ray");

    {
        let world = fx.harness.app.world();
        let sim = &world.resource::<SimWorldRes>().0;
        let origin = world.resource::<FloatingOrigin>().world_origin;
        let cfg = world.resource::<WorldGenConfig>();
        let front_wp = sim.entity_position(fx.aliases.worker_front).unwrap();
        let back_wp = sim.entity_position(fx.aliases.worker_back).unwrap();
        let (t_front, t_back) = cpu_oracle::intersect_pair_cylinders_at_px(
            shared_px, vp, &proj, &cam_gtf, cfg, origin, front_wp, back_wp,
        );
        let tf = t_front.expect("oracle ray must intersect worker_front cylinder");
        let tb = t_back.expect("oracle ray must intersect worker_back cylinder");
        assert!(
            tf < tb,
            "worker_front must be strictly nearer than worker_back: t_front={tf}, t_back={tb}"
        );
        let winner = cpu_oracle::pick_at_px(
            shared_px, vp, &proj, &cam_gtf, cfg, origin, sim, 512.0,
        );
        assert_eq!(
            winner.entity_id(),
            Some(to_gen_id(fx.aliases.worker_front)),
            "independent oracle must pick worker_front, got {winner:?}"
        );
    }

    let step_overlap = InteractionStep::Click {
        level: InteractionLevel::PhysicalInput,
        target: TargetRef::ViewportPx([shared_px.x, shared_px.y]),
        button: MouseButtonKind::Left,
        shift: false,
    };
    let tick = fx.probe.sim_tick(fx.harness.app.world());
    let ack_overlap = fx
        .harness
        .click_viewport(shared_px, MouseButtonKind::Left, tick)
        .expect("click worker_front/back shared pixel");
    fx.harness
        .record_step(step_overlap, Some(ack_overlap), &fx.probe);

    {
        let sel = fx.harness.app.world().resource::<RtsSelectionState>();
        if sel.selected_units != vec![fx.aliases.worker_front] {
            fail_with_bundle(
                &fx.harness,
                &fx.probe,
                format!(
                    "Step 3a expected exact [worker_front ({:?})], got {:?}",
                    fx.aliases.worker_front, sel.selected_units
                ),
            );
        }
    }

    // 3b. Terrain-occluded tree_behind_ridge.
    let ridge_tree_aim = live_entity_aim_render(fx, fx.aliases.tree_behind_ridge, 2.00);
    let ridge_tree_px = cpu_oracle::project_render_point(ridge_tree_aim, vp, &proj, &cam_gtf)
        .expect("oracle projects tree_behind_ridge");
    assert_in_viewport(ridge_tree_px, vp, "tree_behind_ridge");

    {
        let world = fx.harness.app.world();
        let sim = &world.resource::<SimWorldRes>().0;
        let origin = world.resource::<FloatingOrigin>().world_origin;
        let cfg = world.resource::<WorldGenConfig>();
        let oracle_pick = cpu_oracle::pick_at_px(
            ridge_tree_px,
            vp,
            &proj,
            &cam_gtf,
            cfg,
            origin,
            sim,
            512.0,
        );
        match oracle_pick {
            OraclePick::Terrain { t_m, .. } => {
                let (ray_o, ray_d) = cpu_oracle::ray_m_at_logical_px(
                    ridge_tree_px,
                    vp,
                    &proj,
                    &cam_gtf,
                    cfg,
                )
                .unwrap();
                let tree_dist_m =
                    (wp_to_meters(sim.entity_position(fx.aliases.tree_behind_ridge).unwrap(), origin)
                        - ray_o)
                        .dot(ray_d);
                assert!(
                    t_m < tree_dist_m,
                    "oracle terrain hit t={t_m} must be strictly closer than tree t={tree_dist_m}"
                );
            }
            other => panic!("expected OraclePick::Terrain occlusion, got {other:?}"),
        }
    }

    let step_occl = InteractionStep::Click {
        level: InteractionLevel::PhysicalInput,
        target: TargetRef::ViewportPx([ridge_tree_px.x, ridge_tree_px.y]),
        button: MouseButtonKind::Left,
        shift: false,
    };
    let tick = fx.probe.sim_tick(fx.harness.app.world());
    let ack_occl = fx
        .harness
        .click_viewport(ridge_tree_px, MouseButtonKind::Left, tick)
        .expect("click terrain-occluded tree_behind_ridge");
    fx.harness.record_step(step_occl, Some(ack_occl), &fx.probe);

    {
        let sel = fx.harness.app.world().resource::<RtsSelectionState>();
        assert!(
            !sel.selected_units.contains(&fx.aliases.tree_behind_ridge),
            "terrain-occluded tree_behind_ridge must not be selected"
        );
        assert!(
            sel.selected_units.is_empty(),
            "clicking occluding terrain without Shift must clear selection, got {:?}",
            sel.selected_units
        );
        assert!(
            matches!(sel.hover_pick, PickTarget::Terrain { .. }),
            "hover_pick must hit terrain ridge rather than tree_behind_ridge, got {:?}",
            sel.hover_pick
        );
    }
}

/// Step 4 — Marquee Projection & `DirectSquad` Cap=5 Saturation:
/// - Real LMB drag marquee across all 6 friendly mobiles -> `selected_units.len() == 6`
/// - Real RMB click on bare dry terrain -> advance `<= 1` sim tick ->
///   assert `MoveUnits` enqueued, exactly 5 units enter `DirectSquad`, 6th stays `Autonomous`
///   with `move_targets == None`.
fn step4_marquee_and_cap5_saturation(fx: &mut ValleySuiteFixture) {
    let (vp, proj, cam_gtf) = live_camera_params(fx);

    let (min_px, max_px) = {
        let world = fx.harness.app.world();
        let sim = &world.resource::<SimWorldRes>().0;
        let origin = world.resource::<FloatingOrigin>();
        let cfg = world.resource::<WorldGenConfig>();

        let mut min_p = Vec2::splat(f32::INFINITY);
        let mut max_p = Vec2::splat(f32::NEG_INFINITY);
        for id in fx.aliases.friendly_six() {
            let wp = sim.entity_position(id).unwrap();
            let rpos = world_pos_to_render_vec3(wp, origin, cfg);
            let px = cpu_oracle::project_render_point(rpos, vp, &proj, &cam_gtf)
                .expect("project friendly unit base");
            min_p = min_p.min(px);
            max_p = max_p.max(px);
        }
        let min_box = min_p - Vec2::splat(16.0);
        let max_box = max_p + Vec2::splat(16.0);
        assert!(min_box.distance(max_box) > MARQUEE_DRAG_THRESHOLD_PX);
        assert_in_viewport(min_box, vp, "marquee min");
        assert_in_viewport(max_box, vp, "marquee max");

        let oracle_selected: BTreeSet<_> = cpu_oracle::marquee_friendly_mobiles(
            sim, origin, cfg, min_box, max_box, vp, &proj, &cam_gtf,
        )
        .into_iter()
        .collect();
        let expected_six: BTreeSet<_> = fx
            .aliases
            .friendly_six()
            .into_iter()
            .map(to_gen_id)
            .collect();
        assert_eq!(
            oracle_selected, expected_six,
            "oracle marquee projection must match exact 6 friendly mobiles"
        );
        (min_box, max_box)
    };

    let drag_step = InteractionStep::Drag {
        level: InteractionLevel::PhysicalInput,
        from: TargetRef::ViewportPx([min_px.x, min_px.y]),
        to: TargetRef::ViewportPx([max_px.x, max_px.y]),
        button: MouseButtonKind::Left,
        steps: 4,
        shift: false,
    };
    let tick = fx.probe.sim_tick(fx.harness.app.world());
    let drag_ack = fx
        .harness
        .drag_viewport(min_px, max_px, MouseButtonKind::Left, 4, tick)
        .expect("marquee drag");
    fx.harness
        .record_step(drag_step, Some(drag_ack), &fx.probe);

    {
        let sel = fx.harness.app.world().resource::<RtsSelectionState>();
        let got: BTreeSet<_> = sel.selected_units.iter().copied().collect();
        let expected: BTreeSet<_> = fx.aliases.friendly_six().into_iter().collect();
        if got != expected || sel.selected_units.len() != 6 {
            fail_with_bundle(
                &fx.harness,
                &fx.probe,
                format!(
                    "Step 4 marquee expected 6 friendly mobiles, got len={} {:?}",
                    sel.selected_units.len(),
                    sel.selected_units
                ),
            );
        }
    }

    // Real RMB click on bare dry terrain.
    let (vp, proj, cam_gtf) = live_camera_params(fx);
    let move_px = {
        let world = fx.harness.app.world();
        let sim = &world.resource::<SimWorldRes>().0;
        let origin = world.resource::<FloatingOrigin>();
        let cfg = world.resource::<WorldGenConfig>();
        let rpos = world_pos_to_render_vec3(fx.waypoints.move_ground_wp, origin, cfg);
        let px = cpu_oracle::project_render_point(rpos, vp, &proj, &cam_gtf)
            .expect("project bare dry terrain");
        assert_in_viewport(px, vp, "move_ground_wp");
        let pick = cpu_oracle::pick_at_px(
            px,
            vp,
            &proj,
            &cam_gtf,
            cfg,
            origin.world_origin,
            sim,
            512.0,
        );
        assert!(
            matches!(pick, OraclePick::Terrain { .. }),
            "oracle move target must be bare dry terrain, got {pick:?}"
        );
        px
    };

    // Pause briefly only to verify <= 1 sim tick step explicitly & inspect pending MoveUnits if desired,
    // OR drive directly on live schedule: here we emit raw RMB press+release on live schedule and assert
    // MoveUnits enqueued + applied within <= 1 sim tick of press!
    let tick_before_rmb = fx.probe.sim_tick(fx.harness.app.world());
    fx.harness.move_cursor(move_px).expect("move cursor to dry ground");
    fx.harness
        .mouse_button(MouseButtonKind::Right, bevy::input::ButtonState::Pressed)
        .expect("RMB press");
    fx.harness.app.update();
    let tick_after_press = fx.probe.sim_tick(fx.harness.app.world());
    assert!(
        tick_after_press - tick_before_rmb <= 1,
        "RMB press must advance <= 1 sim tick"
    );

    // Finish the click by releasing RMB on the next frame.
    fx.harness
        .mouse_button(MouseButtonKind::Right, bevy::input::ButtonState::Released)
        .expect("RMB release");
    fx.harness.app.update();

    let rmb_step = InteractionStep::Click {
        level: InteractionLevel::PhysicalInput,
        target: TargetRef::ViewportPx([move_px.x, move_px.y]),
        button: MouseButtonKind::Right,
        shift: false,
    };
    fx.harness.record_step(rmb_step, None, &fx.probe);

    {
        let world = fx.harness.app.world();
        let sel = world.resource::<RtsSelectionState>();
        let sim = &world.resource::<SimWorldRes>().0;
        assert_eq!(
            sel.last_enqueued_cmd.as_deref(),
            Some("MoveUnits"),
            "expected MoveUnits enqueued on bare dry terrain RMB"
        );
        let ds_members = &sim.economy.faction_influence[&FactionId(1)].direct_squad_members;
        assert_eq!(
            ds_members.len(),
            DEFAULT_RETINUE_CAP,
            "expected exactly 5 units in DirectSquad, got {ds_members:?}"
        );

        let mut direct_count = 0usize;
        let mut auto_count = 0usize;
        for id in fx.aliases.friendly_six() {
            let slot = sim.entities.slot_of(id).unwrap();
            match sim.entities.control_modes[slot] {
                ControlMode::DirectSquad => {
                    direct_count += 1;
                    assert!(
                        sim.entities.move_targets[slot].is_some(),
                        "DirectSquad unit {id:?} should have active move_target"
                    );
                }
                ControlMode::Autonomous => {
                    auto_count += 1;
                    assert_eq!(
                        sim.entities.move_targets[slot], None,
                        "6th overflow unit {id:?} must remain Autonomous with move_targets == None"
                    );
                }
                other => panic!("unexpected ControlMode {other:?} for {id:?}"),
            }
        }
        assert_eq!(direct_count, 5);
        assert_eq!(auto_count, 1);
        assert_eq!(
            sim.entities.control_modes[sim.entities.slot_of(fx.aliases.worker_0).unwrap()],
            ControlMode::DirectSquad,
            "worker_0 must be in DirectSquad entering Step 5"
        );
    }
}

/// Step 5 — Entity `ContextualOrder` + Real Economic Progress:
/// - LMB click selects `worker_0` (currently in `DirectSquad`)
/// - RMB click on `tree_near` (`generation >= 2`) -> `<= 1` sim tick ->
///   assert `ContextualOrder` carries exact `(index, generation)`, `worker_0` returns to `Autonomous`,
///   and leaves `DirectSquad`.
/// - Bounded `wait_until` up to `max_ticks: 40` (`0` sleeps) -> assert real economic progress.
fn step5_contextual_order_and_harvest_progress(fx: &mut ValleySuiteFixture) {
    // 5a. LMB click to select worker_0 at its live position.
    let (vp, proj, cam_gtf) = live_camera_params(fx);
    let w0_aim = live_entity_aim_render(fx, fx.aliases.worker_0, 0.90);
    let w0_px = cpu_oracle::project_render_point(w0_aim, vp, &proj, &cam_gtf)
        .expect("project live worker_0");
    assert_in_viewport(w0_px, vp, "live worker_0");
    {
        let world = fx.harness.app.world();
        let sim = &world.resource::<SimWorldRes>().0;
        let origin = world.resource::<FloatingOrigin>().world_origin;
        let cfg = world.resource::<WorldGenConfig>();
        let pick = cpu_oracle::pick_at_px(w0_px, vp, &proj, &cam_gtf, cfg, origin, sim, 512.0);
        assert_eq!(
            pick.entity_id(),
            Some(to_gen_id(fx.aliases.worker_0)),
            "oracle must pick live worker_0, got {pick:?}"
        );
    }

    let sel_step = InteractionStep::Click {
        level: InteractionLevel::SemanticInput,
        target: TargetRef::Alias("worker_0".to_string()),
        button: MouseButtonKind::Left,
        shift: false,
    };
    let tick = fx.probe.sim_tick(fx.harness.app.world());
    let sel_ack = fx
        .harness
        .click_viewport(w0_px, MouseButtonKind::Left, tick)
        .expect("LMB select worker_0");
    fx.harness.record_step(sel_step, Some(sel_ack), &fx.probe);
    assert_eq!(
        fx.harness
            .app
            .world()
            .resource::<RtsSelectionState>()
            .selected_units,
        vec![fx.aliases.worker_0]
    );

    // 5b. RMB click on tree_near (generation >= 2).
    let (vp, proj, cam_gtf) = live_camera_params(fx);
    let tree_aim = live_entity_aim_render(fx, fx.aliases.tree_near, 2.00);
    let tree_px = cpu_oracle::project_render_point(tree_aim, vp, &proj, &cam_gtf)
        .expect("project tree_near");
    assert_in_viewport(tree_px, vp, "tree_near");
    {
        let world = fx.harness.app.world();
        let sim = &world.resource::<SimWorldRes>().0;
        let origin = world.resource::<FloatingOrigin>().world_origin;
        let cfg = world.resource::<WorldGenConfig>();
        let pick =
            cpu_oracle::pick_at_px(tree_px, vp, &proj, &cam_gtf, cfg, origin, sim, 512.0);
        assert_eq!(
            pick.entity_id(),
            Some(to_gen_id(fx.aliases.tree_near)),
            "oracle must pick tree_near, got {pick:?}"
        );
    }

    let initial_tree_yield: u32 = fx
        .harness
        .app
        .world()
        .resource::<SimWorldRes>()
        .0
        .economy
        .deposit_ecology
        .get(&fx.aliases.tree_near)
        .map_or(0, |d| d.remaining_yields.iter().map(|&(_, amt)| amt).sum());

    let tick_before = fx.probe.sim_tick(fx.harness.app.world());
    fx.harness.move_cursor(tree_px).expect("move to tree_near");
    fx.harness
        .mouse_button(MouseButtonKind::Right, bevy::input::ButtonState::Pressed)
        .expect("RMB press tree_near");
    fx.harness.app.update();
    let tick_after = fx.probe.sim_tick(fx.harness.app.world());
    assert!(
        tick_after - tick_before <= 1,
        "ContextualOrder press must advance <= 1 sim tick"
    );

    fx.harness
        .mouse_button(MouseButtonKind::Right, bevy::input::ButtonState::Released)
        .expect("RMB release tree_near");
    fx.harness.app.update();

    let order_step = InteractionStep::Click {
        level: InteractionLevel::SemanticInput,
        target: TargetRef::Alias("tree_near".to_string()),
        button: MouseButtonKind::Right,
        shift: false,
    };
    fx.harness.record_step(order_step, None, &fx.probe);

    {
        let world = fx.harness.app.world();
        let sel = world.resource::<RtsSelectionState>();
        let sim = &world.resource::<SimWorldRes>().0;
        assert_eq!(sel.last_enqueued_cmd.as_deref(), Some("ContextualOrder"));

        let task = sim.worker_jobs.get(&fx.aliases.worker_0).map(|j| j.task);
        match task {
            Some(WorkerTask::HarvestingNode { node_id, .. })
                if node_id == fx.aliases.tree_near && node_id.generation >= 2 => {}
            other => fail_with_bundle(
                &fx.harness,
                &fx.probe,
                format!(
                    "Step 5 expected HarvestingNode targeting recycled {:?}, got {other:?}",
                    fx.aliases.tree_near
                ),
            ),
        }

        let w0_slot = sim.entities.slot_of(fx.aliases.worker_0).unwrap();
        assert_eq!(
            sim.entities.control_modes[w0_slot],
            ControlMode::Autonomous,
            "ContextualOrder must return worker_0 to Autonomous"
        );
        let ds = &sim.economy.faction_influence[&FactionId(1)].direct_squad_members;
        assert!(
            !ds.contains(&fx.aliases.worker_0),
            "worker_0 must leave DirectSquad after ContextualOrder"
        );
    }

    // 5c. Bounded wait_until up to max_ticks: 40 (0 sleeps) for real economic progress.
    let worker_0 = fx.aliases.worker_0;
    let tree_near = fx.aliases.tree_near;
    fx.harness
        .wait_until(
            WaitPolicy::new(40, 40, None),
            "worker_0_economic_progress",
            &fx.probe,
            |world| {
                let sim = &world.resource::<SimWorldRes>().0;
                let cur_yield: u32 = sim
                    .economy
                    .deposit_ecology
                    .get(&tree_near)
                    .map_or(0, |d| d.remaining_yields.iter().map(|&(_, amt)| amt).sum());
                let inv_total: u32 = sim
                    .economy
                    .storage
                    .get(&worker_0)
                    .map_or(0, |inv| inv.slots.iter().map(|s| s.amount()).sum());
                let active_harvest_progress = sim
                    .worker_jobs
                    .get(&worker_0)
                    .is_some_and(|j| match j.task {
                        WorkerTask::HarvestingNode { progress_ticks, .. } => progress_ticks > 0,
                        _ => false,
                    });
                let tree_depleted = sim
                    .entities
                    .slot_of(tree_near)
                    .is_some_and(|s| sim.entities.archetype_ids[s] == ArchetypeId::TREE_STUMP);
                cur_yield < initial_tree_yield
                    || inv_total > 0
                    || active_harvest_progress
                    || tree_depleted
            },
        )
        .expect("worker_0 must achieve real economic progress within 40 sim ticks");
}

/// Step 6 — Blueprint Placement:
/// - KeyTap 'B' + StartPlacement(Stockpile) -> Pause sim -> LMB on river water ->
///   assert invalid placement surfaced & state_hash/entities/construction_sites unchanged.
/// - Still paused: LMB on dry valid pad -> assert pending_blueprint_count == 1 & sites unchanged ->
///   unpause & step -> assert ConstructionSite spawns within <= 0.05 render units of oracle pad.
/// - Switch to Possessed (`ThirdPersonFollow`) via F1 -> place Stockpile on dry valid cell ->
///   assert deterministic ConstructionSite spawn.
fn step6_blueprint_placement_and_possessed(fx: &mut ValleySuiteFixture) {
    // 6a. KeyTap 'B' + StartPlacement(Stockpile).
    let tick = fx.probe.sim_tick(fx.harness.app.world());
    let key_step = InteractionStep::KeyTap {
        level: InteractionLevel::PhysicalInput,
        key: "KeyB".to_string(),
    };
    let key_ack = fx
        .harness
        .key_tap(KeyCode::KeyB, Key::Character("b".into()), tick)
        .expect("KeyTap B");
    fx.harness.record_step(key_step, Some(key_ack), &fx.probe);
    assert!(
        fx.harness
            .app
            .world()
            .resource::<RtsSelectionState>()
            .build_drawer_open,
        "KeyTap B must open build drawer"
    );

    fx.handles
        .cmds
        .send(RtsUiCmd::StartPlacement(Some(ArchetypeId::STOCKPILE)));
    fx.handles.cmds.send(RtsUiCmd::TogglePause);
    fx.harness.app.update();

    {
        let world = fx.harness.app.world();
        assert!(world.resource::<SimControl>().paused);
        assert_eq!(
            world.resource::<RtsSelectionState>().placement_archetype,
            Some(ArchetypeId::STOCKPILE)
        );
    }

    // 6b. Paused invalid placement on river water cell.
    let (vp, proj, cam_gtf) = live_camera_params(fx);
    let water_px = {
        let world = fx.harness.app.world();
        let sim = &world.resource::<SimWorldRes>().0;
        let origin = world.resource::<FloatingOrigin>();
        let cfg = world.resource::<WorldGenConfig>();
        let geology = cfg.geology();
        let oracle_res = cpu_oracle::blueprint_suitability(
            &sim.registry,
            &geology,
            &sim.terrain_edits,
            &sim.surface_wear,
            ArchetypeId::STOCKPILE,
            fx.waypoints.river_water_wp,
            None,
            sim.p0_compat_mode,
        );
        assert_eq!(
            oracle_res,
            Err("Blocked: Water"),
            "independent oracle must reject river water placement"
        );
        let rpos = world_pos_to_render_vec3(fx.waypoints.river_water_wp, origin, cfg);
        let px = cpu_oracle::project_render_point(rpos, vp, &proj, &cam_gtf)
            .expect("project river water");
        assert_in_viewport(px, vp, "river_water_wp");
        px
    };

    let sim = &fx.harness.app.world().resource::<SimWorldRes>().0;
    let hash_before = sim.state_hash();
    let ids_before = sim.entities.iter_active_ids().collect::<Vec<_>>();
    let sites_before = sim.economy.construction_sites.len();

    let water_step = InteractionStep::Click {
        level: InteractionLevel::PhysicalInput,
        target: TargetRef::ViewportPx([water_px.x, water_px.y]),
        button: MouseButtonKind::Left,
        shift: false,
    };
    let tick = fx.probe.sim_tick(fx.harness.app.world());
    let water_ack = fx
        .harness
        .click_viewport(water_px, MouseButtonKind::Left, tick)
        .expect("click river water while placing Stockpile");
    fx.harness
        .record_step(water_step, Some(water_ack), &fx.probe);

    {
        let world = fx.harness.app.world();
        let sel = world.resource::<RtsSelectionState>();
        let sim = &world.resource::<SimWorldRes>().0;
        assert_eq!(
            sel.placement_error.as_deref(),
            Some("Blocked: Water"),
            "invalid placement reason must be surfaced"
        );
        assert_eq!(sim.state_hash(), hash_before);
        assert_eq!(
            sim.entities.iter_active_ids().collect::<Vec<_>>(),
            ids_before,
            "invalid placement must preserve entity indices and generations"
        );
        assert_eq!(sim.economy.construction_sites.len(), sites_before);
        assert_eq!(
            sim.pending_commands()
                .iter()
                .filter(|sc| matches!(sc.command, SimCommand::PlaceBlueprint { .. }))
                .count(),
            0
        );
    }

    // 6c. Still paused: valid Stockpile placement on dry_pad_wp.
    let (pad_px, expected_pad_render) = {
        let world = fx.harness.app.world();
        let sim = &world.resource::<SimWorldRes>().0;
        let origin = world.resource::<FloatingOrigin>();
        let cfg = world.resource::<WorldGenConfig>();
        let geology = cfg.geology();
        let placed_wp = cpu_oracle::blueprint_suitability(
            &sim.registry,
            &geology,
            &sim.terrain_edits,
            &sim.surface_wear,
            ArchetypeId::STOCKPILE,
            fx.waypoints.dry_pad_wp,
            None,
            sim.p0_compat_mode,
        )
        .expect("independent oracle must validate dry_pad_wp");
        let rpos = world_pos_to_render_vec3(placed_wp, origin, cfg);
        let px = cpu_oracle::project_render_point(rpos, vp, &proj, &cam_gtf)
            .expect("project dry_pad_wp");
        assert_in_viewport(px, vp, "dry_pad_wp");
        (px, rpos)
    };

    let pad_step = InteractionStep::Click {
        level: InteractionLevel::PhysicalInput,
        target: TargetRef::ViewportPx([pad_px.x, pad_px.y]),
        button: MouseButtonKind::Left,
        shift: false,
    };
    let tick = fx.probe.sim_tick(fx.harness.app.world());
    let pad_ack = fx
        .harness
        .click_viewport(pad_px, MouseButtonKind::Left, tick)
        .expect("click dry_pad_wp while paused");
    fx.harness.record_step(pad_step, Some(pad_ack), &fx.probe);

    {
        let world = fx.harness.app.world();
        let sim = &world.resource::<SimWorldRes>().0;
        let pending_bp = sim
            .pending_commands()
            .iter()
            .filter(|sc| matches!(sc.command, SimCommand::PlaceBlueprint { .. }))
            .count();
        assert_eq!(
            pending_bp, 1,
            "expected pending_blueprint_count == 1 while paused"
        );
        assert_eq!(fx.handles.state.snapshot().pending_blueprint_count, 1);
        assert_eq!(
            sim.economy.construction_sites.len(),
            sites_before,
            "construction sites must remain unchanged while paused"
        );
    }

    // Independently project the expected snapped pad, including the pending pill's render offset.
    let overlays = fx.handles.overlays.snapshot();
    let badge = overlays
        .badges
        .iter()
        .find(|b| b.id.starts_with("pending-bp-"))
        .expect("pending blueprint badge");
    let (vp, projection, camera) = live_camera_params(fx);
    let anchor = expected_pad_render + Vec3::Y * 1.5;
    let expected = cpu_oracle::project_render_point(anchor, vp, &projection, &camera).unwrap();
    let actual = Vec2::new(badge.x_px as f32, badge.y_px as f32);
    assert!(actual.distance(expected) <= 2.0, "pending badge {actual:?} vs {expected:?}");
    assert_eq!(overlays.frame + 1, fx.harness.frame_count());

    // Unpause & step -> verify deterministic ConstructionSite spawn within <= 0.05 render units.
    fx.handles.cmds.send(RtsUiCmd::TogglePause);
    fx.harness
        .wait_until(
            WaitPolicy::new(10, 10, None),
            "paused_stockpile_site_spawned",
            &fx.probe,
            |world| {
                world
                    .resource::<SimWorldRes>()
                    .0
                    .economy
                    .construction_sites
                    .len()
                    == sites_before + 1
            },
        )
        .expect("Stockpile ConstructionSite must spawn after unpause");

    {
        let world = fx.harness.app.world();
        let sim = &world.resource::<SimWorldRes>().0;
        let origin = world.resource::<FloatingOrigin>();
        let cfg = world.resource::<WorldGenConfig>();
        assert_eq!(
            fx.handles.state.snapshot().pending_blueprint_count,
            0,
            "resuming must clear the pending blueprint badge"
        );
        let (&site_id, site) = sim
            .economy
            .construction_sites
            .iter()
            .next()
            .expect("spawned site");
        assert_eq!(site.target_archetype, ArchetypeId::STOCKPILE);
        let site_rpos =
            world_pos_to_render_vec3(sim.entity_position(site_id).unwrap(), origin, cfg);
        let dist = (site_rpos - expected_pad_render).length();
        assert!(
            dist <= 0.05,
            "spawned ConstructionSite render distance {dist} > 0.05 (got {site_rpos:?} vs {expected_pad_render:?})"
        );
    }

    // 6d. Switch to Possessed (`ThirdPersonFollow`) via KeyTap F1, place Stockpile on dry valid cell.
    let tick = fx.probe.sim_tick(fx.harness.app.world());
    let f1_step = InteractionStep::KeyTap {
        level: InteractionLevel::PhysicalInput,
        key: "F1".to_string(),
    };
    let f1_ack = fx
        .harness
        .key_tap(KeyCode::F1, Key::F1, tick)
        .expect("KeyTap F1 to possess protagonist");
    fx.harness.record_step(f1_step, Some(f1_ack), &fx.probe);

    assert_eq!(
        fx.harness.app.world().resource::<CameraRigSettings>().mode,
        CameraModeKind::ThirdPersonFollow,
        "F1 must transition camera rig to ThirdPersonFollow"
    );

    fx.handles
        .cmds
        .send(RtsUiCmd::StartPlacement(Some(ArchetypeId::STOCKPILE)));
    fx.harness.app.update();

    let (poss_px, expected_poss_render) = {
        let (vp, proj, cam_gtf) = live_camera_params(fx);
        let world = fx.harness.app.world();
        let sim = &world.resource::<SimWorldRes>().0;
        let origin = world.resource::<FloatingOrigin>();
        let cfg = world.resource::<WorldGenConfig>();
        let geology = cfg.geology();
        let placed_wp = cpu_oracle::blueprint_suitability(
            &sim.registry,
            &geology,
            &sim.terrain_edits,
            &sim.surface_wear,
            ArchetypeId::STOCKPILE,
            fx.waypoints.possessed_pad_wp,
            None,
            sim.p0_compat_mode,
        )
        .expect("oracle validates possessed_pad_wp");
        let rpos = world_pos_to_render_vec3(placed_wp, origin, cfg);
        let px = cpu_oracle::project_render_point(rpos, vp, &proj, &cam_gtf)
            .expect("project possessed_pad_wp in ThirdPersonFollow");
        assert_in_viewport(px, vp, "possessed_pad_wp");
        (px, rpos)
    };

    let sites_before_poss = fx
        .harness
        .app
        .world()
        .resource::<SimWorldRes>()
        .0
        .economy
        .construction_sites
        .keys()
        .copied()
        .collect::<Vec<_>>();

    fx.harness.move_cursor(poss_px).unwrap();
    fx.harness.app.update();
    assert!(matches!(
        fx.harness.app.world().resource::<RtsSelectionState>().hover_pick,
        PickTarget::Terrain { .. }
    ));
    let poss_step = InteractionStep::Click {
        level: InteractionLevel::PhysicalInput,
        target: TargetRef::ViewportPx([poss_px.x, poss_px.y]),
        button: MouseButtonKind::Left,
        shift: false,
    };
    let tick = fx.probe.sim_tick(fx.harness.app.world());
    let poss_ack = fx
        .harness
        .click_viewport(poss_px, MouseButtonKind::Left, tick)
        .expect("place Stockpile in Possessed mode");
    fx.harness.record_step(poss_step, Some(poss_ack), &fx.probe);

    fx.harness
        .wait_until(
            WaitPolicy::new(10, 10, None),
            "possessed_stockpile_site_spawned",
            &fx.probe,
            |world| {
                world
                    .resource::<SimWorldRes>()
                    .0
                    .economy
                    .construction_sites
                    .len()
                    == sites_before_poss.len() + 1
            },
        )
        .expect("Stockpile ConstructionSite must spawn in Possessed mode");

    {
        let world = fx.harness.app.world();
        let sim = &world.resource::<SimWorldRes>().0;
        let origin = world.resource::<FloatingOrigin>();
        let cfg = world.resource::<WorldGenConfig>();
        let (&new_id, site) = sim
            .economy
            .construction_sites
            .iter()
            .find(|(id, _)| !sites_before_poss.contains(id))
            .expect("new possessed construction site");
        assert_eq!(site.target_archetype, ArchetypeId::STOCKPILE);
        let actual = world_pos_to_render_vec3(sim.entity_position(new_id).unwrap(), origin, cfg);
        let distance = (actual - expected_poss_render).length();
        assert!(
            distance <= 0.05,
            "Possessed ConstructionSite render distance {distance} > 0.05"
        );
    }
}

fn run_full_flow_a_once(dpr: f32) -> TraceRecord {
    let mut fx = build_valley_pointer_suite("econ_rts/valley_pointer_suite", dpr);
    let _init_hash = step1_ready_barrier(&fx);
    step2_ui_click_through_negative(&mut fx);
    step3_overlap_and_terrain_occlusion(&mut fx);
    step4_marquee_and_cap5_saturation(&mut fx);
    step5_contextual_order_and_harvest_progress(&mut fx);
    step6_blueprint_placement_and_possessed(&mut fx);
    fx.harness.trace
}

// ============================================================================
// Tests: Flow A (DPR 1.0 & 2.0), A-B-A Reset Isolation, 5-Ordering Shuffle
// ============================================================================

#[test]
fn valley_pointer_suite_full_flow_a_dpr_1_0() {
    let _guard = lock_global_state();
    let trace_a = run_full_flow_a_once(1.0);
    let json = trace_a.to_json_pretty().expect("serialize TraceRecord");
    let parsed = TraceRecord::from_json_str(&json).expect("deserialize TraceRecord");
    assert_eq!(parsed, trace_a);

    // Second independent run must produce bit-identical initial & final state hashes.
    let trace_b = run_full_flow_a_once(1.0);
    assert_eq!(trace_a.initial_state_hash, trace_b.initial_state_hash);
    assert_eq!(trace_a.final_state_hash, trace_b.final_state_hash);
}

#[test]
fn valley_pointer_suite_full_flow_a_dpr_2_0() {
    let _guard = lock_global_state();
    let trace_1x = run_full_flow_a_once(1.0);
    let trace_2x = run_full_flow_a_once(2.0);

    assert_eq!(trace_2x.scenario.viewport.physical_size(), (2560, 1440));
    assert_eq!(trace_1x.initial_state_hash, trace_2x.initial_state_hash);
    assert_eq!(
        trace_1x.final_state_hash, trace_2x.final_state_hash,
        "DPR 1.0 and DPR 2.0 must produce bit-identical simulation outcome"
    );
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AbaDelta {
    selected: Vec<GenerationSafeId>,
    direct_squad_count: usize,
    construction_sites: usize,
    worker_0_inventory: u32,
    tree_near_remaining_yield: u32,
}

#[test]
fn valley_pointer_suite_aba_isolation() {
    let _guard = lock_global_state();
    let mut fx = build_valley_pointer_suite("econ_rts/aba_isolation", 1.0);

    let outcome = verify_aba_equivalence(
        &mut fx,
        // Scenario A: UI click-through + overlap/occlusion + marquee/cap5 + contextual order + harvest.
        |state| {
            let init_hash = step1_ready_barrier(state);
            step2_ui_click_through_negative(state);
            step3_overlap_and_terrain_occlusion(state);
            step4_marquee_and_cap5_saturation(state);
            step5_contextual_order_and_harvest_progress(state);

            let world = state.harness.app.world();
            let sim = &world.resource::<SimWorldRes>().0;
            let sel = world.resource::<RtsSelectionState>();
            let final_hash = sim.state_hash();
            let delta = AbaDelta {
                selected: sel.selected_units.iter().copied().map(to_gen_id).collect(),
                direct_squad_count: sim.economy.faction_influence[&FactionId(1)]
                    .direct_squad_members
                    .len(),
                construction_sites: sim.economy.construction_sites.len(),
                worker_0_inventory: sim
                    .economy
                    .storage
                    .get(&state.aliases.worker_0)
                    .map_or(0, |inv| inv.slots.iter().map(|s| s.amount()).sum()),
                tree_near_remaining_yield: sim
                    .economy
                    .deposit_ecology
                    .get(&state.aliases.tree_near)
                    .map_or(0, |d| d.remaining_yields.iter().map(|&(_, amt)| amt).sum()),
            };
            Ok((init_hash, final_hash, delta))
        },
        // Scenario B: distinct mutation workload (marquee + cap5 + paused/unpaused Stockpile + Possessed placement).
        |state| {
            let _ = step1_ready_barrier(state);
            step4_marquee_and_cap5_saturation(state);
            step6_blueprint_placement_and_possessed(state);
            Ok(state.harness.app.world().resource::<SimWorldRes>().0.state_hash())
        },
        // Reset reused App/harness in place back to pristine fixture state.
        |state| {
            reset_valley_pointer_suite(state, "econ_rts/aba_isolation", 1.0);
        },
    )
    .expect("A-B-A isolation must pass with 0 / 3 failures");

    assert_ne!(
        outcome.a_fresh_final_hash, outcome.b_final_hash,
        "Scenario B must perform a distinct state mutation"
    );
    assert_eq!(outcome.a_fresh_initial_hash, outcome.a_reused_initial_hash);
    assert_eq!(outcome.a_fresh_final_hash, outcome.a_reused_final_hash);
    assert_eq!(outcome.a_fresh_delta, outcome.a_reused_delta);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ModularCase {
    UiClickThrough,
    OverlapAndOcclusion,
    MarqueeAndCap5,
    ContextualOrderAndHarvest,
    BlueprintPausedAndPossessed,
    Dpr2_0SelectionAndPlacementParity,
}

#[test]
fn valley_pointer_suite_five_ordering_shuffle() {
    let _guard = lock_global_state();
    let cases = [
        ModularCase::UiClickThrough,
        ModularCase::OverlapAndOcclusion,
        ModularCase::MarqueeAndCap5,
        ModularCase::ContextualOrderAndHarvest,
        ModularCase::BlueprintPausedAndPossessed,
        ModularCase::Dpr2_0SelectionAndPlacementParity,
    ];

    let mut fx = build_valley_pointer_suite("econ_rts/ordering_init", 1.0);

    let records = verify_ordering_independence(&cases, &ORDERING_SEEDS, |ord_name, case| {
        let dpr = match case {
            ModularCase::Dpr2_0SelectionAndPlacementParity => 2.0,
            _ => 1.0,
        };
        let case_id = format!("econ_rts/{ord_name}/{case:?}");
        reset_valley_pointer_suite(&mut fx, &case_id, dpr);
        let init_hash = step1_ready_barrier(&fx);

        match case {
            ModularCase::UiClickThrough => {
                step2_ui_click_through_negative(&mut fx);
            }
            ModularCase::OverlapAndOcclusion => {
                step3_overlap_and_terrain_occlusion(&mut fx);
            }
            ModularCase::MarqueeAndCap5 => {
                step4_marquee_and_cap5_saturation(&mut fx);
            }
            ModularCase::ContextualOrderAndHarvest => {
                step4_marquee_and_cap5_saturation(&mut fx);
                step5_contextual_order_and_harvest_progress(&mut fx);
            }
            ModularCase::BlueprintPausedAndPossessed => {
                step6_blueprint_placement_and_possessed(&mut fx);
            }
            ModularCase::Dpr2_0SelectionAndPlacementParity => {
                step3_overlap_and_terrain_occlusion(&mut fx);
                step6_blueprint_placement_and_possessed(&mut fx);
            }
        }

        let final_hash = fx.harness.app.world().resource::<SimWorldRes>().0.state_hash();
        Ok((init_hash, final_hash))
    })
    .expect("5-ordering suite must pass with 0 / 5 discrepancies");

    assert_eq!(records.len(), 5);
}

#[path = "valley_pointer_suite/stress.rs"]
mod stress;

#[test]
fn sandbox_hud_and_crater() {
    let _guard = lock_global_state();
    let mut fx = build_valley_pointer_suite("econ_rts/sandbox_hud", 1.0);
    fx.handles.cmds.send(RtsUiCmd::ResetSandbox);
    fx.harness.app.update();
    fx.harness
        .app
        .world_mut()
        .resource_mut::<SimControl>()
        .paused = true;
    fx.harness.app.update();

    let initial = fx.handles.state.snapshot();
    assert!(initial.mass_conserved);
    let sim = &fx.harness.app.world().resource::<SimWorldRes>().0;
    assert!(sim.verify_mass_conservation().is_ok());
    let hash = sim.state_hash();
    let ops = sim.terrain_edits.ops().len();
    for changed in [true, false] {
        fx.handles.cmds.send(RtsUiCmd::ToggleTheme);
        fx.harness.app.update();
        let hud = fx.handles.state.snapshot();
        assert_eq!(hud.theme != initial.theme, changed);
        assert_eq!(hud.local_stocks, initial.local_stocks);
        assert_eq!(
            fx.harness
                .app
                .world()
                .resource::<SimWorldRes>()
                .0
                .state_hash(),
            hash
        );
    }
    fx.handles.cmds.send(RtsUiCmd::ApplyTestCrater);
    fx.handles.cmds.send(RtsUiCmd::StepOnce);
    fx.harness.app.update();
    fx.harness.app.update();
    let sim = &fx.harness.app.world().resource::<SimWorldRes>().0;
    assert_eq!(sim.terrain_edits.ops().len(), ops + 1);
    assert_ne!(sim.state_hash(), hash);
}

#[test]
fn running_strategic_placement() {
    let _guard = lock_global_state();
    let mut fx = build_valley_pointer_suite("econ_rts/strategic", 1.0);
    fx.handles
        .cmds
        .send(RtsUiCmd::StartPlacement(Some(ArchetypeId::STOCKPILE)));
    fx.harness.app.update();
    let (vp, projection, camera) = live_camera_params(&fx);
    let world = fx.harness.app.world();
    assert!(!world.resource::<SimControl>().paused);
    let expected = world_pos_to_render_vec3(
        fx.waypoints.dry_pad_wp,
        world.resource::<FloatingOrigin>(),
        world.resource::<WorldGenConfig>(),
    );
    let px =
        cpu_oracle::project_render_point(expected, vp, &projection, &camera)
            .unwrap();
    let tick = fx.probe.sim_tick(world);
    fx.harness
        .click_viewport(px, MouseButtonKind::Left, tick)
        .unwrap();
    fx.harness
        .wait_until(
            WaitPolicy::new(10, 10, None),
            "running site",
            &fx.probe,
            |world| {
                world
                    .resource::<SimWorldRes>()
                    .0
                    .economy
                    .construction_sites
                    .len()
                    == 1
            },
        )
        .unwrap();
    let world = fx.harness.app.world();
    let sim = &world.resource::<SimWorldRes>().0;
    let (&id, site) = sim.economy.construction_sites.iter().next().unwrap();
    assert_eq!(site.target_archetype, ArchetypeId::STOCKPILE);
    let actual = world_pos_to_render_vec3(
        sim.entity_position(id).unwrap(),
        world.resource::<FloatingOrigin>(),
        world.resource::<WorldGenConfig>(),
    );
    assert!(actual.distance(expected) <= 0.05);
}

#[test]
fn zoom_out_releases_protagonist() {
    let _guard = lock_global_state();
    let mut fx = build_valley_pointer_suite("econ_rts/handoff", 1.0);
    fx.handles.cmds.send(RtsUiCmd::PossessProtagonist);
    fx.harness.app.update();
    fx.harness.app.update();
    assert_eq!(fx.handles.state.snapshot().protagonist_mode, "Possessed");
    for _ in 0..16 {
        let tick = fx.probe.sim_tick(fx.harness.app.world());
        fx.harness
            .wheel(Some(Vec2::new(480., 320.)), -1., tick)
            .unwrap();
        if fx.harness.app.world().resource::<CameraRigSettings>().mode
            != CameraModeKind::ThirdPersonFollow
        {
            break;
        }
    }
    fx.handles.cmds.send(RtsUiCmd::StepOnce);
    fx.harness.app.update();
    fx.harness.app.update();
    let hud = fx.handles.state.snapshot();
    assert_eq!(hud.protagonist_mode, "Autonomous");
    assert!(hud.protagonist_stance.contains("SelfCare"));
}
