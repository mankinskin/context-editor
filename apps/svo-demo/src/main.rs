//! `svo-demo` — Compressed SVO (Block-DAG) + Ray Tracing + SDF Meshlets + LOD showcase.
//!
//! Demonstrates:
//! - Popcount-packed Block-DAG compression (`CompressedSvo::from_voxel_world`)
//! - All 4 brick-bounded SDF meshlet types (Box, Sphere, Rounded-Box, Torus)
//! - PBR metallic reflections + cone-widened secondary shadow/reflection rays
//! - Live Graphics Debugger heatmaps (Lit, Normals, Depth, Traversal Steps, LOD)
//! - Automated orbital camera rail + zero-physics / zero-editor-tools dependency footprint

use std::sync::OnceLock;
use std::time::Duration;

use bevy::prelude::*;
use dioxus::prelude::*;
use ui_shell::{
    launch_app,
    ui_command_channel,
    ui_state_channel,
    AppShellConfig,
    GlassPanel,
    TreeSection,
    UiCommandSender,
    UiCommands,
    UiInputState,
    UiState,
    UiStateHandle,
};
use voxel_render::{
    DebugViewMode,
    VoxelRenderPlugin,
    VoxelRenderSettings,
};
use voxel_svo::{
    svo::{
        CompressedSvo,
        CompressionStats,
        VoxelMaterial,
        VoxelWorld,
    },
    world::svo_lod::propagate_lod_colors,
};

#[derive(Clone, Debug, Default)]
struct DemoSnapshot {
    fps: f32,
    frame_ms: f32,
    mrays_per_sec: f32,
    stats: CompressionStats,
    view_mode: u32,
    split_ratio: f32,
    orbit_enabled: bool,
    lod_enabled: bool,
    shadow_rays: bool,
    reflection_rays: bool,
    lod_threshold: f32,
}

#[derive(Clone, Debug)]
enum DemoCmd {
    SetViewMode(u32),
    SetSplitRatio(f32),
    SetOrbit(bool),
    SetLodEnabled(bool),
    SetShadowRays(bool),
    SetReflectionRays(bool),
    SetLodThreshold(f32),
}

struct DemoBridge {
    state: UiStateHandle<DemoSnapshot>,
    cmds: UiCommandSender<DemoCmd>,
}

static BRIDGE: OnceLock<DemoBridge> = OnceLock::new();

#[derive(Resource)]
struct OrbitRig {
    enabled: bool,
    angle: f32,
    radius: f32,
    height: f32,
    target: Vec3,
    stats: CompressionStats,
}

/// Build a showcase scene with repeated architectural colonnades (high Block-DAG
/// deduplication) and all 4 SDF meshlet types (Box, Sphere, Rounded-Box, Torus).
fn build_showcase_scene() -> (VoxelWorld, CompressionStats) {
    let mut world = VoxelWorld::new(6); // 64³ resolution

    let floor_a = VoxelMaterial::new(45, 52, 65, 22);
    let floor_b = VoxelMaterial::new(62, 70, 86, 18);
    let chrome = VoxelMaterial {
        r: 210,
        g: 225,
        b: 240,
        roughness: 3,
        metallic: true,
        sdf_type: 2, // rounded-box meshlet
    };
    let gold_sphere = VoxelMaterial {
        r: 245,
        g: 195,
        b: 70,
        roughness: 4,
        metallic: true,
        sdf_type: 1, // sphere meshlet
    };
    let cyan_torus = VoxelMaterial {
        r: 60,
        g: 225,
        b: 240,
        roughness: 6,
        metallic: true,
        sdf_type: 3, // torus meshlet
    };
    let coral_round = VoxelMaterial {
        r: 235,
        g: 95,
        b: 85,
        roughness: 12,
        metallic: false,
        sdf_type: 2, // rounded-box meshlet
    };

    // Checkerboard plinth (massive Block-DAG deduplication across identical 4×4 tiles)
    for x in 4..60 {
        for z in 4..60 {
            let mat = if ((x / 4) + (z / 4)) % 2 == 0 {
                floor_a
            } else {
                floor_b
            };
            world.set_voxel(IVec3::new(x, 2, z), mat);
            world.set_voxel(IVec3::new(x, 3, z), mat);
        }
    }

    // Repeating colonnade of chrome rounded-box pillars
    for &px in &[10, 22, 34, 46, 54] {
        for &pz in &[10, 54] {
            for y in 4..20 {
                world.set_voxel(IVec3::new(px, y, pz), chrome);
                world.set_voxel(IVec3::new(px + 1, y, pz), chrome);
            }
        }
    }

    // Central SDF meshlet gallery: spheres, tori, and bevelled cubes
    for i in 0..5 {
        let x = 16 + i * 8;
        world.set_voxel(IVec3::new(x, 8, 24), gold_sphere);
        world.set_voxel(IVec3::new(x, 8, 32), cyan_torus);
        world.set_voxel(IVec3::new(x, 8, 40), coral_round);
    }

    // Stepped pyramid centerpiece
    for layer in 0..8 {
        let min_c = 24 + layer;
        let max_c = 40 - layer;
        for x in min_c..max_c {
            for z in min_c..max_c {
                if x == min_c || x == max_c - 1 || z == min_c || z == max_c - 1 {
                    world.set_voxel(IVec3::new(x, 4 + layer, z), coral_round);
                }
            }
        }
    }

    propagate_lod_colors(&mut world);

    // Compress into a popcount-packed Block-DAG!
    let compressed = CompressedSvo::from_voxel_world(&world);
    let stats = compressed.stats;
    (compressed.into_voxel_world(), stats)
}

