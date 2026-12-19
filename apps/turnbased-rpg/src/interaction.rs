use super::*;
use kernel_test_support::{
    HeadlessAppHarness,
    HeadlessCorePlugins,
    MouseButtonKind,
    ScenarioDescriptor,
};

fn fixture(
    configure: impl FnOnce(&mut App)
) -> (HeadlessAppHarness, RpgBridge) {
    let (state, handle) = ui_state_channel(RpgSnapshot::default());
    let (commands, sender) = ui_command_channel();
    let mut app = App::new();
    app.add_plugins(HeadlessCorePlugins::default());
    app.init_resource::<diagram_render::DiagramDrawBuffer>();
    install_scene(&mut app, state, commands);
    configure(&mut app);
    app.update();
    app.update();
    let scenario = ScenarioDescriptor {
        id: "turnbased-rpg/battlefield".into(),
        app: "turnbased-rpg".into(),
        fixture: "battlefield".into(),
        seed: 0,
        viewport: Default::default(),
        required_capabilities: vec![],
        diagnostic_channels: vec![],
    };
    (
        HeadlessAppHarness::new(app, scenario, 0),
        RpgBridge {
            state: handle,
            cmds: sender,
        },
    )
}

#[test]
fn battlefield_move() {
    use battlefield::{
        tile_world_pos,
        TacticalState,
    };
    let (mut h, bridge) = fixture(|_| {});
    bridge.cmds.send(RpgCmd::SelectUnit(1));
    h.app.update();
    assert_eq!(bridge.state.snapshot().active_unit_idx, 1);
    let start = h.app.world().resource::<TacticalState>().units[1].tile;
    let goal = start + IVec2::new(3, 0);
    let target =
        tile_world_pos(h.app.world().resource::<VoxelWorld>(), goal.x, goal.y);
    let point =
        HeadlessAppHarness::project_world_to_viewport(h.app.world(), target)
            .unwrap();
    h.click_viewport(point, MouseButtonKind::Left, 0).unwrap();
    let state = h.app.world().resource::<TacticalState>();
    assert_eq!(state.cursor, goal);
    let path = &state.units[1].move_path;
    assert_eq!(path.back(), Some(&goal));
    assert!(!path.contains(&start));
    for _ in 0..40 {
        if h.app.world().resource::<TacticalState>().units[1]
            .move_path
            .is_empty()
        {
            break;
        }
        h.app.update();
    }
    let unit = &h.app.world().resource::<TacticalState>().units[1];
    assert_eq!(unit.tile, goal);
    assert!(unit.move_path.is_empty());
    assert_eq!(unit.world_pos, target);
    bridge.cmds.send(RpgCmd::CycleUnit);
    h.app.update();
    assert_eq!(bridge.state.snapshot().active_unit_idx, 0);
}

#[test]
#[cfg(all(debug_assertions, feature = "e2e-brp", not(target_arch = "wasm32")))]
#[ignore = "requires explicit authenticated local controller"]
fn serve() {
    use battlefield::TacticalState;
    use context_test_native::{
        driver,
        error,
        serde_json::{
            self,
            json,
        },
    };
    let state = fixture(|app| {
        driver::configure(
            app,
            option_env!("CTX_BUILD_FINGERPRINT"),
            "turnbased-rpg/battlefield",
            json!(["cycle","focus","move","crater","wall","reset",{"select":"unit index"},{"cursor":"[dx,dz]"}]),
            json!([{"op":"domain","command":"cycle"}]),
            |world, q| {
                if q == "bindings" || q["kind"] == "bindings" {
                    return driver::bindings::<keymap::StrategyRpgAction>(
                        world, q,
                    );
                }
                if q != "snapshot" {
                    return Err(error(-32602, "expected snapshot"));
                }
                let s = world.resource::<TacticalState>();
                Ok(
                    json!({"active":s.active_unit,"cursor":s.cursor.to_array(),"log":s.log,"units":s.units.iter().map(|u|json!({
                "name":u.name,"tile":u.tile.to_array(),"hp":u.hp,"path":u.move_path.iter().map(|p|p.to_array()).collect::<Vec<_>>()
            })).collect::<Vec<_>>()}),
                )
            },
        )
    });
    driver::serve(
        state,
        |s| &mut s.0,
        |(h, b), v| {
            let cmd = match v.as_str() {
                Some("cycle") => RpgCmd::CycleUnit,
                Some("focus") => RpgCmd::FocusActiveUnit,
                Some("move") => RpgCmd::MoveActiveUnit,
                Some("crater") => RpgCmd::CraterBlast,
                Some("wall") => RpgCmd::RaiseWall,
                Some("reset") => RpgCmd::ResetBattle,
                _ if v.get("cursor").is_some() => {
                    let [x, z]: [i8; 2] =
                        serde_json::from_value(v["cursor"].clone())
                            .map_err(|_| "invalid offset")?;
                    RpgCmd::MoveCursor(x.into(), z.into())
                },
                _ => {
                    let i =
                        v["select"].as_u64().ok_or("expected RPG command")?
                            as usize;
                    if i >= h
                        .app
                        .world()
                        .resource::<TacticalState>()
                        .units
                        .len()
                    {
                        return Err("unknown unit".into());
                    }
                    RpgCmd::SelectUnit(i)
                },
            };
            b.cmds.send(cmd);
            h.app.update();
            Ok(())
        },
    );
}
