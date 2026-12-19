//! Graph topology, force-directed layout simulation, `diagram-render` edge &
//! containment AABB rendering, and `kernel-introspect` bridge for
//! `apps/graph-editor`.

use std::sync::OnceLock;

use bevy::prelude::*;
use camera_rig::{
    CameraFocusHint,
    CameraModeKind,
    CameraPose,
    CameraRigSettings,
};
use diagram_render::DiagramDrawBuffer;
use kernel_input::{
    ActionState,
    CameraAction,
    GlobalAction,
    UiInputGate,
};
use kernel_introspect::{
    CapturedLogLevel,
    FrameMetrics,
    Inspectable,
    InspectableRegistry,
    InspectorEdit,
    InspectorSection,
    LogRingBuffer,
    SelectedEntities,
};
use ui_shell::{
    LogEntry,
    LogLevel,
    UiCommandSender,
    UiCommands,
    UiState,
    UiStateHandle,
};

use crate::keymap::{
    GraphEditorAction,
    GraphToolAction,
};

/// Inspectable force-directed layout & visualization parameters.
#[derive(Resource, Clone, Debug, Inspectable)]
#[inspect(id = "graph_layout", title = "Graph Layout", default_open = true)]
pub struct GraphSimConfig {
    /// Pause or resume the 3D force-directed layout simulation.
    #[inspect(label = "Simulate Layout")]
    pub sim_running: bool,
    /// Show 2D projected node labels in the viewport overlay.
    #[inspect(label = "Show Labels")]
    pub show_labels: bool,
    /// Draw cluster containment AABBs via `diagram-render`.
    #[inspect(label = "Cluster Bounds")]
    pub show_cluster_bounds: bool,
    /// Coulomb repulsion strength between node pairs.
    #[inspect(range(min = 1.0, max = 40.0, step = 1.0), label = "Repulsion")]
    pub repulsion: f32,
    /// Hooke spring stiffness along graph edges.
    #[inspect(range(min = 0.2, max = 6.0, step = 0.2), label = "Spring K")]
    pub spring_k: f32,
    /// Target rest length for spring edges in world units.
    #[inspect(range(min = 1.0, max = 8.0, step = 0.2), label = "Rest Length")]
    pub rest_length: f32,
    /// Per-step velocity damping factor in `(0.5, 0.99)`.
    #[inspect(range(min = 0.5, max = 0.99, step = 0.02), label = "Damping")]
    pub damping: f32,
}

impl Default for GraphSimConfig {
    fn default() -> Self {
        Self {
            sim_running: true,
            show_labels: true,
            show_cluster_bounds: true,
            repulsion: 14.0,
            spring_k: 1.8,
            rest_length: 3.2,
            damping: 0.88,
        }
    }
}

#[derive(Clone, Debug)]
pub struct GraphNodeInfo {
    pub id: usize,
    pub label: String,
    pub cluster: u8,
    pub degree: usize,
    pub center_px: Option<Vec2>,
    pub screen_pos: Option<(f32, f32)>,
}

#[derive(Clone, Debug, Default)]
pub struct GraphSnapshot {
    pub node_count: usize,
    pub edge_count: usize,
    pub energy: f32,
    pub fps: f32,
    pub sim_running: bool,
    pub show_labels: bool,
    pub camera_mode: CameraModeKind,
    pub palette_open: bool,
    pub selected: Option<usize>,
    pub status: String,
    pub nodes: Vec<GraphNodeInfo>,
    pub inspector_sections: Vec<InspectorSection>,
    pub logs: Vec<LogEntry>,
}

#[derive(Clone, Debug)]
pub enum GraphCmd {
    ToggleSim,
    ToggleLabels,
    AddNode,
    AddEdge,
    DeleteSelected,
    SelectNode(usize),
    FocusSelected,
    SetCameraMode(CameraModeKind),
    LoadPreset(u32),
    SetPaletteOpen(bool),
    DispatchPalette(String),
    ApplyInspectorEdit(InspectorEdit),
    ClearLogs,
}

