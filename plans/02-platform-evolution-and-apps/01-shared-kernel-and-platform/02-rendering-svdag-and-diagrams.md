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
3. **Multi-Instance / Dynamic Voxel Assets**: allow dynamic moving entities (ships, vehicles, creatures, editable blueprints) to be rendered as transformed local SVO/SVDAG instances alongside the static world SVO, or hybrid PBR meshes composited via `DepthBridge`.
4. **Coarse Beam Pre-Pass (1/4-res)** & **Headless `wgpu` Compute Readback Tests**: accelerate primary rays on deep worlds and add automated GPU pixel/depth assertions.
5. **N-Dimensional / SVDAG Bridge (Long-Term Convergence with `context-stack`)**: expose a clean `SvdagBuilder` / `ContainmentVolume` trait in `voxel-svo` so that when `context-stack`'s dD Hasse/SVDAG research matures, induced 3D DAGs can compile directly into `CompressedSvo` GPU buffers for zero-copy rendering.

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
