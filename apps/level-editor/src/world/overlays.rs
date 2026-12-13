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
