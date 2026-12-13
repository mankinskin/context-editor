//! Mutable SVO voxel battlefield, `VoxelVolumeInstance` TLAS units & cover
//! props, A* tactical pathfinding, and `diagram-render` tactical overlays for
//! `apps/strategy-rpg` (Phase 4 M0).

use std::{
    cmp::Ordering,
    collections::{
        BinaryHeap,
        HashMap,
        VecDeque,
    },
    sync::OnceLock,
};

use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    window::PrimaryWindow,
};
use camera_rig::{
    CameraFocusHint,
    CameraModeKind,
    CameraPose,
    CameraRigSettings,
    OrthoAxis,
};
use diagram_render::DiagramDrawBuffer;
use kernel_input::{
    ActionState,
    ActiveProfile,
    CameraAction,
    GlobalAction,
    UiInputGate,
};
use kernel_introspect::{
    FrameMetrics,
    SelectedEntities,
};
use ui_shell::{
    AssetStore,
    StorageBackend,
    UiCommandSender,
    UiCommands,
    UiState,
    UiStateHandle,
};
use voxel_render::gpu::TlasStats;
use voxel_svo::{
    AssetBlueprint,
    VoxelMaterial,
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VoxelWorld,
};

use crate::keymap::{
    RpgAction,
    StrategyRpgAction,
    STRATEGY_FREE_CAM_PROFILE,
    STRATEGY_UNIT_CONTROL_PROFILE,
};

/// Logical tactical grid size (24×24 playable tiles centered in a 256³ SVO).
pub const BOARD_SIZE: i32 = 24;
/// World-space SVO offset so the tactical board sits cleanly in positive coords.
pub const BOARD_ORIGIN: IVec3 = IVec3::new(116, 8, 116);
/// Voxel scale for `VoxelVolumeInstance` tactical units (4×6×4 local voxels = 1.0×1.5×1.0 m).
pub const UNIT_VOXEL_SCALE: f32 = 0.25;

/// Seamless tactical camera presets cycled via `C` or the HUD camera bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TacticalCameraPreset {
    #[default]
    RtsOrbit,
    TopDownOrtho,
    FreeCam,
    UnitFps,
}

impl TacticalCameraPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::RtsOrbit => "RTS Orbit",
            Self::TopDownOrtho => "Top-Down Ortho",
            Self::FreeCam => "RTS Free-Cam",
            Self::UnitFps => "Unit FPS",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::RtsOrbit => Self::TopDownOrtho,
            Self::TopDownOrtho => Self::FreeCam,
            Self::FreeCam => Self::UnitFps,
            Self::UnitFps => Self::RtsOrbit,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Faction {
    Player,
    Enemy,
}

#[derive(Clone, Debug)]
pub struct TacticalUnit {
    pub name: String,
    pub role: &'static str,
    pub faction: Faction,
    pub tile: IVec2,
    pub world_pos: Vec3,
    pub yaw: f32,
    pub hp: i32,
    pub max_hp: i32,
    pub move_speed: f32,
    pub move_path: VecDeque<IVec2>,
    pub entity: Option<Entity>,
}

#[derive(Clone, Debug)]
pub struct UnitHudInfo {
    pub idx: usize,
    pub name: String,
    pub role: String,
    pub is_player: bool,
    pub hp: i32,
    pub max_hp: i32,
    pub tile: [i32; 2],
}

#[derive(Clone, Debug, Default)]
pub struct RpgSnapshot {
    pub active_unit_idx: usize,
    pub cursor: [i32; 2],
    pub cursor_elevation: i32,
    pub camera_preset: TacticalCameraPreset,
    pub fps: f32,
    pub svo_nodes: usize,
    pub tlas_instances: u32,
    pub tlas_unique_assets: u32,
    pub palette_open: bool,
    pub log: String,
    pub combat_log: Vec<String>,
    pub units: Vec<UnitHudInfo>,
}

#[derive(Clone, Debug)]
pub enum RpgCmd {
    SelectUnit(usize),
    CycleUnit,
    MoveCursor(i32, i32),
    MoveActiveUnit,
    CraterBlast,
    RaiseWall,
    SetCameraPreset(TacticalCameraPreset),
    FocusActiveUnit,
    ResetBattle,
    #[allow(dead_code)]
    LoadSceneBytes {
        name: String,
        bytes: Vec<u8>,
    },
    #[allow(dead_code)]
    LoadSceneFromDisk,
    SetPaletteOpen(bool),
    DispatchPalette(String),
}

pub struct RpgBridge {
    pub state: UiStateHandle<RpgSnapshot>,
    pub cmds: UiCommandSender<RpgCmd>,
}

pub static BRIDGE: OnceLock<RpgBridge> = OnceLock::new();

#[derive(Resource)]
pub struct TacticalState {
    pub active_unit: usize,
    pub cursor: IVec2,
    pub camera_preset: TacticalCameraPreset,
    pub palette_open: bool,
    pub units: Vec<TacticalUnit>,
    pub prop_entities: Vec<Entity>,
    pub log: String,
    pub combat_log: Vec<String>,
}

#[derive(Resource)]
pub struct RpgVolumeAssets {
    pub player_knight: Handle<VoxelVolumeAsset>,
    pub player_ranger: Handle<VoxelVolumeAsset>,
    pub enemy_brute: Handle<VoxelVolumeAsset>,
    pub enemy_shaman: Handle<VoxelVolumeAsset>,
    pub cover_crate: Handle<VoxelVolumeAsset>,
}

/// Convert logical board tile `(tx, tz)` and local height `h` to SVO world voxel coordinates.
#[inline]
pub fn tile_to_svo(tx: i32, y: i32, tz: i32) -> IVec3 {
    BOARD_ORIGIN + IVec3::new(tx, y, tz)
}

/// World-space center of the top surface of tile `(tx, tz)`.
#[inline]
pub fn tile_world_pos(world: &VoxelWorld, tx: i32, tz: i32) -> Vec3 {
    let h = terrain_height(world, tx, tz);
    Vec3::new(
        (BOARD_ORIGIN.x + tx) as f32 + 0.5,
        (BOARD_ORIGIN.y + h) as f32,
        (BOARD_ORIGIN.z + tz) as f32 + 0.5,
    )
}

/// Convert a continuous world-space XZ coordinate back to a clamped board tile.
#[inline]
pub fn world_to_tile(pos: Vec3) -> IVec2 {
    let tx = (pos.x - BOARD_ORIGIN.x as f32).floor() as i32;
    let tz = (pos.z - BOARD_ORIGIN.z as f32).floor() as i32;
    IVec2::new(tx.clamp(0, BOARD_SIZE - 1), tz.clamp(0, BOARD_SIZE - 1))
}

