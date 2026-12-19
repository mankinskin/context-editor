use super::*;
use context_test_native::{error, install, listen, BrpResult, RemoteLast, Session};
use serde_json::{json, Value};
use std::time::Instant;

#[derive(Resource)]
struct Targets([(SimEntityId, Vec3); 2]);

fn query(world: &World, req: &Value) -> BrpResult {
    let sim = &world.resource::<SimWorldRes>().0;
    let targets = world.resource::<Targets>();
    match req.as_str() {
        Some("snapshot") => Ok(json!({
            "tick":sim.clock.tick,"hash":format!("0x{:016x}",sim.state_hash()),
            "selected":world.resource::<RtsSelectionState>().selected_units.iter().copied().map(to_gen_id).collect::<Vec<_>>(),
            "worker_1":to_gen_id(targets.0[0].0),"deposit_1":to_gen_id(targets.0[1].0),
        })),
        Some(alias @ ("worker_1" | "deposit_1")) => {
            let (id, point) = targets.0[usize::from(alias == "deposit_1")];
            let slot = sim
                .entities
                .slot_of(id)
                .ok_or_else(|| error(-32602, "stale target"))?;
            let vp = HeadlessAppHarness::project_world_to_viewport(world, point)
                .map_err(|_| error(-32602, "projection failed"))?;
            Ok(
                json!({"id":to_gen_id(id),"archetype":sim.entities.archetype_ids[slot].0,
                "position_m":sim.entities.positions[slot].to_meters_f64(),"viewport_px":vp.to_array()}),
            )
        }
        _ => Err(error(-32602, "unknown query")),
    }
}

#[test]
#[ignore = "requires explicit authenticated local controller"]
fn serve() {
    let _guard = lock_global_state();
    let key = std::env::var("CTX_BRP_KEY").expect("controller key");
    let build = option_env!("CTX_BUILD_FINGERPRINT").expect("build fingerprint");
    let mut fixture = worker_fixture(|app| {
        install(
            app,
            Session::new(
                "econ-rts",
                build.into(),
                json!({"fixture":"econ-rts/worker-harvest","queries":["snapshot","worker_1","deposit_1"],
          "actions":harvest_actions(),"units":"logical_px","clock":"manual","max_jobs":1}),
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
    while Instant::now() < deadline {
        let world = fixture.harness.app.world_mut();
        world.run_schedule(RemoteLast);
        let mut session = world.resource_mut::<Session>();
        if session.epoch > 0 {
            return;
        }
        if let Some((_, actions)) = session.take() {
            let result = serde_json::from_value::<Vec<InteractionStep>>(actions)
                .map_err(|e| e.to_string())
                .and_then(|actions| fixture.apply(&actions));
            let (out, trace) = match result {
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
    let trace: TraceRecord = serde_json::from_reader(std::io::stdin().lock()).unwrap();
    let result = replay_harvest(&trace).unwrap();
    println!("CTX_REPLAY_OK {}", result.final_state_hash);
}
