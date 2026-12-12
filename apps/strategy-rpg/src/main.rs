//! `strategy-rpg` — 3D Low-Fi Tactical Strategy RPG with Mutable Voxel Terrain.
//!
//! Uses `voxel-svo`'s `VoxelWorld` as the single source of truth for the 16×16
//! battlefield terrain, and `ui-shell` for the crisp 2D tactical Dioxus HUD.
//! Abilities like **Crater Blast** and **Raise Stone Wall** directly mutate
//! `VoxelWorld` and update the 3D battlefield and walkability in real time.

use std::sync::OnceLock;
use std::time::Duration;

use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseMotion;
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
use voxel_svo::svo::{
    VoxelMaterial,
    VoxelWorld,
};

const BOARD_SIZE: i32 = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Faction {
    Player,
    Enemy,
}

#[derive(Clone, Debug)]
struct TacticalUnit {
    name: String,
    faction: Faction,
    tile: IVec2,
    hp: i32,
    max_hp: i32,
    ap: i32,
    move_range: i32,
    entity: Option<Entity>,
}

#[derive(Clone, Debug, Default)]
struct RpgSnapshot {
    turn: u32,
    active_unit_idx: usize,
    cursor: [i32; 2],
    cursor_elevation: i32,
    svo_nodes: usize,
    log: String,
    units: Vec<(String, bool, i32, i32, i32, [i32; 2])>, // (name, is_player, hp, max_hp, ap, tile)
}

#[derive(Clone, Debug)]
enum RpgCmd {
    SelectUnit(usize),
    MoveCursor(i32, i32),
    MoveActiveUnit,
    CraterBlast,
    RaiseWall,
    EndTurn,
    ResetBattle,
}

struct RpgBridge {
    state: UiStateHandle<RpgSnapshot>,
    cmds: UiCommandSender<RpgCmd>,
}

static BRIDGE: OnceLock<RpgBridge> = OnceLock::new();

#[derive(Resource)]
struct TacticalState {
    turn: u32,
    active_unit: usize,
    cursor: IVec2,
    units: Vec<TacticalUnit>,
    terrain_entities: Vec<Entity>,
    terrain_dirty: bool,
    log: String,
    cam_yaw: f32,
}

#[derive(Resource)]
struct RpgAssets {
    voxel_mesh: Handle<Mesh>,
    unit_mesh: Handle<Mesh>,
    grass_mat: Handle<StandardMaterial>,
    stone_mat: Handle<StandardMaterial>,
    dirt_mat: Handle<StandardMaterial>,
    player_mat: Handle<StandardMaterial>,
    enemy_mat: Handle<StandardMaterial>,
}

fn terrain_height(world: &VoxelWorld, x: i32, z: i32) -> i32 {
    for y in (0..16).rev() {
        if world.get_voxel(IVec3::new(x, y, z)).is_some() {
            return y + 1;
        }
    }
    0
}

fn build_battlefield() -> VoxelWorld {
    let mut world = VoxelWorld::new(4); // 16³ tactical board
    let grass = VoxelMaterial::new(72, 168, 78, 26);
    let dirt = VoxelMaterial::new(130, 96, 62, 28);
    let stone = VoxelMaterial::new(128, 134, 146, 22);

    for x in 0..BOARD_SIZE {
        for z in 0..BOARD_SIZE {
            // Raised central ridge + terraced corners
            let dist_center = ((x - 8).abs() + (z - 8).abs()) as f32;
            let h = if dist_center <= 3.0 {
                4
            } else if dist_center <= 6.0 {
                3
            } else {
                2
            };
            for y in 0..h {
                let mat = if y == h - 1 {
                    if h >= 4 { stone } else { grass }
                } else {
                    dirt
                };
                world.set_voxel(IVec3::new(x, y, z), mat);
            }
        }
    }
    world
}

