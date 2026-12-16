//! RTS world setup, terrain streaming, free unit selection/movement,
//! free/grid-snapped structure placement, and `diagram-render` overlays.

use std::sync::OnceLock;

use bevy::{
    ecs::system::SystemParam,
    prelude::*,
    window::PrimaryWindow,
};
use camera_rig::{
    CameraModeKind,
    CameraPose,
    CameraRigSettings,
};
use diagram_render::DiagramDrawBuffer;
use kernel_input::UiInputGate;
use kernel_introspect::FrameMetrics;
use sim_core::{
    snap_to_grid,
    ArchetypeId,
    FactionId,
    SimCommand,
    SimControl,
    SimEntityId,
    SimTelemetry,
    SimWorldRes,
    TerrainQuery,
    VoxelTerrainQuery,
};
use ui_shell::{
    UiCommandSender,
    UiCommands,
    UiState,
    UiStateHandle,
};
use voxel_svo::{
    RegionPager,
    VoxelWorld,
    WorldGenConfig,
    WorldMapMode,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RtsSnapshot {
    pub tick: u64,
    pub paused: bool,
    pub speed: f32,
    pub time_of_day: f32,
    pub day_of_year: u32,
    pub year: u32,
    pub season: String,
    pub solar_mult: f32,
    pub work_mult: f32,
    pub growth_mult: f32,
    pub entity_count: usize,
    pub selected_count: usize,
    pub grid_snap: bool,
    pub open_world: bool,
    pub placement_label: Option<String>,
    pub fps: f32,
    pub loaded_regions: usize,
}

#[derive(Clone, Debug)]
pub enum RtsUiCmd {
    TogglePause,
    SetSpeed(f32),
    ToggleGridSnap,
    ToggleMapMode,
    SelectAllUnits,
    StartPlacement(Option<ArchetypeId>),
}

pub struct RtsBridge {
    pub state: UiStateHandle<RtsSnapshot>,
    pub cmds: UiCommandSender<RtsUiCmd>,
}

pub static BRIDGE: OnceLock<RtsBridge> = OnceLock::new();

pub fn bridge() -> &'static RtsBridge {
    BRIDGE.get().expect("econ-rts bridge initialized")
}

#[derive(Resource, Default)]
pub struct RtsSelectionState {
    pub selected_units: Vec<SimEntityId>,
    pub placement_archetype: Option<ArchetypeId>,
    pub grid_snap: bool,
    pub hover_world_pos: Option<Vec3>,
}

pub fn setup_econ_rts(
    mut commands: Commands,
    mut vw: ResMut<VoxelWorld>,
    mut pager: ResMut<RegionPager>,
    mut cfg: ResMut<WorldGenConfig>,
    mut sim: ResMut<SimWorldRes>,
    mut rig: ResMut<CameraRigSettings>,
) {
    *cfg = WorldGenConfig {
        seed: 0xECE0_0001,
        mode: WorldMapMode::OpenWorld {
            region_size: 32,
            active_radius_regions: 2,
        },
        voxel_scale: 0.5,
        svo_origin: IVec3::new(128, 4, 128),
        ..Default::default()
    };

    pager.reset(&mut vw);
    pager.stream_around_focus(&mut vw, &cfg, Vec2::ZERO, 32);

    // Spawn 1 starter Command unit + 1 starter Worker unit (core loop bootstrap).
    sim.0.enqueue_command(
        0,
        FactionId(1),
        SimCommand::SpawnEntity {
            archetype_id: ArchetypeId::COMMAND_UNIT,
            pos: Vec3::new(-3.0, 0.0, 0.0),
            yaw: 0.0,
            is_stationary: false,
            max_speed: 6.0,
            radius: 0.5,
        },
    );
    sim.0.enqueue_command(
        0,
        FactionId(1),
        SimCommand::SpawnEntity {
            archetype_id: ArchetypeId::WORKER_UNIT,
            pos: Vec3::new(2.0, 0.0, 1.5),
            yaw: 0.0,
            is_stationary: false,
            max_speed: 4.5,
            radius: 0.45,
        },
    );

    let terrain = VoxelTerrainQuery { config: &cfg };
    sim.0.step(&terrain);

    // Configure an angled RTS orbit camera overlooking the SVO origin.
    let origin = cfg.svo_origin.as_vec3();
    let ground_y = cfg.surface_height_world(0.0, 0.0).unwrap_or(5.0) / cfg.voxel_scale;
    let target = Vec3::new(origin.x, origin.y + ground_y, origin.z);
    rig.mode = CameraModeKind::OrbitFocus;
    rig.orbit_target = target;
    rig.orbit_distance = 52.0;

    commands.spawn((
        Camera3d::default(),
        CameraPose {
            yaw: 0.65,
            pitch: -0.78,
        },
        Transform::from_xyz(origin.x + 28.0, origin.y + ground_y + 38.0, origin.z + 28.0)
            .looking_at(target, Vec3::Y),
    ));
}

