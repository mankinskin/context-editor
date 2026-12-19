//! End-to-end deterministic `econ-rts/worker-harvest` proof (`IT-1a`):
//! - Uses shared `configure_econ_rts_core` production schedule (no `BRIDGE` `OnceLock`)
//! - Uses `HeadlessCorePlugins` (`ManualDuration(50ms)`, mock `PrimaryWindow`, real `CameraUpdateSystems`)
//! - Verifies projected aim points & unambiguous ray-bounds winners via independent `oracle` math
//! - Exercises Level 2 `SemanticInput` LMB selection + contextual RMB order on recycled-generation deposit
//! - Runs bounded `wait_until` (`max_ticks: 40`, `max_frames: 40`) for harvest completion + `TREE_STUMP`
//! - Verifies `TraceRecord` JSON round-trip and bit-identical `state_hash()` across two independent runs.

use std::{collections::BTreeMap, time::Duration};

use bevy::prelude::*;
use camera_rig::{CameraModeKind, CameraPose, CameraRigSettings};
use econ_rts::{
    configure_econ_rts_core,
    interaction::{find_walkable_spawn, RtsSelectionState},
    EconRtsChannels,
};
use kernel_input::{CaptureTargetId, PointerCaptureState, UiInputGate};
use kernel_test_support::{
    lock_global_state,
    oracle::{
        pick_nearest_candidate, project_point_to_viewport, viewport_ray_from_matrices,
        OracleBounds, OracleCandidate,
    },
    serde_json, DiagnosticChannel, FailureDiagnosticBundle, GenerationSafeId, HeadlessAppHarness,
    HeadlessCorePlugins, InteractionLevel, InteractionStep, MouseButtonKind, ScenarioDescriptor,
    StepDiagnostic, TargetRef, TraceRecord, ViewportSpec, WaitPolicy, WorldProbeProvider,
};
use sim_core::{
    fixed_math::FIXED_SCALE, world_pos_to_render_vec3, ArchetypeId, AvatarStance, Bam16,
    ControlMode, EntityFlags, EntitySpawnSpec, FactionId, FloatingOrigin, GeologyTerrainQuery,
    ItemKind, OwnerId, PickTarget, SimConfig, SimEntityId, SimWorld, SimWorldRes, TerrainQuery,
    WorkerTask, WorldPos, DEFAULT_SURFACE_VOXEL_SCALE_M,
};
use voxel_svo::{RegionPager, VoxelWorld, WorldGenConfig, WorldMapMode};

const SCENARIO_SEED: u64 = 0x17C0_FFEE;
const VIEWPORT_W: u32 = 1280;
const VIEWPORT_H: u32 = 720;

fn to_gen_id(id: SimEntityId) -> GenerationSafeId {
    GenerationSafeId::new(id.index, id.generation)
}

struct EconRtsProbe {
    worker_alias_id: SimEntityId,
}

impl WorldProbeProvider for EconRtsProbe {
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
            PickTarget::Water { pos, .. } => Some(format!("Water({},{},{})", pos.x, pos.y, pos.z)),
            PickTarget::None => Some("None".to_string()),
        };

        let selected = sel.selected_units.iter().copied().map(to_gen_id).collect();

        let worker_task = sim
            .worker_jobs
            .get(&self.worker_alias_id)
            .map(|j| format!("{:?}", j.task));

        let worker_timber = sim
            .economy
            .storage
            .get(&self.worker_alias_id)
            .map_or(0, |inv| inv.count_of(ItemKind::Timber));

        let ledger_harvested = sim
            .economy
            .ledger
            .get(&ItemKind::Timber)
            .map_or(0, |l| l.harvested_from_world);

        let mut extra = BTreeMap::new();
        extra.insert("ordered_commands".into(), serde_json::json!(world.resource::<RecordedOrders>().0));
        extra.insert(
            "worker_timber".to_string(),
            serde_json::json!(worker_timber),
        );
        extra.insert(
            "ledger_harvested".to_string(),
            serde_json::json!(ledger_harvested),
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

    fn sim_tick(&self, world: &World) -> u64 {
        world.resource::<SimWorldRes>().0.clock.tick
    }

    fn state_hash(&self, world: &World) -> u64 {
        world.resource::<SimWorldRes>().0.state_hash()
    }
}