fn initial_units() -> Vec<TacticalUnit> {
    vec![
        TacticalUnit {
            name: "Knight".into(),
            faction: Faction::Player,
            tile: IVec2::new(3, 4),
            hp: 30,
            max_hp: 30,
            ap: 2,
            move_range: 4,
            entity: None,
        },
        TacticalUnit {
            name: "Geomancer".into(),
            faction: Faction::Player,
            tile: IVec2::new(4, 11),
            hp: 22,
            max_hp: 22,
            ap: 2,
            move_range: 3,
            entity: None,
        },
        TacticalUnit {
            name: "Goblin".into(),
            faction: Faction::Enemy,
            tile: IVec2::new(12, 5),
            hp: 18,
            max_hp: 18,
            ap: 2,
            move_range: 4,
            entity: None,
        },
        TacticalUnit {
            name: "Stone Golem".into(),
            faction: Faction::Enemy,
            tile: IVec2::new(11, 10),
            hp: 35,
            max_hp: 35,
            ap: 2,
            move_range: 2,
            entity: None,
        },
    ]
}

fn rebuild_terrain_meshes(
    commands: &mut Commands,
    world: &VoxelWorld,
    assets: &RpgAssets,
    state: &mut TacticalState,
) {
    for e in state.terrain_entities.drain(..) {
        commands.entity(e).despawn();
    }
    for x in 0..BOARD_SIZE {
        for z in 0..BOARD_SIZE {
            for y in 0..16 {
                if let Some(v) = world.get_voxel(IVec3::new(x, y, z)) {
                    // Only spawn surface-visible voxels for crisp fast rendering
                    let above = world.get_voxel(IVec3::new(x, y + 1, z)).is_some();
                    if above && y > 0 && x > 0 && z > 0 && x < BOARD_SIZE - 1 && z < BOARD_SIZE - 1
                    {
                        continue;
                    }
                    let mat = if v.g > v.r + 20 {
                        assets.grass_mat.clone()
                    } else if v.b >= v.r {
                        assets.stone_mat.clone()
                    } else {
                        assets.dirt_mat.clone()
                    };
                    let e = commands
                        .spawn((
                            Mesh3d(assets.voxel_mesh.clone()),
                            MeshMaterial3d(mat),
                            Transform::from_xyz(x as f32, y as f32 + 0.5, z as f32),
                        ))
                        .id();
                    state.terrain_entities.push(e);
                }
            }
        }
    }
    state.terrain_dirty = false;
}

fn setup_rpg(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let assets = RpgAssets {
        voxel_mesh: meshes.add(Cuboid::new(0.98, 0.98, 0.98)),
        unit_mesh: meshes.add(Capsule3d::new(0.32, 0.65)),
        grass_mat: materials.add(StandardMaterial {
            base_color: Color::srgb(0.28, 0.66, 0.30),
            perceptual_roughness: 0.9,
            ..default()
        }),
        stone_mat: materials.add(StandardMaterial {
            base_color: Color::srgb(0.50, 0.53, 0.58),
            perceptual_roughness: 0.85,
            ..default()
        }),
        dirt_mat: materials.add(StandardMaterial {
            base_color: Color::srgb(0.48, 0.35, 0.24),
            perceptual_roughness: 0.95,
            ..default()
        }),
        player_mat: materials.add(StandardMaterial {
            base_color: Color::srgb(0.18, 0.68, 0.98),
            perceptual_roughness: 0.4,
            ..default()
        }),
        enemy_mat: materials.add(StandardMaterial {
            base_color: Color::srgb(0.92, 0.28, 0.24),
            perceptual_roughness: 0.4,
            ..default()
        }),
    };

    let world = build_battlefield();
    let mut state = TacticalState {
        turn: 1,
        active_unit: 0,
        cursor: IVec2::new(6, 6),
        units: initial_units(),
        terrain_entities: Vec::new(),
        terrain_dirty: true,
        log: "Turn 1: Use WASD/Arrows to aim cursor, then Move, Crater Blast, or Raise Wall.".into(),
        cam_yaw: 0.78,
    };

    for u in &mut state.units {
        let h = terrain_height(&world, u.tile.x, u.tile.y) as f32;
        let mat = if u.faction == Faction::Player {
            assets.player_mat.clone()
        } else {
            assets.enemy_mat.clone()
        };
        u.entity = Some(
            commands
                .spawn((
                    Mesh3d(assets.unit_mesh.clone()),
                    MeshMaterial3d(mat),
                    Transform::from_xyz(u.tile.x as f32, h + 0.65, u.tile.y as f32),
                ))
                .id(),
        );
    }

    rebuild_terrain_meshes(&mut commands, &world, &assets, &mut state);

    commands.insert_resource(world);
    commands.insert_resource(assets);
    commands.insert_resource(state);

    commands.spawn((
        DirectionalLight {
            illuminance: 18_000.0,
            shadows_enabled: true,
            ..default()
        },
        Transform::from_xyz(12.0, 22.0, 10.0).looking_at(Vec3::new(8.0, 2.0, 8.0), Vec3::Y),
    ));
    commands.spawn((
        Camera3d::default(),
        bevy::core_pipeline::tonemapping::Tonemapping::AcesFitted,
        Transform::from_xyz(22.0, 18.0, 22.0)
            .looking_at(Vec3::new(7.5, 2.5, 7.5), Vec3::Y),
    ));
}

