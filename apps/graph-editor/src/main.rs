//! `graph-editor` — Interactive 3D Force-Directed Graph Editor.
//!
//! Demonstrates that `crates/ui-shell` cleanly hosts non-voxel Bevy 3D
//! applications using standard `bevy_pbr` meshes + `bevy_gizmos` + Dioxus HUD.

use std::sync::OnceLock;
use std::time::Duration;

use bevy::input::mouse::{
    MouseMotion,
    MouseWheel,
};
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

#[derive(Clone, Debug)]
struct GraphNodeInfo {
    id: usize,
    label: String,
    degree: usize,
}

#[derive(Clone, Debug, Default)]
struct GraphSnapshot {
    node_count: usize,
    edge_count: usize,
    energy: f32,
    sim_running: bool,
    selected: Option<usize>,
    nodes: Vec<GraphNodeInfo>,
}

#[derive(Clone, Debug)]
enum GraphCmd {
    ToggleSim,
    AddNode,
    AddEdge,
    DeleteSelected,
    SelectNode(usize),
    LoadPreset(u32),
}

struct GraphBridge {
    state: UiStateHandle<GraphSnapshot>,
    cmds: UiCommandSender<GraphCmd>,
}

static BRIDGE: OnceLock<GraphBridge> = OnceLock::new();

#[derive(Resource)]
struct GraphWorld {
    labels: Vec<String>,
    positions: Vec<Vec3>,
    velocities: Vec<Vec3>,
    edges: Vec<(usize, usize)>,
    entities: Vec<Entity>,
    selected: Option<usize>,
    sim_running: bool,
    energy: f32,
    rng_state: u64,
}

impl GraphWorld {
    fn next_f32(&mut self) -> f32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.rng_state >> 40) as f32) / ((1u32 << 24) as f32)
    }

    fn degree(&self, idx: usize) -> usize {
        self.edges
            .iter()
            .filter(|&&(a, b)| a == idx || b == idx)
            .count()
    }
}

#[derive(Resource)]
struct GraphAssets {
    sphere: Handle<Mesh>,
    normal_mat: Handle<StandardMaterial>,
    selected_mat: Handle<StandardMaterial>,
}

#[derive(Resource)]
struct OrbitCamera {
    yaw: f32,
    pitch: f32,
    distance: f32,
}

fn spawn_preset(
    preset: u32,
    commands: &mut Commands,
    assets: &GraphAssets,
    graph: &mut GraphWorld,
) {
    for e in graph.entities.drain(..) {
        commands.entity(e).despawn();
    }
    graph.labels.clear();
    graph.positions.clear();
    graph.velocities.clear();
    graph.edges.clear();
    graph.selected = Some(0);

    let (count, edges): (usize, Vec<(usize, usize)>) = match preset {
        1 => {
            // Ring with cross-chords
            let n = 12;
            let mut e = (0..n).map(|i| (i, (i + 1) % n)).collect::<Vec<_>>();
            for i in (0..n).step_by(3) {
                e.push((i, (i + 5) % n));
            }
            (n, e)
        }
        2 => {
            // Binary hierarchy tree
            let n = 15;
            let mut e = Vec::new();
            for i in 0..7 {
                e.push((i, 2 * i + 1));
                e.push((i, 2 * i + 2));
            }
            (n, e)
        }
        _ => {
            // Dual cluster bridge
            let mut e = Vec::new();
            for i in 0..6 {
                for j in (i + 1)..6 {
                    if (i + j) % 2 == 0 {
                        e.push((i, j));
                    }
                }
            }
            for i in 6..12 {
                for j in (i + 1)..12 {
                    if (i + j) % 2 == 1 {
                        e.push((i, j));
                    }
                }
            }
            e.push((2, 7));
            e.push((5, 9));
            (12, e)
        }
    };

    for i in 0..count {
        let pos = Vec3::new(
            (graph.next_f32() - 0.5) * 8.0,
            (graph.next_f32() - 0.5) * 8.0,
            (graph.next_f32() - 0.5) * 8.0,
        );
        let mat = if graph.selected == Some(i) {
            assets.selected_mat.clone()
        } else {
            assets.normal_mat.clone()
        };
        let entity = commands
            .spawn((
                Mesh3d(assets.sphere.clone()),
                MeshMaterial3d(mat),
                Transform::from_translation(pos),
            ))
            .id();
        graph.labels.push(format!("Node {}", i));
        graph.positions.push(pos);
        graph.velocities.push(Vec3::ZERO);
        graph.entities.push(entity);
    }
    graph.edges = edges;
}

