# 1.2 — Shared 3D Rendering: SVO/SVDAG, Hybrid Depth & 3D Diagrams

> Parent: [Phase 1 Index](./README.md) · [Plan 02 Index](../README.md) · Execution Split: [Phase 1A Tasks](./04-phase-1a-task-breakdown.md) | [Phase 1B Deferred](./05-phase-1b-deferred-scope.md)

---

## Goal

Extend `crates/voxel-svo` and `crates/voxel-render` so that one cohesive GPU rendering kernel serves:
- **Level & Asset Editor:** real-time voxel/SDF editing, dynamic entities, lighting, and graphics debugging.
- **Context Graph Viewer:** tens of thousands of 3D containment nodes, directed edges, traversal highlights, and eventually induced 3D SVDAG volumes.
- **Strategy RPG Game:** massive destructible voxel worlds, planetary LOD, physical projectiles, view-shadow fog of war, and strategic-zoom tactical overlays.

---

## 1. Voxel SVO → SVDAG & Streaming Evolution (`crates/voxel-svo`, `crates/voxel-render`)

What we already have:
- Parametric 3D octree DDA ray-marcher (`svo_ray_march.wgsl`) outputting directly to `rgba16float` + NDC depth.
- Popcount-packed Block-DAG (`CompressedSvo`) + 4 SDF meshlet primitives + incremental dirty-range uploads + `DepthBridge` into Bevy's `Depth32Float`.

Planned kernel upgrades (ordered by ROI):
1. **Viewport Resolution & Resize Plumbing** (ticket `20670af1`): dynamic render-scale control (e.g., 0.25x pixel-art low-fi mode for Strategy RPG or 1.0x crisp mode for Editor) and clean swapchain resize without buffer realloc panics.
2. **Dense Leaf Bricks (`4³` / `8³`) & Streaming `BrickPool`**: decouple coarse octree/SVDAG topology from dense leaf material bricks so large mutable worlds (Strategy RPG terrain & caves) edit fast without rebuilding the whole Block-DAG.
3. **Multi-Instance / Dynamic Voxel Assets (`VoxelVolumeAsset` + GPU Instance TLAS)**: allow dynamic moving, animated, and destructible entities (ships, vehicles, characters, editable blueprints) to be rendered as transformed local SVO/SVDAG instances in the **same single compute ray-march pass** as the static world SVO, with unified primary, shadow, and reflection rays.
4. **Coarse Beam Pre-Pass (1/4-res)** & **Headless `wgpu` Compute Readback Tests**: accelerate primary rays on deep worlds and add automated GPU pixel/depth assertions.
5. **N-Dimensional / SVDAG Bridge (Long-Term Convergence with `context-stack`)**: expose a clean `SvdagBuilder` / `ContainmentVolume` trait in `voxel-svo` so that when `context-stack`'s dD Hasse/SVDAG research matures, induced 3D DAGs can compile directly into `CompressedSvo` GPU buffers for zero-copy rendering.

### 1.1 Unified Dynamic Voxel Entities (`VoxelVolumeAsset`, GPU Instance TLAS & Segmented Bone Volumes)

> Informed by [DEFORMABLE_SVO_ENTITIES.md](../../../research/DEFORMABLE_SVO_ENTITIES.md).

**Design rule — no per-frame revoxelization:** Dynamic entities are **never** rasterized/revoxelized into the static global `VoxelWorld` SVO each frame (which would stall dirty-chunk rebuilds, break sub-voxel rotation, and destroy material/damage continuity). Instead, static terrain stays in `VoxelWorld`, while movable, animated, and destructible objects live as **transformed local SVO instances** traced in the same `svo_ray_march.wgsl` compute pass:

1. **Data Model (`crates/voxel-svo`):**
   - `VoxelVolumeAsset` (Bevy `Asset`, backed by `.svo` `AssetBlueprint`): stores an immutable rest-pose `CompressedSvo` (exact same 8-byte `OctreeNode` popcount-packed Block-DAG layout), local AABB, `origin_anchor`, `material_palette`, and `sockets: Vec<BlueprintSocket>`.
   - **Copy-on-Write (CoW) mutability:** Multiple entities share one `Handle<VoxelVolumeAsset>` and one GPU node range at zero extra memory. The first voxel edit (`Paint`/`Carve`/damage) on a specific entity forks a mutable `VoxelWorld` / `CompressedSvo` clone for that entity's handle and uploads only its newly allocated GPU slice.
   - `VoxelVolumeInstance` (Bevy `Component`): `{ asset: Handle<VoxelVolumeAsset>, material_tint, flags, bend_params }` paired with standard Bevy `GlobalTransform` (and optional Rapier `RigidBody` / `Collider` + `PickBounds`).
