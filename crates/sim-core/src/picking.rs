//! Deterministic 3D raycasting (`PickTarget`) against `EntityTable` 3D bounds
//! and `ProceduralGeology` + `TerrainEditLog` surfaces.

use glam::Vec3;
use world_geo::{
    fixed_math::FIXED_SCALE,
    ProceduralGeology,
    SurfaceSample,
    TerrainEditLog,
    WorldPos,
};

use crate::{
    archetype::ArchetypeRegistry,
    command::ArchetypeId,
    entity::{
        EntityLifecycle,
        EntityTable,
        SimEntityId,
    },
};

/// Filter controlling which target classes can be hit by [`raycast_pick_target_filtered`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickFilter {
    #[default]
    All,
    TerrainAndWaterOnly,
}

/// Compact 3D picking bounds in world meters relative to an entity's ground-center position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EntityPickBounds {
    Obb {
        half_x: f32,
        height: f32,
        half_z: f32,
    },
    Cylinder {
        radius: f32,
        height: f32,
    },
}

/// Compute tight 3D picking bounds matching `procedural_meshes.rs` voxel silhouettes
/// (`<= 0.25 m` tolerance), `Blueprint` (`1.00 m`) / `UnderConstruction` (`1.75 m`)
/// footprint OBBs, and compact custom fallbacks.
pub fn entity_pick_bounds(
    archetype_id: ArchetypeId,
    lifecycle: EntityLifecycle,
    radius_units: i32,
    is_stationary: bool,
    registry: Option<&ArchetypeRegistry>,
) -> EntityPickBounds {
    match lifecycle {
        EntityLifecycle::Blueprint | EntityLifecycle::UnderConstruction => {
            let height = match lifecycle {
                EntityLifecycle::Blueprint => 1.00,
                EntityLifecycle::UnderConstruction => 1.75,
                _ => unreachable!(),
            };
            let (half_x, half_z) = if let Some(arch) =
                registry.and_then(|r| r.archetype(archetype_id))
            {
                (
                    (arch.footprint_half_extents_fp[0].abs() as f32
                        / FIXED_SCALE as f32)
                        .max(0.25),
                    (arch.footprint_half_extents_fp[2].abs() as f32
                        / FIXED_SCALE as f32)
                        .max(0.25),
                )
            } else {
                let r = (radius_units as f32 / FIXED_SCALE as f32).max(0.25);
                (r, r)
            };
            return EntityPickBounds::Obb {
                half_x,
                height,
                half_z,
            };
        },
        EntityLifecycle::Active
        | EntityLifecycle::Exhausted
        | EntityLifecycle::Destroyed => {},
    }

    match archetype_id {
        ArchetypeId::PIONEER | ArchetypeId::PROTAGONIST =>
            EntityPickBounds::Cylinder {
                radius: 0.45,
                height: 1.80,
            },
        ArchetypeId::TIMBER_TREE => EntityPickBounds::Obb {
            half_x: 1.00,
            height: 4.00,
            half_z: 1.00,
        },
        ArchetypeId::TREE_SAPLING => EntityPickBounds::Obb {
            half_x: 0.30,
            height: 1.20,
            half_z: 0.30,
        },
        ArchetypeId::TREE_STUMP => EntityPickBounds::Obb {
            half_x: 0.45,
            height: 0.45,
            half_z: 0.45,
        },
        ArchetypeId::BERRY_BUSH => EntityPickBounds::Obb {
            half_x: 0.45,
            height: 0.90,
            half_z: 0.45,
        },
        ArchetypeId::REEDS => EntityPickBounds::Obb {
            half_x: 0.45,
            height: 1.20,
            half_z: 0.38,
        },
        ArchetypeId::LOOSE_STONE => EntityPickBounds::Obb {
            half_x: 0.45,
            height: 0.30,
            half_z: 0.45,
        },
        ArchetypeId::FALLEN_BRANCH => EntityPickBounds::Obb {
            half_x: 0.45,
            height: 0.30,
            half_z: 0.38,
        },
        ArchetypeId::STONE_OUTCROP | ArchetypeId::IRON_OUTCROP =>
            EntityPickBounds::Obb {
                half_x: 0.80,
                height: 1.40,
                half_z: 0.60,
            },
        ArchetypeId::EXHAUSTED_VEIN => EntityPickBounds::Obb {
            half_x: 0.45,
            height: 0.30,
            half_z: 0.45,
        },
        ArchetypeId::GROUND_PILE => EntityPickBounds::Obb {
            half_x: 0.50,
            height: 0.64,
            half_z: 0.50,
        },
        ArchetypeId::HANDCART => EntityPickBounds::Obb {
            half_x: 0.72,
            height: 0.85,
            half_z: 0.72,
        },
        ArchetypeId::WELL => EntityPickBounds::Obb {
            half_x: 1.25,
            height: 2.50,
            half_z: 1.00,
        },
        ArchetypeId::CAMPFIRE => EntityPickBounds::Obb {
            half_x: 0.60,
            height: 0.44,
            half_z: 0.60,
        },
        ArchetypeId::STOCKPILE => EntityPickBounds::Obb {
            half_x: 2.00,
            height: 1.25, // midpoint of the 1.0–1.5 m storage stages
            half_z: 2.00,
        },
        ArchetypeId::FARM_PLOT => EntityPickBounds::Obb {
            half_x: 2.00,
            height: 0.49,
            half_z: 2.00,
        },
        ArchetypeId::SHELTER => EntityPickBounds::Obb {
            half_x: 1.50,
            height: 2.50,
            half_z: 1.50,
        },
        ArchetypeId::WORKBENCH => EntityPickBounds::Obb {
            half_x: 1.25,
            height: 1.50,
            half_z: 0.75,
        },
        _ => {
            if let Some(arch) = registry.and_then(|r| r.archetype(archetype_id))
            {
                if is_stationary {
                    let hx = (arch.footprint_half_extents_fp[0].abs() as f32
                        / FIXED_SCALE as f32)
                        .max(0.25);
                    let hy = (arch.footprint_half_extents_fp[1].abs() as f32
                        / FIXED_SCALE as f32)
                        .max(0.25);
                    let hz = (arch.footprint_half_extents_fp[2].abs() as f32
                        / FIXED_SCALE as f32)
                        .max(0.25);
                    EntityPickBounds::Obb {
                        half_x: hx,
                        height: hy * 2.0,
                        half_z: hz,
                    }
                } else {
                    let r =
                        (arch.radius_fp as f32 / FIXED_SCALE as f32).max(0.35);
                    EntityPickBounds::Cylinder {
                        radius: r,
                        height: (r * 3.2).max(1.2),
                    }
                }
            } else {
                let r = (radius_units as f32 / FIXED_SCALE as f32).max(0.25);
                if is_stationary {
                    EntityPickBounds::Obb {
                        half_x: r,
                        height: (r * 2.0).max(0.5),
                        half_z: r,
                    }
                } else {
                    let mr = r.max(0.35);
                    EntityPickBounds::Cylinder {
                        radius: mr,
                        height: (mr * 3.2).max(1.2),
                    }
                }
            }
        },
    }
}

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

    #[inline]
    pub fn entity_id(&self) -> Option<SimEntityId> {
        match *self {
            Self::Entity(id) => Some(id),
            Self::Terrain { .. } | Self::Water { .. } | Self::None => None,
        }
    }

    #[inline]
    pub fn resolve_world_pos(
        &self,
        entities: &EntityTable,
    ) -> Option<WorldPos> {
        match *self {
            Self::Entity(id) =>
                entities.slot_of(id).map(|slot| entities.positions[slot]),
            Self::Terrain { pos, .. } | Self::Water { pos, .. } => Some(pos),
            Self::None => None,
        }
    }
}

