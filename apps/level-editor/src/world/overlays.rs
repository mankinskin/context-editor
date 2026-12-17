use bevy::prelude::*;
use diagram_render::DiagramDrawBuffer;

use super::state::SavedSvoSlot;

pub(super) fn draw_test_diagram_gizmo(
    slot: Res<SavedSvoSlot>,
    mut diagram: ResMut<DiagramDrawBuffer>,
) {
    if !slot.show_test_gizmo {
        return;
    }
    let origin = Vec3::new(2048.0, 1028.0, 2065.0);
    // Depth-tested AABB (partially occluded by voxel floor/structures)
    diagram.aabb(
        origin + Vec3::new(-8.0, -6.0, -8.0),
        origin + Vec3::new(8.0, 8.0, 8.0),
        LinearRgba::new(0.2, 0.9, 1.0, 0.95),
        false,
    );
    // X-ray 3-axis gizmo + reference ring (always on top of voxel geometry)
    diagram.axes_gizmo(origin, 10.0, true);
    diagram.circle(
        origin,
        Vec3::Y,
        6.0,
        24,
        LinearRgba::new(1.0, 0.85, 0.2, 0.9),
        true,
    );
}

/// Render oriented wireframe boxes for [`crate::presets::PhysicsDropBody`]
/// dynamic rigid bodies via [`DiagramDrawBuffer`] so physics motion against
/// mutable SVO chunk colliders is clearly visible in the viewport.
pub(super) fn draw_physics_drop_bodies(
    bodies: Query<(&Transform, &crate::presets::PhysicsDropBody)>,
    diagram: Option<ResMut<DiagramDrawBuffer>>,
) {
    let Some(mut diagram) = diagram else {
        return;
    };
    const EDGES: [(usize, usize); 12] = [
        (0, 1),
        (1, 3),
        (3, 2),
        (2, 0),
        (4, 5),
        (5, 7),
        (7, 6),
        (6, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (tf, body) in &bodies {
        let h = body.half_extents;
        let corners = [
            tf.transform_point(Vec3::new(-h.x, -h.y, -h.z)),
            tf.transform_point(Vec3::new(h.x, -h.y, -h.z)),
            tf.transform_point(Vec3::new(-h.x, h.y, -h.z)),
            tf.transform_point(Vec3::new(h.x, h.y, -h.z)),
            tf.transform_point(Vec3::new(-h.x, -h.y, h.z)),
            tf.transform_point(Vec3::new(h.x, -h.y, h.z)),
            tf.transform_point(Vec3::new(-h.x, h.y, h.z)),
            tf.transform_point(Vec3::new(h.x, h.y, h.z)),
        ];
        for (a, b) in EDGES {
            diagram.line(corners[a], corners[b], body.color, false);
        }
        // Subtle X-ray cross at center so fallen bodies remain easy to spot.
        let c = tf.translation;
        diagram.line(c - Vec3::X * 0.4, c + Vec3::X * 0.4, body.color, true);
        diagram.line(c - Vec3::Y * 0.4, c + Vec3::Y * 0.4, body.color, true);
        diagram.line(c - Vec3::Z * 0.4, c + Vec3::Z * 0.4, body.color, true);
    }
}

/// Render exact integer-corner depth-tested AABBs, corner crosshairs, and
/// origin axis arrows for the `Calibration Grid` preset.
pub(super) fn draw_calibration_markers(
    markers: Query<&crate::presets::CalibrationMarker>,
    diagram: Option<ResMut<DiagramDrawBuffer>>,
) {
    let Some(mut diagram) = diagram else {
        return;
    };
    let eps = Vec3::splat(0.015);
    for m in &markers {
        if m.show_axes {
            diagram.axes_gizmo(m.min, 6.0, false);
            diagram.axes_gizmo(m.min, 6.0, true);
            continue;
        }
        // Depth-tested AABB hugging the exact integer voxel pillar bounds.
        diagram.aabb(m.min - eps, m.max + eps, m.color, false);
        // X-ray crosshair tick at the top-center of each pillar.
        let top_center = Vec3::new(
            (m.min.x + m.max.x) * 0.5,
            m.max.y,
            (m.min.z + m.max.z) * 0.5,
        );
        diagram.line(
            top_center - Vec3::X * 0.6,
            top_center + Vec3::X * 0.6,
            m.color,
            true,
        );
        diagram.line(
            top_center - Vec3::Z * 0.6,
            top_center + Vec3::Z * 0.6,
            m.color,
            true,
        );
        diagram.line(
            top_center,
            top_center + Vec3::Y * 0.8,
            m.color,
            true,
        );
    }
}

/// Render a 3D wireframe character capsule and facing arrow for [`editor_tools::character::PlayerPawn`]
/// whenever the editor is NOT in `FpsCharacter` (PLAY) mode so the character can be seen,
/// picked, and positioned freely in EDIT mode.
pub(super) fn draw_player_character_marker(
    rig: Res<editor_tools::camera_rig::CameraRigSettings>,
    selected: Res<kernel_introspect::SelectedEntities>,
    pawns: Query<(Entity, &Transform, &editor_tools::character::PlayerPawn)>,
    diagram: Option<ResMut<DiagramDrawBuffer>>,
) {
    if matches!(
        rig.mode,
        editor_tools::camera_rig::CameraModeKind::FpsCharacter
    ) {
        return;
    }
    let Some(mut diagram) = diagram else {
        return;
    };

    for (entity, tf, pawn) in &pawns {
        let is_selected = selected.entities.contains(&entity);
        let body_col = if is_selected {
            LinearRgba::new(0.25, 0.98, 1.0, 1.0)
        } else {
            LinearRgba::new(0.28, 0.86, 0.52, 0.95)
        };
        let eye_col = LinearRgba::new(1.0, 0.85, 0.25, 1.0);

        let c = tf.translation;
        let radius = 0.35;
        let half_h = 0.8;
        let foot_y = c.y - half_h - 0.3;
        let head_y = c.y + half_h + 0.3;
        let eye_pos = c + Vec3::Y * pawn.eye_height;

        // Horizontal capsule rings (feet, waist, shoulders, crown)
        for y in [foot_y, c.y - half_h * 0.5, c.y + half_h * 0.5, head_y] {
            diagram.circle(
                Vec3::new(c.x, y, c.z),
                Vec3::Y,
                radius,
                16,
                body_col,
                false,
            );
        }
        // 4 vertical struts connecting foot to head
        for dir in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
            let off = dir * radius;
            diagram.line(
                Vec3::new(c.x + off.x, foot_y, c.z + off.z),
                Vec3::new(c.x + off.x, head_y, c.z + off.z),
                body_col,
                false,
            );
        }
        // Facing direction arrow at eye height (X-ray so orientation is always legible)
        let forward = (tf.rotation * Vec3::NEG_Z).normalize_or_zero();
        diagram.arrow(eye_pos, eye_pos + forward * 1.4, 0.3, eye_col, true);
    }
}

/// Render bounded SVO octree node AABBs at `settings.svo_wireframe_depth`
/// around the active camera so graphics debugging can inspect spatial
/// partitioning without stalling the frame.
pub(super) fn draw_svo_wireframe_overlay(
    settings: Res<voxel_render::VoxelRenderSettings>,
    voxel_world: Res<voxel_svo::VoxelWorld>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    diagram: Option<ResMut<DiagramDrawBuffer>>,
) {
    if !settings.svo_wireframe || voxel_world.nodes.is_empty() {
        return;
    }
    let Some(mut diagram) = diagram else {
        return;
    };
    let cam_pos = cameras
        .iter()
        .next()
        .map(|tf| tf.translation())
        .unwrap_or(Vec3::new(2048.0, 1028.0, 2048.0));

    const MAX_WIREFRAME_BOXES: usize = 1024;
    const CULL_RADIUS: f32 = 160.0;

    let target_depth = settings.svo_wireframe_depth.min(voxel_world.max_depth);
    let root_size = (1u32 << voxel_world.max_depth) as f32;
    let mut stack: Vec<(usize, u32, Vec3, f32)> = Vec::with_capacity(64);
    stack.push((0, 0, Vec3::ZERO, root_size));

    let target_col = LinearRgba::new(0.22, 0.90, 1.0, 0.85);
    let leaf_col = LinearRgba::new(1.0, 0.72, 0.22, 0.80);
    let mut drawn = 0usize;

    while let Some((node_idx, depth, origin, size)) = stack.pop() {
        if drawn >= MAX_WIREFRAME_BOXES {
            break;
        }
        let Some(node) = voxel_world.nodes.get(node_idx) else {
            continue;
        };

        // Distance cull fine nodes outside the camera's local inspection bubble.
        if depth >= 4 {
            let max_p = origin + Vec3::splat(size);
            let closest = cam_pos.clamp(origin, max_p);
            if closest.distance_squared(cam_pos) > CULL_RADIUS * CULL_RADIUS {
                continue;
            }
        }

        let mask = node.child_mask();
        let is_leaf = mask == 0;
        if depth == target_depth || is_leaf {
            if !is_leaf || node.color_data != 0 {
                let col = if is_leaf { leaf_col } else { target_col };
                diagram.aabb(origin, origin + Vec3::splat(size), col, false);
                drawn += 1;
            }
            continue;
        }

        let first_child = node.first_child_index() as usize;
        let child_size = size * 0.5;
        let compact = voxel_world.is_compact;
        for ci in 0..8u32 {
            if (mask & (1u8 << ci)) == 0 {
                continue;
            }
            let offset = if compact {
                (mask & ((1u8 << ci) - 1)).count_ones() as usize
            } else {
                ci as usize
            };
            let child_origin = origin
                + Vec3::new(
                    if (ci & 1) != 0 { child_size } else { 0.0 },
                    if (ci & 2) != 0 { child_size } else { 0.0 },
                    if (ci & 4) != 0 { child_size } else { 0.0 },
                );
            stack.push((first_child + offset, depth + 1, child_origin, child_size));
        }
    }
}

/// Draw `64m × 64m` [`sim_core::SectorId`] boundaries around the camera focus
/// onto the 3D terrain via [`DiagramDrawBuffer`] when toggled in the Simulation
/// debugger panel.
pub(super) fn draw_sim_sector_grid(
    slot: Res<SavedSvoSlot>,
    rig: Res<editor_tools::camera_rig::CameraRigSettings>,
    origin: Option<Res<sim_core::FloatingOrigin>>,
    world_cfg: Option<Res<voxel_svo::WorldGenConfig>>,
    sim: Option<Res<sim_core::SimWorldRes>>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    diagram: Option<ResMut<DiagramDrawBuffer>>,
) {
    let (Some(origin), Some(world_cfg), Some(sim), Some(mut diagram)) =
        (origin, world_cfg, sim, diagram)
    else {
        return;
    };

    let focus_render = if rig.mode
        == editor_tools::camera_rig::CameraModeKind::OrbitFocus
    {
        rig.orbit_target
    } else if let Some(cam_tf) = cameras.iter().next() {
        cam_tf.translation() + cam_tf.forward() * 16.0
    } else {
        rig.orbit_target
    };
    let focus_wp =
        sim_core::render_vec3_to_world_pos(focus_render, &origin, &world_cfg);

    if slot.sim_show_sector_grid {
        draw_sim_sector_grid_inner(
            focus_wp,
            &origin,
            &world_cfg,
            &sim,
            &mut diagram,
        );
    }
    if slot.sim_show_trample_wear {
        draw_sim_trample_overlay(
            focus_wp,
            &origin,
            &world_cfg,
            &sim,
            &mut diagram,
        );
    }
    if slot.sim_show_haul_routes {
        draw_sim_haul_routes_overlay(&origin, &world_cfg, &sim, &mut diagram);
    }
}

fn draw_sim_sector_grid_inner(
    focus_wp: sim_core::WorldPos,
    origin: &sim_core::FloatingOrigin,
    world_cfg: &voxel_svo::WorldGenConfig,
    sim: &sim_core::SimWorldRes,
    diagram: &mut DiagramDrawBuffer,
) {
    let geology = world_cfg.geology();
    let sector_size_fp =
        sim_core::DEFAULT_SECTOR_SIZE_M * sim_core::fixed_math::FIXED_SCALE;
    let center_sector = geology
        .config
        .topology
        .sector_id_of(focus_wp, sector_size_fp);

    let sample_render = |x_fp: i64, z_fp: i64| -> Vec3 {
        let wp = sim_core::WorldPos::new(x_fp, 0, z_fp);
        let y_fp = geology
            .sample_surface(wp, &sim.0.terrain_edits)
            .map(|s| s.ground_y.max(s.water_surface_y))
            .unwrap_or(0);
        let mut r = sim_core::world_pos_to_render_vec3(
            sim_core::WorldPos::new(x_fp, y_fp, z_fp),
            origin,
            world_cfg,
        );
        r.y += 0.25;
        r
    };

    const SEGMENTS: i64 = 8;
    for dz in -2..=2 {
        for dx in -2..=2 {
            let gx = center_sector.gx + dx;
            let gz = center_sector.gz + dz;
            let is_center = dx == 0 && dz == 0;
            let color = if is_center {
                LinearRgba::new(0.25, 0.95, 1.0, 0.95)
            } else {
                LinearRgba::new(0.35, 0.72, 0.95, 0.45)
            };
            let x0 = (gx as i64) * sector_size_fp;
            let z0 = (gz as i64) * sector_size_fp;
            let x1 = x0 + sector_size_fp;
            let z1 = z0 + sector_size_fp;
            let step = sector_size_fp / SEGMENTS;

            for i in 0..SEGMENTS {
                let s0 = i * step;
                let s1 = (i + 1) * step;
                // North/South edges
                diagram.line(
                    sample_render(x0 + s0, z0),
                    sample_render(x0 + s1, z0),
                    color,
                    false,
                );
                diagram.line(
                    sample_render(x0 + s0, z1),
                    sample_render(x0 + s1, z1),
                    color,
                    false,
                );
                // West/East edges
                diagram.line(
                    sample_render(x0, z0 + s0),
                    sample_render(x0, z0 + s1),
                    color,
                    false,
                );
                diagram.line(
                    sample_render(x1, z0 + s0),
                    sample_render(x1, z0 + s1),
                    color,
                    false,
                );
            }
        }
    }
}

/// Draw `2m × 2m` desire-path wear quads from [`sim_core::world_geo::SurfaceWearMap`]
/// within `±40m` of the camera focus, color-graded from amber to bright orange.
fn draw_sim_trample_overlay(
    focus_wp: sim_core::WorldPos,
    origin: &sim_core::FloatingOrigin,
    world_cfg: &voxel_svo::WorldGenConfig,
    sim: &sim_core::SimWorldRes,
    diagram: &mut DiagramDrawBuffer,
) {
    let wear_cell_fp = sim_core::world_geo::wear::WEAR_CELL_SIZE_FP;
    let (center_cx, center_cz) =
        sim_core::world_geo::SurfaceWearMap::cell_coords(focus_wp);
    let geology = world_cfg.geology();
    let half_render = 0.85 / world_cfg.voxel_scale.max(0.05);

    for dz in -20..=20 {
        for dx in -20..=20 {
            let cx = center_cx + dx;
            let cz = center_cz + dz;
            let wear = sim.0.surface_wear.get_cell_wear_q8(cx, cz);
            if wear == 0 {
                continue;
            }
            let t = (wear as f32) / 255.0;
            let col = LinearRgba::new(
                1.0,
                0.78 - 0.43 * t,
                0.20 - 0.15 * t,
                0.55 + 0.40 * t,
            );
            let x_fp = (cx as i64) * wear_cell_fp + wear_cell_fp / 2;
            let z_fp = (cz as i64) * wear_cell_fp + wear_cell_fp / 2;
            let y_fp = geology
                .sample_surface(
                    sim_core::WorldPos::new(x_fp, 0, z_fp),
                    &sim.0.terrain_edits,
                )
                .map(|s| s.ground_y)
                .unwrap_or(0);
            let mut c = sim_core::world_pos_to_render_vec3(
                sim_core::WorldPos::new(x_fp, y_fp, z_fp),
                origin,
                world_cfg,
            );
            c.y += 0.22;

            let p0 = c + Vec3::new(-half_render, 0.0, -half_render);
            let p1 = c + Vec3::new(half_render, 0.0, -half_render);
            let p2 = c + Vec3::new(half_render, 0.0, half_render);
            let p3 = c + Vec3::new(-half_render, 0.0, half_render);
            diagram.line(p0, p1, col, false);
            diagram.line(p1, p2, col, false);
            diagram.line(p2, p3, col, false);
            diagram.line(p3, p0, col, false);
            diagram.line(p0, p2, col, false);
        }
    }
}

/// Draw active worker haul/build/harvest route arrows from `WorkerJobTable` &
/// `move_targets` via `DiagramDrawBuffer`.
fn draw_sim_haul_routes_overlay(
    origin: &sim_core::FloatingOrigin,
    world_cfg: &voxel_svo::WorldGenConfig,
    sim: &sim_core::SimWorldRes,
    diagram: &mut DiagramDrawBuffer,
) {
    let cyan = LinearRgba::new(0.20, 0.95, 1.0, 0.95);
    let amber = LinearRgba::new(1.0, 0.75, 0.15, 0.95);
    let green = LinearRgba::new(0.30, 0.95, 0.40, 0.95);

    for (&worker_id, job) in &sim.0.worker_jobs {
        let Some(w_slot) = sim.0.entities.slot_of(worker_id) else {
            continue;
        };
        let (target_entity, color) = match job.task {
            sim_core::WorkerTask::Idle => continue,
            sim_core::WorkerTask::MovingToPickup { source, .. } => {
                (Some(source), cyan)
            },
            sim_core::WorkerTask::MovingToDeliver { dest, .. } => {
                (Some(dest), cyan)
            },
            sim_core::WorkerTask::WorkingSite { site_id, .. } => {
                (Some(site_id), amber)
            },
            sim_core::WorkerTask::OperatingBuilding { building_id, .. } => {
                (Some(building_id), amber)
            },
            sim_core::WorkerTask::RepairingAtWorkbench { workbench_id } => {
                (Some(workbench_id), amber)
            },
            sim_core::WorkerTask::HarvestingNode { node_id, .. } => {
                (Some(node_id), green)
            },
            sim_core::WorkerTask::HitchingCart { cart_id } => {
                (Some(cart_id), cyan)
            },
        };
        let target_wp = target_entity
            .and_then(|tid| sim.0.entities.slot_of(tid))
            .map(|ts| sim.0.entities.positions[ts])
            .or(sim.0.entities.move_targets[w_slot]);

        if let Some(twp) = target_wp {
            let start = sim_core::world_pos_to_render_vec3(
                sim.0.entities.positions[w_slot],
                origin,
                world_cfg,
            ) + Vec3::Y * 0.8;
            let end = sim_core::world_pos_to_render_vec3(twp, origin, world_cfg)
                + Vec3::Y * 0.8;
            if start.distance_squared(end) > 0.04 {
                diagram.arrow(start, end, 0.4, color, true);
            }
        }
    }
}