/// Step a unit's continuous world position by `delta_xz` while respecting board
/// bounds and walkable voxel elevation (`|delta_h| <= 1`).
pub fn step_unit_realtime(
    world: &VoxelWorld,
    current_pos: Vec3,
    delta_xz: Vec2,
) -> Vec3 {
    let min_x = BOARD_ORIGIN.x as f32 + 0.35;
    let max_x = (BOARD_ORIGIN.x + BOARD_SIZE) as f32 - 0.35;
    let min_z = BOARD_ORIGIN.z as f32 + 0.35;
    let max_z = (BOARD_ORIGIN.z + BOARD_SIZE) as f32 - 0.35;

    let cur_tile = world_to_tile(current_pos);
    let cur_h = terrain_height(world, cur_tile.x, cur_tile.y);

    let mut next_x = (current_pos.x + delta_xz.x).clamp(min_x, max_x);
    let mut next_z = (current_pos.z + delta_xz.y).clamp(min_z, max_z);

    // Slide cleanly along sheer walls (height diff > 1) per axis.
    let tile_x = world_to_tile(Vec3::new(next_x, current_pos.y, current_pos.z));
    let hx = terrain_height(world, tile_x.x, tile_x.y);
    if hx == 0 || (hx - cur_h).abs() > 1 {
        next_x = current_pos.x;
    }

    let tile_z = world_to_tile(Vec3::new(next_x, current_pos.y, next_z));
    let hz = terrain_height(world, tile_z.x, tile_z.y);
    if hz == 0 || (hz - cur_h).abs() > 1 {
        next_z = current_pos.z;
    }

    let final_tile = world_to_tile(Vec3::new(next_x, current_pos.y, next_z));
    let final_h = terrain_height(world, final_tile.x, final_tile.y);
    Vec3::new(next_x, (BOARD_ORIGIN.y + final_h) as f32, next_z)
}

/// Return the height (in voxels above `BOARD_ORIGIN.y`) of the terrain column at `(tx, tz)`.
pub fn terrain_height(world: &VoxelWorld, tx: i32, tz: i32) -> i32 {
    for y in (0..16).rev() {
        if world.get_voxel(tile_to_svo(tx, y, tz)).is_some() {
            return y + 1;
        }
    }
    0
}

/// Populate `VoxelWorld` with a 24×24 tactical battlefield (grassland, raised
/// central stone ridge, river ford, and outer stone parapet).
pub fn build_battlefield_terrain(world: &mut VoxelWorld) {
    *world = VoxelWorld::new(8);
    let grass_a = VoxelMaterial::new(72, 134, 68, 24);
    let grass_b = VoxelMaterial::new(62, 122, 60, 24);
    let dirt = VoxelMaterial::new(112, 86, 60, 26);
    let stone = VoxelMaterial::new(128, 134, 144, 18);
    let water = VoxelMaterial::new_metallic(44, 108, 168, 4, true);

    for tx in 0..BOARD_SIZE {
        for tz in 0..BOARD_SIZE {
            // Gentle tactical elevation: central ridge + flank hills + shallow ford
            let river = (tx - tz).abs() <= 1 && (tx + tz) >= 16 && (tx + tz) <= 30;
            let ridge = (tx >= 9 && tx <= 14 && tz >= 9 && tz <= 14) && !river;
            let hill = (tx <= 4 && tz <= 4) || (tx >= 19 && tz >= 19);
            let h = if river {
                1
            } else if ridge {
                4
            } else if hill {
                3
            } else {
                2
            };

            for y in 0..h {
                let mat = if y == h - 1 {
                    if river {
                        water
                    } else if ridge {
                        stone
                    } else if (tx + tz) % 2 == 0 {
                        grass_a
                    } else {
                        grass_b
                    }
                } else {
                    dirt
                };
                world.set_voxel(tile_to_svo(tx, y, tz), mat);
            }
        }
    }
    voxel_svo::svo_lod::propagate_lod_colors(world);
    world.needs_color_propagation = false;
}

/// Construct the workspace [`AssetStore`] with all shipped `.svob` blueprints
/// registered for `wasm32` / portable runs (on Native, `<workspace>/assets/`
/// files on disk take precedence).
pub fn build_strategy_rpg_asset_store() -> AssetStore {
    let mut store = AssetStore::new_workspace();
    store.register_shipped(
        "blueprints/rpg_player_knight.svob",
        include_bytes!("../../../assets/blueprints/rpg_player_knight.svob"),
    );
    store.register_shipped(
        "blueprints/rpg_player_ranger.svob",
        include_bytes!("../../../assets/blueprints/rpg_player_ranger.svob"),
    );
    store.register_shipped(
        "blueprints/rpg_enemy_brute.svob",
        include_bytes!("../../../assets/blueprints/rpg_enemy_brute.svob"),
    );
    store.register_shipped(
        "blueprints/rpg_enemy_shaman.svob",
        include_bytes!("../../../assets/blueprints/rpg_enemy_shaman.svob"),
    );
    store.register_shipped(
        "blueprints/rpg_cover_crate.svob",
        include_bytes!("../../../assets/blueprints/rpg_cover_crate.svob"),
    );
    store.register_shipped(
        "blueprints/stone_pillar.svob",
        include_bytes!("../../../assets/blueprints/stone_pillar.svob"),
    );
    store.register_shipped(
        "blueprints/wood_crate.svob",
        include_bytes!("../../../assets/blueprints/wood_crate.svob"),
    );
    store.register_shipped(
        "blueprints/showcase_crate.svob",
        include_bytes!("../../../assets/blueprints/showcase_crate.svob"),
    );
    store.register_shipped(
        "blueprints/turret_base.svob",
        include_bytes!("../../../assets/blueprints/turret_base.svob"),
    );
    store.register_shipped(
        "blueprints/turret_barrel.svob",
        include_bytes!("../../../assets/blueprints/turret_barrel.svob"),
    );
    store.register_shipped(
        "blueprints/gothic_watchtower.svob",
        include_bytes!("../../../assets/blueprints/gothic_watchtower.svob"),
    );
    store.register_shipped(
        "blueprints/heavy_mech_turret.svob",
        include_bytes!("../../../assets/blueprints/heavy_mech_turret.svob"),
    );
    store.register_shipped(
        "blueprints/layered_pine_tree.svob",
        include_bytes!("../../../assets/blueprints/layered_pine_tree.svob"),
    );
    store
}

fn load_svob_asset(store: &AssetStore, uri: &str) -> Result<VoxelVolumeAsset, String> {
    let bytes = store.read_bytes(uri)?;
    let bp = AssetBlueprint::from_bytes(&bytes)
        .map_err(|e| format!("failed to decode '{uri}': {e}"))?;
    Ok(VoxelVolumeAsset::from_blueprint(&bp).with_source_uri(uri))
}

#[derive(Copy, Clone, Eq, PartialEq)]
struct AStarNode {
    f_cost: i32,
    g_cost: i32,
    tile: IVec2,
}

impl Ord for AStarNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f_cost
            .cmp(&self.f_cost)
            .then_with(|| other.g_cost.cmp(&self.g_cost))
    }
}