#[derive(SystemParam)]
pub struct RtsSimParams<'w> {
    vw: ResMut<'w, VoxelWorld>,
    pager: ResMut<'w, RegionPager>,
    cfg: ResMut<'w, WorldGenConfig>,
    sim: ResMut<'w, SimWorldRes>,
    control: ResMut<'w, SimControl>,
    telemetry: Res<'w, SimTelemetry>,
}

pub fn update_econ_rts(
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    camera_q: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    gate: Res<UiInputGate>,
    mut sp: RtsSimParams,
    metrics: Res<FrameMetrics>,
    rig: Res<CameraRigSettings>,
    mut sel: ResMut<RtsSelectionState>,
    mut diagram: ResMut<DiagramDrawBuffer>,
    ui_cmds: Res<UiCommands<RtsUiCmd>>,
    ui_state: Res<UiState<RtsSnapshot>>,
) {
    let vw = &mut *sp.vw;
    let pager = &mut *sp.pager;
    let cfg = &mut *sp.cfg;
    let sim = &mut *sp.sim;
    let control = &mut *sp.control;
    let telemetry = &*sp.telemetry;
    // 1. Drain UI commands.
    for cmd in ui_cmds.drain() {
        match cmd {
            RtsUiCmd::TogglePause => {
                control.paused = !control.paused;
            }
            RtsUiCmd::SetSpeed(s) => {
                control.speed_multiplier = s.clamp(0.25, 10.0);
            }
            RtsUiCmd::ToggleGridSnap => {
                sel.grid_snap = !sel.grid_snap;
            }
            RtsUiCmd::ToggleMapMode => {
                cfg.mode = match cfg.mode {
                    WorldMapMode::OpenWorld { .. } => WorldMapMode::BoundedMap {
                        size_x: 64,
                        size_z: 64,
                    },
                    WorldMapMode::BoundedMap { .. } => WorldMapMode::OpenWorld {
                        region_size: 32,
                        active_radius_regions: 2,
                    },
                };
                pager.reset(vw);
                pager.stream_around_focus(vw, cfg, Vec2::ZERO, 32);
            }
            RtsUiCmd::SelectAllUnits => {
                sel.selected_units = collect_mobile_units(&sim.0);
            }
            RtsUiCmd::StartPlacement(arch) => {
                sel.placement_archetype = arch;
            }
        }
    }

    // 2. Keyboard shortcuts when UI is not capturing keyboard.
    if !gate.keyboard_captured {
        if keys.just_pressed(KeyCode::Space) {
            control.paused = !control.paused;
        }
        if keys.just_pressed(KeyCode::KeyG) {
            sel.grid_snap = !sel.grid_snap;
        }
        if keys.just_pressed(KeyCode::Digit1) {
            sel.placement_archetype = Some(ArchetypeId::STRUCTURE_STOCKPILE);
        }
        if keys.just_pressed(KeyCode::Digit2) {
            sel.placement_archetype = Some(ArchetypeId::STRUCTURE_HOUSE);
        }
        if keys.just_pressed(KeyCode::Escape) {
            sel.placement_archetype = None;
        }
        if keys.just_pressed(KeyCode::KeyA) {
            sel.selected_units = collect_mobile_units(&sim.0);
        }
    }

    // 3. Stream open-world regions around camera orbit target.
    let origin = cfg.svo_origin.as_vec3();
    let focus_world = Vec2::new(
        (rig.orbit_target.x - origin.x) * cfg.voxel_scale,
        (rig.orbit_target.z - origin.z) * cfg.voxel_scale,
    );
    pager.stream_around_focus(vw, cfg, focus_world, 2);

    // 4. Raycast cursor onto ground plane for unit selection, movement, and structure placement.
    sel.hover_world_pos = None;
    if !gate.pointer_over_ui {
        if let (Ok(win), Ok((cam, cam_tf))) = (windows.single(), camera_q.single()) {
            if let Some(cursor) = win.cursor_position() {
                if let Ok(ray) = cam.viewport_to_world(cam_tf, cursor) {
                    let approx_plane_y = origin.y + cfg.base_height_voxels;
                    if ray.direction.y.abs() > 1e-4 {
                        let t = (approx_plane_y - ray.origin.y) / ray.direction.y;
                        if t > 0.0 {
                            let hit_svo = ray.origin + ray.direction * t;
                            let wx = (hit_svo.x - origin.x) * cfg.voxel_scale;
                            let wz = (hit_svo.z - origin.z) * cfg.voxel_scale;
                            let wy = cfg.surface_height_world(wx, wz).unwrap_or(0.0);
                            sel.hover_world_pos = Some(Vec3::new(wx, wy, wz));
                        }
                    }
                }
            }
        }
    }

    if let Some(hover_world) = sel.hover_world_pos {
        if mouse.just_pressed(MouseButton::Left) {
            if let Some(arch) = sel.placement_archetype {
                let tick = sim.0.clock.tick;
                sim.0.enqueue_command(
                    tick,
                    FactionId(1),
                    SimCommand::PlaceStructure {
                        archetype_id: arch,
                        pos: hover_world,
                        yaw: 0.0,
                        snap_grid: sel.grid_snap.then_some(1.0),
                    },
                );
                sel.placement_archetype = None;
            } else {
                // Pick nearest mobile unit within 2.5m, or clear selection.
                sel.selected_units.clear();
                let mut best: Option<(f32, SimEntityId)> = None;
                for i in 0..sim.0.entities.capacity_len() {
                    let Some(id) = sim.0.entities.id_at(i) else {
                        continue;
                    };
                    if sim.0.entities.is_stationary[i] {
                        continue;
                    }
                    let p = sim.0.entities.positions[i];
                    let d = Vec2::new(p.x - hover_world.x, p.z - hover_world.z).length();
                    if d < 2.5 && best.map_or(true, |(bd, _)| d < bd) {
                        best = Some((d, id));
                    }
                }
                if let Some((_, id)) = best {
                    sel.selected_units.push(id);
                }
            }
        }

        if mouse.just_pressed(MouseButton::Right) && !sel.selected_units.is_empty() {
            let tick = sim.0.clock.tick;
            sim.0.enqueue_command(
                tick,
                FactionId(1),
                SimCommand::MoveUnits {
                    entity_ids: sel.selected_units.clone(),
                    target: hover_world,
                },
            );
        }
    }

    // 5. Render selection rings, movement arrows, and placement footprint preview.
    let inv_scale = 1.0 / cfg.voxel_scale.max(0.05);
    let world_to_svo = |p: Vec3| -> Vec3 {
        Vec3::new(
            origin.x + p.x * inv_scale,
            origin.y + p.y * inv_scale + 0.15,
            origin.z + p.z * inv_scale,
        )
    };

    for &id in &sel.selected_units {
        if let Some(slot) = sim.0.entities.slot_of(id) {
            let p = world_to_svo(sim.0.entities.positions[slot]);
            let r = sim.0.entities.radii[slot] * inv_scale * 1.4;
            diagram.circle(p, Vec3::Y, r, 16, LinearRgba::new(0.25, 0.95, 0.55, 1.0), true);
            if let Some(target) = sim.0.entities.move_targets[slot] {
                let tp = world_to_svo(target);
                diagram.line(p, tp, LinearRgba::new(0.35, 0.85, 1.0, 0.9), true);
                diagram.circle(tp, Vec3::Y, 0.9, 12, LinearRgba::new(0.35, 0.85, 1.0, 0.9), true);
            }
        }
    }

    if let (Some(_arch), Some(hover)) = (sel.placement_archetype, sel.hover_world_pos) {
        let snapped = snap_to_grid(hover, sel.grid_snap.then_some(1.0));
        let terrain = VoxelTerrainQuery { config: cfg };
        let valid = terrain.can_place_footprint(snapped, Vec3::ONE);
        let color = if valid {
            LinearRgba::new(0.2, 0.95, 0.4, 0.95)
        } else {
            LinearRgba::new(0.95, 0.25, 0.25, 0.95)
        };
        let center = world_to_svo(snapped);
        let half = Vec3::new(inv_scale, inv_scale * 0.75, inv_scale);
        diagram.aabb(
            center - Vec3::new(half.x, 0.0, half.z),
            center + Vec3::new(half.x, half.y * 2.0, half.z),
            color,
            true,
        );
    }

    // 6. Push HUD snapshot.
    let next = RtsSnapshot {
        tick: telemetry.tick,
        paused: control.paused,
        speed: control.speed_multiplier,
        time_of_day: (telemetry.time_of_day * 1000.0).round() / 1000.0,
        day_of_year: telemetry.day_of_year,
        year: telemetry.year,
        season: telemetry
            .season
            .map_or_else(|| "Spring".to_string(), |s| s.label().to_string()),
        solar_mult: (telemetry.multipliers.diurnal_solar_mult * 100.0).round() / 100.0,
        work_mult: (telemetry.multipliers.diurnal_work_mult * 100.0).round() / 100.0,
        growth_mult: (telemetry.multipliers.seasonal_growth_mult * 100.0).round() / 100.0,
        entity_count: telemetry.entity_count,
        selected_count: sel.selected_units.len(),
        grid_snap: sel.grid_snap,
        open_world: matches!(cfg.mode, WorldMapMode::OpenWorld { .. }),
        placement_label: sel.placement_archetype.map(|a| match a {
            ArchetypeId::STRUCTURE_STOCKPILE => "Stockpile".to_string(),
            ArchetypeId::STRUCTURE_HOUSE => "House".to_string(),
            _ => format!("Archetype #{}", a.0),
        }),
        fps: (metrics.fps * 10.0).round() / 10.0,
        loaded_regions: pager.loaded_region_count(),
    };
    if bridge().state.snapshot() != next {
        ui_state.set(next);
    }
}

fn collect_mobile_units(world: &sim_core::SimWorld) -> Vec<SimEntityId> {
    (0..world.entities.capacity_len())
        .filter_map(|i| {
            let id = world.entities.id_at(i)?;
            (!world.entities.is_stationary[i]).then_some(id)
        })
        .collect()
}
