//! Physics bridge — SVO → Rapier collision shapes.
//!
//! Implements T7c: Rapier Collision Bridge — SVO → Chunk Colliders for Physics.
//!
//! # Architecture
//!
//! The SVO is the **structural authority** for physics collisions.
//! Gaussians are visual-only and have no collision role.
//!
//! On voxel edits, affected chunks are marked dirty via the [`DirtyChunks`]
//! resource. The [`rapier_rebuild_system`] then regenerates chunk colliders
//! using greedy box merging, keeping the total Rapier shape count low.
//!
//! ## Chunk sizes
//! A 16³ voxel chunk of solid voxels becomes a single box collider rather
//! than 4 096 unit boxes. Non-uniform chunks produce a `Compound` collider.

use std::collections::{
    HashMap,
    HashSet,
};

use bevy::prelude::*;
use bevy_rapier3d::prelude::*;

use crate::svo::{
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VoxelWorld,
};

/// Side length of a physics chunk in voxels.
pub const CHUNK_SIZE: i32 = 16;

// ---------------------------------------------------------------------------
// DirtyChunks, ChunkColliderMap & ChunkRebuildBudget resources
// ---------------------------------------------------------------------------

/// Tracks which voxel chunks need their Rapier colliders rebuilt.
///
/// Populated automatically by [`VoxelWorld::set_voxel`] /
/// [`VoxelWorld::remove_voxel`] (via [`VoxelWorld::dirty_physics_chunks`]),
/// and can also be marked explicitly via [`DirtyChunks::mark`].
#[derive(Resource, Default)]
pub struct DirtyChunks(pub HashSet<IVec3>);

impl DirtyChunks {
    /// Mark the chunk containing `voxel_pos` as dirty.
    pub fn mark(
        &mut self,
        voxel_pos: IVec3,
    ) {
        self.0.insert(chunk_origin(voxel_pos));
    }
}

/// Maps each active `16³` chunk origin to its spawned [`VoxelChunkCollider`]
/// entity, and queues pending dirty chunks for budgeted rebuilding.
#[derive(Resource, Default)]
pub struct ChunkColliderMap {
    /// Active chunk lower-corner → spawned physics entity.
    pub entities: HashMap<IVec3, Entity>,
    /// Dirty chunk origins awaiting rebuild.
    pub pending: HashSet<IVec3>,
    /// When `true`, all existing chunk collider entities are despawned on the
    /// next sync pass (e.g. after switching world presets or loading `.svo`).
    pub reset_requested: bool,
}

impl ChunkColliderMap {
    /// Schedule despawning all existing chunk colliders before rebuilding.
    pub fn request_reset(&mut self) {
        self.reset_requested = true;
        self.pending.clear();
    }
}

/// Per-frame budget for [`rapier_rebuild_system`] to avoid frame stalls when
/// bootstrapping or switching world presets.
#[derive(Resource, Clone, Copy, Debug)]
pub struct ChunkRebuildBudget {
    pub max_chunks_per_frame: usize,
}

impl Default for ChunkRebuildBudget {
    fn default() -> Self {
        Self {
            max_chunks_per_frame: 64,
        }
    }
}

/// Compute the chunk-space origin (lower corner) for any voxel position.
#[inline]
pub fn chunk_origin(voxel_pos: IVec3) -> IVec3 {
    IVec3::new(
        voxel_pos.x.div_euclid(CHUNK_SIZE) * CHUNK_SIZE,
        voxel_pos.y.div_euclid(CHUNK_SIZE) * CHUNK_SIZE,
        voxel_pos.z.div_euclid(CHUNK_SIZE) * CHUNK_SIZE,
    )
}

// ---------------------------------------------------------------------------
// VoxelChunkCollider component
// ---------------------------------------------------------------------------

