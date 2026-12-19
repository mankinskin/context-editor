use super::*;
use kernel_test_support::{
    HeadlessAppHarness,
    HeadlessCorePlugins,
    MouseButtonKind,
    ScenarioDescriptor,
};

fn fixture() -> (HeadlessAppHarness, GraphBridge) {
    let (state, handle) = ui_state_channel(GraphSnapshot::default());
    let (commands, sender) = ui_command_channel();
    let mut app = App::new();
    app.add_plugins(HeadlessCorePlugins::default());
    app.init_resource::<diagram_render::DiagramDrawBuffer>();
    app.init_asset::<StandardMaterial>();
    install_scene(&mut app, state, commands);
    app.update();
    app.update();
    let scenario = ScenarioDescriptor {
        id: "graph-editor/sample-graph".into(),
        app: "graph-editor".into(),
        fixture: "sample-graph".into(),
        seed: 0,
        viewport: Default::default(),
        required_capabilities: vec![],
        diagnostic_channels: vec![],
    };
    (
        HeadlessAppHarness::new(app, scenario, 0),
        GraphBridge {
            state: handle,
            cmds: sender,
        },
    )
}

#[test]
fn sample_graph() {
    use graph::GraphWorld;
    use kernel_input::UiInputGate;
    use kernel_introspect::SelectedEntities;
    let (mut h, bridge) = fixture();
    bridge.cmds.send(GraphCmd::SetPaletteOpen(true));
    h.app.update();
    assert!(bridge.state.snapshot().palette_open);
    bridge.cmds.send(GraphCmd::SetPaletteOpen(false));
    h.app.update();
    assert!(!bridge.state.snapshot().palette_open);
    let graph = h.app.world().resource::<GraphWorld>();
    let index = usize::from(graph.selected == Some(0));
    let entity = graph.entities[index];
    let point = HeadlessAppHarness::project_world_to_viewport(
        h.app.world(),
        graph.positions[index],
    )
    .unwrap();
    h.app
        .world_mut()
        .resource_mut::<UiInputGate>()
        .pointer_over_ui = true;
    h.click_viewport(point, MouseButtonKind::Left, 0).unwrap();
    assert_ne!(bridge.state.snapshot().selected, Some(index));
    h.app
        .world_mut()
        .resource_mut::<UiInputGate>()
        .pointer_over_ui = false;
    h.click_viewport(point, MouseButtonKind::Left, 0).unwrap();
    assert_eq!(bridge.state.snapshot().selected, Some(index));
    assert_eq!(
        h.app.world().resource::<SelectedEntities>().primary(),
        Some(entity)
    );

    let camera = |app: &mut App| {
        let world = app.world_mut();
        (
            world
                .query::<&camera_rig::CameraPose>()
                .single(world)
                .unwrap()
                .yaw,
            world.resource::<CameraRigSettings>().orbit_target,
        )
    };
    for button in [MouseButtonKind::Middle, MouseButtonKind::Right] {
        let before = camera(&mut h.app);
        let end = point + Vec2::new(32., 12.);
        h.app
            .world_mut()
            .resource_mut::<UiInputGate>()
            .pointer_over_ui = true;
        h.drag_viewport(point, end, button, 3, 0).unwrap();
        assert_eq!(camera(&mut h.app), before);
        h.app
            .world_mut()
            .resource_mut::<UiInputGate>()
            .pointer_over_ui = false;
        h.drag_viewport(point, end, button, 3, 0).unwrap();
        let after = camera(&mut h.app);
        match button {
            MouseButtonKind::Middle => assert_ne!(before.1, after.1, "MMB pan"),
            MouseButtonKind::Right =>
                assert_ne!(before.0, after.0, "RMB orbit"),
            _ => unreachable!(),
        }
        assert!(h.capture_owner().is_none());
    }
}