pub struct GraphBridge {
    pub state: UiStateHandle<GraphSnapshot>,
    pub cmds: UiCommandSender<GraphCmd>,
}

pub static BRIDGE: OnceLock<GraphBridge> = OnceLock::new();

#[derive(Resource)]
pub struct GraphWorld {
    pub labels: Vec<String>,
    pub clusters: Vec<u8>,
    pub positions: Vec<Vec3>,
    pub velocities: Vec<Vec3>,
    pub edges: Vec<(usize, usize)>,
    pub entities: Vec<Entity>,
    pub selected: Option<usize>,
    pub palette_open: bool,
    pub energy: f32,
    pub rng_state: u64,
    pub status: String,
}

impl Default for GraphWorld {
    fn default() -> Self {
        Self {
            labels: Vec::new(),
            clusters: Vec::new(),
            positions: Vec::new(),
            velocities: Vec::new(),
            edges: Vec::new(),
            entities: Vec::new(),
            selected: Some(0),
            palette_open: false,
            energy: 0.0,
            rng_state: 0x1234_5678_9ABC_DEF0,
            status: "Loaded preset: Dual Clusters".to_string(),
        }
    }
}

impl GraphWorld {
    pub fn next_f32(&mut self) -> f32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.rng_state >> 40) as f32) / ((1u32 << 24) as f32)
    }

    pub fn degree(&self, idx: usize) -> usize {
        self.edges
            .iter()
            .filter(|&&(a, b)| a == idx || b == idx)
            .count()
    }

    /// Run one force-directed layout step and return total kinetic energy.
    pub fn step_forces(&mut self, cfg: &GraphSimConfig, dt: f32) -> f32 {
        let n = self.positions.len();
        if n <= 1 {
            self.energy = 0.0;
            return 0.0;
        }
        let mut forces = vec![Vec3::ZERO; n];
        for i in 0..n {
            for j in (i + 1)..n {
                let d = self.positions[i] - self.positions[j];
                let dist_sq = d.length_squared().max(0.25);
                let f = d.normalize_or_zero() * (cfg.repulsion / dist_sq);
                forces[i] += f;
                forces[j] -= f;
            }
            forces[i] -= self.positions[i] * 0.35;
        }
        for &(a, b) in &self.edges {
            if a < n && b < n {
                let d = self.positions[b] - self.positions[a];
                let len = d.length().max(0.01);
                let stretch = len - cfg.rest_length;
                let f = (d / len) * (stretch * cfg.spring_k);
                forces[a] += f;
                forces[b] -= f;
            }
        }
        let mut energy = 0.0f32;
        for i in 0..n {
            let vel = (self.velocities[i] + forces[i] * dt) * cfg.damping;
            self.velocities[i] = vel;
            self.positions[i] += vel * dt;
            energy += vel.length_squared();
        }
        self.energy = energy;
        energy
    }

    /// Remove node `sel` and re-index all remaining edges cleanly.
    pub fn remove_node_data(&mut self, sel: usize) -> Option<Entity> {
        if sel >= self.positions.len() {
            return None;
        }
        let entity = if sel < self.entities.len() {
            Some(self.entities.remove(sel))
        } else {
            None
        };
        self.labels.remove(sel);
        self.clusters.remove(sel);
        self.positions.remove(sel);
        self.velocities.remove(sel);
        self.edges.retain(|&(a, b)| a != sel && b != sel);
        for (a, b) in &mut self.edges {
            if *a > sel {
                *a -= 1;
            }
            if *b > sel {
                *b -= 1;
            }
        }
        self.selected = if self.positions.is_empty() {
            None
        } else {
            Some(sel.min(self.positions.len() - 1))
        };
        entity
    }
}

#[derive(Resource)]
pub struct GraphAssets {
    pub sphere: Handle<Mesh>,
    pub normal_mat: Handle<StandardMaterial>,
    pub cluster_b_mat: Handle<StandardMaterial>,
    pub selected_mat: Handle<StandardMaterial>,
}