fn setup_demo(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        bevy::core_pipeline::tonemapping::Tonemapping::AcesFitted,
        Transform::from_xyz(32.0, 26.0, 72.0)
            .looking_at(Vec3::new(32.0, 8.0, 32.0), Vec3::Y),
    ));
}

fn update_demo(
    time: Res<Time>,
    ui_input: Res<UiInputState>,
    cmds: Res<UiCommands<DemoCmd>>,
    ui_state: Res<UiState<DemoSnapshot>>,
    windows: Query<&Window>,
    mut rig: ResMut<OrbitRig>,
    mut settings: ResMut<VoxelRenderSettings>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
) {
    for cmd in cmds.drain() {
        match cmd {
            DemoCmd::SetViewMode(m) => {
                settings.debug_view_mode = DebugViewMode::from_u32(m)
            }
            DemoCmd::SetSplitRatio(r) => {
                settings.split_screen_ratio = r.clamp(0.0, 1.0);
            }
            DemoCmd::SetOrbit(v) => rig.enabled = v,
            DemoCmd::SetLodEnabled(v) => settings.lod_enabled = v,
            DemoCmd::SetShadowRays(v) => settings.shadow_rays = v,
            DemoCmd::SetReflectionRays(v) => settings.reflection_rays = v,
            DemoCmd::SetLodThreshold(v) => settings.lod_threshold = v,
        }
    }

    if rig.enabled && !ui_input.pointer_over_ui {
        rig.angle += time.delta_secs() * 0.35;
    }

    if let Ok(mut tf) = cameras.single_mut() {
        let pos = Vec3::new(
            rig.target.x + rig.angle.cos() * rig.radius,
            rig.height,
            rig.target.z + rig.angle.sin() * rig.radius,
        );
        *tf = Transform::from_translation(pos).looking_at(rig.target, Vec3::Y);
    }

    let dt = time.delta_secs().max(1e-6);
    let fps = 1.0 / dt;
    let pixels = windows
        .single()
        .map(|w| (w.physical_width() as f32) * (w.physical_height() as f32))
        .unwrap_or(1280.0 * 720.0);
    ui_state.set(DemoSnapshot {
        fps,
        frame_ms: dt * 1000.0,
        mrays_per_sec: pixels * fps / 1_000_000.0,
        stats: rig.stats,
        view_mode: settings.debug_view_mode as u32,
        split_ratio: settings.split_screen_ratio,
        orbit_enabled: rig.enabled,
        lod_enabled: settings.lod_enabled,
        shadow_rays: settings.shadow_rays,
        reflection_rays: settings.reflection_rays,
        lod_threshold: settings.lod_threshold,
    });
}

