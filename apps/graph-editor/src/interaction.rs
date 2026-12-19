use super::*;
use kernel_test_support::{
    HeadlessAppHarness,
    HeadlessCorePlugins,
    MouseButtonKind,
    ScenarioDescriptor,
};

fn fixture(
    configure: impl FnOnce(&mut App)
) -> (HeadlessAppHarness, GraphBridge) {
    let (state, handle) = ui_state_channel(GraphSnapshot::default());
    let (commands, sender) = ui_command_channel();
    let mut app = App::new();
    app.add_plugins(HeadlessCorePlugins::default());
    app.init_resource::<diagram_render::DiagramDrawBuffer>();
    app.init_asset::<StandardMaterial>();
    install_scene(&mut app, state, commands);
    configure(&mut app);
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
    let (mut h, bridge) = fixture(|_| {});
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

#[test]
#[cfg(all(debug_assertions, feature = "e2e-brp", not(target_arch = "wasm32")))]
#[ignore = "requires explicit authenticated local controller"]
fn serve() {
    use context_test_native::{
        driver,
        error,
        serde_json::json,
    };
    use graph::GraphWorld;
    let state = fixture(|app| {
        // In a windowed app the uploader consumes these every frame.
        app.add_systems(
            First,
            |mut draw: ResMut<diagram_render::DiagramDrawBuffer>| draw.clear(),
        );
        driver::configure(
            app,
            option_env!("CTX_BUILD_FINGERPRINT"),
            "graph-editor/sample-graph",
            json!(["toggle_layout","toggle_labels","focus","add_node","add_edge","delete_selected","open_palette","close_palette",{"select":"node index"}]),
            json!([{"op":"domain","command":{"select":1}}]),
            |world, q| {
                if q == "bindings" || q["kind"] == "bindings" {
                    return driver::bindings::<keymap::GraphEditorAction>(
                        world, q,
                    );
                }
                let draw =
                    world.resource::<diagram_render::DiagramDrawBuffer>();
                let g = world.resource::<GraphWorld>();
                match q.as_str() {
                    Some("snapshot") => Ok(
                        json!({"nodes":g.labels.len(),"edges":g.edges.len(),"selected":g.selected,
                    "palette":g.palette_open,"running":world.resource::<GraphSimConfig>().sim_running}),
                    ),
                    Some("graph") => Ok(
                        json!({"labels":g.labels,"positions":g.positions.iter().map(|p|p.to_array()).collect::<Vec<_>>(),"edges":g.edges,
                        "diagram_vertices":{"depth":draw.depth_vertices.len(),"xray":draw.xray_vertices.len()}}),
                    ),
                    _ => Err(error(-32602, "unknown graph query")),
                }
            },
        )
    });
    driver::serve(
        state,
        |s| &mut s.0,
        |(h, bridge), v| {
            let cmd = match v.as_str() {
                Some("toggle_layout") => GraphCmd::ToggleSim,
                Some("toggle_labels") => GraphCmd::ToggleLabels,
                Some("focus") => GraphCmd::FocusSelected,
                Some("add_node") => GraphCmd::AddNode,
                Some("add_edge") => GraphCmd::AddEdge,
                Some("delete_selected") => GraphCmd::DeleteSelected,
                Some("open_palette") => GraphCmd::SetPaletteOpen(true),
                Some("close_palette") => GraphCmd::SetPaletteOpen(false),
                _ => {
                    let i =
                        v["select"].as_u64().ok_or("expected graph command")?
                            as usize;
                    if i >= h
                        .app
                        .world()
                        .resource::<GraphWorld>()
                        .positions
                        .len()
                    {
                        return Err("unknown node".into());
                    }
                    GraphCmd::SelectNode(i)
                },
            };
            bridge.cmds.send(cmd);
            h.app.update();
            Ok(())
        },
    );
}