pub fn spawn_preset(
    preset: u32,
    commands: &mut Commands,
    assets: &GraphAssets,
    graph: &mut GraphWorld,
) {
    for e in graph.entities.drain(..) {
        commands.entity(e).despawn();
    }
    graph.labels.clear();
    graph.clusters.clear();
    graph.positions.clear();
    graph.velocities.clear();
    graph.edges.clear();
    graph.selected = Some(0);

    let (name, count, edges, cluster_fn): (
        &'static str,
        usize,
        Vec<(usize, usize)>,
        fn(usize) -> u8,
    ) = match preset {
        1 => {
            let n = 12;
            let mut e = (0..n).map(|i| (i, (i + 1) % n)).collect::<Vec<_>>();
            for i in (0..n).step_by(3) {
                e.push((i, (i + 5) % n));
            }
            ("Ring + Chords", n, e, |i| (i / 6) as u8)
        },
        2 => {
            let n = 15;
            let mut e = Vec::new();
            for i in 0..7 {
                e.push((i, 2 * i + 1));
                e.push((i, 2 * i + 2));
            }
            ("Binary Tree", n, e, |i| {
                if i == 0 {
                    0
                } else if i % 2 == 1 {
                    1
                } else {
                    2
                }
            })
        },
        _ => {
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
            ("Dual Clusters", 12, e, |i| if i < 6 { 0 } else { 1 })
        },
    };

    for i in 0..count {
        let cluster = cluster_fn(i);
        let offset_x = if cluster == 0 { -2.5 } else { 2.5 };
        let pos = Vec3::new(
            offset_x + (graph.next_f32() - 0.5) * 6.0,
            (graph.next_f32() - 0.5) * 6.0,
            (graph.next_f32() - 0.5) * 6.0,
        );
        let mat = if graph.selected == Some(i) {
            assets.selected_mat.clone()
        } else if cluster == 1 {
            assets.cluster_b_mat.clone()
        } else {
            assets.normal_mat.clone()
        };
        let label = format!("Node {}", i);
        let entity = commands
            .spawn((
                Name::new(label.clone()),
                Mesh3d(assets.sphere.clone()),
                MeshMaterial3d(mat),
                Transform::from_translation(pos),
            ))
            .id();
        graph.labels.push(label);
        graph.clusters.push(cluster);
        graph.positions.push(pos);
        graph.velocities.push(Vec3::ZERO);
        graph.entities.push(entity);
    }
    graph.edges = edges;
    graph.status = format!("Loaded preset: {}", name);
}