impl PartialOrd for AStarNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// 4-connected A* pathfinding over the mutable `VoxelWorld` terrain.
/// Units can step between adjacent tiles whose height difference is at most 1
/// voxel, so raised stone walls (+2 height) genuinely block and redirect paths.
pub fn astar_path(
    world: &VoxelWorld,
    start: IVec2,
    goal: IVec2,
    max_steps: i32,
    occupied: &[IVec2],
) -> Option<Vec<IVec2>> {
    if start == goal {
        return Some(vec![start]);
    }
    if goal.x < 0 || goal.x >= BOARD_SIZE || goal.y < 0 || goal.y >= BOARD_SIZE {
        return None;
    }
    if terrain_height(world, goal.x, goal.y) == 0 || occupied.contains(&goal) {
        return None;
    }

    let heuristic = |p: IVec2| (p.x - goal.x).abs() + (p.y - goal.y).abs();
    let mut open = BinaryHeap::new();
    let mut g_score: HashMap<IVec2, i32> = HashMap::new();
    let mut came_from: HashMap<IVec2, IVec2> = HashMap::new();

    g_score.insert(start, 0);
    open.push(AStarNode {
        f_cost: heuristic(start),
        g_cost: 0,
        tile: start,
    });

    const DIRS: [IVec2; 4] = [
        IVec2::new(1, 0),
        IVec2::new(-1, 0),
        IVec2::new(0, 1),
        IVec2::new(0, -1),
    ];

    while let Some(curr) = open.pop() {
        if curr.tile == goal {
            let mut path = vec![goal];
            let mut p = goal;
            while let Some(&prev) = came_from.get(&p) {
                path.push(prev);
                p = prev;
            }
            path.reverse();
            return Some(path);
        }
        if curr.g_cost >= max_steps {
            continue;
        }
        if curr.g_cost > *g_score.get(&curr.tile).unwrap_or(&i32::MAX) {
            continue;
        }

        let h_curr = terrain_height(world, curr.tile.x, curr.tile.y);
        for d in DIRS {
            let next = curr.tile + d;
            if next.x < 0
                || next.x >= BOARD_SIZE
                || next.y < 0
                || next.y >= BOARD_SIZE
            {
                continue;
            }
            if next != goal && occupied.contains(&next) {
                continue;
            }
            let h_next = terrain_height(world, next.x, next.y);
            if h_next == 0 || (h_next - h_curr).abs() > 1 {
                continue;
            }
            let tentative_g = curr.g_cost + 1;
            if tentative_g < *g_score.get(&next).unwrap_or(&i32::MAX) {
                came_from.insert(next, curr.tile);
                g_score.insert(next, tentative_g);
                open.push(AStarNode {
                    f_cost: tentative_g + heuristic(next),
                    g_cost: tentative_g,
                    tile: next,
                });
            }
        }
    }
    None
}

fn spawn_units_and_props(
    commands: &mut Commands,
    voxel_world: &VoxelWorld,
    vol_assets: &RpgVolumeAssets,
    state: &mut TacticalState,
) {
    for u in &mut state.units {
        if let Some(e) = u.entity.take() {
            commands.entity(e).despawn();
        }
    }
    for e in state.prop_entities.drain(..) {
        commands.entity(e).despawn();
    }

    state.active_unit = 0;
    state.cursor = IVec2::new(9, 8);
    state.log = "Real-Time Mode — WASD steer unit · LMB click terrain to move · 1 Crater · 2 Wall · C Camera".to_string();
    state.combat_log = vec![
        "Real-Time battlefield initialized on SVO terrain + TLAS VoxelVolumeInstances.".into(),
    ];

    let specs = [
        ("Vanguard", "Knight", Faction::Player, IVec2::new(5, 6), 30, 5.5_f32, vol_assets.player_knight.clone(), 0.25),
        ("Ranger", "Scout", Faction::Player, IVec2::new(6, 9), 22, 7.0_f32, vol_assets.player_ranger.clone(), 0.55),
        ("Ironhide", "Brute", Faction::Enemy, IVec2::new(17, 15), 28, 4.5_f32, vol_assets.enemy_brute.clone(), -2.6),
        ("Ashcaller", "Shaman", Faction::Enemy, IVec2::new(18, 12), 20, 5.0_f32, vol_assets.enemy_shaman.clone(), -2.2),
    ];

    state.units.clear();
    for (name, role, faction, tile, max_hp, move_speed, handle, yaw) in specs {
        let pos = tile_world_pos(voxel_world, tile.x, tile.y);
        let mut inst = VoxelVolumeInstance::new(handle);
        inst.voxel_scale = UNIT_VOXEL_SCALE;
        let entity = commands
            .spawn((
                Name::new(format!("{} ({})", name, role)),
                Transform::from_translation(pos)
                    .with_rotation(Quat::from_rotation_y(yaw)),
                inst,
            ))
            .id();
        state.units.push(TacticalUnit {
            name: name.to_string(),
            role,
            faction,
            tile,
            world_pos: pos,
            yaw,
            hp: max_hp,
            max_hp,
            move_speed,
            move_path: VecDeque::new(),
            entity: Some(entity),
        });
    }

    // Spawn reusable TLAS cover crates sharing ONE GPU slab!
    let crate_tiles = [
        (IVec2::new(8, 8), 0.35f32, 0.22f32),
        (IVec2::new(15, 10), -0.45f32, 0.22f32),
        (IVec2::new(10, 15), 0.72f32, 0.20f32),
        (IVec2::new(14, 16), -0.18f32, 0.22f32),
    ];
    for (idx, (tile, yaw, scale)) in crate_tiles.into_iter().enumerate() {
        let pos = tile_world_pos(voxel_world, tile.x, tile.y);
        let mut inst = VoxelVolumeInstance::new(vol_assets.cover_crate.clone());
        inst.voxel_scale = scale;
        let e = commands
            .spawn((
                Name::new(format!("Cover Crate {}", idx + 1)),
                Transform::from_translation(pos)
                    .with_rotation(Quat::from_rotation_y(yaw)),
                inst,
            ))
            .id();
        state.prop_entities.push(e);
    }
}

