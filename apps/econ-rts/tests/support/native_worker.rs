use super::*;
use context_test_native::{
    error,
    install,
    listen,
    BrpResult,
    RemoteLast,
    Session,
};
use serde_json::{
    json,
    Value,
};
use sim_core::bevy_bridge::SimControl;
use std::time::Instant;

#[derive(Resource)]
struct Targets([(SimEntityId, Vec3); 2]);

fn query(
    world: &World,
    req: &Value,
) -> BrpResult {
    if req == "bindings" || req["kind"] == "bindings" {
        return context_test_native::driver::bindings::<
            econ_rts::keymap::EconRtsAction,
        >(world, req);
    }
    let sim = &world.resource::<SimWorldRes>().0;
    let targets = world.resource::<Targets>();
    let control = world.resource::<SimControl>();
    let cfg = world.resource::<WorldGenConfig>();
    let origin = world.resource::<FloatingOrigin>();
    let sel = world.resource::<RtsSelectionState>();
    if req["kind"] == "pick" {
        use kernel_test_support::oracle::{
            ray_march_surface,
            OracleSurfaceSample,
        };
        let bad = || error(-32602, "expected in-viewport logical_px");
        let px: [f32; 2] = serde_json::from_value(req["logical_px"].clone())
            .map_err(|_| bad())?;
        if !(0.0..VIEWPORT_W as f32).contains(&px[0])
            || !(0.0..VIEWPORT_H as f32).contains(&px[1])
        {
            return Err(bad());
        }
        let camera = world
            .archetypes()
            .iter()
            .flat_map(|a| a.entities())
            .map(|e| e.id())
            .find(|e| world.get::<Camera3d>(*e).is_some())
            .ok_or_else(bad)?;
        let ray = world
            .get::<Camera>(camera)
            .ok_or_else(bad)?
            .viewport_to_world(
                world.get::<GlobalTransform>(camera).ok_or_else(bad)?,
                px.into(),
            )
            .map_err(|_| bad())?;
        let relative =
            |v: Vec3| (v - cfg.svo_origin.as_vec3()) * cfg.voxel_scale;
        let start = relative(ray.origin);
        let dir = *ray.direction;
        let geo = cfg.geology();
        let base = origin.world_origin;
        let surface = ray_march_surface(start, dir, 256., |p| {
            let pos = WorldPos {
                x: base.x + (p.x * FIXED_SCALE as f32).round() as i64,
                y: base.y + (p.y * FIXED_SCALE as f32).round() as i64,
                z: base.z + (p.z * FIXED_SCALE as f32).round() as i64,
            };
            let s = geo.sample_surface_with_wear(
                pos,
                &sim.terrain_edits,
                &sim.surface_wear,
            );
            Some(OracleSurfaceSample {
                ground_y_m: (s.ground_y - base.y) as f32 / FIXED_SCALE as f32,
                water_surface_y_m: (s.water_surface_y - base.y) as f32
                    / FIXED_SCALE as f32,
                has_water: s.water_depth() > 0,
            })
        });
        let mut hits = Vec::new();
        for (i, (id, _)) in targets.0.iter().enumerate() {
            let Some(slot) = sim.entities.slot_of(*id) else {
                continue;
            };
            let bounds = if i == 0 {
                OracleBounds::Cylinder {
                    radius: 0.45,
                    height: 1.8,
                }
            } else {
                OracleBounds::Obb {
                    half_x: 1.,
                    half_z: 1.,
                    height: 4.,
                }
            };
            let c = OracleCandidate {
                id: to_gen_id(*id),
                base_center_m: relative(world_pos_to_render_vec3(
                    sim.entities.positions[slot],
                    origin,
                    cfg,
                )),
                bounds,
                yaw_rad: 0.,
            };
            if let Some((id, d)) =
                pick_nearest_candidate(start, dir, &[c], 256.)
            {
                hits.push((d, json!({"id":id,"distance_m":d})))
            }
        }
        if let Some((d, water, pos)) = surface {
            hits.push((d,json!({"surface":if water{"water"}else{"ground"},"distance_m":d,"relative_m":pos.to_array()})))
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        return Ok(
            json!({"basis":"initial fixture bounds and sampled surface","hits":hits.into_iter().enumerate().map(|(i,(_,mut v))|{v["occluded"]=json!(i>0);v}).collect::<Vec<_>>()}),
        );
    }
    match req.as_str() {
        Some("placement") => Ok(
            json!({"archetype":sel.placement_archetype.map(|a|a.0),"suitability":sel.placement_suitability.map(|s|s.label()),"error":sel.placement_error,
            "ghost_m":sel.placement_ghost_world_pos_fp.map(|p|p.to_meters_f64()),"hover":format!("{:?}",sel.hover_pick),"marquee":sel.marquee_start.map(|p|p.to_array()),
            "origin_m":origin.world_origin.to_meters_f64(),"voxel_m":cfg.voxel_scale,"edits":sim.terrain_edits.ops().len()}),
        ),
        Some("economy") => {
            let id = targets.0[0].0;
            Ok(
                json!({"task":sim.worker_jobs.get(&id).map(|job|format!("{:?}",job.task)),
            "timber":sim.economy.storage.get(&id).map_or(0,|inv|inv.count_of(ItemKind::Timber)),
            "harvested":sim.economy.ledger.get(&ItemKind::Timber).map_or(0,|l|l.harvested_from_world),
            "commands":sim.commands.pending_commands(),"seed":SCENARIO_SEED}),
            )
        },
        Some("snapshot") => Ok(json!({
            "paused":control.paused,"tick":sim.clock.tick,"hash":format!("0x{:016x}",sim.state_hash()),
            "selected":world.resource::<RtsSelectionState>().selected_units.iter().copied().map(to_gen_id).collect::<Vec<_>>(),
            "worker_1":to_gen_id(targets.0[0].0),"deposit_1":to_gen_id(targets.0[1].0),
        })),
        Some(alias @ ("worker_1" | "deposit_1")) => {
            let (id, _) = targets.0[usize::from(alias == "deposit_1")];
            let slot = sim
                .entities
                .slot_of(id)
                .ok_or_else(|| error(-32602, "stale target"))?;
            let point = world_pos_to_render_vec3(
                sim.entities.positions[slot],
                origin,
                cfg,
            ) + Vec3::Y
                * (if alias == "worker_1" { 0.9 } else { 2.0 })
                / cfg.voxel_scale;
            let vp =
                HeadlessAppHarness::project_world_to_viewport(world, point)
                    .map_err(|_| error(-32602, "projection failed"))?;
            Ok(
                json!({"id":to_gen_id(id),"archetype":sim.entities.archetype_ids[slot].0,
                "control":format!("{:?}",sim.entities.control_modes[slot]),"target_m":sim.entities.move_targets[slot].map(|p|p.to_meters_f64()),"position_m":sim.entities.positions[slot].to_meters_f64(),"viewport_px":vp.to_array()}),
            )
        },
        _ => Err(error(-32602, "unknown query")),
    }
}

#[test]
#[ignore = "requires explicit authenticated local controller"]
fn serve() {
    let _guard = lock_global_state();
    let key = std::env::var("CTX_BRP_KEY").expect("controller key");
    let build =
        option_env!("CTX_BUILD_FINGERPRINT").expect("build fingerprint");
    let mut fixture = worker_fixture(|app| {
        install(
            app,
            Session::new(
                "econ-rts",
                build.into(),
                json!({"fixture":"econ-rts/worker-harvest","queries":["snapshot","worker_1","deposit_1","economy","placement","pick"],
          "actions":harvest_actions(),"units":"logical_px","clock":"manual","domain":["pause","step","resume","stockpile","cancel_placement","grid","crater","ledger","select_all","autonomous"],"controls":["frame","move","click","drag","key","wheel","edit","domain"]}),
                query,
            ),
        )
    });
    fixture.harness.app.insert_resource(Targets([
        (fixture.probe.worker_alias_id, fixture.worker_aim),
        (fixture.deposit, fixture.deposit_aim),
    ]));
    let endpoint = listen(fixture.harness.app.world(), key).unwrap();
    println!("CTX_BRP_READY {}", endpoint.address);
    let deadline = Instant::now() + Duration::from_secs(90);
    // Keep the manual clock frozen during inspection. Input and waiting
    // use production App::update, exactly like the in-process driver.
    let mut fresh = true;
    while Instant::now() < deadline {
        let world = fixture.harness.app.world_mut();
        world.run_schedule(RemoteLast);
        let mut session = world.resource_mut::<Session>();
        if session.epoch > 0 && std::env::var_os("CTX_BRP_OWNED").is_some() {
            return;
        }
        if let Some((job, actions)) = session.take() {
            if actions != json!(harvest_actions()) {
                fresh = false;
                context_test_native::driver::run_batch(
                    &mut fixture,
                    |f| &mut f.harness,
                    |f, v| {
                        let app = &mut f.harness.app;
                        use econ_rts::interaction::RtsUiCmd as C;
                        let paused =
                            app.world().resource::<SimControl>().paused;
                        let cmd = match v.as_str() {
                            Some("pause") if !paused => C::TogglePause,
                            Some("resume") if paused => C::TogglePause,
                            Some("step") if paused => C::StepOnce,
                            Some("stockpile") =>
                                C::StartPlacement(Some(ArchetypeId::STOCKPILE)),
                            Some("cancel_placement") => C::StartPlacement(None),
                            Some("grid") => C::ToggleGridSnap,
                            Some("ledger") => C::ToggleLedger,
                            Some("crater") => C::ApplyTestCrater,
                            Some("select_all") => C::SelectAllUnits,
                            Some("autonomous") => C::ReleaseToAutonomous,
                            _ => return Err(
                                "unknown command or invalid clock transition"
                                    .into(),
                            ),
                        };
                        f.handles.cmds.send(cmd);
                        app.update();
                        Ok(())
                    },
                    job,
                    actions,
                );
                continue;
            }
            if !fresh {
                session.finish(json!({"status":"failed","error":"reset before scripted harvest"}),None);
                continue;
            }
            fresh = false;
            let result =
                serde_json::from_value::<Vec<InteractionStep>>(actions)
                    .map_err(|e| e.to_string())
                    .and_then(|actions| fixture.apply(&actions));
            let (out, trace) = match result {
                _ if fixture
                    .harness
                    .app
                    .world()
                    .resource::<Session>()
                    .cancel =>
                    (json!({"status":"cancelled"}), None),
                Ok(()) => (
                    json!({"status":"done","hash":fixture.harness.trace.final_state_hash}),
                    Some(json!(fixture.harness.trace)),
                ),
                Err(e) => (json!({"status":"failed","error":e}), None),
            };
            fixture
                .harness
                .app
                .world_mut()
                .resource_mut::<Session>()
                .finish(out, trace);
        } else {
            std::thread::park_timeout(Duration::from_millis(2));
        }
    }
    panic!("worker controller timed out")
}

#[test]
#[ignore = "requires a recorded trace on stdin"]
fn replay() {
    let _guard = lock_global_state();
    let trace: TraceRecord =
        serde_json::from_reader(std::io::stdin().lock()).unwrap();
    match replay_harvest(&trace) {
        Ok(result) => println!("CTX_REPLAY_OK {}", result.final_state_hash),
        Err(reason) => println!(
            "CTX_DIVERGENCE {}",
            json!({"status":"diverged","reason":reason})
        ),
    }
}
