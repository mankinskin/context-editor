//! Immediate-mode 3D line & gizmo draw buffer (`DiagramDrawBuffer`).

use bevy::prelude::*;
use bytemuck::{
    Pod,
    Zeroable,
};

/// Single per-vertex line record (`position` + RGBA `color`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct DiagramVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

/// Immediate-mode 3D diagram buffer cleared each frame after GPU upload.
///
/// Primitives with `xray = false` are depth-tested against `SvoDepthTexture`
/// (occluded by voxel geometry). Primitives with `xray = true` render always
/// on top (for transform gizmos, selection outlines, and active debug vectors).
#[derive(Resource, Default, Clone, Debug)]
pub struct DiagramDrawBuffer {
    pub depth_vertices: Vec<DiagramVertex>,
    pub xray_vertices: Vec<DiagramVertex>,
}

impl DiagramDrawBuffer {
    /// Remove all queued vertices (called automatically after GPU upload).
    pub fn clear(&mut self) {
        self.depth_vertices.clear();
        self.xray_vertices.clear();
    }

    #[inline]
    fn target_mut(
        &mut self,
        xray: bool,
    ) -> &mut Vec<DiagramVertex> {
        if xray {
            &mut self.xray_vertices
        } else {
            &mut self.depth_vertices
        }
    }

    #[inline]
    fn rgba(color: LinearRgba) -> [f32; 4] {
        [color.red, color.green, color.blue, color.alpha]
    }

    /// Push a single 3D line segment (`2` vertices).
    pub fn line(
        &mut self,
        start: Vec3,
        end: Vec3,
        color: LinearRgba,
        xray: bool,
    ) {
        let c = Self::rgba(color);
        let dst = self.target_mut(xray);
        dst.push(DiagramVertex {
            position: start.to_array(),
            color: c,
        });
        dst.push(DiagramVertex {
            position: end.to_array(),
            color: c,
        });
    }

    /// Push a 3D arrow with a 4-fin cone head (`10` vertices).
    pub fn arrow(
        &mut self,
        start: Vec3,
        end: Vec3,
        head_len: f32,
        color: LinearRgba,
        xray: bool,
    ) {
        self.line(start, end, color, xray);
        let diff = end - start;
        let len = diff.length();
        if len <= 1e-5 {
            return;
        }
        let dir = diff / len;
        let clamped_head = head_len.clamp(0.0, len * 0.5);
        if clamped_head <= 1e-5 {
            return;
        }
        let (u, v) = orthonormal_basis(dir);
        let base = end - dir * clamped_head;
        let radius = clamped_head * 0.35;
        for offset in [u * radius, -u * radius, v * radius, -v * radius] {
            self.line(end, base + offset, color, xray);
        }
    }

    /// Push an axis-aligned bounding box wireframe (`12` edges = `24` vertices).
    pub fn aabb(
        &mut self,
        min: Vec3,
        max: Vec3,
        color: LinearRgba,
        xray: bool,
    ) {
        let lo = min.min(max);
        let hi = min.max(max);
        let c = [
            Vec3::new(lo.x, lo.y, lo.z),
            Vec3::new(hi.x, lo.y, lo.z),
            Vec3::new(hi.x, hi.y, lo.z),
            Vec3::new(lo.x, hi.y, lo.z),
            Vec3::new(lo.x, lo.y, hi.z),
            Vec3::new(hi.x, lo.y, hi.z),
            Vec3::new(hi.x, hi.y, hi.z),
            Vec3::new(lo.x, hi.y, hi.z),
        ];
        const EDGES: [(usize, usize); 12] = [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ];
        for (a, b) in EDGES {
            self.line(c[a], c[b], color, xray);
        }
    }

    /// Push a 3D circle lying in the plane perpendicular to `normal`
    /// (`segments.max(3) * 2` vertices).
    pub fn circle(
        &mut self,
        center: Vec3,
        normal: Vec3,
        radius: f32,
        segments: u32,
        color: LinearRgba,
        xray: bool,
    ) {
        let segs = segments.max(3);
        let n = normal.normalize_or_zero();
        if n == Vec3::ZERO || radius <= 0.0 {
            return;
        }
        let (u, v) = orthonormal_basis(n);
        let step = std::f32::consts::TAU / (segs as f32);
        let mut prev = center + u * radius;
        for i in 1..=segs {
            let angle = (i as f32) * step;
            let next = center + (u * angle.cos() + v * angle.sin()) * radius;
            self.line(prev, next, color, xray);
            prev = next;
        }
    }

    /// Push a standard RGB 3-axis gizmo at `origin`.
    pub fn axes_gizmo(
        &mut self,
        origin: Vec3,
        size: f32,
        xray: bool,
    ) {
        let head = size * 0.2;
        self.arrow(
            origin,
            origin + Vec3::X * size,
            head,
            LinearRgba::new(1.0, 0.2, 0.2, 1.0),
            xray,
        );
        self.arrow(
            origin,
            origin + Vec3::Y * size,
            head,
            LinearRgba::new(0.2, 1.0, 0.2, 1.0),
            xray,
        );
        self.arrow(
            origin,
            origin + Vec3::Z * size,
            head,
            LinearRgba::new(0.25, 0.55, 1.0, 1.0),
            xray,
        );
    }
}

fn orthonormal_basis(dir: Vec3) -> (Vec3, Vec3) {
    let helper = if dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let u = dir.cross(helper).normalize();
    let v = dir.cross(u).normalize();
    (u, v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_line_arrow_aabb_and_circle_into_depth_and_xray_buffers() {
        let mut buf = DiagramDrawBuffer::default();
        let red = LinearRgba::new(1.0, 0.0, 0.0, 1.0);
        let cyan = LinearRgba::new(0.0, 1.0, 1.0, 1.0);

        buf.line(Vec3::ZERO, Vec3::X, red, false);
        assert_eq!(buf.depth_vertices.len(), 2);
        assert_eq!(buf.xray_vertices.len(), 0);

        buf.aabb(Vec3::new(-1.0, -2.0, -3.0), Vec3::new(4.0, 5.0, 6.0), red, false);
        assert_eq!(buf.depth_vertices.len(), 2 + 24);

        buf.arrow(Vec3::ZERO, Vec3::Y * 4.0, 0.8, cyan, true);
        assert_eq!(buf.xray_vertices.len(), 10);

        buf.circle(Vec3::ZERO, Vec3::Y, 2.0, 16, cyan, true);
        assert_eq!(buf.xray_vertices.len(), 10 + 32);

        // Verify circle vertices sit at radius 2.0 in the XZ plane.
        for v in &buf.xray_vertices[10..] {
            let p = Vec3::from_array(v.position);
            assert!(p.y.abs() < 1e-4);
            assert!((p.length() - 2.0).abs() < 1e-4);
        }

        buf.clear();
        assert!(buf.depth_vertices.is_empty());
        assert!(buf.xray_vertices.is_empty());
    }
}