pub fn setup_strategy_rpg(
    mut commands: Commands,
    mut voxel_world: ResMut<VoxelWorld>,
    mut volume_assets: ResMut<Assets<VoxelVolumeAsset>>,
    asset_store: Res<AssetStore>,
    mut rig: ResMut<CameraRigSettings>,
) {
    build_battlefield_terrain(&mut voxel_world);

    let vol_assets = RpgVolumeAssets {
        player_knight: volume_assets.add(
            load_svob_asset(&asset_store, "blueprints/rpg_player_knight.svob")
                .expect("load blueprints/rpg_player_knight.svob"),
        ),
        player_ranger: volume_assets.add(
            load_svob_asset(&asset_store, "blueprints/rpg_player_ranger.svob")
                .expect("load blueprints/rpg_player_ranger.svob"),
        ),
        enemy_brute: volume_assets.add(
            load_svob_asset(&asset_store, "blueprints/rpg_enemy_brute.svob")
                .expect("load blueprints/rpg_enemy_brute.svob"),
        ),
        enemy_shaman: volume_assets.add(
            load_svob_asset(&asset_store, "blueprints/rpg_enemy_shaman.svob")
                .expect("load blueprints/rpg_enemy_shaman.svob"),
        ),
        cover_crate: volume_assets.add(
            load_svob_asset(&asset_store, "blueprints/rpg_cover_crate.svob")
                .expect("load blueprints/rpg_cover_crate.svob"),
        ),
    };

    let mut state = TacticalState {
        active_unit: 0,
        cursor: IVec2::new(9, 8),
        camera_preset: TacticalCameraPreset::RtsOrbit,
        palette_open: false,
        units: Vec::new(),
        prop_entities: Vec::new(),
        log: String::new(),
        combat_log: Vec::new(),
    };

    spawn_units_and_props(&mut commands, &voxel_world, &vol_assets, &mut state);

    let board_center = tile_world_pos(&voxel_world, BOARD_SIZE / 2, BOARD_SIZE / 2);
    rig.mode = CameraModeKind::OrbitFocus;
    rig.orbit_target = board_center;
    rig.orbit_distance = 26.0;
    rig.ortho_axis = OrthoAxis::Top;
    rig.ortho_scale = 24.0;
    rig.move_speed = 14.0;

    commands.insert_resource(vol_assets);
    commands.insert_resource(state);

    commands.spawn((
        Name::new("Sun Light"),
        DirectionalLight {
            illuminance: 18_000.0,
            shadows_enabled: true,
            ..default()
        },
        Transform::from_xyz(140.0, 60.0, 140.0)
            .looking_at(board_center, Vec3::Y),
    ));

    commands.spawn((
        Name::new("Tactical Camera"),
        Camera3d::default(),
        Msaa::Off,
        CameraPose {
            yaw: 0.65,
            pitch: -0.68,
        },
        bevy::core_pipeline::tonemapping::Tonemapping::AcesFitted,
        Transform::from_translation(board_center + Vec3::new(16.0, 18.0, 16.0))
            .looking_at(board_center, Vec3::Y),
    ));
}

fn apply_camera_preset(
    preset: TacticalCameraPreset,
    voxel_world: &VoxelWorld,
    state: &TacticalState,
    rig: &mut CameraRigSettings,
    cam_q: &mut Query<
        (&Camera, &GlobalTransform, &mut Transform, &mut CameraPose),
        With<Camera3d>,
    >,
) {
    let unit_pos = state
        .units
        .get(state.active_unit)
        .map(|u| u.world_pos)
        .unwrap_or_else(|| {
            tile_world_pos(voxel_world, BOARD_SIZE / 2, BOARD_SIZE / 2)
        });

    match preset {
        TacticalCameraPreset::RtsOrbit => {
            rig.mode = CameraModeKind::OrbitFocus;
            rig.orbit_target = unit_pos;
            rig.orbit_distance = 22.0;
            if let Ok((_, _, _, mut pose)) = cam_q.single_mut() {
                pose.pitch = -0.68;
            }
        },
        TacticalCameraPreset::TopDownOrtho => {
            rig.mode = CameraModeKind::Orthographic;
            rig.ortho_axis = OrthoAxis::Top;
            rig.ortho_scale = 22.0;
            rig.orbit_target = unit_pos;
        },
        TacticalCameraPreset::FreeCam => {
            rig.mode = CameraModeKind::FreeFly;
        },
        TacticalCameraPreset::UnitFps => {
            rig.mode = CameraModeKind::FreeFly;
            if let Ok((_, _, mut tf, mut pose)) = cam_q.single_mut() {
                let unit_yaw = state
                    .units
                    .get(state.active_unit)
                    .map(|u| u.yaw)
                    .unwrap_or(-0.78);
                tf.translation = unit_pos + Vec3::new(0.0, 1.55, 0.0);
                pose.yaw = unit_yaw;
                pose.pitch = -0.08;
                tf.rotation =
                    Quat::from_euler(EulerRot::YXZ, pose.yaw, pose.pitch, 0.0);
            }
        },
    }
}

fn issue_astar_move_order(
    voxel_world: &VoxelWorld,
    state: &mut TacticalState,
    goal: IVec2,
) {
    let idx = state.active_unit;
    if idx >= state.units.len() || state.units[idx].faction != Faction::Player {
        return;
    }
    let start = state.units[idx].tile;
    if start == goal {
        return;
    }
    let occupied: Vec<IVec2> = state
        .units
        .iter()
        .enumerate()
        .filter(|&(i, _)| i != idx)
        .map(|(_, u)| u.tile)
        .collect();
    if let Some(path) = astar_path(voxel_world, start, goal, 64, &occupied) {
        let steps = path.len().saturating_sub(1);
        if steps > 0 {
            let mut queue = VecDeque::from(path);
            // Drop the starting tile since the unit is already standing on it.
            queue.pop_front();
            state.units[idx].move_path = queue;
            let msg = format!(
                "{} moving {} tiles to ({}, {})",
                state.units[idx].name, steps, goal.x, goal.y
            );
            state.log = msg.clone();
            state.combat_log.push(msg);
        }
    } else {
        state.log =
            "Unreachable tile (blocked by wall or occupied)".into();
    }
}

#[derive(SystemParam)]
pub struct RpgInputParams<'w, 's> {
    time: Res<'w, Time>,
    actions: Res<'w, ActionState<StrategyRpgAction>>,
    active_profile: ResMut<'w, ActiveProfile<StrategyRpgAction>>,
    mouse_buttons: Res<'w, ButtonInput<MouseButton>>,
    ui_gate: Res<'w, UiInputGate>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    ui_cmds: Res<'w, UiCommands<RpgCmd>>,
}

#[derive(SystemParam)]
pub struct RpgHudParams<'w> {
    ui_state: Res<'w, UiState<RpgSnapshot>>,
    metrics: Res<'w, FrameMetrics>,
    tlas_stats: Option<Res<'w, TlasStats>>,
    asset_store: Res<'w, AssetStore>,
}