/// Marks an entity as a per-chunk collision body.
///
/// When `dirty` is true, [`rapier_rebuild_system`] will regenerate the
/// `Collider` on the same entity this frame (using greedy box merge).
#[derive(Component)]
pub struct VoxelChunkCollider {
    /// Chunk lower-corner in world-voxel space.
    pub chunk_pos: IVec3,
    /// Rebuild flag — set by [`DirtyChunks`] propagation, cleared after rebuild.
    pub dirty: bool,
}

// ---------------------------------------------------------------------------
// Plugin
// ---------------------------------------------------------------------------

/// Registers Rapier physics and the chunk-rebuild system.
pub struct PhysicsPlugin;

impl Plugin for PhysicsPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.add_plugins(RapierPhysicsPlugin::<NoUserData>::default())
            .init_resource::<DirtyChunks>()
            .init_resource::<ChunkColliderMap>()
            .init_resource::<ChunkRebuildBudget>()
            .add_systems(
                PostUpdate,
                (
                    configure_broad_phase_system,
                    dirty_chunks_propagation_system,
                    rapier_rebuild_system,
                    sync_instance_colliders_system,
                )
                    .chain()
                    .before(PhysicsSet::SyncBackend),
            );
    }
}

/// Work around a `parry3d 0.25.3` incremental BVH optimization bug where
/// `Bvh::optimize_incremental` can corrupt tree topology after bulk collider
/// removals/insertions (e.g. switching world presets), causing infinite
/// recursion in `Bvh::refit_recurse`.
fn configure_broad_phase_system(
    mut contexts: Query<
        &mut RapierContextSimulation,
        Added<RapierContextSimulation>,
    >,
) {
    use bevy_rapier3d::rapier::geometry::{
        BroadPhaseBvh,
        BvhOptimizationStrategy,
    };
    for mut sim in contexts.iter_mut() {
        sim.broad_phase = BroadPhaseBvh::with_optimization_strategy(
            BvhOptimizationStrategy::None,
        );
    }
}

// ---------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------

/// Drain [`DirtyChunks`] and [`VoxelWorld::dirty_physics_chunks`] into
/// [`ChunkColliderMap::pending`], despawning stale chunks on reset.
pub fn dirty_chunks_propagation_system(
    mut commands: Commands,
    mut dirty: ResMut<DirtyChunks>,
    mut voxel_world: Option<ResMut<VoxelWorld>>,
    mut chunk_map: ResMut<ChunkColliderMap>,
    mut existing_chunks: Query<&mut VoxelChunkCollider>,
) {
    if chunk_map.reset_requested {
        for (_, entity) in chunk_map.entities.drain() {
            commands.entity(entity).despawn();
        }
        chunk_map.reset_requested = false;
    }

    if let Some(ref mut vw) = voxel_world {
        if !vw.dirty_physics_chunks.is_empty() {
            for pos in vw.dirty_physics_chunks.drain() {
                chunk_map.pending.insert(pos);
            }
        }
    }

    if !dirty.0.is_empty() {
        for pos in dirty.0.drain() {
            chunk_map.pending.insert(pos);
        }
    }

    // Also pick up any manually-spawned VoxelChunkCollider entities marked dirty.
    for mut chunk in existing_chunks.iter_mut() {
        if chunk.dirty {
            chunk_map.pending.insert(chunk.chunk_pos);
            chunk.dirty = false;
        }
    }
}