fn spawn_recycled_timber_tree(sim: &mut SimWorld, pos: WorldPos) -> SimEntityId {
    let sector_id = sim
        .config
        .topology
        .sector_id_of(pos, sim.config.sector_size_fp);

    let dummy1 = sim.entities.spawn(EntitySpawnSpec {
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
    assert!(sim.entities.despawn(dummy1));

    let dummy2 = sim.entities.spawn(EntitySpawnSpec {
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
    assert_eq!(tree.index, dummy1.index);
    assert!(
        tree.generation >= 2,
        "recycled slot must have generation >= 2, got {}",
        tree.generation
    );
    sim.init_entity_economy_tables(tree, ArchetypeId::TIMBER_TREE);
    tree
}

fn fail_with_bundle(harness: &HeadlessAppHarness, probe: &EconRtsProbe, reason: String) -> ! {
    let bundle: FailureDiagnosticBundle = harness.failure_bundle(reason, probe);
    panic!("{bundle}");
}

struct WorkerFixture {
    #[cfg(all(debug_assertions,feature="e2e-brp", not(target_arch="wasm32")))]
    handles: econ_rts::EconRtsChannelHandles,
    harness: HeadlessAppHarness,
    probe: EconRtsProbe,
    deposit: SimEntityId,
    worker_aim: Vec3,
    deposit_aim: Vec3,
}

#[derive(Resource, Default)]
struct RecordedOrders(Vec<sim_core::StampedCommand>);

// Commands can drain in the same update. Observe the queue at the production
// schedule boundary and avoid counting paused commands more than once.
fn record_orders(sim: Res<SimWorldRes>, mut orders: ResMut<RecordedOrders>) {
    for cmd in sim.0.commands.pending_commands() {
        if !orders.0.iter().any(|old| old.sequence == cmd.sequence) {
            orders.0.push(cmd.clone());
        }
    }
    orders.0.sort_by_key(|cmd| (cmd.exec_tick, cmd.faction, cmd.sequence));
}

fn worker_fixture(configure: impl FnOnce(&mut App)) -> WorkerFixture {
    let viewport = ViewportSpec::new(VIEWPORT_W, VIEWPORT_H, 1.0);
    let scenario = ScenarioDescriptor {
        id: "econ-rts/worker-harvest".to_string(),
        app: "econ-rts".to_string(),
        fixture: "valley_recycled_timber_harvest".to_string(),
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
    };

    let mut app = App::new();
    app.add_plugins(HeadlessCorePlugins {
        viewport,
        fixed_frame_dt: Duration::from_millis(50),
    });
    let (channels, _handles) = EconRtsChannels::new_headless();
    configure_econ_rts_core(&mut app, channels, false);

    let cfg = WorldGenConfig {
        seed: SCENARIO_SEED,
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
    let terrain = GeologyTerrainQuery::new(&geology, &edits_snapshot);

    let dry_center = find_walkable_spawn(&terrain, river_x_m + 14, 0);
    let worker_pos = dry_center;

    // Place deposit_1 within 2.0m of worker_1 on walkable terrain.
    let deposit_probe = WorldPos::new(dry_center.x + 2 * FIXED_SCALE, 0, dry_center.z);
    let deposit_y = terrain
        .sample_surface(deposit_probe)
        .map_or(dry_center.y, |s| s.ground_y);
    let deposit_pos = WorldPos::new(deposit_probe.x, deposit_y, deposit_probe.z);
    let dx_m = (deposit_pos.x - worker_pos.x) as f32 / (FIXED_SCALE as f32);
    let dz_m = (deposit_pos.z - worker_pos.z) as f32 / (FIXED_SCALE as f32);
    assert!(
        (dx_m * dx_m + dz_m * dz_m).sqrt() <= 2.05,
        "deposit must be within 2.0m of worker_1"
    );

    let worker_sector = sim
        .config
        .topology
        .sector_id_of(worker_pos, sim.config.sector_size_fp);
    let worker_1 = sim.entities.spawn(EntitySpawnSpec {
        archetype_id: ArchetypeId::PIONEER,
        faction: FactionId(1),
        owner: OwnerId::Faction(FactionId(1)),
        flags: EntityFlags::MOBILE,
        pos: worker_pos,
        yaw: Bam16::ZERO,
        max_speed_units_s: (9 * FIXED_SCALE as i32) / 2,
        radius_units: (45 * FIXED_SCALE as i32) / 100,
        sector_id: worker_sector,
        control_mode: ControlMode::Autonomous,
        avatar_stance: AvatarStance::SelfCareAndLocalLead,
    });
    sim.init_entity_economy_tables(worker_1, ArchetypeId::PIONEER);
    sim.economy
        .seed_tool_into_equipment(&sim.registry, worker_1, ItemKind::StoneAxe)
        .expect("seed StoneAxe into worker_1 equipment");

    let deposit_1 = spawn_recycled_timber_tree(&mut sim, deposit_pos);
    assert!(deposit_1.generation >= 2);

    {
        let mut vw = app.world_mut().resource_mut::<VoxelWorld>();
        let mut pager = RegionPager::default();
        let [cx, _, cz] = dry_center.to_meters_f64();
        pager.stream_around_focus_with_edits(
            &mut vw,
            &cfg,
            Vec2::new(cx as f32, cz as f32),
            16,
            &edits_snapshot,
        );
        *app.world_mut().resource_mut::<RegionPager>() = pager;
    }

    let focus_render = world_pos_to_render_vec3(dry_center, &origin, &cfg);
    let (cam_pos, cam_rot) = camera_rig::orbit_pose_clamped(focus_render, 32.0, 512.0, 0.65, -0.85);

    app.insert_resource(cfg);
    app.insert_resource(origin);
    app.insert_resource(SimWorldRes(sim));
    {
        let mut rig = app.world_mut().resource_mut::<CameraRigSettings>();
        rig.mode = CameraModeKind::OrbitFocus;
        rig.orbit_allow_rmb = false;
        rig.orbit_allow_mmb = true;
        rig.orbit_target = focus_render;
        rig.orbit_distance = 32.0;
        rig.follow_target = focus_render;
        rig.follow_distance = 6.0;
    }
    let cam_entity = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            CameraPose {
                yaw: 0.65,
                pitch: -0.85,
            },
            Transform::from_translation(cam_pos).with_rotation(cam_rot),
        ))
        .id();

    use sim_core::bevy_bridge::SimSet;
    app.init_resource::<RecordedOrders>().add_systems(
        Update,
        record_orders.after(SimSet::CommandEnqueue).before(SimSet::StepWorld),
    );
    configure(&mut app);
    // 1 boot update so CameraUpdateSystems, TransformSystems, and project_rts_overlays settle.
    app.update();

    let initial_hash = app.world().resource::<SimWorldRes>().0.state_hash();
    let probe = EconRtsProbe {
        worker_alias_id: worker_1,
    };
    let mut harness = HeadlessAppHarness::new(app, scenario, initial_hash);
    harness
        .aliases
        .bind_domain("worker_1", to_gen_id(worker_1))
        .expect("bind worker_1");
    harness
        .aliases
        .bind_domain("deposit_1", to_gen_id(deposit_1))
        .expect("bind deposit_1");

    // Verify independent CPU oracle projection & unambiguous ray-bounds winners (never reading hover_pick).
    let worker_aim_render = world_pos_to_render_vec3(worker_pos, &origin, &cfg)
        + Vec3::new(0.0, 0.90 / cfg.voxel_scale, 0.0);
    let deposit_aim_render = world_pos_to_render_vec3(deposit_pos, &origin, &cfg)
        + Vec3::new(0.0, 2.00 / cfg.voxel_scale, 0.0);

    {
        let world = harness.app.world();
        let cam = world.get::<Camera>(cam_entity).expect("camera");
        let cam_gtf = world
            .get::<GlobalTransform>(cam_entity)
            .expect("camera GlobalTransform");
        let clip_from_view = cam.clip_from_view();
        let world_from_view = cam_gtf.to_matrix();
        let view_from_world = world_from_view.inverse();
        let vp_size = Vec2::new(VIEWPORT_W as f32, VIEWPORT_H as f32);

        let worker_px =
            project_point_to_viewport(worker_aim_render, vp_size, clip_from_view, view_from_world)
                .expect("worker_1 projected");
        let deposit_px =
            project_point_to_viewport(deposit_aim_render, vp_size, clip_from_view, view_from_world)
                .expect("deposit_1 projected");

        assert!(
            worker_px.x >= 0.0
                && worker_px.x < vp_size.x
                && worker_px.y >= 0.0
                && worker_px.y < vp_size.y,
            "worker_1 projected outside viewport: {worker_px:?}"
        );
        assert!(
            deposit_px.x >= 0.0
                && deposit_px.x < vp_size.x
                && deposit_px.y >= 0.0
                && deposit_px.y < vp_size.y,
            "deposit_1 projected outside viewport: {deposit_px:?}"
        );

        let to_meters = |wp: WorldPos| {
            Vec3::new(
                (wp.x - origin.world_origin.x) as f32 / (FIXED_SCALE as f32),
                (wp.y - origin.world_origin.y) as f32 / (FIXED_SCALE as f32),
                (wp.z - origin.world_origin.z) as f32 / (FIXED_SCALE as f32),
            )
        };
        let candidates = [
            OracleCandidate {
                id: to_gen_id(worker_1),
                base_center_m: to_meters(worker_pos),
                bounds: OracleBounds::Cylinder {
                    radius: 0.45,
                    height: 1.80,
                },
                yaw_rad: 0.0,
            },
            OracleCandidate {
                id: to_gen_id(deposit_1),
                base_center_m: to_meters(deposit_pos),
                bounds: OracleBounds::Obb {
                    half_x: 1.00,
                    height: 4.00,
                    half_z: 1.00,
                },
                yaw_rad: 0.0,
            },
        ];

        let svo_origin = cfg.svo_origin.as_vec3();
        let w_ray = viewport_ray_from_matrices(worker_px, vp_size, clip_from_view, world_from_view)
            .expect("worker ray");
        let w_win = pick_nearest_candidate(
            (w_ray.origin - svo_origin) * cfg.voxel_scale,
            w_ray.dir,
            &candidates,
            512.0 * cfg.voxel_scale,
        );
        assert_eq!(
            w_win.map(|(id, _)| id),
            Some(to_gen_id(worker_1)),
            "oracle ray must unambiguously pick worker_1"
        );

        let d_ray =
            viewport_ray_from_matrices(deposit_px, vp_size, clip_from_view, world_from_view)
                .expect("deposit ray");
        let d_win = pick_nearest_candidate(
            (d_ray.origin - svo_origin) * cfg.voxel_scale,
            d_ray.dir,
            &candidates,
            512.0 * cfg.voxel_scale,
        );
        assert_eq!(
            d_win.map(|(id, _)| id),
            Some(to_gen_id(deposit_1)),
            "oracle ray must unambiguously pick deposit_1"
        );
    }

    WorkerFixture {
        #[cfg(all(debug_assertions,feature="e2e-brp", not(target_arch="wasm32")))]
        handles: _handles,
        harness,
        probe,
        deposit: deposit_1,
        worker_aim: worker_aim_render,
        deposit_aim: deposit_aim_render,
    }
}

fn harvest_actions() -> Vec<InteractionStep> {
    let click = |name: &str, button| InteractionStep::Click {
        level: InteractionLevel::SemanticInput,
        target: TargetRef::Alias(name.to_owned()),
        button,
        shift: false,
    };
    vec![
        click("worker_1", MouseButtonKind::Left),
        click("deposit_1", MouseButtonKind::Right),
        InteractionStep::WaitUntil {
            policy: WaitPolicy::new(40, 40, None),
            predicate: "worker_harvest_complete".into(),
        },
    ]
}

impl WorkerFixture {
    // Validate the entire fixture contract before injecting any messages.
    fn apply(&mut self, actions: &[InteractionStep]) -> Result<(), String> {
        if actions != harvest_actions() || !self.harness.trace.steps.is_empty() {
            return Err("expected a fresh worker-harvest scenario and its ordered actions".into());
        }
        let worker_1 = self.probe.worker_alias_id;
        let deposit_1 = self.deposit;
        let probe = &self.probe;
        let harness = &mut self.harness;
        for (index, step) in actions.iter().enumerate() {
            #[cfg(all(debug_assertions,feature="e2e-brp", not(target_arch="wasm32")))]
            if harness.app.world().get_resource::<context_test_native::Session>().is_some_and(|s|s.cancel) {
                return Err("cancelled".into());
            }
            step.validate()
                .map_err(|e| format!("step {index}: {e:?}"))?;
            match step {
                InteractionStep::Click {
                    target: TargetRef::Alias(alias),
                    button,
                    ..
                } => {
                    let aim = match alias.as_str() {
                        "worker_1" => self.worker_aim,
                        "deposit_1" => self.deposit_aim,
                        _ => return Err(format!("unknown alias {alias}")),
                    };
                    let at =
                        HeadlessAppHarness::project_world_to_viewport(harness.app.world(), aim)
                            .map_err(|e| format!("project {alias}: {e:?}"))?;
                    let tick = probe.sim_tick(harness.app.world());
                    let ack = harness
                        .click_viewport(at, *button, tick)
                        .map_err(|e| format!("click {alias}: {e:?}"))?;
                    harness.record_step(step.clone(), Some(ack), probe);
                    if index == 0 {
                        let world = harness.app.world();
                        let gate = world.resource::<UiInputGate>();
                        let capture = world.resource::<PointerCaptureState>();
                        let sel = world.resource::<RtsSelectionState>();
                        if gate.pointer_over_ui
                            || gate.pointer_dragging_ui
                            || capture.is_owned_by(CaptureTargetId::UI_WIDGET)
                        {
                            fail_with_bundle(
                                harness,
                                probe,
                                "Step 0 blocked by UI capture gate".to_string(),
                            );
                        }
                        if sel.selected_units != vec![worker_1] {
                            fail_with_bundle(
                                harness,
                                probe,
                                format!(
                                    "Step 0 expected selected_units=[{worker_1:?}], got {:?}",
                                    sel.selected_units
                                ),
                            );
                        }
                    } else {
                        let world = harness.app.world();
                        let sel = world.resource::<RtsSelectionState>();
                        let sim = &world.resource::<SimWorldRes>().0;
                        if sel.last_enqueued_cmd.as_deref() != Some("ContextualOrder") {
                            fail_with_bundle(
                                harness,
                                probe,
                                format!(
                                    "Step 1 expected ContextualOrder, got {:?}",
                                    sel.last_enqueued_cmd
                                ),
                            );
                        }
                        let task = sim.worker_jobs.get(&worker_1).map(|j| j.task);
                        match task {
                            Some(WorkerTask::HarvestingNode { node_id, .. })
                                if node_id == deposit_1 && node_id.generation >= 2 => {}
                            other => {
                                fail_with_bundle(
                    harness,
                    probe,
                    format!(
                        "Step 1 expected WorkerTask::HarvestingNode targeting {deposit_1:?}, got {other:?}"
                    ),
                );
                            }
                        }
                    }
                }
                InteractionStep::WaitUntil { policy, predicate } => {
                    let wait_outcome = harness
                        .wait_until(*policy, predicate, probe, |world| {
                            let sim = &world.resource::<SimWorldRes>().0;
                            let has_timber = sim
                                .economy
                                .storage
                                .get(&worker_1)
                                .is_some_and(|inv| inv.count_of(ItemKind::Timber) > 0);
                            let ledger_ok = sim
                                .economy
                                .ledger
                                .get(&ItemKind::Timber)
                                .is_some_and(|l| l.harvested_from_world > 0);
                            let is_stump = sim.entities.slot_of(deposit_1).is_some_and(|s| {
                                sim.entities.archetype_ids[s] == ArchetypeId::TREE_STUMP
                            });
                            has_timber && ledger_ok && is_stump
                        })
                        .map_err(|bundle| bundle.to_string())?;

                    assert!(wait_outcome.ticks_elapsed <= 40);
                    assert!(wait_outcome.frames_elapsed <= 40);
                }
                _ => return Err(format!("unsupported step {index}")),
            }
        }
        Ok(())
    }
}

fn replay_harvest(trace: &TraceRecord) -> Result<TraceRecord, String> {
    let mut fixture = worker_fixture(|_| {});
    let fresh = &fixture.harness.trace;
    if trace.schema_version != TraceRecord::SCHEMA_VERSION
        || trace.scenario != fresh.scenario
        || trace.initial_state_hash != fresh.initial_state_hash
    {
        return Err("fixture mismatch".into());
    }
    let actions: Vec<_> = trace.steps.iter().map(|s| s.step.clone()).collect();
    fixture.apply(&actions)?;
    let actual = fixture.harness.trace;
    for (i, (expected, observed)) in trace.steps.iter().zip(&actual.steps).enumerate() {
        if expected != observed {
            return Err(format!(
                "first divergence at step {i}: expected {expected:?}, observed {observed:?}"
            ));
        }
    }
    if actual.final_state_hash != trace.final_state_hash {
        return Err("final state mismatch".into());
    }
    Ok(actual)
}

#[test]
fn worker_harvest_end_to_end_trace_and_deterministic_replay() {
    let _guard = lock_global_state();

    let mut fixture = worker_fixture(|_| {});
    fixture.apply(&harvest_actions()).unwrap();
    let trace_1 = fixture.harness.trace;
    assert_ne!(
        trace_1.final_state_hash, trace_1.initial_state_hash,
        "harvest progression must mutate state_hash"
    );

    let orders = &trace_1.steps[1].diagnostic.extra["ordered_commands"];
    assert_eq!(orders.as_array().unwrap().len(), 1, "{orders}");
    assert!(orders[0]["command"]["ContextualOrder"].is_object(), "{orders}");
    drop(fixture.harness.app);
    // Verify JSON round-trip serialization of TraceRecord.
    let json = trace_1.to_json_pretty().expect("serialize TraceRecord");
    let round_tripped = TraceRecord::from_json_str(&json).expect("deserialize TraceRecord");
    assert_eq!(round_tripped, trace_1);
    if let Some(path) = std::env::var_os("CTX_WORKER_TRACE") {
        use std::io::Write;
        std::fs::File::create_new(path)
            .expect("create fresh worker trace")
            .write_all(json.as_bytes())
            .expect("export worker trace");
    }

    let trace_2 = replay_harvest(&round_tripped).unwrap();
    assert_eq!(trace_1, trace_2);
    let mut mismatch = round_tripped;
    mismatch.steps[1].state_hash_after = "controlled mismatch".into();
    assert!(replay_harvest(&mismatch)
        .unwrap_err()
        .starts_with("first divergence at step 1"));
}

#[cfg(all(debug_assertions,feature="e2e-brp", not(target_arch="wasm32")))]
#[path = "support/native_worker.rs"]
mod native_worker;
