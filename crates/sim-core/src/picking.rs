//! Deterministic 3D raycasting (`PickTarget`) against `EntityTable` 3D bounds
//! and `ProceduralGeology` + `TerrainEditLog` surfaces.

use glam::Vec3;
use world_geo::fixed_math::FIXED_SCALE;
use world_geo::{
    ProceduralGeology,
    SurfaceSample,
    TerrainEditLog,
    WorldPos,
};

use crate::entity::{
    EntityTable,
    SimEntityId,
};

/// Result of a 3D world-space raycast against simulation entities, water, and terrain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickTarget {
    Entity(SimEntityId),
    Terrain {
        pos: WorldPos,
        sample: SurfaceSample,
    },
    Water {
        pos: WorldPos,
        sample: SurfaceSample,
    },
    #[default]
    None,
}

impl PickTarget {
    #[inline]
    pub fn world_pos(&self) -> Option<WorldPos> {
        match *self {
            Self::Entity(_) | Self::None => None,
            Self::Terrain { pos, .. } | Self::Water { pos, .. } => Some(pos),
        }
    }
}

/// Raycast a 3D render-space ray against active `EntityTable` 3D bounds (cylinders for
/// mobile units/fauna, AABBs for stationary structures) and stepped + binary-refined
/// `ProceduralGeology::sample_surface` (water + sloped terrain).
///
/// Read-only: never mutates `SimWorld` or `state_hash()`.
#[allow(clippy::too_many_arguments)]
pub fn raycast_pick_target(
    ray_origin_render: Vec3,
    ray_dir_render: Vec3,
    max_dist_render: f32,
    svo_origin: Vec3,
    voxel_scale: f32,
    world_origin: WorldPos,
    entities: &EntityTable,
    geology: &ProceduralGeology,
    edits: &TerrainEditLog,
) -> PickTarget {
    let dir = ray_dir_render.normalize_or_zero();
    if dir == Vec3::ZERO || max_dist_render <= 0.0 {
        return PickTarget::None;
    }

    let scale = voxel_scale.max(0.05);
    let ray_origin_m = (ray_origin_render - svo_origin) * scale;
    let max_dist_m = max_dist_render * scale;

    // 1. Test active entities in world meters relative to `world_origin`.
    let mut best_entity: Option<(f32, SimEntityId)> = None;
    for i in 0..entities.capacity_len() {
        let Some(id) = entities.id_at(i) else {
            continue;
        };
        let pos = entities.positions[i];
        let ex = (pos.x - world_origin.x) as f32 / (FIXED_SCALE as f32);
        let ey = (pos.y - world_origin.y) as f32 / (FIXED_SCALE as f32);
        let ez = (pos.z - world_origin.z) as f32 / (FIXED_SCALE as f32);
        let r_m = ((entities.radii_units[i] as f32) / (FIXED_SCALE as f32)).max(0.35);

        let hit_t = if entities.flags[i].is_stationary() {
            let hx = r_m.max(1.5);
            let hy = 1.75;
            let hz = r_m.max(1.5);
            let min = Vec3::new(ex - hx, ey, ez - hz);
            let max = Vec3::new(ex + hx, ey + hy * 2.0, ez + hz);
            ray_aabb_intersect(ray_origin_m, dir, min, max)
        } else {
            let radius = r_m.max(0.55);
            let height = (r_m * 3.2).max(1.8);
            ray_vertical_cylinder_intersect(
                ray_origin_m,
                dir,
                Vec3::new(ex, ey, ez),
                radius,
                height,
            )
        };

        if let Some(t) = hit_t {
            if t >= 0.0 && t <= max_dist_m && best_entity.map_or(true, |(bt, _)| t < bt) {
                best_entity = Some((t, id));
            }
        }
    }

    // 2. Stepped 3D ray march + binary refinement against geology + terrain edits.
    let march_limit = best_entity.map_or(max_dist_m, |(t, _)| t);
    let surface_hit = raycast_surface(
        ray_origin_m,
        dir,
        march_limit,
        world_origin,
        geology,
        edits,
    );

    match (best_entity, surface_hit) {
        (Some((et, id)), Some((st, target))) => {
            if et <= st {
                PickTarget::Entity(id)
            } else {
                target
            }
        }
        (Some((_, id)), None) => PickTarget::Entity(id),
        (None, Some((_, target))) => target,
        (None, None) => PickTarget::None,
    }
}