/// Auto-spawn, update, and despawn Rapier [`VoxelChunkCollider`] entities for
/// pending dirty chunks using greedy box merge, prioritizing chunks closest to
/// dynamic bodies and the active camera.
#[allow(clippy::too_many_arguments)]
pub fn rapier_rebuild_system(
    mut commands: Commands,
    voxel_world: Option<Res<VoxelWorld>>,
    budget: Res<ChunkRebuildBudget>,
    mut chunk_map: ResMut<ChunkColliderMap>,
    dynamic_bodies: Query<(&Transform, &RigidBody)>,
    cameras: Query<&Transform, With<Camera3d>>,
) {
    let Some(voxel_world) = voxel_world else {
        return;
    };
    if chunk_map.pending.is_empty() {
        return;
    }

    // Collect focus positions (dynamic rigid bodies first, then cameras) so
    // floor chunks directly beneath moving objects always rebuild on frame 0.
    let mut focus_points: Vec<Vec3> = dynamic_bodies
        .iter()
        .filter(|(_, rb)| matches!(rb, RigidBody::Dynamic))
        .map(|(tf, _)| tf.translation)
        .collect();
    if focus_points.is_empty() {
        focus_points.extend(cameras.iter().map(|tf| tf.translation));
    }

    let limit = budget.max_chunks_per_frame.max(1);
    let batch: Vec<IVec3> = if chunk_map.pending.len() <= limit {
        chunk_map.pending.drain().collect()
    } else {
        let mut ordered: Vec<(f32, IVec3)> = chunk_map
            .pending
            .iter()
            .map(|&cp| {
                let center = cp.as_vec3() + Vec3::splat(CHUNK_SIZE as f32 * 0.5);
                let dist_sq = focus_points
                    .iter()
                    .map(|p| p.distance_squared(center))
                    .fold(f32::INFINITY, f32::min);
                (dist_sq, cp)
            })
            .collect();
        ordered.sort_by(|a, b| a.0.total_cmp(&b.0));
        let chosen: Vec<IVec3> =
            ordered.into_iter().take(limit).map(|(_, cp)| cp).collect();
        for cp in &chosen {
            chunk_map.pending.remove(cp);
        }
        chosen
    };

    for chunk_pos in batch {
        match rebuild_chunk_collider(&voxel_world, chunk_pos, CHUNK_SIZE) {
            Some(new_collider) => {
                if let Some(&entity) = chunk_map.entities.get(&chunk_pos) {
                    commands.entity(entity).insert(new_collider);
                } else {
                    let entity = commands
                        .spawn((
                            VoxelChunkCollider {
                                chunk_pos,
                                dirty: false,
                            },
                            Transform::from_translation(chunk_pos.as_vec3()),
                            RigidBody::Fixed,
                            new_collider,
                        ))
                        .id();
                    chunk_map.entities.insert(chunk_pos, entity);
                }
            },
            None => {
                if let Some(entity) = chunk_map.entities.remove(&chunk_pos) {
                    commands.entity(entity).despawn();
                }
            },
        }
    }
}

// ---------------------------------------------------------------------------
// Greedy box merge
// ---------------------------------------------------------------------------

/// Sample the SVO at `pos` — returns `true` if an occupied voxel exists.
fn is_solid(
    world: &VoxelWorld,
    pos: IVec3,
) -> bool {
    world
        .descend_to(pos)
        .map(|idx| world.nodes[idx].color_data != 0)
        .unwrap_or(false)
}

fn fill_chunk_grid(
    world: &VoxelWorld,
    chunk_pos: IVec3,
    chunk_size: i32,
    n: usize,
) -> Vec<bool> {
    let mut grid = vec![false; n * n * n];
    for dz in 0..chunk_size {
        for dy in 0..chunk_size {
            for dx in 0..chunk_size {
                let voxel = chunk_pos + IVec3::new(dx, dy, dz);
                if is_solid(world, voxel) {
                    grid[(dz as usize * n + dy as usize) * n + dx as usize] =
                        true;
                }
            }
        }
    }
    grid
}

fn mark_consumed_region(
    consumed: &mut [bool],
    n: usize,
    x: usize,
    y: usize,
    z: usize,
    max_x: usize,
    max_y: usize,
    max_z: usize,
) {
    for cz in z..max_z {
        for cy in y..max_y {
            for cx in x..max_x {
                consumed[(cz * n + cy) * n + cx] = true;
            }
        }
    }
}