/// Refine the generic pick proxy when the current visual stage is known.
/// Heights are in metres, measured from the ground anchor.
#[cfg(feature = "bevy")]
pub(crate) fn staged_bounds(
    mut bounds: EntityPickBounds,
    arch: ArchetypeId,
    stage: u8,
) -> EntityPickBounds {
    if let EntityPickBounds::Obb { height, .. } = &mut bounds {
        *height = match (arch, stage) {
            (ArchetypeId::GROUND_PILE, 0) => 0.4,
            (ArchetypeId::GROUND_PILE, 1) => 0.8,
            (ArchetypeId::GROUND_PILE, 2) => 1.0,
            (ArchetypeId::CAMPFIRE, 0) => 0.2,
            (ArchetypeId::CAMPFIRE, 1) => 1.0,
            (ArchetypeId::FARM_PLOT, 0) => 0.25,
            (ArchetypeId::FARM_PLOT, 1) => 0.5,
            (ArchetypeId::FARM_PLOT, 2) => 0.75,
            (ArchetypeId::FARM_PLOT, 3) => 1.25,
            _ => *height,
        };
    }
    bounds
}

/// Raycast a 3D render-space ray against active `EntityTable` 3D bounds (when
/// `filter == PickFilter::All`) and stepped + binary-refined `ProceduralGeology::sample_surface`.
///
/// Supports optional [`ArchetypeRegistry`] bounds lookup, `position_overrides_m`
/// (in meters relative to `world_origin`), yaw-rotated OBB intersection, final-step
/// clamping to `march_limit`, and deterministic `(index, generation)` tie-breaking.
/// Read-only: never mutates `SimWorld` or `state_hash()`.
#[allow(clippy::too_many_arguments)]
pub fn raycast_pick_target_filtered(
    ray_origin_render: Vec3,
    ray_dir_render: Vec3,
    max_dist_render: f32,
    svo_origin: Vec3,
    voxel_scale: f32,
    world_origin: WorldPos,
    entities: &EntityTable,
    geology: &ProceduralGeology,
    edits: &TerrainEditLog,
    registry: Option<&ArchetypeRegistry>,
    filter: PickFilter,
    position_overrides_m: Option<&[Option<Vec3>]>,
) -> PickTarget {
    raycast_with_bounds(
        ray_origin_render, ray_dir_render, max_dist_render, svo_origin,
        voxel_scale, world_origin, entities, geology, edits, filter,
        position_overrides_m,
        |_, i| entity_pick_bounds(
            entities.archetype_ids[i],
            entities.lifecycles[i],
            entities.radii_units[i],
            entities.flags[i].is_stationary(),
            registry,
        ),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn raycast_with_bounds(
    ray_origin_render: Vec3,
    ray_dir_render: Vec3,
    max_dist_render: f32,
    svo_origin: Vec3,
    voxel_scale: f32,
    world_origin: WorldPos,
    entities: &EntityTable,
    geology: &ProceduralGeology,
    edits: &TerrainEditLog,
    filter: PickFilter,
    position_overrides_m: Option<&[Option<Vec3>]>,
    bounds_for: impl Fn(SimEntityId, usize) -> EntityPickBounds,
) -> PickTarget {
    let dir = ray_dir_render.normalize_or_zero();
    if dir == Vec3::ZERO || max_dist_render <= 0.0 {
        return PickTarget::None;
    }

    let scale = voxel_scale.max(0.05);
    let ray_origin_m = (ray_origin_render - svo_origin) * scale;
    let max_dist_m = max_dist_render * scale;

    // 1. Test active entities in world meters relative to `world_origin` (unless TerrainAndWaterOnly).
    let mut best_entity: Option<(f32, SimEntityId)> = None;
    if filter == PickFilter::All {
        for i in 0..entities.capacity_len() {
            let Some(id) = entities.id_at(i) else {
                continue;
            };
            let base_m = position_overrides_m
                .and_then(|ov| ov.get(i).copied().flatten())
                .unwrap_or_else(|| {
                    let pos = entities.positions[i];
                    Vec3::new(
                        (pos.x - world_origin.x) as f32 / (FIXED_SCALE as f32),
                        (pos.y - world_origin.y) as f32 / (FIXED_SCALE as f32),
                        (pos.z - world_origin.z) as f32 / (FIXED_SCALE as f32),
                    )
                });
            let bounds = bounds_for(id, i);

            let hit_t = match bounds {
                EntityPickBounds::Obb {
                    half_x,
                    height,
                    half_z,
                } => {
                    let yaw_rad = entities.yaws[i].to_radians_f32();
                    let (sin_y, cos_y) = yaw_rad.sin_cos();
                    let rel_o = ray_origin_m - base_m;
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
                    ray_aabb_intersect(
                        local_o,
                        local_d,
                        Vec3::new(-half_x, 0.0, -half_z),
                        Vec3::new(half_x, height, half_z),
                    )
                },
                EntityPickBounds::Cylinder { radius, height } =>
                    ray_vertical_cylinder_intersect(
                        ray_origin_m,
                        dir,
                        base_m,
                        radius,
                        height,
                    ),
            };

            if let Some(t) = hit_t {
                if t >= 0.0 && t <= max_dist_m {
                    let is_better = match best_entity {
                        None => true,
                        Some((bt, bid)) =>
                            t < bt
                                || (t == bt
                                    && (id.index, id.generation)
                                        < (bid.index, bid.generation)),
                    };
                    if is_better {
                        best_entity = Some((t, id));
                    }
                }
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
        (Some((et, id)), Some((st, target))) =>
            if et <= st {
                PickTarget::Entity(id)
            } else {
                target
            },
        (Some((_, id)), None) => PickTarget::Entity(id),
        (None, Some((_, target))) => target,
        (None, None) => PickTarget::None,
    }
}

/// Raycast a 3D render-space ray against active `EntityTable` 3D bounds and
/// stepped + binary-refined `ProceduralGeology::sample_surface` (water + sloped terrain).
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
    raycast_pick_target_filtered(
        ray_origin_render,
        ray_dir_render,
        max_dist_render,
        svo_origin,
        voxel_scale,
        world_origin,
        entities,
        geology,
        edits,
        None,
        PickFilter::All,
        None,
    )
}

fn meters_to_world_pos(
    p: Vec3,
    world_origin: WorldPos,
) -> WorldPos {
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
    let mut at_limit = max_dist_m <= 0.0;

    loop {
        let p = ray_origin_m + dir * t;
        let wp = meters_to_world_pos(p, world_origin);
        if let Some(sample) = geology.sample_surface(wp, edits) {
            let ground_y_m = (sample.ground_y - world_origin.y) as f32
                / (FIXED_SCALE as f32);
            let water_y_m = (sample.water_surface_y - world_origin.y) as f32
                / (FIXED_SCALE as f32);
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
                    return Some((
                        rt,
                        PickTarget::Water {
                            pos: rpos,
                            sample: rsample,
                        },
                    ));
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
                    return Some((
                        rt,
                        PickTarget::Terrain {
                            pos: rpos,
                            sample: rsample,
                        },
                    ));
                }
                prev_above_water = !has_water || p.y > water_y_m;
                prev_above_ground = p.y > ground_y_m;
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
            let target_y_m =
                (target_y_fp - world_origin.y) as f32 / (FIXED_SCALE as f32);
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
    let sample = geology.sample_surface(wp, edits).unwrap_or_default();
    let final_y = if check_water && sample.water_depth() > 0 {
        sample.water_surface_y
    } else {
        sample.ground_y
    };
    let snapped_wp = WorldPos::new(wp.x, final_y, wp.z);
    (hi, snapped_wp, sample)
}

/// Ray vs axis-aligned bounding box (`min..=max`), returning closest non-negative `t`.
fn ray_aabb_intersect(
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
    use crate::{
        command::{
            ArchetypeId,
            FactionId,
        },
        entity::{
            AvatarStance,
            ControlMode,
            EntityFlags,
            EntitySpawnSpec,
            OwnerId,
        },
        terrain_query::{
            GeologyTerrainQuery,
            TerrainQuery,
        },
        world::{
            SimConfig,
            SimWorld,
        },
    };
    use world_geo::{
        Bam16,
        GeologyConfig,
        SectorId,
    };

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
        let struct_target_render = svo_origin
            + Vec3::new(10.0, struct_ground_m + 1.5, 10.0) / voxel_scale;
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
        let unit_target_render = svo_origin
            + Vec3::new(-6.0, unit_ground_m + 0.9, -4.0) / voxel_scale;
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
        let sim = SimWorld::new(
            GeologyConfig::default().world_seed,
            SimConfig::default(),
        );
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
                    } else if s.water_depth() == 0
                        && s.ground_y > 6 * FIXED_SCALE
                        && dry_pt.is_none()
                    {
                        dry_pt = Some((wp, s));
                    }
                }
            }
            if dry_pt.is_some() && water_pt.is_some() {
                break;
            }
        }

        let (dry_wp, dry_sample) =
            dry_pt.expect("expected elevated dry terrain");
        let dry_m = dry_sample.ground_y as f32 / (FIXED_SCALE as f32);
        let [dx, _, dz] = dry_wp.to_meters_f64();
        let dry_render =
            svo_origin + Vec3::new(dx as f32, dry_m, dz as f32) / voxel_scale;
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
            },
            other => panic!("expected PickTarget::Terrain, got {other:?}"),
        }

        if let Some((wat_wp, wat_sample)) = water_pt {
            let wat_m =
                wat_sample.water_surface_y as f32 / (FIXED_SCALE as f32);
            let [wx, _, wz] = wat_wp.to_meters_f64();
            let wat_render = svo_origin
                + Vec3::new(wx as f32, wat_m, wz as f32) / voxel_scale;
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
                },
                other => panic!("expected PickTarget::Water, got {other:?}"),
            }
        }

        assert_eq!(sim.state_hash(), hash_before);
    }

    #[cfg(feature = "bevy")]
    #[test]
    fn canonical_archetype_pick_bounds_match_procedural_volumes() {
        use crate::procedural_meshes::{
            archetype_voxel_size_m,
            build_all_stage_volumes,
        };
        use bevy::prelude::Assets;
        use voxel_svo::VoxelVolumeAsset;

        let registry = ArchetypeRegistry::default_p1();
        let mut assets = Assets::<VoxelVolumeAsset>::default();
        let volumes = build_all_stage_volumes(&mut assets);

        // A failed procedural builder silently omits its key. Check the
        // expected inventory as well as every returned stage.
        use ArchetypeId as A;
        for (arch, stages) in [
            (A::PIONEER, 3), (A::PROTAGONIST, 3), (A::TIMBER_TREE, 1),
            (A::TREE_SAPLING, 1), (A::TREE_STUMP, 1), (A::BERRY_BUSH, 2),
            (A::REEDS, 1), (A::LOOSE_STONE, 1), (A::FALLEN_BRANCH, 1),
            (A::STONE_OUTCROP, 1), (A::IRON_OUTCROP, 1), (A::EXHAUSTED_VEIN, 1),
            (A::GROUND_PILE, 3), (A::HANDCART, 2), (A::WELL, 1),
            (A::CAMPFIRE, 2), (A::STOCKPILE, 5), (A::FARM_PLOT, 4),
            (A::SHELTER, 1), (A::WORKBENCH, 1),
        ] {
            for stage in 0..stages {
                assert!(volumes.contains_key(&(arch, stage)), "missing {arch:?}/{stage}");
            }
        }
        for stage in 200..=202 {
            assert!(volumes.contains_key(&(A::STOCKPILE, stage)), "missing construction stage {stage}");
        }

        for (&(arch_id, stage), handle) in &volumes {
            let is_stationary = !matches!(arch_id, A::PIONEER | A::PROTAGONIST | A::HANDCART);
            let lifecycle = match stage {
                200 => EntityLifecycle::Blueprint,
                201 | 202 => EntityLifecycle::UnderConstruction,
                _ => EntityLifecycle::Active,
            };
            let vol = assets.get(handle).unwrap();
            let min = vol.local_aabb_min;
            let max = vol.local_aabb_max;
            assert_eq!(min.y, 0.0, "{arch_id:?}/{stage} ground");
            // The voxel grid is ground-centered. Occupied cells can be
            // asymmetric (equipment, handles, and sparse foliage).
            let dims = vol.dimensions.as_vec3();
            let anchor = Vec3::new(dims.x * 0.5, 0.0, dims.z * 0.5);
            assert_eq!(vol.origin_anchor, anchor, "{arch_id:?}/{stage} anchor");
            let vscale = archetype_voxel_size_m(arch_id, stage);
            let ext_x =
                (vol.local_aabb_max.x - vol.local_aabb_min.x) * vscale * 0.5;
            let ext_y = (vol.local_aabb_max.y - vol.local_aabb_min.y) * vscale;
            let ext_z =
                (vol.local_aabb_max.z - vol.local_aabb_min.z) * vscale * 0.5;

            let bounds = entity_pick_bounds(
                arch_id,
                lifecycle,
                FIXED_SCALE as i32,
                is_stationary,
                Some(&registry),
            );
            let center = (min + max) * (vscale * 0.5);
            assert!(center.x.abs().max(center.z.abs()) <= 0.25,
                "{arch_id:?}/{stage} lateral offset {center:?}");
            let (bx, by, bz) = match staged_bounds(bounds, arch_id, stage) {
                EntityPickBounds::Obb {
                    half_x,
                    height,
                    half_z,
                } => (half_x, height, half_z),
                EntityPickBounds::Cylinder { radius, height } =>
                    (radius, height, radius),
            };
            assert!(
                (bx - ext_x).abs() <= 0.25,
                "{arch_id:?}/{stage} half_x={bx} vs mesh ext_x={ext_x}"
            );
            assert!(
                (by - ext_y).abs() <= 0.25,
                "{arch_id:?}/{stage} height={by} vs mesh ext_y={ext_y}"
            );
            assert!(
                (bz - ext_z).abs() <= 0.25,
                "{arch_id:?}/{stage} half_z={bz} vs mesh ext_z={ext_z}"
            );
        }

        // Blueprint (1.00 m) and UnderConstruction (1.75 m) footprint OBBs.
        assert_eq!(
            entity_pick_bounds(
                ArchetypeId::STOCKPILE,
                EntityLifecycle::Blueprint,
                2048,
                true,
                Some(&registry),
            ),
            EntityPickBounds::Obb {
                half_x: 2.0,
                height: 1.00,
                half_z: 2.0,
            }
        );
        assert_eq!(
            entity_pick_bounds(
                ArchetypeId::WORKBENCH,
                EntityLifecycle::UnderConstruction,
                1024,
                true,
                Some(&registry),
            ),
            EntityPickBounds::Obb {
                half_x: 1.0,
                height: 1.75,
                half_z: 1.0,
            }
        );

        // Compact custom fallback without 1.5m/1.75m inflation.
        assert_eq!(
            entity_pick_bounds(
                ArchetypeId(9999),
                EntityLifecycle::Active,
                FIXED_SCALE as i32 / 4,
                true,
                None,
            ),
            EntityPickBounds::Obb {
                half_x: 0.25,
                height: 0.50,
                half_z: 0.25,
            }
        );
    }

    #[test]
    fn scatter_adjacent_to_pioneer_and_tree_does_not_steal_clicks_and_depth_orders(
    ) {
        let geology = ProceduralGeology::new(GeologyConfig::default());
        let edits = TerrainEditLog::new();
        let terrain = GeologyTerrainQuery::new(&geology, &edits);
        let registry = ArchetypeRegistry::default_p1();
        let mut table = EntityTable::default();

        let river_x_m = geology.river_center_x_fp(0) / FIXED_SCALE;
        let base = WorldPos::from_whole_meters(river_x_m + 18, 0, 0);
        let gy = terrain.sample_surface(base).unwrap().ground_y;
        let gy_m = gy as f32 / (FIXED_SCALE as f32);
        let bx_m = base.x as f32 / (FIXED_SCALE as f32);

        let pioneer_id = table.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::PIONEER,
            faction: FactionId(1),
            owner: OwnerId::Faction(FactionId(1)),
            flags: EntityFlags::MOBILE,
            pos: WorldPos::new(base.x, gy, base.z),
            yaw: Bam16::ZERO,
            max_speed_units_s: 4608,
            radius_units: 460,
            sector_id: SectorId::default(),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::SelfCareAndLocalLead,
        });

        // Loose stone placed 1.2 m in front (+z) of the pioneer.
        let stone_wp =
            WorldPos::new(base.x, gy, base.z + (12 * FIXED_SCALE) / 10);
        let stone_id = table.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::LOOSE_STONE,
            faction: FactionId(0),
            owner: OwnerId::None,
            flags: EntityFlags::STATIONARY.union(EntityFlags::FLORA),
            pos: stone_wp,
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: 350,
            sector_id: SectorId::default(),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });

        // Timber tree behind the pioneer at -3.5 m in z.
        let tree_wp =
            WorldPos::new(base.x, gy, base.z - (35 * FIXED_SCALE) / 10);
        let tree_id = table.spawn(EntitySpawnSpec {
            archetype_id: ArchetypeId::TIMBER_TREE,
            faction: FactionId(0),
            owner: OwnerId::None,
            flags: EntityFlags::STATIONARY.union(EntityFlags::FLORA),
            pos: tree_wp,
            yaw: Bam16::ZERO,
            max_speed_units_s: 0,
            radius_units: 600,
            sector_id: SectorId::default(),
            control_mode: ControlMode::Autonomous,
            avatar_stance: AvatarStance::HoldAndGuard,
        });

        let svo_origin = Vec3::ZERO;
        let voxel_scale = 1.0;
        let world_origin = WorldPos::ZERO;

        // Ray passing over the loose stone toward the pioneer's chest (y = +1.1 m) must hit Pioneer, NOT LooseStone.
        let pioneer_chest = Vec3::new(bx_m, gy_m + 1.1, 0.0);
        let ray_origin = Vec3::new(bx_m, gy_m + 1.35, 3.0);
        let ray_dir = (pioneer_chest - ray_origin).normalize();
        let hit = raycast_pick_target_filtered(
            ray_origin,
            ray_dir,
            100.0,
            svo_origin,
            voxel_scale,
            world_origin,
            &table,
            &geology,
            &edits,
            Some(&registry),
            PickFilter::All,
            None,
        );
        assert_eq!(hit, PickTarget::Entity(pioneer_id));
        assert_eq!(hit.entity_id(), Some(pioneer_id));
        assert_eq!(
            hit.resolve_world_pos(&table),
            Some(WorldPos::new(base.x, gy, base.z))
        );

        // Ray aimed at the tree canopy (y = +3.0 m) over both pioneer and stone must hit TimberTree.
        let tree_canopy = Vec3::new(bx_m, gy_m + 3.0, -3.5);
        let ray_dir_tree =
            (tree_canopy - Vec3::new(bx_m, gy_m + 3.2, 3.0)).normalize();
        let hit_tree = raycast_pick_target_filtered(
            Vec3::new(bx_m, gy_m + 3.2, 3.0),
            ray_dir_tree,
            100.0,
            svo_origin,
            voxel_scale,
            world_origin,
            &table,
            &geology,
            &edits,
            Some(&registry),
            PickFilter::All,
            None,
        );
        assert_eq!(hit_tree, PickTarget::Entity(tree_id));

        // Ray aimed directly at LooseStone (y = +0.15 m) hits LooseStone (nearest occluder along ray).
        let stone_center = Vec3::new(bx_m, gy_m + 0.15, 1.2);
        let ray_origin_s = Vec3::new(bx_m, gy_m + 2.0, 4.0);
        let hit_stone = raycast_pick_target_filtered(
            ray_origin_s,
            (stone_center - ray_origin_s).normalize(),
            100.0,
            svo_origin,
            voxel_scale,
            world_origin,
            &table,
            &geology,
            &edits,
            Some(&registry),
            PickFilter::All,
            None,
        );
        assert_eq!(hit_stone, PickTarget::Entity(stone_id));

        // TerrainAndWaterOnly skips entities completely.
        let hit_terrain_only = raycast_pick_target_filtered(
            ray_origin,
            ray_dir,
            100.0,
            svo_origin,
            voxel_scale,
            world_origin,
            &table,
            &geology,
            &edits,
            Some(&registry),
            PickFilter::TerrainAndWaterOnly,
            None,
        );
        assert!(matches!(hit_terrain_only, PickTarget::Terrain { .. }));
        assert_eq!(hit_terrain_only.entity_id(), None);
    }
}