fn meters_to_world_pos(p: Vec3, world_origin: WorldPos) -> WorldPos {
    WorldPos::new(
        world_origin.x + (p.x as f64 * FIXED_SCALE as f64).round() as i64,
        world_origin.y + (p.y as f64 * FIXED_SCALE as f64).round() as i64,
        world_origin.z + (p.z as f64 * FIXED_SCALE as f64).round() as i64,
    )
}

fn raycast_surface(
    ray_origin_m: Vec3,
    dir: Vec3,
    max_dist_m: f32,
    world_origin: WorldPos,
    geology: &ProceduralGeology,
    edits: &TerrainEditLog,
) -> Option<(f32, PickTarget)> {
    let mut t_prev = 0.0f32;
    let mut t = 0.0f32;
    let mut prev_above_water = false;
    let mut prev_above_ground = false;

    while t <= max_dist_m {
        let p = ray_origin_m + dir * t;
        let wp = meters_to_world_pos(p, world_origin);
        if let Some(sample) = geology.sample_surface(wp, edits) {
            let ground_y_m = (sample.ground_y - world_origin.y) as f32 / (FIXED_SCALE as f32);
            let water_y_m =
                (sample.water_surface_y - world_origin.y) as f32 / (FIXED_SCALE as f32);
            let has_water = sample.water_depth() > 0;

            if t == 0.0 {
                prev_above_water = !has_water || p.y > water_y_m;
                prev_above_ground = p.y > ground_y_m;
            } else {
                if has_water && prev_above_water && p.y <= water_y_m {
                    let (rt, rpos, rsample) = refine_surface_hit(
                        ray_origin_m,
                        dir,
                        t_prev,
                        t,
                        world_origin,
                        geology,
                        edits,
                        true,
                    );
                    return Some((rt, PickTarget::Water { pos: rpos, sample: rsample }));
                }
                if prev_above_ground && p.y <= ground_y_m {
                    let (rt, rpos, rsample) = refine_surface_hit(
                        ray_origin_m,
                        dir,
                        t_prev,
                        t,
                        world_origin,
                        geology,
                        edits,
                        false,
                    );
                    return Some((rt, PickTarget::Terrain { pos: rpos, sample: rsample }));
                }
                prev_above_water = !has_water || p.y > water_y_m;
                prev_above_ground = p.y > ground_y_m;
            }
        }
        t_prev = t;
        let step = if t < 60.0 { 1.0 } else { 2.5 };
        t += step;
    }

    None
}

#[allow(clippy::too_many_arguments)]
fn refine_surface_hit(
    ray_origin_m: Vec3,
    dir: Vec3,
    mut lo: f32,
    mut hi: f32,
    world_origin: WorldPos,
    geology: &ProceduralGeology,
    edits: &TerrainEditLog,
    check_water: bool,
) -> (f32, WorldPos, SurfaceSample) {
    for _ in 0..10 {
        let mid = 0.5 * (lo + hi);
        let p = ray_origin_m + dir * mid;
        let wp = meters_to_world_pos(p, world_origin);
        if let Some(sample) = geology.sample_surface(wp, edits) {
            let target_y_fp = if check_water && sample.water_depth() > 0 {
                sample.water_surface_y
            } else {
                sample.ground_y
            };
            let target_y_m = (target_y_fp - world_origin.y) as f32 / (FIXED_SCALE as f32);
            if p.y <= target_y_m {
                hi = mid;
            } else {
                lo = mid;
            }
        } else {
            lo = mid;
        }
    }

    let p = ray_origin_m + dir * hi;
    let wp = meters_to_world_pos(p, world_origin);
    let sample = geology
        .sample_surface(wp, edits)
        .unwrap_or_default();
    let final_y = if check_water && sample.water_depth() > 0 {
        sample.water_surface_y
    } else {
        sample.ground_y
    };
    let snapped_wp = WorldPos::new(wp.x, final_y, wp.z);
    (hi, snapped_wp, sample)
}

/// Ray vs axis-aligned bounding box (`min..=max`), returning closest non-negative `t`.
fn ray_aabb_intersect(origin: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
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
            let inv_d = 1.0 / d;
            let mut t1 = (bmin - o) * inv_d;
            let mut t2 = (bmax - o) * inv_d;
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

    Some(tmin)
}