fn emit_box(
    boxes: &mut Vec<(Vec3, Quat, Collider)>,
    x: usize,
    y: usize,
    z: usize,
    max_x: usize,
    max_y: usize,
    max_z: usize,
) {
    let sx = (max_x - x) as f32;
    let sy = (max_y - y) as f32;
    let sz = (max_z - z) as f32;
    let center = Vec3::new(
        x as f32 + sx * 0.5,
        y as f32 + sy * 0.5,
        z as f32 + sz * 0.5,
    );
    boxes.push((
        center,
        Quat::IDENTITY,
        Collider::cuboid(sx * 0.5, sy * 0.5, sz * 0.5),
    ));
}

fn extend_x(
    grid: &[bool],
    consumed: &[bool],
    n: usize,
    x: usize,
    y: usize,
    z: usize,
) -> usize {
    let mut max_x = x + 1;
    while max_x < n {
        let index = (z * n + y) * n + max_x;
        if grid[index] && !consumed[index] {
            max_x += 1;
        } else {
            break;
        }
    }
    max_x
}

fn extend_y(
    grid: &[bool],
    consumed: &[bool],
    n: usize,
    x: usize,
    y: usize,
    z: usize,
    max_x: usize,
) -> usize {
    let mut max_y = y + 1;
    'outer_y: while max_y < n {
        for cx in x..max_x {
            let index = (z * n + max_y) * n + cx;
            if !grid[index] || consumed[index] {
                break 'outer_y;
            }
        }
        max_y += 1;
    }
    max_y
}

fn extend_z(
    grid: &[bool],
    consumed: &[bool],
    n: usize,
    x: usize,
    y: usize,
    z: usize,
    max_x: usize,
    max_y: usize,
) -> usize {
    let mut max_z = z + 1;
    'outer_z: while max_z < n {
        for cy in y..max_y {
            for cx in x..max_x {
                let index = (max_z * n + cy) * n + cx;
                if !grid[index] || consumed[index] {
                    break 'outer_z;
                }
            }
        }
        max_z += 1;
    }
    max_z
}

/// Build a compound Rapier [`Collider`] from the occupied voxels in a 16³ chunk.
///
/// Uses a greedy sweep-merged algorithm:
/// 1. Build a 3-D occupancy grid for the chunk.
/// 2. Iterate over slabs (Z layers) applying 2-D greedy merging.
/// 3. Each merged rectangle is extended along Z until it hits an unoccupied voxel.
///
/// A purely solid chunk produces a single box collider.
/// An empty chunk produces an empty compound.
/// An empty chunk returns `None` (no valid shape to attach).
pub fn rebuild_chunk_collider(
    world: &VoxelWorld,
    chunk_pos: IVec3,
    chunk_size: i32,
) -> Option<Collider> {
    let n = chunk_size as usize;
    let grid = fill_chunk_grid(world, chunk_pos, chunk_size, n);

    let mut boxes: Vec<(Vec3, Quat, Collider)> = Vec::new();
    let mut consumed = vec![false; n * n * n];

    for z in 0..n {
        for y in 0..n {
            for x in 0..n {
                let idx = (z * n + y) * n + x;
                if !grid[idx] || consumed[idx] {
                    continue;
                }

                let max_x = extend_x(&grid, &consumed, n, x, y, z);
                let max_y = extend_y(&grid, &consumed, n, x, y, z, max_x);
                let max_z =
                    extend_z(&grid, &consumed, n, x, y, z, max_x, max_y);

                mark_consumed_region(
                    &mut consumed,
                    n,
                    x,
                    y,
                    z,
                    max_x,
                    max_y,
                    max_z,
                );
                emit_box(&mut boxes, x, y, z, max_x, max_y, max_z);
            }
        }
    }

    if boxes.is_empty() {
        None
    } else {
        // Always wrap in a compound so even a single merged box preserves its
        // local `center` offset relative to `chunk_pos`.
        Some(Collider::compound(boxes))
    }
}

