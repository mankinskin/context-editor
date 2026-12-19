use super::*;
use kernel_test_support::{
    HeadlessAppHarness,
    HeadlessCorePlugins,
    MouseButtonKind,
    ScenarioDescriptor,
};

fn fixture() -> (HeadlessAppHarness, RpgBridge) {
    let (state, handle) = ui_state_channel(RpgSnapshot::default());
    let (commands, sender) = ui_command_channel();
    let mut app = App::new();
    app.add_plugins(HeadlessCorePlugins::default());
    app.init_resource::<diagram_render::DiagramDrawBuffer>();
    install_scene(&mut app, state, commands);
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
    let (mut h, bridge) = fixture();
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