fn setup_graph_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let assets = GraphAssets {
        sphere: meshes.add(Sphere::new(0.42)),
        normal_mat: materials.add(StandardMaterial {
            base_color: Color::srgb(0.22, 0.72, 0.96),
            perceptual_roughness: 0.3,
            metallic: 0.2,
            ..default()
        }),
        selected_mat: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.65, 0.18),
            emissive: LinearRgba::rgb(0.8, 0.35, 0.05),
            perceptual_roughness: 0.25,
            ..default()
        }),
    };

    let mut graph = GraphWorld {
        labels: Vec::new(),
        positions: Vec::new(),
        velocities: Vec::new(),
        edges: Vec::new(),
        entities: Vec::new(),
        selected: Some(0),
        sim_running: true,
        energy: 0.0,
        rng_state: 0x1234_5678_9ABC_DEF0,
    };

    spawn_preset(0, &mut commands, &assets, &mut graph);

    commands.insert_resource(assets);
    commands.insert_resource(graph);
    commands.insert_resource(OrbitCamera {
        yaw: 0.6,
        pitch: 0.35,
        distance: 18.0,
    });

    commands.spawn((
        PointLight {
            intensity: 4_000_000.0,
            range: 80.0,
            ..default()
        },
        Transform::from_xyz(12.0, 16.0, 14.0),
    ));
    commands.spawn((
        Camera3d::default(),
        bevy::core_pipeline::tonemapping::Tonemapping::AcesFitted,
        Transform::from_xyz(12.0, 7.0, 14.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn update_graph(
    mut commands: Commands,
    time: Res<Time>,
    ui_input: Res<UiInputState>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mut motion_evr: MessageReader<MouseMotion>,
    mut wheel_evr: MessageReader<MouseWheel>,
    cmds: Res<UiCommands<GraphCmd>>,
    ui_state: Res<UiState<GraphSnapshot>>,
    assets: Res<GraphAssets>,
    mut graph: ResMut<GraphWorld>,
    mut orbit: ResMut<OrbitCamera>,
    mut transforms: Query<&mut Transform, Without<Camera3d>>,
    mut mats: Query<&mut MeshMaterial3d<StandardMaterial>>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
    mut gizmos: Gizmos,
) {
    // 1. Drain UI commands
    for cmd in cmds.drain() {
        match cmd {
            GraphCmd::ToggleSim => graph.sim_running = !graph.sim_running,
            GraphCmd::AddNode => {
                let id = graph.positions.len();
                let pos = Vec3::new(
                    (graph.next_f32() - 0.5) * 6.0,
                    (graph.next_f32() - 0.5) * 6.0,
                    (graph.next_f32() - 0.5) * 6.0,
                );
                let entity = commands
                    .spawn((
                        Mesh3d(assets.sphere.clone()),
                        MeshMaterial3d(assets.normal_mat.clone()),
                        Transform::from_translation(pos),
                    ))
                    .id();
                graph.labels.push(format!("Node {}", id));
                graph.positions.push(pos);
                graph.velocities.push(Vec3::ZERO);
                graph.entities.push(entity);
                if let Some(sel) = graph.selected {
                    if sel < id {
                        graph.edges.push((sel, id));
                    }
                } else if id > 0 {
                    graph.edges.push((id - 1, id));
                }
                graph.selected = Some(id);
            }
            GraphCmd::AddEdge => {
                let n = graph.positions.len();
                if n >= 2 {
                    let a = graph.selected.unwrap_or(0) % n;
                    let b = ((graph.next_f32() * n as f32) as usize) % n;
                    if a != b
                        && !graph
                            .edges
                            .iter()
                            .any(|&(u, v)| (u == a && v == b) || (u == b && v == a))
                    {
                        graph.edges.push((a, b));
                    }
                }
            }
            GraphCmd::DeleteSelected => {
                if let Some(sel) = graph.selected {
                    if sel < graph.entities.len() {
                        let e = graph.entities.remove(sel);
                        commands.entity(e).despawn();
                        graph.labels.remove(sel);
                        graph.positions.remove(sel);
                        graph.velocities.remove(sel);
                        graph.edges.retain(|&(a, b)| a != sel && b != sel);
                        for (a, b) in &mut graph.edges {
                            if *a > sel {
                                *a -= 1;
                            }
                            if *b > sel {
                                *b -= 1;
                            }
                        }
                        graph.selected = if graph.entities.is_empty() {
                            None
                        } else {
                            Some(sel.min(graph.entities.len() - 1))
                        };
                    }
                }
            }
            GraphCmd::SelectNode(id) => {
                if id < graph.positions.len() {
                    graph.selected = Some(id);
                }
            }
            GraphCmd::LoadPreset(p) => {
                spawn_preset(p, &mut commands, &assets, &mut graph);
            }
        }
    }

    // 2. Orbit camera (only when pointer is outside the 2D HUD)
    if !ui_input.pointer_over_ui {
        if mouse_buttons.pressed(MouseButton::Left)
            || mouse_buttons.pressed(MouseButton::Right)
        {
            for ev in motion_evr.read() {
                orbit.yaw -= ev.delta.x * 0.008;
                orbit.pitch = (orbit.pitch + ev.delta.y * 0.008).clamp(-1.4, 1.4);
            }
        } else {
            motion_evr.clear();
        }
        for ev in wheel_evr.read() {
            orbit.distance = (orbit.distance - ev.y * 1.2).clamp(5.0, 50.0);
        }
    } else {
        motion_evr.clear();
        wheel_evr.clear();
    }

    if let Ok(mut cam_tf) = cameras.single_mut() {
        let pos = Vec3::new(
            orbit.distance * orbit.pitch.cos() * orbit.yaw.sin(),
            orbit.distance * orbit.pitch.sin(),
            orbit.distance * orbit.pitch.cos() * orbit.yaw.cos(),
        );
        *cam_tf = Transform::from_translation(pos).looking_at(Vec3::ZERO, Vec3::Y);
    }

    // 3. Force-directed 3D layout step
    let dt = time.delta_secs().min(0.033);
    let n = graph.positions.len();
    if graph.sim_running && n > 1 {
        let mut forces = vec![Vec3::ZERO; n];
        // Coulomb repulsion
        for i in 0..n {
            for j in (i + 1)..n {
                let d = graph.positions[i] - graph.positions[j];
                let dist_sq = d.length_squared().max(0.25);
                let f = d.normalize_or_zero() * (14.0 / dist_sq);
                forces[i] += f;
                forces[j] -= f;
            }
            // Gentle centering
            forces[i] -= graph.positions[i] * 0.35;
        }
        // Hooke springs along edges
        for &(a, b) in &graph.edges {
            if a < n && b < n {
                let d = graph.positions[b] - graph.positions[a];
                let len = d.length().max(0.01);
                let stretch = len - 3.2;
                let f = (d / len) * (stretch * 1.8);
                forces[a] += f;
                forces[b] -= f;
            }
        }
        let mut energy = 0.0f32;
        for i in 0..n {
            let vel = (graph.velocities[i] + forces[i] * dt) * 0.88;
            graph.velocities[i] = vel;
            graph.positions[i] += vel * dt;
            energy += vel.length_squared();
        }
        graph.energy = energy;
    }

    // 4. Sync Bevy mesh transforms, selection highlight, and draw gizmo edges
    for (i, &entity) in graph.entities.iter().enumerate() {
        if let Ok(mut tf) = transforms.get_mut(entity) {
            tf.translation = graph.positions[i];
        }
        if let Ok(mut mat) = mats.get_mut(entity) {
            mat.0 = if graph.selected == Some(i) {
                assets.selected_mat.clone()
            } else {
                assets.normal_mat.clone()
            };
        }
    }
    for &(a, b) in &graph.edges {
        if a < n && b < n {
            let highlighted =
                graph.selected == Some(a) || graph.selected == Some(b);
            let col = if highlighted {
                Color::srgb(1.0, 0.78, 0.3)
            } else {
                Color::srgba(0.55, 0.78, 0.95, 0.75)
            };
            gizmos.line(graph.positions[a], graph.positions[b], col);
        }
    }

    // 5. Publish typed snapshot to Dioxus HUD
    let nodes = (0..n)
        .map(|i| GraphNodeInfo {
            id: i,
            label: graph.labels[i].clone(),
            degree: graph.degree(i),
        })
        .collect();
    ui_state.set(GraphSnapshot {
        node_count: n,
        edge_count: graph.edges.len(),
        energy: graph.energy,
        sim_running: graph.sim_running,
        selected: graph.selected,
        nodes,
    });
}

#[component]
fn GraphEditorHud() -> Element {
    let mut version = use_signal(|| 0u64);
    let _ = *version.read();

    use_future(move || async move {
        loop {
            futures_timer::Delay::new(Duration::from_millis(150)).await;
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

    let send = |cmd: GraphCmd| {
        if let Some(b) = BRIDGE.get() {
            b.cmds.send(cmd);
        }
    };

    rsx! {
        div { class: "fixed top-4 left-4 w-72 pointer-events-auto ui-interactive",
            GlassPanel { title: "3D Graph Editor".to_string(),
                div { class: "space-y-1.5 text-xs",
                    TreeSection { label: "Topology".to_string(), default_open: true,
                        div { class: "flex justify-between text-white/75",
                            span { "Nodes" }
                            span { class: "font-mono text-cyan-300", "{snap.node_count}" }
                        }
                        div { class: "flex justify-between text-white/75",
                            span { "Edges" }
                            span { class: "font-mono text-cyan-300", "{snap.edge_count}" }
                        }
                        div { class: "flex justify-between text-white/75",
                            span { "Kinetic Energy" }
                            span { class: "font-mono", "{snap.energy:.2}" }
                        }
                    }

                    TreeSection { label: "Actions".to_string(), default_open: true,
                        div { class: "flex flex-wrap gap-1",
                            button {
                                class: "px-2 py-1 rounded bg-cyan-500/30 border border-cyan-400/60 text-white text-[10px]",
                                onclick: move |_| send(GraphCmd::AddNode),
                                "+ Node"
                            }
                            button {
                                class: "px-2 py-1 rounded bg-white/10 border border-white/20 text-white text-[10px]",
                                onclick: move |_| send(GraphCmd::AddEdge),
                                "+ Edge"
                            }
                            button {
                                class: "px-2 py-1 rounded bg-red-500/25 border border-red-400/50 text-white text-[10px]",
                                onclick: move |_| send(GraphCmd::DeleteSelected),
                                "Delete"
                            }
                            button {
                                class: "px-2 py-1 rounded bg-white/10 border border-white/20 text-white text-[10px]",
                                onclick: move |_| send(GraphCmd::ToggleSim),
                                if snap.sim_running { "Pause Layout" } else { "Resume Layout" }
                            }
                        }
                        div { class: "flex gap-1 pt-1",
                            for (label, id) in [("Clusters", 0u32), ("Ring", 1u32), ("Tree", 2u32)] {
                                button {
                                    class: "px-1.5 py-0.5 rounded bg-white/5 hover:bg-white/15 border border-white/15 text-white/75 text-[10px]",
                                    onclick: move |_| send(GraphCmd::LoadPreset(id)),
                                    "{label}"
                                }
                            }
                        }
                    }

                    TreeSection { label: "Nodes (Drag 3D to Orbit)".to_string(), default_open: true,
                        div { class: "max-h-44 overflow-y-auto space-y-0.5",
                            for node in snap.nodes.iter() {
                                {
                                    let id = node.id;
                                    let selected = snap.selected == Some(id);
                                    let cls = if selected {
                                        "w-full flex justify-between px-1.5 py-0.5 rounded bg-amber-500/30 border border-amber-400/60 text-white text-[10px]"
                                    } else {
                                        "w-full flex justify-between px-1.5 py-0.5 rounded bg-white/5 hover:bg-white/10 text-white/70 text-[10px]"
                                    };
                                    rsx! {
                                        button {
                                            class: "{cls}",
                                            onclick: move |_| send(GraphCmd::SelectNode(id)),
                                            span { "{node.label}" }
                                            span { class: "font-mono text-white/50", "deg {node.degree}" }
                                        }
                                    }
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
    let (ui_state, state_handle) = ui_state_channel(GraphSnapshot::default());
    let (ui_cmds, cmd_sender) = ui_command_channel::<GraphCmd>();
    let _ = BRIDGE.set(GraphBridge {
        state: state_handle,
        cmds: cmd_sender,
    });

    launch_app(
        AppShellConfig {
            title: "3D Graph Editor".to_string(),
            ..Default::default()
        },
        GraphEditorHud,
        move |app| {
            app.insert_resource(ui_state);
            app.insert_resource(ui_cmds);
            app.add_systems(Startup, setup_graph_scene);
            app.add_systems(Update, update_graph);
        },
    );
}