pub fn setup_graph_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut rig: ResMut<CameraRigSettings>,
    logs: ResMut<LogRingBuffer>,
) {
    let assets = GraphAssets {
        sphere: meshes.add(Sphere::new(0.42)),
        normal_mat: materials.add(StandardMaterial {
            base_color: Color::srgb(0.22, 0.72, 0.96),
            perceptual_roughness: 0.3,
            metallic: 0.2,
            ..default()
        }),
        cluster_b_mat: materials.add(StandardMaterial {
            base_color: Color::srgb(0.48, 0.85, 0.62),
            perceptual_roughness: 0.32,
            metallic: 0.15,
            ..default()
        }),
        selected_mat: materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.65, 0.18),
            emissive: LinearRgba::rgb(0.8, 0.35, 0.05),
            perceptual_roughness: 0.25,
            ..default()
        }),
    };

    let mut graph = GraphWorld::default();
    spawn_preset(0, &mut commands, &assets, &mut graph);

    rig.mode = CameraModeKind::OrbitFocus;
    rig.orbit_target = Vec3::ZERO;
    rig.orbit_distance = 18.0;
    rig.ortho_scale = 18.0;

    logs.push(
        CapturedLogLevel::Info,
        "graph-editor",
        "Initialized 3D Graph Editor (Orbit/Ortho CameraRig + diagram-render + kernel-introspect)",
    );

    commands.insert_resource(assets);
    commands.insert_resource(graph);

    commands.spawn((
        Name::new("Key Light"),
        PointLight {
            intensity: 4_000_000.0,
            range: 80.0,
            ..default()
        },
        Transform::from_xyz(12.0, 16.0, 14.0),
    ));
    commands.spawn((
        Name::new("Main Camera"),
        Camera3d::default(),
        CameraPose {
            yaw: 0.6,
            pitch: -0.35,
        },
        Msaa::Off,
        bevy::core_pipeline::tonemapping::Tonemapping::AcesFitted,
        Transform::from_xyz(12.0, 7.0, 14.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn ray_sphere_hit(ray: Ray3d, center: Vec3, radius: f32) -> Option<f32> {
    let oc = ray.origin - center;
    let b = oc.dot(*ray.direction);
    let c = oc.length_squared() - radius * radius;
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    let t = -b - disc.sqrt();
    (t > 0.0).then_some(t)
}

/// Process keyboard actions (`kernel-input`) and UI commands (`ui-shell`),
/// including `InspectorEdit` mutations via `InspectableRegistry`.
pub fn process_graph_commands(world: &mut World) {
    let mut pending: Vec<GraphCmd> = Vec::new();
    if let Some(cmds) = world.get_resource::<UiCommands<GraphCmd>>() {
        pending.extend(cmds.drain());
    }

    // Translate kernel-input actions into GraphCmds.
    if let Some(actions) =
        world.get_resource::<ActionState<GraphEditorAction>>()
    {
        if actions.just_pressed(GraphEditorAction::Global(
            GlobalAction::OpenCommandPalette,
        )) {
            let open = world
                .get_resource::<GraphWorld>()
                .map(|g| !g.palette_open)
                .unwrap_or(false);
            pending.push(GraphCmd::SetPaletteOpen(open));
        }
        if actions
            .just_pressed(GraphEditorAction::Global(GlobalAction::CloseModal))
        {
            pending.push(GraphCmd::SetPaletteOpen(false));
        }
        if actions.just_pressed(GraphEditorAction::Tool(
            GraphToolAction::ToggleSim,
        )) {
            pending.push(GraphCmd::ToggleSim);
        }
        if actions.just_pressed(GraphEditorAction::Tool(
            GraphToolAction::ToggleLabels,
        )) {
            pending.push(GraphCmd::ToggleLabels);
        }
        if actions
            .just_pressed(GraphEditorAction::Tool(GraphToolAction::AddNode))
        {
            pending.push(GraphCmd::AddNode);
        }
        if actions
            .just_pressed(GraphEditorAction::Tool(GraphToolAction::AddEdge))
        {
            pending.push(GraphCmd::AddEdge);
        }
        if actions.just_pressed(GraphEditorAction::Tool(
            GraphToolAction::DeleteSelected,
        )) {
            pending.push(GraphCmd::DeleteSelected);
        }
        if actions
            .just_pressed(GraphEditorAction::Tool(GraphToolAction::ToggleOrtho))
        {
            let next = match world.resource::<CameraRigSettings>().mode {
                CameraModeKind::Orthographic => CameraModeKind::OrbitFocus,
                _ => CameraModeKind::Orthographic,
            };
            pending.push(GraphCmd::SetCameraMode(next));
        }
        if actions.just_pressed(GraphEditorAction::Tool(
            GraphToolAction::PresetClusters,
        )) {
            pending.push(GraphCmd::LoadPreset(0));
        }
        if actions
            .just_pressed(GraphEditorAction::Tool(GraphToolAction::PresetRing))
        {
            pending.push(GraphCmd::LoadPreset(1));
        }
        if actions
            .just_pressed(GraphEditorAction::Tool(GraphToolAction::PresetTree))
        {
            pending.push(GraphCmd::LoadPreset(2));
        }
        if actions.just_pressed(GraphEditorAction::Camera(
            CameraAction::FocusSelection,
        )) {
            pending.push(GraphCmd::FocusSelected);
        }
    }

    for cmd in pending {
        apply_graph_cmd(world, cmd);
    }
}

fn apply_graph_cmd(world: &mut World, cmd: GraphCmd) {
    match cmd {
        GraphCmd::ToggleSim => {
            let mut cfg = world.resource_mut::<GraphSimConfig>();
            cfg.sim_running = !cfg.sim_running;
            let running = cfg.sim_running;
            world.resource_mut::<GraphWorld>().status = if running {
                "Layout simulation resumed".to_string()
            } else {
                "Layout simulation paused".to_string()
            };
        },
        GraphCmd::ToggleLabels => {
            let mut cfg = world.resource_mut::<GraphSimConfig>();
            cfg.show_labels = !cfg.show_labels;
        },
        GraphCmd::AddNode => {
            let (sphere, normal_mat) = {
                let assets = world.resource::<GraphAssets>();
                (assets.sphere.clone(), assets.normal_mat.clone())
            };
            let (id, pos, cluster) = {
                let mut g = world.resource_mut::<GraphWorld>();
                let id = g.positions.len();
                let pos = Vec3::new(
                    (g.next_f32() - 0.5) * 6.0,
                    (g.next_f32() - 0.5) * 6.0,
                    (g.next_f32() - 0.5) * 6.0,
                );
                let cluster = g
                    .selected
                    .and_then(|s| g.clusters.get(s).copied())
                    .unwrap_or(0);
                (id, pos, cluster)
            };
            let label = format!("Node {}", id);
            let entity = world
                .spawn((
                    Name::new(label.clone()),
                    Mesh3d(sphere),
                    MeshMaterial3d(normal_mat),
                    Transform::from_translation(pos),
                ))
                .id();
            let mut g = world.resource_mut::<GraphWorld>();
            g.labels.push(label);
            g.clusters.push(cluster);
            g.positions.push(pos);
            g.velocities.push(Vec3::ZERO);
            g.entities.push(entity);
            if let Some(sel) = g.selected {
                if sel < id {
                    g.edges.push((sel, id));
                }
            } else if id > 0 {
                g.edges.push((id - 1, id));
            }
            g.selected = Some(id);
            g.status = format!("Added Node {}", id);
            world.resource_mut::<LogRingBuffer>().push(
                CapturedLogLevel::Info,
                "graph",
                format!("Added Node {}", id),
            );
        },
        GraphCmd::AddEdge => {
            let mut g = world.resource_mut::<GraphWorld>();
            let n = g.positions.len();
            if n >= 2 {
                let a = g.selected.unwrap_or(0) % n;
                let b = ((g.next_f32() * n as f32) as usize) % n;
                if a != b
                    && !g
                        .edges
                        .iter()
                        .any(|&(u, v)| (u == a && v == b) || (u == b && v == a))
                {
                    g.edges.push((a, b));
                    g.status = format!("Connected Node {} ↔ Node {}", a, b);
                }
            }
        },
        GraphCmd::DeleteSelected => {
            let sel = world.resource::<GraphWorld>().selected;
            if let Some(sel) = sel {
                let removed =
                    world.resource_mut::<GraphWorld>().remove_node_data(sel);
                if let Some(e) = removed {
                    world.despawn(e);
                    world.resource_mut::<GraphWorld>().status =
                        format!("Deleted Node {}", sel);
                }
            }
        },
        GraphCmd::SelectNode(id) => {
            let mut g = world.resource_mut::<GraphWorld>();
            if id < g.positions.len() {
                g.selected = Some(id);
                g.status = format!("Selected {}", g.labels[id]);
            }
        },
        GraphCmd::FocusSelected => {
            let target = {
                let g = world.resource::<GraphWorld>();
                g.selected
                    .and_then(|s| g.positions.get(s).copied())
                    .unwrap_or(Vec3::ZERO)
            };
            let mut rig = world.resource_mut::<CameraRigSettings>();
            rig.orbit_target = target;
            world.resource_mut::<GraphWorld>().status = format!(
                "Focused camera on ({:.1}, {:.1}, {:.1})",
                target.x, target.y, target.z
            );
        },
        GraphCmd::SetCameraMode(mode) => {
            world.resource_mut::<CameraRigSettings>().mode = mode;
            world.resource_mut::<GraphWorld>().status =
                format!("Camera mode: {}", mode.label());
        },
        GraphCmd::LoadPreset(p) => {
            let old_entities: Vec<Entity> = world
                .resource_mut::<GraphWorld>()
                .entities
                .drain(..)
                .collect();
            for e in old_entities {
                world.despawn(e);
            }
            // Spawn preset using world resource access.
            let (sphere, normal_mat, cluster_b_mat, selected_mat) = {
                let a = world.resource::<GraphAssets>();
                (
                    a.sphere.clone(),
                    a.normal_mat.clone(),
                    a.cluster_b_mat.clone(),
                    a.selected_mat.clone(),
                )
            };
            let temp_assets = GraphAssets {
                sphere,
                normal_mat,
                cluster_b_mat,
                selected_mat,
            };
            let mut graph = std::mem::take(&mut *world.resource_mut::<GraphWorld>());
            {
                let mut cmd_queue = bevy::ecs::world::CommandQueue::default();
                let mut commands = Commands::new(&mut cmd_queue, world);
                spawn_preset(p, &mut commands, &temp_assets, &mut graph);
                cmd_queue.apply(world);
            }
            *world.resource_mut::<GraphWorld>() = graph;
        },
        GraphCmd::SetPaletteOpen(open) => {
            world.resource_mut::<GraphWorld>().palette_open = open;
        },
        GraphCmd::DispatchPalette(id) => {
            world.resource_mut::<GraphWorld>().palette_open = false;
            match id.as_str() {
                "graph.add_node" => apply_graph_cmd(world, GraphCmd::AddNode),
                "graph.add_edge" => apply_graph_cmd(world, GraphCmd::AddEdge),
                "graph.delete_selected" => {
                    apply_graph_cmd(world, GraphCmd::DeleteSelected)
                },
                "graph.toggle_sim" => {
                    apply_graph_cmd(world, GraphCmd::ToggleSim)
                },
                "graph.toggle_labels" => {
                    apply_graph_cmd(world, GraphCmd::ToggleLabels)
                },
                "camera.focus_selection" => {
                    apply_graph_cmd(world, GraphCmd::FocusSelected)
                },
                "graph.toggle_ortho" => {
                    let next = match world.resource::<CameraRigSettings>().mode {
                        CameraModeKind::Orthographic => {
                            CameraModeKind::OrbitFocus
                        },
                        _ => CameraModeKind::Orthographic,
                    };
                    apply_graph_cmd(world, GraphCmd::SetCameraMode(next));
                },
                "graph.preset_clusters" => {
                    apply_graph_cmd(world, GraphCmd::LoadPreset(0))
                },
                "graph.preset_ring" => {
                    apply_graph_cmd(world, GraphCmd::LoadPreset(1))
                },
                "graph.preset_tree" => {
                    apply_graph_cmd(world, GraphCmd::LoadPreset(2))
                },
                _ => {},
            }
        },
        GraphCmd::ApplyInspectorEdit(edit) => {
            world.resource_scope(
                |world, registry: Mut<InspectableRegistry>| {
                    let _ = registry.apply_edit(world, &edit);
                },
            );
        },
        GraphCmd::ClearLogs => {
            world.resource_mut::<LogRingBuffer>().clear();
        },
    }
}

/// Step physics, handle LMB node picking, draw edges/clusters via
/// `diagram-render`, and sync `SelectedEntities` + `FocusTargetHint`.
pub fn update_graph_simulation_and_diagrams(
    time: Res<Time>,
    ui_gate: Res<UiInputGate>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    cfg: Res<GraphSimConfig>,
    assets: Res<GraphAssets>,
    mut graph: ResMut<GraphWorld>,
    mut selected_entities: ResMut<SelectedEntities>,
    mut focus_hint: ResMut<CameraFocusHint>,
    mut draw_buf: ResMut<DiagramDrawBuffer>,
    mut transforms: Query<&mut Transform, Without<Camera3d>>,
    mut mats: Query<&mut MeshMaterial3d<StandardMaterial>>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
) {
    // 1. Click-to-pick node on LMB click outside UI
    if !ui_gate.pointer_over_ui && mouse_buttons.just_pressed(MouseButton::Left)
    {
        if let (Ok(win), Ok((cam, cam_gt))) =
            (windows.single(), cameras.single())
        {
            if let Some(cursor) = win.cursor_position() {
                if let Ok(ray) = cam.viewport_to_world(cam_gt, cursor) {
                    let mut best: Option<(usize, f32)> = None;
                    for (i, &pos) in graph.positions.iter().enumerate() {
                        if let Some(t) = ray_sphere_hit(ray, pos, 0.55) {
                            if best.map_or(true, |(_, bt)| t < bt) {
                                best = Some((i, t));
                            }
                        }
                    }
                    if let Some((idx, _)) = best {
                        graph.selected = Some(idx);
                        graph.status = format!("Selected {}", graph.labels[idx]);
                    }
                }
            }
        }
    }

    // 2. Step force-directed layout
    let dt = time.delta_secs().min(0.033);
    if cfg.sim_running {
        graph.step_forces(&cfg, dt);
    }

    // 3. Sync node transforms, materials, SelectedEntities, and FocusTargetHint
    let n = graph.positions.len();
    let entity_count = graph.entities.len();
    for i in 0..entity_count {
        let entity = graph.entities[i];
        if let Ok(mut tf) = transforms.get_mut(entity) {
            if cfg.sim_running {
                tf.translation = graph.positions[i];
            } else {
                // Allow Inspector SelectedTransform edits to move the node when paused!
                graph.positions[i] = tf.translation;
            }
        }
        if let Ok(mut mat) = mats.get_mut(entity) {
            mat.0 = if graph.selected == Some(i) {
                assets.selected_mat.clone()
            } else if graph.clusters.get(i).copied() == Some(1) {
                assets.cluster_b_mat.clone()
            } else {
                assets.normal_mat.clone()
            };
        }
    }

    if let Some(sel) = graph.selected.filter(|&s| s < graph.entities.len()) {
        selected_entities.select_single(graph.entities[sel]);
        focus_hint.hover_point = Some(graph.positions[sel]);
    } else {
        selected_entities.clear_all();
        focus_hint.hover_point = Some(Vec3::ZERO);
    }

    // 4. Draw graph edges & cluster containment bounds via `diagram-render`
    let edge_col = LinearRgba::new(0.35, 0.72, 0.96, 0.75);
    let sel_edge_col = LinearRgba::new(1.0, 0.76, 0.24, 0.95);
    for &(a, b) in &graph.edges {
        if a < n && b < n {
            let pa = graph.positions[a];
            let pb = graph.positions[b];
            let highlighted =
                graph.selected == Some(a) || graph.selected == Some(b);
            draw_buf.line(
                pa,
                pb,
                if highlighted { sel_edge_col } else { edge_col },
                highlighted,
            );
        }
    }

    // Draw selected node X-ray bounding box halo
    if let Some(sel) = graph.selected.filter(|&s| s < n) {
        let p = graph.positions[sel];
        let r = Vec3::splat(0.62);
        draw_buf.aabb(
            p - r,
            p + r,
            LinearRgba::new(1.0, 0.82, 0.25, 0.95),
            true,
        );
    }

    // Draw cluster containment AABBs
    if cfg.show_cluster_bounds && n > 0 {
        for cluster_id in 0..3u8 {
            let mut cmin = Vec3::splat(f32::MAX);
            let mut cmax = Vec3::splat(f32::MIN);
            let mut count = 0usize;
            for i in 0..n {
                if graph.clusters[i] == cluster_id {
                    cmin = cmin.min(graph.positions[i]);
                    cmax = cmax.max(graph.positions[i]);
                    count += 1;
                }
            }
            if count >= 2 {
                let pad = Vec3::splat(0.9);
                let col = match cluster_id {
                    0 => LinearRgba::new(0.22, 0.72, 0.96, 0.35),
                    1 => LinearRgba::new(0.48, 0.85, 0.62, 0.35),
                    _ => LinearRgba::new(0.85, 0.55, 0.96, 0.35),
                };
                draw_buf.aabb(cmin - pad, cmax + pad, col, false);
            }
        }
    }
}

/// Publish the full workbench snapshot (nodes, inspector sections, logs,
/// metrics) to `ui-shell`.
pub fn sync_graph_hud_state(world: &mut World) {
    let sections = world.resource_scope(
        |world, registry: Mut<InspectableRegistry>| registry.snapshot(world),
    );
    let logs: Vec<LogEntry> = world
        .resource::<LogRingBuffer>()
        .snapshot()
        .into_iter()
        .map(|e| LogEntry {
            timestamp: e.timestamp,
            level: match e.level {
                CapturedLogLevel::Info => LogLevel::Info,
                CapturedLogLevel::Warn => LogLevel::Warn,
                CapturedLogLevel::Error => LogLevel::Error,
            },
            target: e.target,
            message: e.message,
        })
        .collect();

    let fps = world.resource::<FrameMetrics>().fps;
    let camera_mode = world.resource::<CameraRigSettings>().mode;
    let cfg = world.resource::<GraphSimConfig>().clone();
    let cam_proj = {
        let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<Camera3d>>();
        q.iter(world).next().map(|(c, gt)| (c.clone(), *gt))
    };

    let graph = world.resource::<GraphWorld>();
    let n = graph.positions.len();
    let nodes = (0..n)
        .map(|i| {
            let screen_pos = if cfg.show_labels {
                cam_proj.as_ref().and_then(|(cam, gt)| {
                    cam.world_to_viewport(gt, graph.positions[i] + Vec3::Y * 0.6)
                        .ok()
                        .map(|p| (p.x, p.y))
                })
            } else {
                None
            };
            GraphNodeInfo {
                id: i,
                label: graph.labels[i].clone(),
                cluster: graph.clusters[i],
                degree: graph.degree(i),
                center_px: cam_proj.as_ref().and_then(|(camera, transform)| {
                    camera.world_to_viewport(transform, graph.positions[i]).ok()
                }),
                screen_pos,
            }
        })
        .collect();

    let snapshot = GraphSnapshot {
        node_count: n,
        edge_count: graph.edges.len(),
        energy: graph.energy,
        fps,
        sim_running: cfg.sim_running,
        show_labels: cfg.show_labels,
        camera_mode,
        palette_open: graph.palette_open,
        selected: graph.selected,
        status: graph.status.clone(),
        nodes,
        inspector_sections: sections,
        logs,
    };

    world.resource::<UiState<GraphSnapshot>>().set(snapshot);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn force_step_reduces_overlap_and_remains_finite() {
        let mut g = GraphWorld::default();
        g.labels = vec!["A".into(), "B".into()];
        g.clusters = vec![0, 0];
        g.positions = vec![Vec3::new(-0.2, 0.0, 0.0), Vec3::new(0.2, 0.0, 0.0)];
        g.velocities = vec![Vec3::ZERO; 2];
        g.edges = vec![(0, 1)];
        let cfg = GraphSimConfig::default();

        let initial_dist = g.positions[0].distance(g.positions[1]);
        for _ in 0..10 {
            let e = g.step_forces(&cfg, 0.016);
            assert!(e.is_finite());
        }
        assert!(g.positions[0].distance(g.positions[1]) > initial_dist);
    }

    #[test]
    fn remove_node_reindexes_edges_cleanly() {
        let mut g = GraphWorld::default();
        g.labels = vec!["0".into(), "1".into(), "2".into()];
        g.clusters = vec![0, 0, 1];
        g.positions = vec![Vec3::ZERO, Vec3::X, Vec3::Y];
        g.velocities = vec![Vec3::ZERO; 3];
        g.edges = vec![(0, 1), (1, 2), (0, 2)];

        g.remove_node_data(1);
        assert_eq!(g.positions.len(), 2);
        assert_eq!(g.edges, vec![(0, 1)]);
    }
}
