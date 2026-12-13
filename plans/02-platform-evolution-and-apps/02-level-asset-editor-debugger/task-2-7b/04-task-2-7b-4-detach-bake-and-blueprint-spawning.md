# Task 2.7b.4 — Detach/Bake Workflow, Blueprint Instance Spawning & Multi-Part Socket Rigs

> Parent: [Task 2.7b Index](./README.md) · Depends on: [Task 2.7b.3](./03-task-2-7b-3-picking-cow-editing-and-gizmo.md) · Crates: `crates/editor-tools`, `apps/level-editor`

---

## Goal

Close the authoring loop between static world SVO terrain and dynamic `VoxelVolumeInstance` entities: let users detach any static voxel selection into a movable/rotatable entity, bake any entity back into static world terrain, and spawn `.svo` blueprints from the Asset Browser as either static stamps or dynamic entities (including `BlueprintSocket`-snapped child parts for segmented rigs).

---

## 1. Undoable Detach & Bake Commands (`crates/editor-tools/src/selection.rs`, `undo.rs`)

### **Detach Selection → Voxel Entity**
- **Trigger:** Button in `Voxel Selection` panel + `CommandPalette` (`Detach Selection to Voxel Entity`).
- **Behavior:**
  1. Reads `SelectedEntities.voxel_region = Some((min, max))`.
  2. Calls `VoxelVolumeAsset::from_world_region(&world, min, max)` (computing `origin_anchor` at the bottom-center of the region so rotation/grounding feels natural).
  3. Clears the extracted non-empty voxels from static `VoxelWorld` (marking `DirtyChunks` for physics and dirty SVO pages for GPU upload).
  4. Spawns a `VoxelVolumeInstance` entity at the exact matching world `Transform` (`min + origin_anchor`), with `Name("Detached Voxel Entity")` and `Collider` if physics is enabled.
  5. Switches `SelectedEntities` from `voxel_region` to the newly spawned `Entity` so the Transform Gizmo appears immediately with zero visual pop!
  6. Pushes an atomic `UndoAction::DetachToEntity` onto `VoxelUndoStack` (Undo despawns the entity and restores the exact removed world voxels; Redo re-clears and re-spawns).

### **Bake Entity → World SVO**
- **Trigger:** Button in `Selected Transform` / `Voxel Volume` panel + `CommandPalette` (`Bake Entity to World SVO`).
- **Behavior:**
  1. For the selected `VoxelVolumeInstance`, computes its world-space integer AABB `(w_min, w_max)`.
  2. For each integer world voxel cell inside `(w_min..=w_max)`, transforms the cell center by `world_to_local_svo` and samples the local `CompressedSvo` (inverse-mapping avoids holes when baking rotated or scaled entities!).
  3. Writes sampled materials into static `VoxelWorld` (recording previous world voxels for undo), marks `DirtyChunks`, and despawns the `VoxelVolumeInstance` entity.
  4. Pushes an atomic `UndoAction::BakeEntityToWorld` onto `VoxelUndoStack` (Undo restores previous world voxels and re-spawns the entity at its exact `Transform` and `Handle<VoxelVolumeAsset>`).

---

## 2. Asset Browser: Static Stamp vs. Dynamic Entity + Socket Snapping (`apps/level-editor`)

- Add a spawn mode toggle in the Asset Browser panel:
  - **Stamp into World SVO** (existing Task 2.7 behavior — merges into static terrain).
  - **Spawn as Dynamic Entity** (creates/reuses a cached `Handle<VoxelVolumeAsset>` for that `.svo` blueprint and spawns a `VoxelVolumeInstance` at the cursor/focus point — zero duplicate GPU nodes across repeated spawns!).
- **Multi-Part `BlueprintSocket` Snapping (Foundation for Segmented Bone Volumes):**
  - When a `VoxelVolumeInstance` with `sockets` is selected, show its socket list in the Inspector (with 3D socket gizmo markers in `diagram-render`).
  - Provide **"Attach Blueprint to Socket..."** which spawns a child `VoxelVolumeInstance` parented to the selected entity with its local `Transform` aligned to `socket.local_pos` / `socket.local_forward`.
  - Moving or rotating the parent automatically transforms all attached child bone volumes in the GPU TLAS with zero SVO rebuilds.

---

## 3. Dynamic Entities Showcase Preset (`apps/level-editor/src/presets.rs`)

- Add a **"Dynamic Voxel Entities"** scenario preset (or extend the Physics Drop preset) containing:
  - Static SVO floor with a metallic reflective strip and sunlight for shadow/reflection validation.
  - Multiple `VoxelVolumeInstance` props sharing one `VoxelVolumeAsset` at different rotations and `voxel_scale`s (e.g., `1.0` crate, `0.25` tabletop prop) to visually validate CoW sharing, sub-meter scaling, shadows, reflections, and `DepthBridge` occlusion.
  - A 2-part socket-attached rig (e.g., turret base + rotating barrel) demonstrating segmented bone volumes.

---

## 4. Verification (L1, L3, L4)

- **L1 (Unit Tests):**
  1. `detach_and_undo_restores_exact_world_voxels` — detaches a region, verifies world cells are empty and entity has matching voxels & world transform, undoes, verifies exact world restoration.
  2. `bake_rotated_entity_has_no_holes_and_undoes_cleanly` — rotates a `VoxelVolumeInstance` 45° around Y, bakes into `VoxelWorld`, asserts solid interior with zero inverse-mapping holes, undoes cleanly.
  3. `socket_child_inherits_parent_world_transform` — verifies child bone entity world AABB updates when parent rotates.
- **L3 (Agent Browser Test):**
  1. Load Default/Dynamic Entities preset → box-select static voxels → click **Detach to Entity** → drag Translate & Rotate gizmos → capture screenshot confirming real-time shadows and reflections.
  2. Click **Bake to World** → verify entity despawns and voxels remain in static world → click **Undo** → verify entity reappears cleanly.
- **L4 (Human Checkpoint):** User tests Detach/Bake, Blueprint entity spawning, CoW carving, and gizmo feel in the live browser before moving to Task 2.8.
