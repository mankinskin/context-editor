# Task 2.7b.1 — `VoxelVolumeAsset`, CoW Mutability, CPU Local Raycast & Coarse Rapier Colliders

> Parent: [Task 2.7b Index](./README.md) · Crate: `crates/voxel-svo`

---

## Goal

Establish the pure-data and physics foundation for dynamic voxel entities in `crates/voxel-svo`, completely decoupled from GPU rendering so it can be thoroughly unit-tested and reused across `apps/level-editor`, `apps/graph-editor`, and `apps/strategy-rpg`.

---

## 1. Data Model (`crates/voxel-svo/src/svo/volume_instance.rs`)

### `VoxelVolumeAsset` (Bevy `Asset` + `TypePath`)
- `svo: CompressedSvo` — immutable rest-pose popcount-packed Block-DAG (`Vec<OctreeNode>` + `max_depth`).
- `mutable_world: Option<VoxelWorld>` — lazily materialized only when a CoW edit occurs; rebuilt into `svo` on edit and bumps `revision`.
- `dimensions: UVec3` — occupied voxel extent `(dx, dy, dz)` in local integer coordinates `[0..dx, 0..dy, 0..dz)`.
- `origin_anchor: Vec3` — local pivot / ground-contact offset in local voxel units (matches `AssetBlueprint::origin_anchor`).
- `material_palette: Vec<VoxelMaterial>` — palette metadata preserved across blueprint round-trips.
- `sockets: Vec<BlueprintSocket>` — attachment points for multi-part segmented bone rigs, turrets, and props.
- `local_aabb_min: Vec3`, `local_aabb_max: Vec3` — tight local-space bounds in local voxel units centered around `origin_anchor` (`-origin_anchor` .. `dimensions - origin_anchor`).
- `revision: u64` — monotonically incremented on every mutation so `InstanceNodePool` (GPU upload) and `DirtyInstanceColliders` (physics) know exactly when to refresh.

### `VoxelVolumeInstance` (Bevy `Component`)
- `asset: Handle<VoxelVolumeAsset>` — shared handle (zero-copy across identical instances).
- `voxel_scale: f32` — world meters per local voxel (default `1.0`; `0.01` supports 1 cm tabletop props without deepening the global world SVO).
- `tint: [f32; 4]` — per-instance RGB multiplier + alpha/blend weight (`[1.0, 1.0, 1.0, 1.0]` default).
- `flags: u32` — bitfield:
  - `bit 0`: `CAST_SHADOWS` (default `1`)
  - `bit 1`: `ENABLE_RAY_BEND` (default `0`; reserved for Phase 1B/4 analytical tree sway)
  - `bit 2`: `COLLIDABLE` (default `1`)
- `bend_params: [f32; 4]` — reserved `[amp_x, amp_z, freq, height_inv]` for analytical ray bending.

### Constructors & Conversions
- `VoxelVolumeAsset::from_blueprint(bp: &AssetBlueprint) -> Self`
- `VoxelVolumeAsset::to_blueprint(&self, id: String, name: String, tags: Vec<String>) -> AssetBlueprint`
- `VoxelVolumeAsset::from_world_region(world: &VoxelWorld, min: IVec3, max: IVec3) -> Option<Self>` — extracts a region into a compact local `CompressedSvo` with tight `max_depth` (`ceil(log2(max_dim)).clamp(1, 8)`).
- `VoxelVolumeAsset::world_to_local_svo_matrix(global_tf: &GlobalTransform, voxel_scale: f32) -> Mat4` — single authoritative transform helper mapping world space → `[0, 1]³` local SVO space (respecting `origin_anchor`, `voxel_scale`, and `2^max_depth` side length) so CPU raycasting and GPU shader traversal agree to floating-point precision.

---

## 2. Copy-on-Write (CoW) Fork Helper

- `fork_volume_asset_for_edit(instance: &mut VoxelVolumeInstance, assets: &mut Assets<VoxelVolumeAsset>, ref_count_is_shared: bool) -> Option<&mut VoxelVolumeAsset>`:
  - Checks whether `instance.asset` is shared by more than one `VoxelVolumeInstance` (or marked read-only template).
  - If shared: clones the `VoxelVolumeAsset` into a new `Handle<VoxelVolumeAsset>`, assigns it to `instance.asset`, materializes `mutable_world` if `None`, and returns `&mut VoxelVolumeAsset`.
  - If unique: materializes `mutable_world` if `None` and edits in place.
- `VoxelVolumeAsset::set_local_voxel(&mut self, local_pos: IVec3, mat: Option<VoxelMaterial>) -> bool`:
  - Applies edit to `mutable_world`, re-compresses `svo` (fast because local entity SVOs are small, typically `≤ 64³`–`128³`), recomputes tight `local_aabb`, and increments `revision`.

---

## 3. Exact CPU Local-Space Raycast (`raycast_volume_instance`)

- `pub struct InstanceVoxelHit { pub t_world: f32, pub world_pos: Vec3, pub world_normal: Vec3, pub local_voxel: IVec3, pub local_normal: IVec3, pub material: VoxelMaterial }`
- Transforms `(world_origin, world_dir)` into local SVO `[0, 1]³` space via `world_to_local_svo_matrix`, performs slab AABB clip against `[0, 1]³` (and `local_aabb`), then steps through `CompressedSvo` via `svo/traversal.rs` (handling both solid cubes and SDF leaf primitives).
- Converts hit `t` back to world space (`t_world`) and transforms the surface normal via the inverse-transpose upper 3×3 (normalized).

---

## 4. Coarse Macro-Cell Rapier Collider Generation (`crates/voxel-svo/src/physics.rs`, feature `rapier`)

- `build_instance_collider(asset: &VoxelVolumeAsset, voxel_scale: f32, macro_cell_size: u32) -> Option<Collider>`:
  - Downsamples occupied local voxels into coarse macro-cells (default `macro_cell_size = 1` for small `≤ 16³` props, `2`–`4` for larger `32³–128³` entities) and runs the existing greedy box-merging pass from `physics.rs` to produce a minimal `Collider::compound` shifted by `-origin_anchor * voxel_scale`.
  - Returns `None` if the volume has been completely carved empty (so the collider is cleanly removed).
- `InstanceColliderTracker` component (`last_revision: u64`, `last_voxel_scale: f32`) + `sync_instance_colliders_system` that only rebuilds colliders whose `asset.revision` or `voxel_scale` changed (respecting a per-frame rebuild budget).

---

## 5. Verification (L1)

Unit tests in `crates/voxel-svo`:
1. `blueprint_to_volume_asset_roundtrip` — preserves dimensions, `origin_anchor`, sockets, palette, and voxel occupancy.
2. `cow_fork_isolates_shared_instances` — two instances sharing one handle; editing instance A forks its handle and increments revision while instance B retains original voxels and revision.
3. `local_raycast_matches_transformed_entity` — raycasts a translated, rotated (45° Y), and scaled (`0.5×`) `VoxelVolumeInstance`; asserts exact `local_voxel`, `world_pos`, and rotated `world_normal`.
4. `instance_collider_rebuilds_after_carve` (`--features rapier`) — generates compound collider for a hollow frame, carves away all voxels, verifies collider returns `None`.