fn update_rpg(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mut motion_evr: MessageReader<MouseMotion>,
    ui_input: Res<UiInputState>,
    cmds: Res<UiCommands<RpgCmd>>,
    ui_state: Res<UiState<RpgSnapshot>>,
    assets: Res<RpgAssets>,
    mut world: ResMut<VoxelWorld>,
    mut state: ResMut<TacticalState>,
    mut transforms: Query<&mut Transform, Without<Camera3d>>,
    mut cameras: Query<&mut Transform, With<Camera3d>>,
    mut gizmos: Gizmos,
) {
    // Keyboard cursor movement (respecting UI keyboard capture)
    if !ui_input.keyboard_captured {
        if keys.just_pressed(KeyCode::KeyW) || keys.just_pressed(KeyCode::ArrowUp) {
            state.cursor.y = (state.cursor.y - 1).clamp(0, BOARD_SIZE - 1);
        }
        if keys.just_pressed(KeyCode::KeyS) || keys.just_pressed(KeyCode::ArrowDown) {
            state.cursor.y = (state.cursor.y + 1).clamp(0, BOARD_SIZE - 1);
        }
        if keys.just_pressed(KeyCode::KeyA) || keys.just_pressed(KeyCode::ArrowLeft) {
            state.cursor.x = (state.cursor.x - 1).clamp(0, BOARD_SIZE - 1);
        }
        if keys.just_pressed(KeyCode::KeyD) || keys.just_pressed(KeyCode::ArrowRight) {
            state.cursor.x = (state.cursor.x + 1).clamp(0, BOARD_SIZE - 1);
        }
    }

    // Right-drag isometric orbit
    if !ui_input.pointer_over_ui && mouse_buttons.pressed(MouseButton::Right) {
        for ev in motion_evr.read() {
            state.cam_yaw -= ev.delta.x * 0.008;
        }
    } else {
        motion_evr.clear();
    }

    if let Ok(mut cam_tf) = cameras.single_mut() {
        let center = Vec3::new(7.5, 2.5, 7.5);
        let radius = 21.0;
        let pos = Vec3::new(
            center.x + state.cam_yaw.cos() * radius,
            17.5,
            center.z + state.cam_yaw.sin() * radius,
        );
        *cam_tf = Transform::from_translation(pos).looking_at(center, Vec3::Y);
    }

    // Drain HUD commands
    for cmd in cmds.drain() {
        match cmd {
            RpgCmd::SelectUnit(idx) => {
                if idx < state.units.len() {
                    state.active_unit = idx;
                    state.cursor = state.units[idx].tile;
                }
            }
            RpgCmd::MoveCursor(dx, dz) => {
                state.cursor.x = (state.cursor.x + dx).clamp(0, BOARD_SIZE - 1);
                state.cursor.y = (state.cursor.y + dz).clamp(0, BOARD_SIZE - 1);
            }
            RpgCmd::MoveActiveUnit => {
                let idx = state.active_unit;
                let target = state.cursor;
                if let Some(u) = state.units.get(idx) {
                    let dist = (u.tile.x - target.x).abs() + (u.tile.y - target.y).abs();
                    let h = terrain_height(&world, target.x, target.y);
                    let occupied = state
                        .units
                        .iter()
                        .any(|other| other.hp > 0 && other.tile == target);
                    if u.faction != Faction::Player || u.ap <= 0 {
                        state.log = "Select a Player unit with AP > 0.".into();
                    } else if dist > u.move_range {
                        state.log = format!("Out of range ({} > {}).", dist, u.move_range);
                    } else if h == 0 || occupied {
                        state.log = "Tile blocked or pit!".into();
                    } else {
                        state.units[idx].tile = target;
                        state.units[idx].ap -= 1;
                        state.log = format!("{} moved to ({}, {}).", state.units[idx].name, target.x, target.y);
                    }
                }
            }
            RpgCmd::CraterBlast => {
                let idx = state.active_unit;
                if state.units.get(idx).is_some_and(|u| u.faction == Faction::Player && u.ap > 0) {
                    let c = state.cursor;
                    for dx in -1..=1 {
                        for dz in -1..=1 {
                            let tx = (c.x + dx).clamp(0, BOARD_SIZE - 1);
                            let tz = (c.y + dz).clamp(0, BOARD_SIZE - 1);
                            let h = terrain_height(&world, tx, tz);
                            if h > 1 {
                                world.remove_voxel(IVec3::new(tx, h - 1, tz));
                            }
                        }
                    }
                    let mut hits = 0;
                    for u in &mut state.units {
                        if u.faction == Faction::Enemy
                            && u.hp > 0
                            && (u.tile.x - c.x).abs() <= 1
                            && (u.tile.y - c.y).abs() <= 1
                        {
                            u.hp = (u.hp - 12).max(0);
                            hits += 1;
                        }
                    }
                    state.units[idx].ap -= 1;
                    state.terrain_dirty = true;
                    state.log = format!("Crater Blast carved VoxelWorld at ({},{}) — {} enemy hit(s)!", c.x, c.y, hits);
                } else {
                    state.log = "No AP remaining on active player unit.".into();
                }
            }
            RpgCmd::RaiseWall => {
                let idx = state.active_unit;
                if state.units.get(idx).is_some_and(|u| u.faction == Faction::Player && u.ap > 0) {
                    let c = state.cursor;
                    let stone = VoxelMaterial::new(145, 152, 168, 20);
                    let h = terrain_height(&world, c.x, c.y);
                    for dy in 0..2 {
                        let y = (h + dy).min(15);
                        world.set_voxel(IVec3::new(c.x, y, c.y), stone);
                    }
                    state.units[idx].ap -= 1;
                    state.terrain_dirty = true;
                    state.log = format!("Raised Stone Wall in VoxelWorld at ({},{}).", c.x, c.y);
                } else {
                    state.log = "No AP remaining on active player unit.".into();
                }
            }
            RpgCmd::EndTurn => {
                state.turn += 1;
                // Simple enemy step toward nearest player
                let player_tiles: Vec<IVec2> = state
                    .units
                    .iter()
                    .filter(|u| u.faction == Faction::Player && u.hp > 0)
                    .map(|u| u.tile)
                    .collect();
                for u in &mut state.units {
                    u.ap = 2;
                    if u.faction == Faction::Enemy && u.hp > 0 {
                        if let Some(&target) = player_tiles.first() {
                            let step_x = (target.x - u.tile.x).signum();
                            let step_y = (target.y - u.tile.y).signum();
                            let next = IVec2::new(
                                (u.tile.x + step_x).clamp(0, BOARD_SIZE - 1),
                                (u.tile.y + step_y).clamp(0, BOARD_SIZE - 1),
                            );
                            if terrain_height(&world, next.x, next.y) > 0 {
                                u.tile = next;
                            }
                        }
                    }
                }
                state.log = format!("Turn {} started — AP refreshed.", state.turn);
            }
            RpgCmd::ResetBattle => {
                *world = build_battlefield();
                for u in &state.units {
                    if let Some(e) = u.entity {
                        commands.entity(e).despawn();
                    }
                }
                state.units = initial_units();
                for u in &mut state.units {
                    let h = terrain_height(&world, u.tile.x, u.tile.y) as f32;
                    let mat = if u.faction == Faction::Player {
                        assets.player_mat.clone()
                    } else {
                        assets.enemy_mat.clone()
                    };
                    u.entity = Some(
                        commands
                            .spawn((
                                Mesh3d(assets.unit_mesh.clone()),
                                MeshMaterial3d(mat),
                                Transform::from_xyz(u.tile.x as f32, h + 0.65, u.tile.y as f32),
                            ))
                            .id(),
                    );
                }
                state.turn = 1;
                state.active_unit = 0;
                state.terrain_dirty = true;
                state.log = "Battlefield reset.".into();
            }
        }
    }

    if state.terrain_dirty {
        rebuild_terrain_meshes(&mut commands, &world, &assets, &mut state);
    }

    // Sync unit vertical positions to live VoxelWorld terrain elevation
    for u in &state.units {
        if let Some(e) = u.entity {
            if let Ok(mut tf) = transforms.get_mut(e) {
                let h = terrain_height(&world, u.tile.x, u.tile.y) as f32;
                tf.translation = Vec3::new(u.tile.x as f32, h + 0.65, u.tile.y as f32);
                tf.scale = if u.hp > 0 { Vec3::ONE } else { Vec3::splat(0.25) };
            }
        }
    }

    // Draw 3D tactical cursor highlight via Gizmos
    let ch = terrain_height(&world, state.cursor.x, state.cursor.y) as f32;
    gizmos.cube(
        Transform::from_xyz(state.cursor.x as f32, ch + 0.08, state.cursor.y as f32)
            .with_scale(Vec3::new(1.04, 0.12, 1.04)),
        Color::srgb(1.0, 0.85, 0.2),
    );

    // Publish typed snapshot to Dioxus HUD
    let units_snap = state
        .units
        .iter()
        .map(|u| {
            (
                u.name.clone(),
                u.faction == Faction::Player,
                u.hp,
                u.max_hp,
                u.ap,
                [u.tile.x, u.tile.y],
            )
        })
        .collect();
    ui_state.set(RpgSnapshot {
        turn: state.turn,
        active_unit_idx: state.active_unit,
        cursor: [state.cursor.x, state.cursor.y],
        cursor_elevation: ch as i32,
        svo_nodes: world.nodes.len(),
        log: state.log.clone(),
        units: units_snap,
    });
}

