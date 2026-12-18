//! Pure-math independent CPU oracle helpers (projection & analytical ray intersection).
//! Zero `sim-core` or app dependencies.

use glam::{
    Mat4,
    Vec2,
    Vec3,
    Vec4,
};

use crate::scenario::GenerationSafeId;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    pub dir: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OracleBounds {
    Cylinder {
        radius: f32,
        height: f32,
    },
    Obb {
        half_x: f32,
        height: f32,
        half_z: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OracleCandidate {
    pub id: GenerationSafeId,
    pub base_center_m: Vec3,
    pub bounds: OracleBounds,
    pub yaw_rad: f32,
}

/// Project a world-space point into logical viewport pixel coordinates using
/// explicit projection & view matrices (`clip_from_view`, `view_from_world`).
pub fn project_point_to_viewport(
    world_pos: Vec3,
    viewport_size: Vec2,
    clip_from_view: Mat4,
    view_from_world: Mat4,
) -> Option<Vec2> {
    if viewport_size.x <= 0.0 || viewport_size.y <= 0.0 {
        return None;
    }
    let clip = clip_from_view * view_from_world * Vec4::from((world_pos, 1.0));
    if !clip.w.is_finite() || clip.w <= 1e-6 {
        return None;
    }
    let ndc = clip.truncate() / clip.w;
    if !ndc.x.is_finite() || !ndc.y.is_finite() || !ndc.z.is_finite() {
        return None;
    }
    if ndc.z < -1.0 || ndc.z > 1.0 {
        return None;
    }
    let x = (ndc.x + 1.0) * 0.5 * viewport_size.x;
    let y = (1.0 - ndc.y) * 0.5 * viewport_size.y;
    Some(Vec2::new(x, y))
}

/// Reconstruct a world-space ray from logical viewport pixel coordinates using
/// explicit projection & camera-to-world matrices (`clip_from_view`, `world_from_view`).
pub fn viewport_ray_from_matrices(
    viewport_px: Vec2,
    viewport_size: Vec2,
    clip_from_view: Mat4,
    world_from_view: Mat4,
) -> Option<Ray> {
    if viewport_size.x <= 0.0 || viewport_size.y <= 0.0 {
        return None;
    }
    let ndc_x = (viewport_px.x / viewport_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (viewport_px.y / viewport_size.y) * 2.0;
    let view_from_clip = clip_from_view.inverse();

    let p_a = view_from_clip.project_point3(Vec3::new(ndc_x, ndc_y, 1.0));
    let p_b = view_from_clip.project_point3(Vec3::new(ndc_x, ndc_y, 0.5));
    if !p_a.is_finite() || !p_b.is_finite() {
        return None;
    }
    let mut view_dir = p_b - p_a;
    let mut view_origin = p_a;
    if view_dir.z > 0.0 {
        let p_near = view_from_clip.project_point3(Vec3::new(ndc_x, ndc_y, -1.0));
        let p_mid = view_from_clip.project_point3(Vec3::new(ndc_x, ndc_y, 0.0));
        view_origin = p_near;
        view_dir = p_mid - p_near;
    }
    let world_origin = world_from_view.transform_point3(view_origin);
    let world_dir = world_from_view
        .transform_vector3(view_dir)
        .normalize_or_zero();
    if world_dir == Vec3::ZERO {
        return None;
    }
    Some(Ray {
        origin: world_origin,
        dir: world_dir,
    })
}

/// Analytical ray vs axis-aligned box `[min, max]` returning closest non-negative `t`.
pub fn ray_vs_aabb(
    origin: Vec3,
    dir: Vec3,
    min: Vec3,
    max: Vec3,
) -> Option<f32> {
    let mut tmin = 0.0f32;
    let mut tmax = f32::INFINITY;

    for axis in 0..3 {
        let o = origin[axis];
        let d = dir[axis];
        let bmin = min[axis];
        let bmax = max[axis];
        if d.abs() < 1e-6 {
            if o < bmin || o > bmax {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (bmin - o) * inv;
            let mut t2 = (bmax - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }

    (tmax >= 0.0).then_some(tmin.max(0.0))
}

/// Analytical ray vs yaw-rotated OBB anchored at ground `base_center` with height `[0, height]`.
pub fn ray_vs_obb_yaw(
    ray_origin: Vec3,
    ray_dir: Vec3,
    base_center: Vec3,
    half_x: f32,
    height: f32,
    half_z: f32,
    yaw_rad: f32,
) -> Option<f32> {
    let dir = ray_dir.normalize_or_zero();
    if dir == Vec3::ZERO {
        return None;
    }
    let (sin_y, cos_y) = yaw_rad.sin_cos();
    let rel_o = ray_origin - base_center;
    let local_o = Vec3::new(
        rel_o.x * cos_y - rel_o.z * sin_y,
        rel_o.y,
        rel_o.x * sin_y + rel_o.z * cos_y,
    );
    let local_d = Vec3::new(
        dir.x * cos_y - dir.z * sin_y,
        dir.y,
        dir.x * sin_y + dir.z * cos_y,
    );
    ray_vs_aabb(
        local_o,
        local_d,
        Vec3::new(-half_x, 0.0, -half_z),
        Vec3::new(half_x, height, half_z),
    )
}

/// Analytical ray vs finite vertical cylinder anchored at ground `base_center` with height `[0, height]`.
pub fn ray_vs_vertical_cylinder(
    ray_origin: Vec3,
    ray_dir: Vec3,
    base_center: Vec3,
    radius: f32,
    height: f32,
) -> Option<f32> {
    let dir = ray_dir.normalize_or_zero();
    if dir == Vec3::ZERO || radius <= 0.0 || height <= 0.0 {
        return None;
    }

    let rel_o = ray_origin - base_center;
    let r2 = radius * radius;
    let mut best_t: Option<f32> = None;

    let mut consider = |t: f32| {
        if t >= 0.0 && best_t.is_none_or(|b| t < b) {
            best_t = Some(t);
        }
    };

    if rel_o.y >= 0.0 && rel_o.y <= height && (rel_o.x * rel_o.x + rel_o.z * rel_o.z) <= r2 {
        return Some(0.0);
    }

    let a = dir.x * dir.x + dir.z * dir.z;
    if a > 1e-8 {
        let b = 2.0 * (rel_o.x * dir.x + rel_o.z * dir.z);
        let c = rel_o.x * rel_o.x + rel_o.z * rel_o.z - r2;
        let disc = b * b - 4.0 * a * c;
        if disc >= 0.0 {
            let sqrt_d = disc.sqrt();
            let inv_2a = 0.5 / a;
            for t in [(-b - sqrt_d) * inv_2a, (-b + sqrt_d) * inv_2a] {
                if t >= 0.0 {
                    let y = rel_o.y + t * dir.y;
                    if y >= 0.0 && y <= height {
                        consider(t);
                    }
                }
            }
        }
    }

    if dir.y.abs() > 1e-6 {
        for cap_y in [0.0, height] {
            let t = (cap_y - rel_o.y) / dir.y;
            if t >= 0.0 {
                let x = rel_o.x + t * dir.x;
                let z = rel_o.z + t * dir.z;
                if x * x + z * z <= r2 {
                    consider(t);
                }
            }
        }
    }

    best_t
}

/// Independently pick the nearest candidate intersected by a world-meter ray.
pub fn pick_nearest_candidate(
    ray_origin_m: Vec3,
    ray_dir_m: Vec3,
    candidates: &[OracleCandidate],
    max_dist_m: f32,
) -> Option<(GenerationSafeId, f32)> {
    let dir = ray_dir_m.normalize_or_zero();
    if dir == Vec3::ZERO || max_dist_m <= 0.0 {
        return None;
    }
    let mut best: Option<(GenerationSafeId, f32)> = None;
    for c in candidates {
        let hit = match c.bounds {
            OracleBounds::Cylinder { radius, height } => {
                ray_vs_vertical_cylinder(ray_origin_m, dir, c.base_center_m, radius, height)
            }
            OracleBounds::Obb {
                half_x,
                height,
                half_z,
            } => ray_vs_obb_yaw(
                ray_origin_m,
                dir,
                c.base_center_m,
                half_x,
                height,
                half_z,
                c.yaw_rad,
            ),
        };
        if let Some(t) = hit {
            if t >= 0.0 && t <= max_dist_m {
                let better = match best {
                    None => true,
                    Some((bid, bt)) => t < bt || (t == bt && c.id < bid),
                };
                if better {
                    best = Some((c.id, t));
                }
            }
        }
    }
    best
}

/// Pure-math terrain/water surface sample in world meters relative to floating origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OracleSurfaceSample {
    pub ground_y_m: f32,
    pub water_surface_y_m: f32,
    pub has_water: bool,
}

/// Independent CPU oracle pick winner across entity bounds and ray-marched surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OraclePick {
    Entity { id: GenerationSafeId, t_m: f32 },
    Terrain { t_m: f32, pos_m: Vec3 },
    Water { t_m: f32, pos_m: Vec3 },
    None,
}

impl OraclePick {
    pub fn entity_id(self) -> Option<GenerationSafeId> {
        match self {
            Self::Entity { id, .. } => Some(id),
            _ => None,
        }
    }
}

fn refine_oracle_surface_hit(
    ray_origin_m: Vec3,
    dir: Vec3,
    mut lo: f32,
    mut hi: f32,
    check_water: bool,
    sampler: &impl Fn(Vec3) -> Option<OracleSurfaceSample>,
) -> (f32, Vec3) {
    for _ in 0..10 {
        let mid = 0.5 * (lo + hi);
        let p = ray_origin_m + dir * mid;
        if let Some(sample) = sampler(p) {
            let target_y = if check_water && sample.has_water {
                sample.water_surface_y_m
            } else {
                sample.ground_y_m
            };
            if p.y <= target_y {
                hi = mid;
            } else {
                lo = mid;
            }
        } else {
            lo = mid;
        }
    }
    let p = ray_origin_m + dir * hi;
    let final_y = sampler(p).map_or(p.y, |s| {
        if check_water && s.has_water {
            s.water_surface_y_m
        } else {
            s.ground_y_m
        }
    });
    (hi, Vec3::new(p.x, final_y, p.z))
}

/// Pure-math stepped 3D ray march + binary refinement against an arbitrary surface heightfield.
/// Returns `(t_m, is_water, hit_pos_m)`.
pub fn ray_march_surface(
    ray_origin_m: Vec3,
    ray_dir_m: Vec3,
    max_dist_m: f32,
    sampler: impl Fn(Vec3) -> Option<OracleSurfaceSample>,
) -> Option<(f32, bool, Vec3)> {
    let dir = ray_dir_m.normalize_or_zero();
    if dir == Vec3::ZERO || max_dist_m < 0.0 {
        return None;
    }

    let mut t_prev = 0.0f32;
    let mut t = 0.0f32;
    let mut prev_above_water = false;
    let mut prev_above_ground = false;
    let mut at_limit = max_dist_m <= 0.0;

    loop {
        let p = ray_origin_m + dir * t;
        if let Some(sample) = sampler(p) {
            if t == 0.0 {
                prev_above_water = !sample.has_water || p.y > sample.water_surface_y_m;
                prev_above_ground = p.y > sample.ground_y_m;
            } else {
                if sample.has_water && prev_above_water && p.y <= sample.water_surface_y_m {
                    let (rt, rpos) = refine_oracle_surface_hit(
                        ray_origin_m,
                        dir,
                        t_prev,
                        t,
                        true,
                        &sampler,
                    );
                    return Some((rt, true, rpos));
                }
                if prev_above_ground && p.y <= sample.ground_y_m {
                    let (rt, rpos) = refine_oracle_surface_hit(
                        ray_origin_m,
                        dir,
                        t_prev,
                        t,
                        false,
                        &sampler,
                    );
                    return Some((rt, false, rpos));
                }
                prev_above_water = !sample.has_water || p.y > sample.water_surface_y_m;
                prev_above_ground = p.y > sample.ground_y_m;
            }
        }
        if at_limit || t >= max_dist_m {
            break;
        }
        t_prev = t;
        let step = if t < 60.0 { 1.0 } else { 2.5 };
        let next_t = t + step;
        if next_t >= max_dist_m {
            t = max_dist_m;
            at_limit = true;
        } else {
            t = next_t;
        }
    }

    None
}

/// Independently pick the winning target (entity vs terrain/water occlusion) along a world-meter ray.
pub fn pick_nearest_with_surface(
    ray_origin_m: Vec3,
    ray_dir_m: Vec3,
    candidates: &[OracleCandidate],
    max_dist_m: f32,
    sampler: impl Fn(Vec3) -> Option<OracleSurfaceSample>,
) -> OraclePick {
    let dir = ray_dir_m.normalize_or_zero();
    if dir == Vec3::ZERO || max_dist_m <= 0.0 {
        return OraclePick::None;
    }

    let best_entity = pick_nearest_candidate(ray_origin_m, dir, candidates, max_dist_m);
    let march_limit = best_entity.map_or(max_dist_m, |(_, t)| t);
    let surface_hit = ray_march_surface(ray_origin_m, dir, march_limit, sampler);

    match (best_entity, surface_hit) {
        (Some((id, et)), Some((st, is_water, pos_m))) => {
            if et <= st {
                OraclePick::Entity { id, t_m: et }
            } else if is_water {
                OraclePick::Water { t_m: st, pos_m }
            } else {
                OraclePick::Terrain { t_m: st, pos_m }
            }
        }
        (Some((id, t_m)), None) => OraclePick::Entity { id, t_m },
        (None, Some((st, true, pos_m))) => OraclePick::Water { t_m: st, pos_m },
        (None, Some((st, false, pos_m))) => OraclePick::Terrain { t_m: st, pos_m },
        (None, None) => OraclePick::None,
    }
}

/// Independently compute which candidates fall inside a logical-pixel marquee box
/// using explicit projection/view matrices (`clip_from_view`, `view_from_world`).
pub fn project_marquee_selection(
    candidates: &[(GenerationSafeId, Vec3)],
    marquee_a_px: Vec2,
    marquee_b_px: Vec2,
    viewport_size: Vec2,
    clip_from_view: Mat4,
    view_from_world: Mat4,
) -> Vec<GenerationSafeId> {
    let min_px = marquee_a_px.min(marquee_b_px);
    let max_px = marquee_a_px.max(marquee_b_px);
    let mut selected = Vec::new();
    for &(id, world_pos) in candidates {
        if let Some(vp) = project_point_to_viewport(
            world_pos,
            viewport_size,
            clip_from_view,
            view_from_world,
        ) {
            if vp.x >= min_px.x && vp.x <= max_px.x && vp.y >= min_px.y && vp.y <= max_px.y {
                selected.push(id);
            }
        }
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analytical_ray_vs_yaw_obb_and_cylinder() {
        // Yaw-rotated OBB (45 deg): ray hitting corner along +Z axis should intersect.
        let hit = ray_vs_obb_yaw(
            Vec3::new(0.0, 0.5, -5.0),
            Vec3::Z,
            Vec3::ZERO,
            0.5,
            1.0,
            0.5,
            std::f32::consts::FRAC_PI_4,
        );
        assert!(hit.is_some());

        // Ray missing outside cylinder radius.
        let miss = ray_vs_vertical_cylinder(
            Vec3::new(1.0, 0.5, -5.0),
            Vec3::Z,
            Vec3::ZERO,
            0.45,
            1.8,
        );
        assert!(miss.is_none());

        // Nearest candidate tie-break & occlusion.
        let near = OracleCandidate {
            id: GenerationSafeId::new(2, 1),
            base_center_m: Vec3::new(0.0, 0.0, -2.0),
            bounds: OracleBounds::Cylinder {
                radius: 0.45,
                height: 1.8,
            },
            yaw_rad: 0.0,
        };
        let far = OracleCandidate {
            id: GenerationSafeId::new(1, 3),
            base_center_m: Vec3::new(0.0, 0.0, 2.0),
            bounds: OracleBounds::Obb {
                half_x: 1.0,
                height: 4.0,
                half_z: 1.0,
            },
            yaw_rad: 0.0,
        };
        let picked = pick_nearest_candidate(
            Vec3::new(0.0, 0.9, -10.0),
            Vec3::Z,
            &[far, near],
            100.0,
        );
        assert_eq!(picked.map(|(id, _)| id), Some(near.id));

        // Terrain ridge occluding a far candidate.
        let occluded = pick_nearest_with_surface(
            Vec3::new(0.0, 2.0, -10.0),
            Vec3::new(0.0, -0.05, 1.0).normalize(),
            &[far],
            100.0,
            |p| {
                // Elevated ridge at z in [-1.0, 0.5] reaching y = 5.0m.
                let ground_y_m = if p.z >= -1.0 && p.z <= 0.5 { 5.0 } else { 0.0 };
                Some(OracleSurfaceSample {
                    ground_y_m,
                    water_surface_y_m: ground_y_m,
                    has_water: false,
                })
            },
        );
        assert!(matches!(occluded, OraclePick::Terrain { .. }));
    }
}
