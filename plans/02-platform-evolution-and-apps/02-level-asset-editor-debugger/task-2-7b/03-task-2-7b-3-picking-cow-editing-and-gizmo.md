# Task 2.7b.3 — Unified Picking, CoW Local Editing & Gizmo/Inspector Integration

> Parent: [Task 2.7b Index](./README.md) · Depends on: [Task 2.7b.2](./02-task-2-7b-2-gpu-instance-pool-and-tlas.md) · Crates: `crates/editor-tools`, `apps/level-editor`

---

## Goal

Make `VoxelVolumeInstance` entities feel like first-class editable citizens in `apps/level-editor`: clicking selects them with exact local-voxel accuracy, `TransformGizmoPlugin` moves/rotates/scales them continuously in 3D, `Paint`/`Carve`/SDF brushes edit their voxels via CoW with full undo/redo, and the `PropertyGrid` exposes their parameters.

---

## 1. Unified Raycast Picking (`crates/editor-tools/src/selection.rs`)

- Extend `resolve_pick` to evaluate three candidates and pick the smallest positive `t_world`:
  1. Static `VoxelWorld` SVO raycast.
  2. All `VoxelVolumeInstance` entities: fast world-AABB reject, then exact `raycast_volume_instance` in local SVO space (so clicking through a hollow arch or donut hole on a dynamic entity hits what's behind it, not an invisible bounding box!).
  3. Standard ECS `PickBounds` entities (lights, markers, pawns).
- When a `VoxelVolumeInstance` is clicked in Select mode:
  - Updates `SelectedEntities` to select that entity (supporting Shift-multi-select).
  - Renders its oriented bounding box (OBB) wireframe via `diagram-render` so rotated/scaled instances show crisp selection feedback.

---

## 2. CoW Local Voxel Editing & Undo (`crates/editor-tools/src/undo.rs`, `advanced_tools.rs`, `sdf_cutting.rs`)

- **Brush Routing:** When `Paint`, `Carve`, `Smooth`, `ReplaceMaterial`, or SDF stamp/cut fires on a viewport ray:
  - Test both static `VoxelWorld` and `VoxelVolumeInstance` entities; route the edit to whichever was hit closest.
  - If a `VoxelVolumeInstance` is hit:
    - Call `fork_volume_asset_for_edit` (clones the shared `VoxelVolumeAsset` only if another entity shares the handle).
    - Convert brush hit position + radius into the entity's local voxel coordinates (scaling radius by `1.0 / voxel_scale`).
    - Apply the edit to the asset's `mutable_world`, re-compress its `svo`, and increment `revision` (which automatically triggers `InstanceNodePool` GPU re-upload and `sync_instance_colliders_system` Rapier rebuild!).
- **Undo/Redo Support (`VoxelUndoStack`):**
  - Add an `EntityVoxelEdit { entity: Entity, prev_handle: Handle<VoxelVolumeAsset>, new_handle: Handle<VoxelVolumeAsset>, edits: Vec<(IVec3, Option<VoxelMaterial>, Option<VoxelMaterial>)> }` variant to `VoxelUndoStack`.
  - Undoing reverts the local voxel changes (and restores `prev_handle` if a CoW fork occurred, cleanly freeing the forked slab via deferred reclamation).

---

## 3. Continuous Transform Gizmo & Inspector (`crates/editor-tools/src/gizmo.rs`, `apps/level-editor`)

- **Transform Gizmo:** Selecting a `VoxelVolumeInstance` automatically activates Translate / Rotate / Scale gizmos on its `Transform` (free continuous motion + optional grid/angle snapping — unlike static voxel regions which lock to integer grid steps). Dragging updates `GlobalTransform` every frame, which refits the GPU TLAS in `< 0.2 ms` for smooth 60+ FPS real-time shadows and reflections.
- **`#[derive(Inspectable)]` Integration:**
  - Expose `VoxelVolumeInstance` fields (`voxel_scale`, `tint`, `cast_shadows`, `collidable`, `enable_ray_bend`, `bend_params`) and read-only diagnostics (`dimensions`, `node_count`, `revision`, `shared_ref_count`, `socket_count`) in the right-hand `PropertyGrid`.
  - Add a quick toggle for **Physics Mode** (`Static` / `Dynamic RigidBody` / `No Collider`) so designers can test dropping any voxel entity onto the SVO terrain immediately.

---

## 4. Verification (L1 & L3)

- **L1 (Unit Tests in `crates/editor-tools`):**
  1. `pick_prefers_exact_instance_voxel_over_world_behind` and `pick_passes_through_hollow_instance_aabb`.
  2. `carving_shared_instance_forks_cow_and_undoes_cleanly`.
- **L3 (Agent Browser Test):** Spawn two instances sharing one asset → select one with LMB → rotate 35° with the Rotate gizmo → carve a notch into it with `Carve` → verify the second instance is untouched and `Undo` restores the notch.