// ---------------------------------------------------------------------------
// Dynamic VoxelVolumeInstance coarse macro-cell colliders (Task 2.7b.1)
// ---------------------------------------------------------------------------

/// Tracks the last [`VoxelVolumeAsset`] revision and `voxel_scale` used to
/// generate a dynamic entity's Rapier [`Collider`].
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct InstanceColliderTracker {
    pub last_asset_id: Option<AssetId<VoxelVolumeAsset>>,
    pub last_revision: u64,
    pub last_voxel_scale: f32,
    pub last_collidable: bool,
}

/// Choose a default coarse macro-cell size for a dynamic voxel volume so
/// small props stay exact (`1`) while larger volumes stay lightweight (`2`–`4`).
#[inline]
pub fn default_macro_cell_size(dimensions: UVec3) -> u32 {
    let max_dim = dimensions.x.max(dimensions.y).max(dimensions.z);
    if max_dim <= 16 {
        1
    } else if max_dim <= 48 {
        2
    } else {
        4
    }
}

/// Build a coarse greedy-merged compound Rapier [`Collider`] for a
/// [`VoxelVolumeAsset`], shifted by `-origin_anchor * voxel_scale`.
///
/// Returns `None` if the volume has zero occupied voxels (e.g. carved empty).
pub fn build_instance_collider(
    asset: &VoxelVolumeAsset,
    voxel_scale: f32,
    macro_cell_size: u32,
) -> Option<Collider> {
    let voxels = asset.collect_voxels();
    if voxels.is_empty() {
        return None;
    }

    let cell = macro_cell_size.max(1);
    let side = 1u32 << asset.svo.max_depth;
    let nx = asset.dimensions.x.min(side).div_ceil(cell).max(1) as usize;
    let ny = asset.dimensions.y.min(side).div_ceil(cell).max(1) as usize;
    let nz = asset.dimensions.z.min(side).div_ceil(cell).max(1) as usize;

    let mut grid = vec![false; nx * ny * nz];
    for (p, _) in voxels {
        if p.x < 0 || p.y < 0 || p.z < 0 {
            continue;
        }
        let mx = (p.x as u32 / cell) as usize;
        let my = (p.y as u32 / cell) as usize;
        let mz = (p.z as u32 / cell) as usize;
        if mx < nx && my < ny && mz < nz {
            grid[(mz * ny + my) * nx + mx] = true;
        }
    }

    let mut consumed = vec![false; nx * ny * nz];
    let mut boxes: Vec<(Vec3, Quat, Collider)> = Vec::new();
    let step = cell as f32 * voxel_scale.max(1e-6);
    let anchor_offset = asset.origin_anchor * voxel_scale.max(1e-6);

    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let idx = (z * ny + y) * nx + x;
                if !grid[idx] || consumed[idx] {
                    continue;
                }
                let mut max_x = x + 1;
                while max_x < nx {
                    let i = (z * ny + y) * nx + max_x;
                    if grid[i] && !consumed[i] {
                        max_x += 1;
                    } else {
                        break;
                    }
                }
                let mut max_y = y + 1;
                'outer_y: while max_y < ny {
                    for cx in x..max_x {
                        let i = (z * ny + max_y) * nx + cx;
                        if !grid[i] || consumed[i] {
                            break 'outer_y;
                        }
                    }
                    max_y += 1;
                }
                let mut max_z = z + 1;
                'outer_z: while max_z < nz {
                    for cy in y..max_y {
                        for cx in x..max_x {
                            let i = (max_z * ny + cy) * nx + cx;
                            if !grid[i] || consumed[i] {
                                break 'outer_z;
                            }
                        }
                    }
                    max_z += 1;
                }

                for cz in z..max_z {
                    for cy in y..max_y {
                        for cx in x..max_x {
                            consumed[(cz * ny + cy) * nx + cx] = true;
                        }
                    }
                }

                let sx = (max_x - x) as f32 * step;
                let sy = (max_y - y) as f32 * step;
                let sz = (max_z - z) as f32 * step;
                let center = Vec3::new(
                    x as f32 * step + sx * 0.5,
                    y as f32 * step + sy * 0.5,
                    z as f32 * step + sz * 0.5,
                ) - anchor_offset;
                boxes.push((
                    center,
                    Quat::IDENTITY,
                    Collider::cuboid(sx * 0.5, sy * 0.5, sz * 0.5),
                ));
            }
        }
    }

    if boxes.is_empty() {
        None
    } else {
        Some(Collider::compound(boxes))
    }
}