#[allow(clippy::too_many_arguments)]
pub fn update_strategy_rpg(
    mut commands: Commands,
    mut input: RpgInputParams,
    hud: RpgHudParams,
    mut voxel_world: ResMut<VoxelWorld>,
    mut volume_assets: ResMut<Assets<VoxelVolumeAsset>>,
    vol_assets: Res<RpgVolumeAssets>,
    mut state: ResMut<TacticalState>,
    mut rig: ResMut<CameraRigSettings>,
    mut selected_entities: ResMut<SelectedEntities>,
    mut focus_hint: ResMut<CameraFocusHint>,
    mut draw_buf: ResMut<DiagramDrawBuffer>,
    mut transforms: Query<&mut Transform, Without<Camera3d>>,
    mut cam_q: Query<
        (&Camera, &GlobalTransform, &mut Transform, &mut CameraPose),
        With<Camera3d>,
    >,
    mut hud_timer_secs: Local<f32>,
) {
    let dt = input.time.delta_secs().min(0.1);
    let mut pending: Vec<RpgCmd> = input.ui_cmds.drain();
    let mut state_changed = !pending.is_empty();

    // Keep keymap profile synchronized with camera preset:
    // - RTS Free-Cam: WASD+QE fly the camera via CameraRigPlugin
    // - All other modes: WASD directly steers the active unit in real time
    let desired_profile = if state.camera_preset == TacticalCameraPreset::FreeCam
    {
        &STRATEGY_FREE_CAM_PROFILE
    } else {
        &STRATEGY_UNIT_CONTROL_PROFILE
    };
    input.active_profile.set_static(desired_profile);

    if input.actions.just_pressed(StrategyRpgAction::Global(
        GlobalAction::OpenCommandPalette,
    )) {
        pending.push(RpgCmd::SetPaletteOpen(!state.palette_open));
    }
    if input
        .actions
        .just_pressed(StrategyRpgAction::Global(GlobalAction::CloseModal))
    {
        pending.push(RpgCmd::SetPaletteOpen(false));
    }
    if input
        .actions
        .just_pressed(StrategyRpgAction::Rpg(RpgAction::CycleUnit))
    {
        pending.push(RpgCmd::CycleUnit);
    }
    if input
        .actions
        .just_pressed(StrategyRpgAction::Rpg(RpgAction::CursorNorth))
    {
        pending.push(RpgCmd::MoveCursor(0, -1));
    }
    if input
        .actions
        .just_pressed(StrategyRpgAction::Rpg(RpgAction::CursorSouth))
    {
        pending.push(RpgCmd::MoveCursor(0, 1));
    }
    if input
        .actions
        .just_pressed(StrategyRpgAction::Rpg(RpgAction::CursorWest))
    {
        pending.push(RpgCmd::MoveCursor(-1, 0));
    }
    if input
        .actions
        .just_pressed(StrategyRpgAction::Rpg(RpgAction::CursorEast))
    {
        pending.push(RpgCmd::MoveCursor(1, 0));
    }
    if input
        .actions
        .just_pressed(StrategyRpgAction::Rpg(RpgAction::MoveUnit))
    {
        pending.push(RpgCmd::MoveActiveUnit);
    }
    if input
        .actions
        .just_pressed(StrategyRpgAction::Rpg(RpgAction::CraterBlast))
    {
        pending.push(RpgCmd::CraterBlast);
    }
    if input
        .actions
        .just_pressed(StrategyRpgAction::Rpg(RpgAction::RaiseWall))
    {
        pending.push(RpgCmd::RaiseWall);
    }
    if input
        .actions
        .just_pressed(StrategyRpgAction::Rpg(RpgAction::CycleCameraMode))
    {
        pending.push(RpgCmd::SetCameraPreset(state.camera_preset.next()));
    }
    if input
        .actions
        .just_pressed(StrategyRpgAction::Camera(CameraAction::FocusSelection))
    {
        pending.push(RpgCmd::FocusActiveUnit);
    }
    if input
        .actions
        .just_pressed(StrategyRpgAction::Rpg(RpgAction::ResetBattle))
    {
        pending.push(RpgCmd::ResetBattle);
    }

    // Left-click on 3D voxel terrain: place cursor & issue real-time A* move order!
    if !input.ui_gate.pointer_over_ui
        && !input.ui_gate.pointer_dragging_ui
        && !state.palette_open
        && input.mouse_buttons.just_pressed(MouseButton::Left)
    {
        if let (Ok(window), Ok((camera, cam_gtf, _, _))) =
            (input.windows.single(), cam_q.single())
        {
            if let Some(cursor_px) = window.cursor_position() {
                if let Ok(ray) = camera.viewport_to_world(cam_gtf, cursor_px) {
                    if let Some(hit) = voxel_world.raycast_dda(
                        ray.origin,
                        *ray.direction,
                        256.0,
                    ) {
                        let tx = hit.cell.x - BOARD_ORIGIN.x;
                        let tz = hit.cell.z - BOARD_ORIGIN.z;
                        if tx >= 0
                            && tx < BOARD_SIZE
                            && tz >= 0
                            && tz < BOARD_SIZE
                        {
                            let goal = IVec2::new(tx, tz);
                            state.cursor = goal;
                            issue_astar_move_order(
                                &voxel_world,
                                &mut state,
                                goal,
                            );
                            state_changed = true;
                        }
                    }
                }
            }
        }
    }

    let mut terrain_mutated = false;
    if !pending.is_empty() {
        state_changed = true;
    }

    for cmd in pending {
        match cmd {
            RpgCmd::SelectUnit(idx) => {
                if idx < state.units.len() {
                    state.active_unit = idx;
                    state.cursor = state.units[idx].tile;
                    let msg = format!(
                        "Selected {} ({})",
                        state.units[idx].name, state.units[idx].role
                    );
                    state.log = msg;
                }
            },
            RpgCmd::CycleUnit => {
                let player_indices: Vec<usize> = state
                    .units
                    .iter()
                    .enumerate()
                    .filter(|(_, u)| u.faction == Faction::Player)
                    .map(|(i, _)| i)
                    .collect();
                if !player_indices.is_empty() {
                    let cur_pos = player_indices
                        .iter()
                        .position(|&i| i == state.active_unit)
                        .unwrap_or(0);
                    let next_idx =
                        player_indices[(cur_pos + 1) % player_indices.len()];
                    state.active_unit = next_idx;
                    state.log = format!(
                        "Controlling {} ({})",
                        state.units[next_idx].name, state.units[next_idx].role
                    );
                }
            },
            RpgCmd::MoveCursor(dx, dz) => {
                state.cursor.x = (state.cursor.x + dx).clamp(0, BOARD_SIZE - 1);
                state.cursor.y = (state.cursor.y + dz).clamp(0, BOARD_SIZE - 1);
            },
            RpgCmd::MoveActiveUnit => {
                let goal = state.cursor;
                issue_astar_move_order(&voxel_world, &mut state, goal);
            },
            RpgCmd::CraterBlast => {
                let idx = state.active_unit;
                if idx < state.units.len()
                    && state.units[idx].faction == Faction::Player
                {
                    let c = state.cursor;
                    let mut removed = 0usize;
                    for dx in -1..=1 {
                        for dz in -1..=1 {
                            let tx = c.x + dx;
                            let tz = c.y + dz;
                            if tx >= 0
                                && tx < BOARD_SIZE
                                && tz >= 0
                                && tz < BOARD_SIZE
                            {
                                let h = terrain_height(&voxel_world, tx, tz);
                                if h > 1 {
                                    voxel_world
                                        .remove_voxel(tile_to_svo(tx, h - 1, tz));
                                    removed += 1;
                                }
                            }
                        }
                    }
                    if removed > 0 {
                        terrain_mutated = true;
                        let msg = format!(
                            "{} cast Crater Blast at ({}, {}) — carved {} voxels!",
                            state.units[idx].name, c.x, c.y, removed
                        );
                        state.log = msg.clone();
                        state.combat_log.push(msg);
                    }
                }
            },
            RpgCmd::RaiseWall => {
                let idx = state.active_unit;
                if idx < state.units.len()
                    && state.units[idx].faction == Faction::Player
                {
                    let c = state.cursor;
                    let stone = VoxelMaterial::new(142, 148, 158, 16);
                    let h = terrain_height(&voxel_world, c.x, c.y);
                    if h < 12 {
                        voxel_world.set_voxel(tile_to_svo(c.x, h, c.y), stone);
                        voxel_world
                            .set_voxel(tile_to_svo(c.x, h + 1, c.y), stone);
                        terrain_mutated = true;
                        let msg = format!(
                            "{} raised a Stone Wall at ({}, {}) — blocks movement & A*!",
                            state.units[idx].name, c.x, c.y
                        );
                        state.log = msg.clone();
                        state.combat_log.push(msg);
                    }
                }
            },
            RpgCmd::SetCameraPreset(preset) => {
                state.camera_preset = preset;
                apply_camera_preset(
                    preset,
                    &voxel_world,
                    &state,
                    &mut rig,
                    &mut cam_q,
                );
                state.log = format!("Camera: {}", preset.label());
            },
            RpgCmd::FocusActiveUnit => {
                if let Some(u) = state.units.get(state.active_unit) {
                    rig.orbit_target = u.world_pos;
                }
            },
            RpgCmd::ResetBattle => {
                build_battlefield_terrain(&mut voxel_world);
                spawn_units_and_props(
                    &mut commands,
                    &voxel_world,
                    &vol_assets,
                    &mut state,
                );
            },
            RpgCmd::LoadSceneFromDisk => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    match ui_shell::file_io::read_file_bytes_native(
                        "scene.ctxscene",
                    ) {
                        Ok(bytes) => {
                            let msg = load_scene_manifest_into_battlefield(
                                "scene.ctxscene",
                                &bytes,
                                &hud.asset_store,
                                &mut commands,
                                &mut voxel_world,
                                &mut volume_assets,
                                &mut state,
                                &mut rig,
                            );
                            state.log = msg.clone();
                            state.combat_log.push(msg);
                        },
                        Err(e) => {
                            state.log = format!("Load scene failed: {e}");
                        },
                    }
                }
                #[cfg(target_arch = "wasm32")]
                {
                    state.log =
                        "Use the Load Scene button to pick a .ctxscene file"
                            .into();
                }
            },
            RpgCmd::LoadSceneBytes { name, bytes } => {
                let msg = load_scene_manifest_into_battlefield(
                    &name,
                    &bytes,
                    &hud.asset_store,
                    &mut commands,
                    &mut voxel_world,
                    &mut volume_assets,
                    &mut state,
                    &mut rig,
                );
                state.log = msg.clone();
                state.combat_log.push(msg);
            },
            RpgCmd::SetPaletteOpen(open) => {
                state.palette_open = open;
            },
            RpgCmd::DispatchPalette(id) => {
                state.palette_open = false;
                match id.as_str() {
                    "rpg.move_unit" => {
                        let goal = state.cursor;
                        issue_astar_move_order(&voxel_world, &mut state, goal);
                    },
                    "rpg.cycle_unit" => {
                        let player_indices: Vec<usize> = state
                            .units
                            .iter()
                            .enumerate()
                            .filter(|(_, u)| u.faction == Faction::Player)
                            .map(|(i, _)| i)
                            .collect();
                        if !player_indices.is_empty() {
                            let cur_pos = player_indices
                                .iter()
                                .position(|&i| i == state.active_unit)
                                .unwrap_or(0);
                            state.active_unit = player_indices
                                [(cur_pos + 1) % player_indices.len()];
                        }
                    },
                    "rpg.cycle_camera" => {
                        let next = state.camera_preset.next();
                        state.camera_preset = next;
                        apply_camera_preset(
                            next,
                            &voxel_world,
                            &state,
                            &mut rig,
                            &mut cam_q,
                        );
                    },
                    "rpg.reset_battle" => {
                        build_battlefield_terrain(&mut voxel_world);
                        spawn_units_and_props(
                            &mut commands,
                            &voxel_world,
                            &vol_assets,
                            &mut state,
                        );
                    },
                    _ => {},
                }
            },
        }
    }

    if terrain_mutated {
        voxel_svo::svo_lod::propagate_lod_colors(&mut voxel_world);
        voxel_world.needs_color_propagation = false;
    }

    // --- Real-time direct WASD unit steering (all modes except RTS Free-Cam) ---
    if state.camera_preset != TacticalCameraPreset::FreeCam
        && !state.palette_open
        && !input.ui_gate.keyboard_captured
    {
        let mut steer = Vec2::ZERO;
        if input
            .actions
            .pressed(StrategyRpgAction::Rpg(RpgAction::UnitForward))
        {
            steer.y += 1.0;
        }
        if input
            .actions
            .pressed(StrategyRpgAction::Rpg(RpgAction::UnitBackward))
        {
            steer.y -= 1.0;
        }
        if input
            .actions
            .pressed(StrategyRpgAction::Rpg(RpgAction::UnitRight))
        {
            steer.x += 1.0;
        }
        if input
            .actions
            .pressed(StrategyRpgAction::Rpg(RpgAction::UnitLeft))
        {
            steer.x -= 1.0;
        }

        if steer.length_squared() > 0.0 {
            let idx = state.active_unit;
            if idx < state.units.len()
                && state.units[idx].faction == Faction::Player
            {
                let (cam_fwd, cam_right, cam_up) = cam_q
                    .single()
                    .map(|(_, _, tf, _)| (*tf.forward(), *tf.right(), *tf.up()))
                    .unwrap_or((Vec3::NEG_Z, Vec3::X, Vec3::Y));
                let mut horiz_fwd = Vec3::new(cam_fwd.x, 0.0, cam_fwd.z);
                if horiz_fwd.length_squared() < 1e-4 {
                    horiz_fwd = Vec3::new(cam_up.x, 0.0, cam_up.z);
                }
                horiz_fwd = horiz_fwd.normalize_or_zero();
                let horiz_right =
                    Vec3::new(cam_right.x, 0.0, cam_right.z).normalize_or_zero();

                let move_world =
                    (horiz_fwd * steer.y + horiz_right * steer.x).normalize_or_zero();
                let sprint_mult = if input
                    .actions
                    .pressed(StrategyRpgAction::Rpg(RpgAction::UnitSprint))
                {
                    1.65
                } else {
                    1.0
                };
                let speed = state.units[idx].move_speed * sprint_mult;
                let delta_xz =
                    Vec2::new(move_world.x, move_world.z) * speed * dt;

                // Direct steering overrides any queued A* path.
                state.units[idx].move_path.clear();
                let prev_tile = state.units[idx].tile;
                let next_pos = step_unit_realtime(
                    &voxel_world,
                    state.units[idx].world_pos,
                    delta_xz,
                );
                let actual_disp = next_pos - state.units[idx].world_pos;
                if Vec2::new(actual_disp.x, actual_disp.z).length_squared()
                    > 1e-6
                {
                    state.units[idx].yaw =
                        actual_disp.x.atan2(actual_disp.z);
                }
                state.units[idx].world_pos = next_pos;
                state.units[idx].tile = world_to_tile(next_pos);
                if state.units[idx].tile != prev_tile {
                    state_changed = true;
                }

                // Smoothly keep the orbit/ortho camera centered on the steered unit.
                if matches!(
                    state.camera_preset,
                    TacticalCameraPreset::RtsOrbit
                        | TacticalCameraPreset::TopDownOrtho
                ) {
                    rig.orbit_target =
                        rig.orbit_target.lerp(next_pos, (dt * 8.0).min(1.0));
                }
            }
        }
    }

    // --- Real-time smooth A* path traversal for all units ---
    for u in &mut state.units {
        if let Some(&next_tile) = u.move_path.front() {
            let target = tile_world_pos(&voxel_world, next_tile.x, next_tile.y);
            let to_target = Vec2::new(
                target.x - u.world_pos.x,
                target.z - u.world_pos.z,
            );
            let dist = to_target.length();
            let step = u.move_speed * dt;
            if dist <= step || dist < 1e-3 {
                u.world_pos = target;
                u.tile = next_tile;
                u.move_path.pop_front();
                state_changed = true;
            } else {
                let dir = to_target / dist;
                let next_x = u.world_pos.x + dir.x * step;
                let next_z = u.world_pos.z + dir.y * step;
                let cur_t = world_to_tile(Vec3::new(next_x, u.world_pos.y, next_z));
                let cur_h = terrain_height(&voxel_world, cur_t.x, cur_t.y);
                u.world_pos =
                    Vec3::new(next_x, (BOARD_ORIGIN.y + cur_h) as f32, next_z);
                u.tile = cur_t;
                u.yaw = dir.x.atan2(dir.y);
            }
        } else {
            // Keep standing units flush with terrain height if terrain mutated beneath them.
            let h = terrain_height(&voxel_world, u.tile.x, u.tile.y);
            u.world_pos.y = (BOARD_ORIGIN.y + h) as f32;
        }
    }

    // --- Unit FPS camera follows active unit's eye height in real time ---
    if state.camera_preset == TacticalCameraPreset::UnitFps {
        if let Some(active) = state.units.get(state.active_unit) {
            if let Ok((_, _, mut cam_tf, _)) = cam_q.single_mut() {
                cam_tf.translation =
                    active.world_pos + Vec3::new(0.0, 1.55, 0.0);
            }
        }
    }

    // Keep combat log bounded
    if state.combat_log.len() > 8 {
        let excess = state.combat_log.len() - 8;
        state.combat_log.drain(0..excess);
    }

    // Sync unit `VoxelVolumeInstance` transforms to real-time position & facing
    for (idx, u) in state.units.iter().enumerate() {
        if let Some(e) = u.entity {
            if let Ok(mut tf) = transforms.get_mut(e) {
                tf.translation = u.world_pos;
                tf.rotation = Quat::from_rotation_y(u.yaw);
            }
            if idx == state.active_unit {
                selected_entities.select_single(e);
                focus_hint.hover_point = Some(u.world_pos);
            }
        }
    }

    // Draw tactical cursor, active unit halo, and active/preview A* path via `diagram-render`
    let cursor_pos =
        tile_world_pos(&voxel_world, state.cursor.x, state.cursor.y);
    draw_buf.aabb(
        cursor_pos + Vec3::new(-0.48, 0.02, -0.48),
        cursor_pos + Vec3::new(0.48, 0.14, 0.48),
        LinearRgba::new(1.0, 0.88, 0.25, 0.95),
        true,
    );

    if let Some(active) = state.units.get(state.active_unit) {
        let upos = active.world_pos;
        if state.camera_preset != TacticalCameraPreset::UnitFps {
            draw_buf.aabb(
                upos + Vec3::new(-0.52, 0.0, -0.52),
                upos + Vec3::new(0.52, 1.55, 0.52),
                LinearRgba::new(0.25, 0.85, 1.0, 0.95),
                true,
            );
        }
        if !active.move_path.is_empty() {
            let mut prev = upos + Vec3::Y * 0.25;
            for &tile in &active.move_path {
                let next =
                    tile_world_pos(&voxel_world, tile.x, tile.y) + Vec3::Y * 0.25;
                draw_buf.arrow(
                    prev,
                    next,
                    0.22,
                    LinearRgba::new(0.32, 0.95, 0.62, 0.95),
                    true,
                );
                prev = next;
            }
        } else if active.tile != state.cursor {
            let occupied: Vec<IVec2> = state
                .units
                .iter()
                .enumerate()
                .filter(|&(i, _)| i != state.active_unit)
                .map(|(_, u)| u.tile)
                .collect();
            if let Some(path) =
                astar_path(&voxel_world, active.tile, state.cursor, 64, &occupied)
            {
                for win in path.windows(2) {
                    let a = tile_world_pos(&voxel_world, win[0].x, win[0].y)
                        + Vec3::Y * 0.25;
                    let b = tile_world_pos(&voxel_world, win[1].x, win[1].y)
                        + Vec3::Y * 0.25;
                    draw_buf.arrow(
                        a,
                        b,
                        0.22,
                        LinearRgba::new(0.32, 0.95, 0.62, 0.55),
                        true,
                    );
                }
            }
        }
    }

    // Publish HUD snapshot (immediately on state changes, or throttled to ~16 Hz for FPS)
    *hud_timer_secs += dt;
    if state_changed || *hud_timer_secs >= 0.06 {
        *hud_timer_secs = 0.0;
        let (tlas_instances, tlas_unique_assets) = hud
            .tlas_stats
            .as_deref()
            .map(|s| (s.instance_count, s.unique_assets))
            .unwrap_or((0, 0));

        hud.ui_state.set(RpgSnapshot {
            active_unit_idx: state.active_unit,
            cursor: [state.cursor.x, state.cursor.y],
            cursor_elevation: terrain_height(
                &voxel_world,
                state.cursor.x,
                state.cursor.y,
            ),
            camera_preset: state.camera_preset,
            fps: hud.metrics.fps,
            svo_nodes: voxel_world.nodes.len(),
            tlas_instances,
            tlas_unique_assets,
            palette_open: state.palette_open,
            log: state.log.clone(),
            combat_log: state.combat_log.clone(),
            units: state
                .units
                .iter()
                .enumerate()
                .map(|(idx, u)| UnitHudInfo {
                    idx,
                    name: u.name.clone(),
                    role: u.role.to_string(),
                    is_player: u.faction == Faction::Player,
                    hp: u.hp,
                    max_hp: u.max_hp,
                    tile: [u.tile.x, u.tile.y],
                })
                .collect(),
        });
    }
}

