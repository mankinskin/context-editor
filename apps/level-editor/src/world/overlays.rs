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