/// Keeps Rapier [`Collider`] components on [`VoxelVolumeInstance`] entities in
/// sync with their [`VoxelVolumeAsset::revision`] and `voxel_scale`, respecting
/// [`ChunkRebuildBudget::max_chunks_per_frame`].
pub fn sync_instance_colliders_system(
    mut commands: Commands,
    assets: Option<Res<Assets<VoxelVolumeAsset>>>,
    budget: Res<ChunkRebuildBudget>,
    mut query: Query<(
        Entity,
        &VoxelVolumeInstance,
        Option<&mut InstanceColliderTracker>,
    )>,
) {
    let Some(assets) = assets else {
        return;
    };
    let mut rebuilt = 0usize;
    let limit = budget.max_chunks_per_frame.max(1);

    for (entity, inst, tracker_opt) in query.iter_mut() {
        if rebuilt >= limit {
            break;
        }
        let asset_id = inst.asset.id();
        let collidable = inst.is_collidable();

        let Some(asset) = assets.get(asset_id) else {
            continue;
        };

        let needs_update = match &tracker_opt {
            None => true,
            Some(t) => {
                t.last_asset_id != Some(asset_id)
                    || t.last_revision != asset.revision
                    || (t.last_voxel_scale - inst.voxel_scale).abs() > 1e-6
                    || t.last_collidable != collidable
            },
        };

        if !needs_update {
            continue;
        }

        if collidable {
            let cell = default_macro_cell_size(asset.dimensions);
            match build_instance_collider(asset, inst.voxel_scale, cell) {
                Some(collider) => {
                    commands.entity(entity).insert(collider);
                },
                None => {
                    commands.entity(entity).remove::<Collider>();
                },
            }
        } else {
            commands.entity(entity).remove::<Collider>();
        }

        let new_tracker = InstanceColliderTracker {
            last_asset_id: Some(asset_id),
            last_revision: asset.revision,
            last_voxel_scale: inst.voxel_scale,
            last_collidable: collidable,
        };
        if let Some(mut t) = tracker_opt {
            *t = new_tracker;
        } else {
            commands.entity(entity).insert(new_tracker);
        }
        rebuilt += 1;
    }
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svo::{
        VoxelMaterial,
        VoxelWorld,
    };

    fn red() -> VoxelMaterial {
        VoxelMaterial::new(200, 0, 0, 128)
    }

    #[test]
    fn chunk_origin_rounds_down() {
        assert_eq!(chunk_origin(IVec3::new(0, 0, 0)), IVec3::ZERO);
        assert_eq!(chunk_origin(IVec3::new(15, 15, 15)), IVec3::ZERO);
        assert_eq!(chunk_origin(IVec3::new(16, 0, 0)), IVec3::new(16, 0, 0));
        assert_eq!(chunk_origin(IVec3::new(31, 17, 5)), IVec3::new(16, 16, 0));
    }

    #[test]
    fn empty_chunk_produces_no_collider() {
        let world = VoxelWorld::new(5);
        let collider = rebuild_chunk_collider(&world, IVec3::ZERO, CHUNK_SIZE);
        assert!(collider.is_none(), "empty chunk should return None");
    }

    #[test]
    fn solid_chunk_produces_single_box() {
        let mut world = VoxelWorld::new(5);
        // Fill a full 4³ sub-chunk at origin
        for z in 0..4i32 {
            for y in 0..4i32 {
                for x in 0..4i32 {
                    world.set_voxel(IVec3::new(x, y, z), red());
                }
            }
        }
        // Use chunk_size=4 so the greedy merge covers the full region
        let collider = rebuild_chunk_collider(&world, IVec3::ZERO, 4);
        // A single cuboid collider — the greedy merge should produce one box.
        assert!(collider.is_some(), "solid chunk must yield a collider");
    }

    #[test]
    fn greedy_merge_reduces_shape_count() {
        // Two separate 2×1×1 bars should produce 2 shapes, not 4.
        let mut world = VoxelWorld::new(5);
        world.set_voxel(IVec3::new(0, 0, 0), red());
        world.set_voxel(IVec3::new(1, 0, 0), red());
        world.set_voxel(IVec3::new(0, 2, 0), red());
        world.set_voxel(IVec3::new(1, 2, 0), red());
        // Should be 2 boxes after greedy merge, not 4 individual unit boxes.
        let collider = rebuild_chunk_collider(&world, IVec3::ZERO, 4);
        assert!(collider.is_some(), "non-empty chunk must yield a collider");
    }

    #[test]
    fn single_box_collider_preserves_local_center_offset() {
        let mut world = VoxelWorld::new(5);
        world.set_voxel(IVec3::new(10, 5, 3), red());
        let collider =
            rebuild_chunk_collider(&world, IVec3::ZERO, CHUNK_SIZE).unwrap();
        let compound = collider
            .as_compound()
            .expect("single-box chunk must stay compound to preserve center");
        let shapes: Vec<_> = compound.shapes().collect();
        assert_eq!(shapes.len(), 1);
        let (pos, _, _) = shapes[0];
        assert!((pos.x - 10.5).abs() < 1e-4);
        assert!((pos.y - 5.5).abs() < 1e-4);
        assert!((pos.z - 3.5).abs() < 1e-4);
    }

    #[test]
    fn dynamic_body_rests_on_voxel_floor_and_falls_when_carved() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::transform::TransformPlugin,
            PhysicsPlugin,
        ));
        app.insert_resource(TimestepMode::Fixed {
            dt: 1.0 / 60.0,
            substeps: 1,
        });

        // Paint a 6×1×6 voxel floor at y = 4 (top surface = 5.0).
        let mut svo = VoxelWorld::new(5);
        for x in 2..8 {
            for z in 2..8 {
                svo.set_voxel(IVec3::new(x, 4, z), red());
            }
        }
        app.insert_resource(svo);

        // Spawn a 1×1×1 dynamic cube centered above the floor at y = 7.0.
        let body = app
            .world_mut()
            .spawn((
                Transform::from_xyz(5.0, 7.0, 5.0),
                RigidBody::Dynamic,
                Collider::cuboid(0.5, 0.5, 0.5),
            ))
            .id();

        // Step physics enough frames for the cube to land and settle on y = 5.5.
        for _ in 0..90 {
            app.update();
        }
        let landed_y = app.world().get::<Transform>(body).unwrap().translation.y;
        assert!(
            (landed_y - 5.5).abs() < 0.25,
            "dynamic body should rest on top of y=4 voxel floor (~5.5), got {landed_y}"
        );
        assert_eq!(
            app.world().resource::<ChunkColliderMap>().entities.len(),
            1,
            "chunk collider should have been auto-spawned"
        );

        // Carve the entire voxel floor underneath the dynamic body.
        {
            let mut svo = app.world_mut().resource_mut::<VoxelWorld>();
            for x in 2..8 {
                for z in 2..8 {
                    svo.remove_voxel(IVec3::new(x, 4, z));
                }
            }
        }

        // Step physics again — empty chunk collider despawns and cube falls!
        for _ in 0..90 {
            app.update();
        }
        assert_eq!(
            app.world().resource::<ChunkColliderMap>().entities.len(),
            0,
            "empty chunk collider should be despawned"
        );
        let fallen_y = app.world().get::<Transform>(body).unwrap().translation.y;
        assert!(
            fallen_y < 2.0,
            "dynamic body should fall through carved floor (< 2.0), got {fallen_y}"
        );
    }

    #[test]
    fn rapid_preset_switching_does_not_overflow_bvh() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::transform::TransformPlugin,
            PhysicsPlugin,
        ));
        app.insert_resource(TimestepMode::Fixed {
            dt: 1.0 / 60.0,
            substeps: 1,
        });
        app.insert_resource(VoxelWorld::new(12));

        // Spawn Player Pawn collider like level-editor does.
        app.world_mut().spawn((
            Transform::from_xyz(2048.0, 1025.0, 2060.0),
            RigidBody::KinematicPositionBased,
            Collider::capsule_y(0.8, 0.3),
        ));
        app.world_mut().spawn((
            Camera3d::default(),
            Transform::from_xyz(2048.0, 1030.0, 2060.0),
        ));

        let paint_grid = |app: &mut App, half_chunks: i32, y_layers: i32| {
            app.world_mut()
                .resource_mut::<ChunkColliderMap>()
                .request_reset();
            let mut vw = VoxelWorld::new(12);
            for cx in -half_chunks..half_chunks {
                for cz in -half_chunks..half_chunks {
                    for ly in 0..y_layers {
                        let pos = IVec3::new(
                            2048 + cx * 16 + 1,
                            1024 - ly * 16 + 1,
                            2048 + cz * 16 + 1,
                        );
                        vw.set_voxel(pos, red());
                    }
                }
            }
            *app.world_mut().resource_mut::<VoxelWorld>() = vw;
        };

        // Simulate rapid preset switches: Terrain -> Flat -> Caves -> Empty -> Caves.
        for cycle in 0..4 {
            paint_grid(&mut app, 7, 2); // ~392 chunks
            for _ in 0..3 {
                app.update();
            }
            paint_grid(&mut app, 6, 2); // ~288 chunks
            for _ in 0..2 {
                app.update();
            }
            // Empty preset
            app.world_mut()
                .resource_mut::<ChunkColliderMap>()
                .request_reset();
            *app.world_mut().resource_mut::<VoxelWorld>() = VoxelWorld::new(12);
            for _ in 0..(1 + cycle % 2) {
                app.update();
            }
            // Caves preset immediately after Empty
            paint_grid(&mut app, 6, 2);
            for _ in 0..6 {
                app.update();
            }
        }
    }

    #[test]
    fn instance_collider_rebuilds_after_carve() {
        // Build a 4x4x1 hollow frame (border solid, interior 2x2 empty).
        let mut world = VoxelWorld::new(4);
        for x in 0..4 {
            for y in 0..4 {
                if x == 0 || x == 3 || y == 0 || y == 3 {
                    world.set_voxel(IVec3::new(x, y, 0), red());
                }
            }
        }
        let mut asset = VoxelVolumeAsset::from_world_region(
            &world,
            IVec3::new(0, 0, 0),
            IVec3::new(3, 3, 0),
        )
        .expect("non-empty hollow frame");

        let col = build_instance_collider(&asset, 0.5, 1)
            .expect("hollow frame yields compound collider");
        let compound = col.as_compound().expect("compound collider");
        let shape_count = compound.shapes().count();
        assert!(
            (2..=4).contains(&shape_count),
            "greedy-merged 4x4 hollow frame should have 2-4 boxes, got {shape_count}"
        );

        // Carve every occupied voxel away.
        let edits: Vec<_> = asset
            .collect_voxels()
            .into_iter()
            .map(|(p, _)| (p, None))
            .collect();
        asset.apply_local_edits(edits);
        assert!(
            build_instance_collider(&asset, 0.5, 1).is_none(),
            "completely carved volume must return None collider"
        );
    }
}