#[component]
fn RpgHud() -> Element {
    let mut version = use_signal(|| 0u64);
    let _ = *version.read();

    use_future(move || async move {
        loop {
            futures_timer::Delay::new(Duration::from_millis(120)).await;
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

    let send = |cmd: RpgCmd| {
        if let Some(b) = BRIDGE.get() {
            b.cmds.send(cmd);
        }
    };

    rsx! {
        div { class: "fixed top-4 left-4 w-72 pointer-events-auto ui-interactive",
            GlassPanel { title: format!("Strategy RPG — Turn {}", snap.turn),
                div { class: "space-y-1.5 text-xs",
                    div { class: "text-[11px] text-amber-200/90 leading-snug", "{snap.log}" }

                    TreeSection { label: "Tile Cursor (WASD / Arrows)".to_string(), default_open: true,
                        div { class: "flex justify-between text-white/75",
                            span { "Coords" }
                            span { class: "font-mono", "({snap.cursor[0]}, {snap.cursor[1]})  elev {snap.cursor_elevation}" }
                        }
                        div { class: "flex justify-between text-white/75",
                            span { "SVO Nodes" }
                            span { class: "font-mono text-cyan-300", "{snap.svo_nodes}" }
                        }
                        div { class: "flex gap-1 pt-1",
                            button { class: "px-2 py-0.5 rounded bg-white/10 text-white text-[10px]", onclick: move |_| send(RpgCmd::MoveCursor(0, -1)), "↑" }
                            button { class: "px-2 py-0.5 rounded bg-white/10 text-white text-[10px]", onclick: move |_| send(RpgCmd::MoveCursor(0, 1)), "↓" }
                            button { class: "px-2 py-0.5 rounded bg-white/10 text-white text-[10px]", onclick: move |_| send(RpgCmd::MoveCursor(-1, 0)), "←" }
                            button { class: "px-2 py-0.5 rounded bg-white/10 text-white text-[10px]", onclick: move |_| send(RpgCmd::MoveCursor(1, 0)), "→" }
                        }
                    }

                    TreeSection { label: "Tactical Actions".to_string(), default_open: true,
                        div { class: "flex flex-wrap gap-1",
                            button {
                                class: "px-2 py-1 rounded bg-cyan-500/30 border border-cyan-400/60 text-white text-[10px]",
                                onclick: move |_| send(RpgCmd::MoveActiveUnit),
                                "Move"
                            }
                            button {
                                class: "px-2 py-1 rounded bg-orange-500/30 border border-orange-400/60 text-white text-[10px]",
                                onclick: move |_| send(RpgCmd::CraterBlast),
                                "Crater Blast"
                            }
                            button {
                                class: "px-2 py-1 rounded bg-emerald-500/30 border border-emerald-400/60 text-white text-[10px]",
                                onclick: move |_| send(RpgCmd::RaiseWall),
                                "Raise Wall"
                            }
                            button {
                                class: "px-2 py-1 rounded bg-amber-500/30 border border-amber-400/60 text-white text-[10px]",
                                onclick: move |_| send(RpgCmd::EndTurn),
                                "End Turn"
                            }
                            button {
                                class: "px-2 py-1 rounded bg-white/10 border border-white/20 text-white/80 text-[10px]",
                                onclick: move |_| send(RpgCmd::ResetBattle),
                                "Reset"
                            }
                        }
                    }

                    TreeSection { label: "Units".to_string(), default_open: true,
                        div { class: "space-y-0.5",
                            for (i, (name, is_player, hp, max_hp, ap, _tile)) in snap.units.iter().enumerate() {
                                {
                                    let selected = snap.active_unit_idx == i;
                                    let cls = if selected {
                                        "w-full flex justify-between px-1.5 py-0.5 rounded bg-cyan-500/35 border border-cyan-400 text-white text-[10px]"
                                    } else if *is_player {
                                        "w-full flex justify-between px-1.5 py-0.5 rounded bg-white/5 hover:bg-white/10 text-cyan-200 text-[10px]"
                                    } else {
                                        "w-full flex justify-between px-1.5 py-0.5 rounded bg-red-500/15 hover:bg-red-500/25 text-red-200 text-[10px]"
                                    };
                                    rsx! {
                                        button {
                                            class: "{cls}",
                                            onclick: move |_| send(RpgCmd::SelectUnit(i)),
                                            span { "{name}" }
                                            span { class: "font-mono", "HP {hp}/{max_hp}  AP {ap}" }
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
    let (ui_state, state_handle) = ui_state_channel(RpgSnapshot::default());
    let (ui_cmds, cmd_sender) = ui_command_channel::<RpgCmd>();
    let _ = BRIDGE.set(RpgBridge {
        state: state_handle,
        cmds: cmd_sender,
    });

    launch_app(
        AppShellConfig {
            title: "3D Strategy RPG — Mutable Voxel Terrain".to_string(),
            ..Default::default()
        },
        RpgHud,
        move |app| {
            app.insert_resource(ui_state);
            app.insert_resource(ui_cmds);
            app.add_systems(Startup, setup_rpg);
            app.add_systems(Update, update_rpg);
        },
    );
}
