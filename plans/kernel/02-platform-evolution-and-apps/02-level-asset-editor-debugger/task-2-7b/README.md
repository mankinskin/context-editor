# Task 2.7b — Dynamic `VoxelVolumeInstance` Entities, GPU Instance TLAS & Detach/Bake Workflow

> Parent: [Phase 2 Execution Tasks](../03-execution-tasks-and-blueprint-spec.md) · [Phase 2 Index](../README.md) · [1.2 Shared 3D Rendering](../../01-shared-kernel-and-platform/02-rendering-svdag-and-diagrams.md)
>
> Research basis: [DEFORMABLE_SVO_ENTITIES.md](../../../../../research/DEFORMABLE_SVO_ENTITIES.md)

---

## Why This Task Is Split Into 4 Steps

Task 2.7b introduces the **transform-invariant local-volume half** of our hybrid voxel rendering architecture (pairing a static world SVO/HashDAG with instanced local SVO volumes in a single-pass GPU TLAS). It spans four distinct layers — data/physics (`crates/voxel-svo`), GPU slab allocation + BVH + WGSL compute (`crates/voxel-render`), picking/editing/gizmos (`crates/editor-tools`), and Detach/Bake + Asset Browser workflows (`apps/level-editor`) — so splitting it into four independently testable vertical steps keeps each commit verifiable, reviewable, and free of cross-layer regressions.

---

## Architectural Invariants

1. **Rest-Pose Storage Only (Zero Per-Frame Revoxelization):** Dynamic entities never rasterize into the static global `VoxelWorld` each frame. Edits mutate the entity's local rest-pose volume; transforms, animation, and physics only change how rays and forces map into local space.
2. **Transform-Invariant Deduplication (CoW):** Identical props, furniture, vehicles, and segmented character limbs share one `Handle<VoxelVolumeAsset>` and one GPU slab range in `InstanceNodePool` regardless of world position, rotation, or scale (`voxel_scale` supports sub-meter/1 cm props without bloating world SVO depth). The first edit forks only that instance's asset.
3. **Single-Pass WebGPU Budget (`6 ≤ 8` Storage Buffers):** `svo_ray_march.wgsl` `group(0)` currently uses 3 storage buffers (`@binding(0) octree`, `@binding(3) depth_buffer`, `@binding(5) page_table`). Adding `@binding(6) instance_nodes`, `@binding(7) instances`, and `@binding(8) tlas_nodes` totals **6 storage buffers**, staying within WebGPU's guaranteed `maxStorageBuffersPerShaderStage = 8` minimum.
4. **Deferred Slot Reclamation (Zero GPU Read Races / GC Stalls):** Freed `InstanceNodePool` slabs are placed in a 3–4 frame ring buffer before reuse so in-flight GPU frames never read overwritten node data.
5. **Coarse Macro-Cell Physics Colliders:** Dynamic entity colliders are greedy-merged compound AABBs (never per-voxel triangle meshes or 1 cm unit boxes), rebuilt only when an instance's `VoxelVolumeAsset` revision increments.
6. **Forward-Compatible Hooks:** `GpuVoxelInstance` reserves `flags` and `bend_params` for Phase 1B/Phase 4 analytical ray bending (swaying trees) and secondary-ray LOD bias without changing the WGSL struct layout later.

---

## Sub-Task Sequence & Dependencies

| Step | Document | Crates | Core Deliverable |
|---|---|---|---|
| **2.7b.1** | [01-task-2-7b-1-volume-asset-and-cow.md](./01-task-2-7b-1-volume-asset-and-cow.md) | `voxel-svo` | `VoxelVolumeAsset`, `VoxelVolumeInstance`, CoW fork-on-edit, `AssetBlueprint` conversion, CPU local-space raycast, coarse greedy Rapier compound collider |
| **2.7b.2** | [02-task-2-7b-2-gpu-instance-pool-and-tlas.md](./02-task-2-7b-2-gpu-instance-pool-and-tlas.md) | `voxel-render` | `InstanceNodePool` slab allocator with deferred ring-buffer GC, `GpuVoxelInstance`, CPU flat BVH `TlasNode`, single-pass `traverse_svo_local` + `traverse_tlas` / `tlas_trace_occlusion` in `svo_ray_march.wgsl` |
| **2.7b.3** | [03-task-2-7b-3-picking-cow-editing-and-gizmo.md](./03-task-2-7b-3-picking-cow-editing-and-gizmo.md) | `editor-tools`, `level-editor` | Unified `resolve_pick` (world SVO + local instance SVO + ECS), CoW `Paint`/`Carve`/SDF brush routing with undo, continuous `TransformGizmoPlugin` + `Inspectable` panel integration |
| **2.7b.4** | [04-task-2-7b-4-detach-bake-and-blueprint-spawning.md](./04-task-2-7b-4-detach-bake-and-blueprint-spawning.md) | `editor-tools`, `level-editor` | Undoable **Detach Selection → Voxel Entity** & **Bake Entity → World SVO**, Asset Browser **Stamp vs. Spawn Entity** (+ `BlueprintSocket` child snapping), Dynamic Entities showcase/regression preset |

```text
2.7b.1 (voxel-svo: Asset, Instance, CoW, CPU Raycast, Physics)
   │
   ▼
2.7b.2 (voxel-render: InstanceNodePool, TLAS BVH, WGSL Single-Pass)
   │
   ▼
2.7b.3 (editor-tools + level-editor: Picking, CoW Editing, Gizmo, Inspector)
   │
   ▼
2.7b.4 (editor-tools + level-editor: Detach/Bake, Blueprint Spawning, Socket Rigs, Preset)
```

---

## End-to-End Sign-Off Criteria (After 2.7b.4)

- **L1:** All targeted unit tests pass (`cargo test -p voxel-svo --features rapier`, `cargo test -p voxel-render --features voxel-svo/rapier`, `cargo test -p editor-tools --features voxel-svo/rapier`, `cargo check --workspace --target wasm32-unknown-unknown`).
- **L2 (Living Specs & Behavioral E2E):** Update `.workflow-tools/spec/` entries (`voxel-svo`, `voxel-render`, `editor-tools`, `level-editor`) with `VoxelVolumeInstance`/TLAS/Detach-Bake contracts, and add behavioral E2E tests in `apps/level-editor/e2e/verify-behavioral.mjs` covering Detach → Gizmo Transform → CoW Carve → Bake → Undo.
- **L3 (Agent Browser Test):** Box-select static voxels → **Detach to Entity** → move, rotate, and scale smoothly with the Transform Gizmo → verify real-time ray-traced shadows, metallic reflections, and `DepthBridge` occlusion against static terrain → carve a hole into one of two shared-asset instances and verify CoW isolation → **Bake to World** and verify Undo reverts cleanly.
- **L4 (Human Checkpoint):** Interactive verification in `apps/level-editor` on Web (and Native) before proceeding to Task 2.7c (Multi-App Kernel Adoption) and Task 2.8.