/// Load a `.ctxscene` v2 ([`voxel_svo::SceneManifest`]) authored in
/// `apps/level-editor` directly into the `strategy-rpg` battlefield, resolving
/// every external `.svob` asset reference from [`AssetStore`].
fn load_scene_manifest_into_battlefield(
    source_name: &str,
    bytes: &[u8],
    asset_store: &AssetStore,
    commands: &mut Commands,
    voxel_world: &mut VoxelWorld,
    volume_assets: &mut Assets<VoxelVolumeAsset>,
    state: &mut TacticalState,
    rig: &mut CameraRigSettings,
) -> String {
    let manifest = match voxel_svo::SceneManifest::from_bytes(bytes) {
        Ok(m) => m,
        Err(e) => return format!("Failed to decode {source_name}: {e}"),
    };
    let loaded_world = match manifest.decode_world() {
        Ok(w) => w,
        Err(e) => {
            return format!(
                "Failed to decode terrain in {source_name}: {e}"
            );
        },
    };

    // Resolve all external .svob asset references atomically before mutating.
    let mut resolved: Vec<(String, VoxelVolumeAsset)> =
        Vec::with_capacity(manifest.asset_refs.len());
    let mut missing: Vec<String> = Vec::new();
    for aref in &manifest.asset_refs {
        match load_svob_asset(asset_store, &aref.uri) {
            Ok(asset) => resolved.push((aref.asset_id.clone(), asset)),
            Err(_) => missing.push(aref.uri.clone()),
        }
    }
    if !missing.is_empty() {
        return format!(
            "Failed to load {source_name}: {}",
            voxel_svo::SceneLoadError::MissingAssets(missing)
        );
    }

    *voxel_world = loaded_world;

    // Despawn previous static prop entities before spawning scene instances.
    for e in state.prop_entities.drain(..) {
        commands.entity(e).despawn();
    }

    let mut bp_handles: HashMap<String, Handle<VoxelVolumeAsset>> =
        HashMap::new();
    for (asset_id, asset) in resolved {
        let h = volume_assets.add(asset);
        bp_handles.insert(asset_id, h);
    }

    let mut id_to_entity: HashMap<u32, Entity> = HashMap::new();
    let mut pending_parents: Vec<(Entity, u32)> = Vec::new();
    let mut spawned_instances = 0usize;
    for inst in &manifest.instances {
        let Some(handle) = bp_handles.get(&inst.asset_id).cloned() else {
            continue;
        };
        let mut comp = VoxelVolumeInstance::new(handle);
        comp.voxel_scale = inst.voxel_scale;
        comp.tint = inst.tint;
        comp.flags = inst.flags;
        let tf = Transform {
            translation: Vec3::from_array(inst.translation),
            rotation: Quat::from_array(inst.rotation).normalize(),
            scale: Vec3::from_array(inst.scale),
        };
        let e = commands
            .spawn((Name::new(inst.name.clone()), tf, comp))
            .id();
        state.prop_entities.push(e);
        id_to_entity.insert(inst.id, e);
        if let Some(pid) = inst.parent_id {
            pending_parents.push((e, pid));
        }
        spawned_instances += 1;
    }
    for (child, pid) in pending_parents {
        if let Some(&parent) = id_to_entity.get(&pid) {
            commands.entity(child).insert(ChildOf(parent));
        }
    }

    // Reposition active squad onto player_spawn if present in the manifest.
    if let Some(ps) = &manifest.player_spawn {
        let spawn_pos = Vec3::from_array(ps.translation);
        if let Some(u) = state.units.first_mut() {
            u.world_pos = spawn_pos;
            u.yaw = ps.yaw;
            u.move_path.clear();
        }
        rig.orbit_target = spawn_pos;
    }

    format!(
        "Loaded scene '{}' ({} nodes, {} instances)",
        manifest.name,
        voxel_world.nodes.len(),
        spawned_instances
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battlefield_terrain_and_astar_detour_around_raised_wall() {
        let mut world = VoxelWorld::new(8);
        build_battlefield_terrain(&mut world);

        let start = IVec2::new(5, 6);
        let goal = IVec2::new(7, 6);
        let direct = astar_path(&world, start, goal, 8, &[]).unwrap();
        assert_eq!(direct.len(), 3); // (5,6) -> (6,6) -> (7,6)

        // Raise a 2-voxel wall on (6, 6): height diff > 1 blocks direct step!
        let h = terrain_height(&world, 6, 6);
        let stone = VoxelMaterial::new(140, 140, 145, 16);
        world.set_voxel(tile_to_svo(6, h, 6), stone);
        world.set_voxel(tile_to_svo(6, h + 1, 6), stone);

        let detour = astar_path(&world, start, goal, 8, &[]).unwrap();
        assert!(!detour.contains(&IVec2::new(6, 6)));
        assert!(detour.len() > direct.len());
    }

    #[test]
    fn realtime_unit_steering_moves_freely_and_blocks_on_steep_walls() {
        let mut world = VoxelWorld::new(8);
        build_battlefield_terrain(&mut world);

        let start = tile_world_pos(&world, 5, 6);
        let moved = step_unit_realtime(&world, start, Vec2::new(1.0, 0.0));
        assert!((moved.x - (start.x + 1.0)).abs() < 1e-4);

        // Raise a 2-voxel wall at tile (6, 6): direct X movement into it is blocked.
        let h = terrain_height(&world, 6, 6);
        let stone = VoxelMaterial::new(140, 140, 145, 16);
        world.set_voxel(tile_to_svo(6, h, 6), stone);
        world.set_voxel(tile_to_svo(6, h + 1, 6), stone);

        let blocked = step_unit_realtime(&world, start, Vec2::new(1.0, 0.0));
        assert!((blocked.x - start.x).abs() < 1e-4);
    }

    #[test]
    fn unit_and_crate_volume_assets_load_from_persistent_svob_files() {
        let store = build_strategy_rpg_asset_store();
        let unit = load_svob_asset(&store, "blueprints/rpg_player_knight.svob")
            .expect("load knight svob");
        let crate_asset =
            load_svob_asset(&store, "blueprints/rpg_cover_crate.svob")
                .expect("load crate svob");
        assert!(!unit.svo.nodes.is_empty());
        assert!(!crate_asset.svo.nodes.is_empty());
        assert_eq!(unit.origin_anchor.y, 0.0);
        assert_eq!(crate_asset.origin_anchor.y, 0.0);
        assert_eq!(
            unit.source_uri.as_deref(),
            Some("blueprints/rpg_player_knight.svob")
        );
    }
}