/// Ray vs vertical cylinder `[base.y, base.y + height]` with given `radius` in XZ.
fn ray_vertical_cylinder_intersect(
    origin: Vec3,
    dir: Vec3,
    base: Vec3,
    radius: f32,
    height: f32,
) -> Option<f32> {
    let rel = origin - base;
    let a = dir.x * dir.x + dir.z * dir.z;
    let b = 2.0 * (rel.x * dir.x + rel.z * dir.z);
    let c = rel.x * rel.x + rel.z * rel.z - radius * radius;

    let mut best_t: Option<f32> = None;

    if a > 1e-6 {
        let disc = b * b - 4.0 * a * c;
        if disc >= 0.0 {
            let sqrt_d = disc.sqrt();
            for t in [(-b - sqrt_d) / (2.0 * a), (-b + sqrt_d) / (2.0 * a)] {
                if t >= 0.0 {
                    let y = rel.y + dir.y * t;
                    if y >= 0.0 && y <= height {
                        best_t = Some(best_t.map_or(t, |bt| bt.min(t)));
                    }
                }
            }
        }
    }

    // Top and bottom disk caps.
    if dir.y.abs() > 1e-6 {
        for cap_y in [0.0, height] {
            let t = (cap_y - rel.y) / dir.y;
            if t >= 0.0 {
                let x = rel.x + dir.x * t;
                let z = rel.z + dir.z * t;
                if x * x + z * z <= radius * radius {
                    best_t = Some(best_t.map_or(t, |bt| bt.min(t)));
                }
            }
        }
    }

    best_t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{ArchetypeId, FactionId};
    use crate::entity::{AvatarStance, ControlMode, EntityFlags, EntitySpawnSpec, OwnerId};
    use crate::terrain_query::{GeologyTerrainQuery, TerrainQuery};
    use crate::world::{SimConfig, SimWorld};
    use world_geo::{Bam16, GeologyConfig, SectorId};

    #[test]
    fn raycast_picks_stationary_structure_and_mobile_unit() {
        let geology = ProceduralGeology::new(GeologyConfig::default());
        let edits = TerrainEditLog::new();
        let terrain = GeologyTerrainQuery::new(&geology, &edits);
        let mut table = EntityTable::default();

        let struct_pos = WorldPos::from_whole_meters(10, 0, 10);
        let struct_y = terrain.sample_surface(struct_pos).unwrap().ground_y;
        let struct_wp = WorldPos::new(struct_pos.x, struct_y, struct_pos.z);
        let struct_id = table.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::STRUCTURE_HOUSE,
            faction: FactionId(1),
            owner: OwnerId::Faction(FactionId(1)),
            flags: EntityFlags::STATIONARY.union(EntityFlags::STRUCTURE),
            pos: struct_wp,
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: FIXED_SCALE as i32,
            sector_id: SectorId::default(),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });

        let unit_pos = WorldPos::from_whole_meters(-6, 0, -4);
        let unit_y = terrain.sample_surface(unit_pos).unwrap().ground_y;
        let unit_wp = WorldPos::new(unit_pos.x, unit_y, unit_pos.z);
        let unit_id = table.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::WORKER_UNIT,
            faction: FactionId(1),
            owner: OwnerId::Faction(FactionId(1)),
            flags: EntityFlags::MOBILE,
            pos: unit_wp,
            yaw: Bam16::ZERO,
            max_speed_units_s: 5 * FIXED_SCALE as i32,
            radius_units: FIXED_SCALE as i32 / 2,
            sector_id: SectorId::default(),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::SelfCareAndLocalLead,
        });

        let svo_origin = Vec3::new(128.0, 4.0, 128.0);
        let voxel_scale = 0.5;
        let world_origin = WorldPos::ZERO;

        // Ray aimed directly at structure center (+10m, +1.5m above ground, +10m).
        let struct_ground_m = struct_y as f32 / (FIXED_SCALE as f32);
        let struct_target_render =
            svo_origin + Vec3::new(10.0, struct_ground_m + 1.5, 10.0) / voxel_scale;
        let ray_origin_s = struct_target_render + Vec3::new(0.0, 20.0, 20.0);
        let ray_dir_s = (struct_target_render - ray_origin_s).normalize();
        let hit_struct = raycast_pick_target(
            ray_origin_s,
            ray_dir_s,
            512.0,
            svo_origin,
            voxel_scale,
            world_origin,
            &table,
            &geology,
            &edits,
        );
        assert_eq!(hit_struct, PickTarget::Entity(struct_id));

        // Ray aimed directly at mobile unit center (-6m, +0.9m above ground, -4m).
        let unit_ground_m = unit_y as f32 / (FIXED_SCALE as f32);
        let unit_target_render =
            svo_origin + Vec3::new(-6.0, unit_ground_m + 0.9, -4.0) / voxel_scale;
        let ray_origin_u = unit_target_render + Vec3::new(15.0, 20.0, 15.0);
        let ray_dir_u = (unit_target_render - ray_origin_u).normalize();
        let hit_unit = raycast_pick_target(
            ray_origin_u,
            ray_dir_u,
            512.0,
            svo_origin,
            voxel_scale,
            world_origin,
            &table,
            &geology,
            &edits,
        );
        assert_eq!(hit_unit, PickTarget::Entity(unit_id));
    }

    #[test]
    fn raycast_hits_sloped_terrain_and_water_without_mutating_state_hash() {
        let geology = ProceduralGeology::new(GeologyConfig::default());
        let edits = TerrainEditLog::new();
        let sim = SimWorld::new(GeologyConfig::default().world_seed, SimConfig::default());
        let hash_before = sim.state_hash();

        let svo_origin = Vec3::new(128.0, 4.0, 128.0);
        let voxel_scale = 0.5;
        let world_origin = WorldPos::ZERO;

        // Find a sloped hillside point and a river/water point deterministically.
        let mut dry_pt = None;
        let mut water_pt = None;
        for gz in -80..=80 {
            for gx in -80..=80 {
                let wp = WorldPos::from_whole_meters(gx * 2, 0, gz * 2);
                if let Some(s) = geology.sample_surface(wp, &edits) {
                    if s.water_depth() > FIXED_SCALE / 4 && water_pt.is_none() {
                        water_pt = Some((wp, s));
                    } else if s.water_depth() == 0 && s.ground_y > 6 * FIXED_SCALE && dry_pt.is_none() {
                        dry_pt = Some((wp, s));
                    }
                }
            }
            if dry_pt.is_some() && water_pt.is_some() {
                break;
            }
        }

        let (dry_wp, dry_sample) = dry_pt.expect("expected elevated dry terrain");
        let dry_m = dry_sample.ground_y as f32 / (FIXED_SCALE as f32);
        let [dx, _, dz] = dry_wp.to_meters_f64();
        let dry_render = svo_origin + Vec3::new(dx as f32, dry_m, dz as f32) / voxel_scale;
        let ray_origin_d = dry_render + Vec3::new(20.0, 30.0, 20.0);
        let ray_dir_d = (dry_render - ray_origin_d).normalize();
        let hit_dry = raycast_pick_target(
            ray_origin_d,
            ray_dir_d,
            512.0,
            svo_origin,
            voxel_scale,
            world_origin,
            &sim.entities,
            &geology,
            &edits,
        );
        match hit_dry {
            PickTarget::Terrain { pos, .. } => {
                assert!((pos.x - dry_wp.x).abs() < FIXED_SCALE);
                assert!((pos.z - dry_wp.z).abs() < FIXED_SCALE);
            }
            other => panic!("expected PickTarget::Terrain, got {other:?}"),
        }

        if let Some((wat_wp, wat_sample)) = water_pt {
            let wat_m = wat_sample.water_surface_y as f32 / (FIXED_SCALE as f32);
            let [wx, _, wz] = wat_wp.to_meters_f64();
            let wat_render = svo_origin + Vec3::new(wx as f32, wat_m, wz as f32) / voxel_scale;
            let ray_origin_w = wat_render + Vec3::new(10.0, 25.0, 10.0);
            let ray_dir_w = (wat_render - ray_origin_w).normalize();
            let hit_wat = raycast_pick_target(
                ray_origin_w,
                ray_dir_w,
                512.0,
                svo_origin,
                voxel_scale,
                world_origin,
                &sim.entities,
                &geology,
                &edits,
            );
            match hit_wat {
                PickTarget::Water { pos, sample } => {
                    assert!(sample.water_depth() > 0);
                    assert!((pos.x - wat_wp.x).abs() < FIXED_SCALE * 2);
                    assert!((pos.z - wat_wp.z).abs() < FIXED_SCALE * 2);
                }
                other => panic!("expected PickTarget::Water, got {other:?}"),
            }
        }

        assert_eq!(sim.state_hash(), hash_before);
    }
}
