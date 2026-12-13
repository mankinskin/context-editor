# 1.5 — Phase 1B Deferred Kernel Scope (Just-in-Time for Phases 3 & 4)

> Parent: [Phase 1 Index](./README.md) · [Plan 02 Index](../README.md)

To avoid over-engineering before [Phase 2](../02-level-asset-editor-debugger/README.md) is complete, the following Phase 1 capabilities are **explicitly deferred to Phase 1B** and will be deepened into concrete task plans right before the phase that first requires them.

---

## Deferred Until Phase 3 (`apps/graph-editor`)

1. **`ui-shell::TimelineScrubber` & `VirtualTree`** ([01-ui-shell-and-design-system.md](./01-ui-shell-and-design-system.md)):
   - Play/pause, step forward/back, speed selector, event marker track, keyframe jump.
   - Virtualized tree/list for thousands of DAG vertices.
2. **`ui-shell::ProjectedOverlayLayer`**:
   - Batched 3D-to-2D screen projection for crisp Dioxus node badges, token labels, and unit health bars.
3. **`crates/kernel-replay`** ([03-entity-introspection-and-replay.md](./03-entity-introspection-and-replay.md)):
   - Generic `ReplayEnvelope` / `ReplayController` (`Live`, `Paused`, `Playing`, `Stepping`, `seek`, `diff`) aligned with `graph-replay/v1`.
4. **`diagram-render` Instanced 3D Primitives & Translucent Hulls** ([02-rendering-svdag-and-diagrams.md](./02-rendering-svdag-and-diagrams.md)):
   - Instanced spheres, rounded boxes, and translucent containment volumes for DAG parent-contains-child visualization.

---

## Deferred Until Phase 4 (`apps/strategy-rpg` M0–M6)

1. **`ui-shell::DataTable` & `SplitPane`** (needed for M3 economy ledgers & M0+ tactical HUD).
2. **`CameraRigMode::StrategicZoom`** (continuous transition from tactical birds-eye view to high-altitude map/icon LOD, needed for M0/M6).
3. **View-Shadow / Fog-of-War Mask Pass** in `diagram-render` / `voxel-render` (needed for M1 Teleglitch line-of-sight).
4. **Dense Leaf Bricks (`4³`/`8³`) & Streaming `BrickPool`** in `crates/voxel-svo` + `crates/voxel-render` (needed for M6 large mutable planets).
5. **Segmented Bone Animation Rigs, Analytical Ray Bending, Macro-Cell Fracture & Coarse 1/4-res Beam Pre-Pass** (builds on Phase 2 Task 2.7b's `VoxelVolumeInstance` + GPU Instance TLAS to add socket-driven skeletal animation with rounded SDF joint caps, swaying-tree ray bending, `16³` macro-cell connectivity splitting into dynamic debris, and M6 deep-world beam pre-pass performance).
6. **Headless `wgpu` Compute Readback Tests** (automated GPU pixel/depth assertions without a browser).
7. **N-Dimensional / SVDAG Bridge (`SvdagBuilder` / `ContainmentVolume`)** (long-term convergence once `context-stack`'s dD Hasse/SVDAG research matures).

---

*Back to [Phase 1 Index](./README.md) · [04-phase-1a-task-breakdown.md](./04-phase-1a-task-breakdown.md)*