2. **Single-Pass GPU Pipeline (`crates/voxel-render`):**
   - Add 3 read-only storage buffers to `svo_ray_march.wgsl` `group(0)` (bringing total storage buffers from 3 to **6 ≤ 8**, safely inside WebGPU's guaranteed `maxStorageBuffersPerShaderStage = 8` minimum):
     - `@binding(6) instance_nodes: array<vec2u>` — slab-allocated pool of local `CompressedSvo` node arrays (shared by all instances pointing to the same `VoxelVolumeAsset`).
     - `@binding(7) instances: array<GpuVoxelInstance>` — per-instance `world_to_local: mat4x4f`, `local_to_world_normal: mat3x3f`, `node_base: u32`, `max_depth: u32`, `local_size: f32`, `flags: u32`, `bend_params: vec4f`.
     - `@binding(8) tlas_nodes: array<TlasNode>` — flat CPU-built LBVH/SAH BVH over active instance world AABBs (rebuilt/refit each frame in `< 0.2 ms` for hundreds–thousands of instances).
   - Factor `traverse_svo` in `svo_ray_march.wgsl` to support traversing either the global paged `octree` or a local `instance_nodes[node_base..]` slab.
   - For every **primary ray**, **shadow ray** (`svo_trace_occlusion`), and **metallic reflection ray**: trace the static `VoxelWorld` SVO first to obtain `t_hit`, then traverse `tlas_nodes` with `t_max = t_hit`; for each candidate leaf instance, transform `(ro, rd)` by `world_to_local` and run local SVO DDA. The closest hit wins and feeds the exact same PBR lighting + `depth_buffer` (`DepthBridge`) output.
3. **Animation, Organic Sway & Destruction (Phased):**
   - **Segmented Bone Volumes (primary animation model):** Characters, mechs, turrets, and vehicles are hierarchies of rigid `VoxelVolumeInstance` bone parts snapped together via `BlueprintSocket` transforms (e.g., torso, head, upper/lower arms & legs, turret barrel). Overlapping rounded-cap SDF joint spheres/capsules prevent cracks at bends. Every limb stays 100% ray-traced, editable, and shadow-casting with zero per-frame SVO rebuilds.
   - **Analytical Ray Bending (optional per-instance flag):** Swaying trees, grass clusters, and banners apply a cheap quadratic/sinusoidal world-to-local ray bend during local traversal without mutating their SVO.
   - **Destruction & Severing:** Carving/projectile damage mutates the CoW `VoxelVolumeAsset`. A coarse `16³` macro-cell BFS connectivity check detects disconnected voxel islands and splits them into newly spawned dynamic `VoxelVolumeInstance` + Rapier `RigidBody` debris entities.
4. **Seamless Editor Bridge (`crates/editor-tools`, `apps/level-editor`):**
   - Unified `resolve_pick` tests both static `VoxelWorld` and `VoxelVolumeInstance` entities (ray-transformed into local SVO space for exact voxel hits, not just bounding-box approximations).
   - `Paint`/`Carve` tools automatically route to the hit `VoxelVolumeInstance` (triggering CoW fork) or static `VoxelWorld`.
   - **Detach Selection → Voxel Entity:** extracts `SelectedEntities.voxel_region` out of static `VoxelWorld` into a new `VoxelVolumeInstance` entity at the same world position (undoable).
   - **Bake Entity → World SVO:** rasterizes a `VoxelVolumeInstance`'s voxels back into static `VoxelWorld` and despawns the entity (undoable).

---

## 2. Shared 3D Diagram & Tactical Overlay Rendering

Currently `editor-tools` has `WireframeOverlayRenderPlugin` (depth-tested line segments after `DepthBridge`). All three apps need richer 3D diagram drawing:

- **Promote & generalize into a shared `diagram-render` module/crate** (depending on `voxel-render::VoxelRenderLabel::DepthBridge`):
  - **Instanced 3D Primitives:** spheres, capsules, rounded boxes, translucent containment hulls (for DAG parent-contains-child volumes, selection bounds, and unit ranges).
  - **Batched Thick/Antialiased Lines & Arrows:** directed edges (Graph Viewer), ballistic projectile trajectories (Strategy RPG), supply-chain flow arrows (Strategy RPG), transform gizmos & wireframe bounds (Level Editor).
  - **Depth-Tested & X-Ray Passes:** support both world-occluded lines (respecting `DepthBridge`) and always-on-top HUD/gizmo lines.
  - **View-Shadow / Fog-of-War Mask Hook:** optional 2D/3D visibility mask pass for top-down Teleglitch-style line-of-sight shadow casting in the Strategy RPG.

---

## 3. Shared Multi-Mode Camera Rig

Consolidate camera controllers (currently split between `editor-tools::character`, `svo-demo`'s `OrbitRig`, `graph-editor`'s `OrbitCamera`, and `strategy-rpg`'s `cam_yaw`) into one reusable camera rig supporting:
- **First-Person / Character Mode** (kinematic collider + gravity/jump)
- **Free-Fly Editor Mode** (WASD + mouse look + speed wheel)
- **Orbit / Focus Mode** (pan, zoom, orbit around target, smooth focus-on-selection — ticket `bf84b044`)
- **Orthographic / Perspective Toggle** (ticket `bf84b044`)
- **Strategic Zoom Mode** (continuous transition from close-up tactical/birds-eye view to high-altitude planetary/map overview with LOD icon transitions)