#[component]
fn SvoDemoHud() -> Element {
    let mut version = use_signal(|| 0u64);
    let _ = *version.read();

    use_future(move || async move {
        loop {
            futures_timer::Delay::new(Duration::from_millis(200)).await;
            if let Some(b) = BRIDGE.get() {
                let v = b.state.version();
                if v != *version.read() {
                    version.set(v);
                }
            }
        }
    });

    let snap = BRIDGE
        .get()
        .map(|b| b.state.snapshot())
        .unwrap_or_default();

    let send = |cmd: DemoCmd| {
        if let Some(b) = BRIDGE.get() {
            b.cmds.send(cmd);
        }
    };

    let ratio = snap.stats.ratio();
    let raw_kb = snap.stats.raw_bytes() as f32 / 1024.0;
    let dag_kb = snap.stats.dag_bytes() as f32 / 1024.0;

    rsx! {
        div { class: "fixed top-4 right-4 w-72 pointer-events-auto ui-interactive",
            GlassPanel { title: "SVO / Block-DAG Showcase".to_string(),
                div { class: "space-y-1 text-xs",
                    TreeSection { label: "Performance".to_string(), default_open: true,
                        div { class: "flex justify-between text-white/75",
                            span { "FPS" }
                            span { class: "font-mono text-green-400", "{snap.fps:.0}" }
                        }
                        div { class: "flex justify-between text-white/75",
                            span { "Frame" }
                            span { class: "font-mono", "{snap.frame_ms:.2} ms" }
                        }
                        div { class: "flex justify-between text-white/75",
                            span { "Primary Rays" }
                            span { class: "font-mono text-cyan-300", "{snap.mrays_per_sec:.1} MRays/s" }
                        }
                    }

                    TreeSection { label: "Block-DAG Compression".to_string(), default_open: true,
                        div { class: "flex justify-between text-white/75",
                            span { "Raw 8-slot" }
                            span { class: "font-mono", "{snap.stats.raw_nodes} ({raw_kb:.1} KB)" }
                        }
                        div { class: "flex justify-between text-white/75",
                            span { "Popcount" }
                            span { class: "font-mono", "{snap.stats.compact_nodes} nodes" }
                        }
                        div { class: "flex justify-between text-white/75",
                            span { "DAG Final" }
                            span { class: "font-mono text-cyan-300", "{snap.stats.dag_nodes} ({dag_kb:.1} KB)" }
                        }
                        div { class: "flex justify-between text-white/75",
                            span { "Ratio" }
                            span { class: "font-mono text-amber-300", "{ratio:.2}x smaller" }
                        }
                    }

                    TreeSection { label: "Debug View Mode".to_string(), default_open: true,
                        div { class: "flex flex-wrap gap-1",
                            for (label, mode_id) in DebugViewMode::ALL {
                                button {
                                    "data-build": option_env!("CTX_BUILD_FINGERPRINT").unwrap_or("dev"),
                                    "aria-pressed": if snap.view_mode == mode_id { "true" } else { "false" },
                                    class: if snap.view_mode == mode_id {
                                        "px-2 py-0.5 rounded bg-cyan-500/35 border border-cyan-400 text-white text-[10px]"
                                    } else {
                                        "px-2 py-0.5 rounded bg-white/5 border border-white/10 text-white/60 hover:text-white text-[10px]"
                                    },
                                    onclick: move |_| send(DemoCmd::SetViewMode(mode_id)),
                                    "{label}"
                                }
                            }
                        }
                        if snap.view_mode != 0 {
                            div { class: "pt-1.5 space-y-0.5",
                                div { class: "flex justify-between text-white/70 text-[10px]",
                                    span { "Split (Lit | Debug)" }
                                    span { class: "font-mono", "{(snap.split_ratio * 100.0) as u32}%" }
                                }
                                input {
                                    r#type: "range",
                                    min: "0",
                                    max: "100",
                                    value: "{(snap.split_ratio * 100.0) as u32}",
                                    class: "w-full accent-cyan-400",
                                    oninput: move |evt| {
                                        if let Ok(v) = evt.value().parse::<f32>() {
                                            send(DemoCmd::SetSplitRatio(v / 100.0));
                                        }
                                    },
                                }
                            }
                        }
                    }

                    TreeSection { label: "Ray Tracer & Camera".to_string(), default_open: true,
                        label { class: "flex items-center gap-2 cursor-pointer text-white/75",
                            input {
                                r#type: "checkbox",
                                checked: snap.orbit_enabled,
                                onclick: move |_| send(DemoCmd::SetOrbit(!snap.orbit_enabled)),
                            }
                            "Orbit Camera Rail"
                        }
                        label { class: "flex items-center gap-2 cursor-pointer text-white/75",
                            input {
                                r#type: "checkbox",
                                checked: snap.shadow_rays,
                                onclick: move |_| send(DemoCmd::SetShadowRays(!snap.shadow_rays)),
                            }
                            "Cone-Widened Shadows"
                        }
                        label { class: "flex items-center gap-2 cursor-pointer text-white/75",
                            input {
                                r#type: "checkbox",
                                checked: snap.reflection_rays,
                                onclick: move |_| send(DemoCmd::SetReflectionRays(!snap.reflection_rays)),
                            }
                            "Metallic Reflections"
                        }
                        label { class: "flex items-center gap-2 cursor-pointer text-white/75",
                            input {
                                r#type: "checkbox",
                                checked: snap.lod_enabled,
                                onclick: move |_| send(DemoCmd::SetLodEnabled(!snap.lod_enabled)),
                            }
                            "Hierarchical LOD"
                        }
                        div { class: "flex items-center justify-between text-white/75 pt-1",
                            span { "LOD px: {snap.lod_threshold:.1}" }
                            div { class: "flex gap-1",
                                button {
                                    class: "px-1.5 py-0.5 rounded bg-white/10 hover:bg-white/20 text-white",
                                    onclick: move |_| send(DemoCmd::SetLodThreshold((snap.lod_threshold - 2.0).max(1.0))),
                                    "-"
                                }
                                button {
                                    class: "px-1.5 py-0.5 rounded bg-white/10 hover:bg-white/20 text-white",
                                    onclick: move |_| send(DemoCmd::SetLodThreshold((snap.lod_threshold + 2.0).min(64.0))),
                                    "+"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn main() {
    let (voxel_world, stats) = build_showcase_scene();
    let (ui_state, state_handle) = ui_state_channel(DemoSnapshot {
        stats,
        orbit_enabled: true,
        lod_enabled: true,
        shadow_rays: true,
        reflection_rays: true,
        lod_threshold: 16.0,
        ..Default::default()
    });
    let (ui_cmds, cmd_sender) = ui_command_channel::<DemoCmd>();
    let _ = BRIDGE.set(DemoBridge {
        state: state_handle,
        cmds: cmd_sender,
    });

    launch_app(
        AppShellConfig {
            title: "SVO / Block-DAG / SDF Meshlets Showcase".to_string(),
            ..Default::default()
        },
        SvoDemoHud,
        move |app| {
            install_demo(app, voxel_world, stats, ui_state, ui_cmds);
            app.add_plugins(VoxelRenderPlugin);
        },
    );
}

fn install_demo(
    app: &mut App,
    voxel_world: VoxelWorld,
    stats: CompressionStats,
    ui_state: UiState<DemoSnapshot>,
    ui_cmds: UiCommands<DemoCmd>,
) {
    app.insert_resource(voxel_world);
    app.insert_resource(VoxelRenderSettings {
        compact_dag: true,
        shadow_rays: true,
        reflection_rays: true,
        lod_enabled: true,
        ..Default::default()
    });
    app.insert_resource(OrbitRig {
        enabled: true,
        angle: 0.7,
        radius: 44.0,
        height: 24.0,
        target: Vec3::new(32.0, 8.0, 32.0),
        stats,
    });
    app.insert_resource(ui_state);
    app.insert_resource(ui_cmds);
    app.add_systems(Startup, setup_demo);
    app.add_systems(Update, update_demo);
}

#[cfg(test)]
mod interaction {
    use super::*;

    #[test]
    fn showcase_controls() {
        let (world, stats) = build_showcase_scene();
        let (state, hud) = ui_state_channel(DemoSnapshot::default());
        let (commands, sender) = ui_command_channel();
        let mut app = App::new();
        app.init_resource::<Time>().init_resource::<UiInputState>();
        install_demo(&mut app, world, stats, state, commands);
        let advance = |app: &mut App| {
            app.world_mut().resource_mut::<Time>().advance_by(Duration::from_millis(100));
            app.update();
        };
        advance(&mut app);
        let before = hud.snapshot();
        assert_eq!(before.view_mode, DebugViewMode::Lit as u32);
        assert!(before.orbit_enabled && before.lod_enabled);
        let angle = app.world().resource::<OrbitRig>().angle;
        sender.send(DemoCmd::SetViewMode(DebugViewMode::Normals as u32));
        sender.send(DemoCmd::SetOrbit(false));
        sender.send(DemoCmd::SetLodEnabled(false));
        advance(&mut app);
        let paused = hud.snapshot();
        assert_eq!(paused.view_mode, DebugViewMode::Normals as u32);
        assert!(!paused.orbit_enabled && !paused.lod_enabled);
        assert_eq!(app.world().resource::<OrbitRig>().angle, angle);
        sender.send(DemoCmd::SetViewMode(DebugViewMode::Lit as u32));
        sender.send(DemoCmd::SetOrbit(true));
        sender.send(DemoCmd::SetLodEnabled(true));
        advance(&mut app);
        let after = hud.snapshot();
        assert_eq!(after.view_mode, before.view_mode);
        assert!(after.orbit_enabled && after.lod_enabled);
        assert!(app.world().resource::<OrbitRig>().angle > angle);
    }
}

#[test]
#[cfg(all(debug_assertions, feature = "e2e-brp", not(target_arch = "wasm32")))]
#[ignore = "requires explicit authenticated local controller"]
fn serve() {
    use context_test_native::{
        driver,
        error,
        serde_json::{
            self,
            json,
        },
        support::*,
    };
    let (world, stats) = build_showcase_scene();
    let (ui, handle) = ui_state_channel(DemoSnapshot::default());
    let (commands, sender) = ui_command_channel();
    let mut app = App::new();
    app.add_plugins(HeadlessCorePlugins::default());
    app.init_resource::<UiInputState>();
    install_demo(&mut app, world, stats, ui, commands);
    driver::configure(
        &mut app,
        option_env!("CTX_BUILD_FINGERPRINT"),
        "svo-demo/showcase",
        json!(["lit","normals","depth","steps","lod_view",{"lod":"bool","orbit":"bool","shadow":"bool","reflection":"bool"}]),
        json!([{"op":"domain","command":"normals"}]),
        |world, q| {
            let vox = world.resource::<VoxelWorld>();
            if q["kind"] == "nodes" {
                let skip = q["offset"].as_u64().unwrap_or(0) as usize;
                let rows=vox.nodes.iter().enumerate().skip(skip).take(64).map(|(index,n)|json!({"index":index,"child_pointer":n.child_pointer,"color_data":n.color_data})).collect::<Vec<_>>();
                return Ok(
                    json!({"root":vox.root_index,"depth":vox.max_depth,"total":vox.nodes.len(),"items":rows}),
                );
            }
            if let Some(cell) = q.get("voxel") {
                let xyz: [i32; 3] = serde_json::from_value(cell.clone())
                    .map_err(|_| error(-32602, "expected cell index"))?;
                if !xyz.iter().all(|i| (0..1 << vox.max_depth).contains(i)) {
                    return Err(error(-32602, "outside volume"));
                }
                return Ok(
                    json!({"cell":xyz,"material":vox.get_voxel(xyz.into()).map(|m|json!({
                        "rgb":[m.r,m.g,m.b],"roughness":m.roughness,"metallic":m.metallic,"sdf":m.sdf_type
                    }))}),
                );
            }
            if q != "snapshot" {
                return Err(error(-32602, "expected snapshot or voxel"));
            }
            let rig = world.resource::<OrbitRig>();
            let settings = world.resource::<VoxelRenderSettings>();
            Ok(
                json!({"nodes":vox.nodes.len(),"depth":vox.max_depth,"raw_bytes":rig.stats.raw_bytes(),
                "dag_bytes":rig.stats.dag_bytes(),"view":settings.debug_view_mode as u32,"orbit":rig.enabled,
                "angle":rig.angle,"lod":settings.lod_enabled,"shadows":settings.shadow_rays,"reflections":settings.reflection_rays}),
            )
        },
    );
    app.update();
    let scenario = ScenarioDescriptor {
        id: "svo-demo/showcase".into(),
        app: "svo-demo".into(),
        fixture: "showcase".into(),
        seed: 0,
        viewport: Default::default(),
        required_capabilities: vec![],
        diagnostic_channels: vec![],
    };
    let state = (
        HeadlessAppHarness::new(app, scenario, 0),
        DemoBridge {
            state: handle,
            cmds: sender,
        },
    );
    driver::serve(
        state,
        |s| &mut s.0,
        |(h, b), v| {
            let cmd = match v.as_str() {
                Some("lit") => DemoCmd::SetViewMode(0),
                Some("normals") => DemoCmd::SetViewMode(1),
                Some("depth") => DemoCmd::SetViewMode(2),
                Some("steps") => DemoCmd::SetViewMode(3),
                Some("lod_view") => DemoCmd::SetViewMode(4),
                _ if v["lod"].is_boolean() =>
                    DemoCmd::SetLodEnabled(v["lod"] == true),
                _ if v["orbit"].is_boolean() =>
                    DemoCmd::SetOrbit(v["orbit"] == true),
                _ if v["shadow"].is_boolean() =>
                    DemoCmd::SetShadowRays(v["shadow"] == true),
                _ if v["reflection"].is_boolean() =>
                    DemoCmd::SetReflectionRays(v["reflection"] == true),
                _ => return Err("unknown demo command".into()),
            };
            b.cmds.send(cmd);
            h.app.update();
            Ok(())
        },
    );
}
