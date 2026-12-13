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
4. **Dense Leaf Bricks (`4³`/`8³`), Fixed-VRAM LRU Streaming `BrickPool` & World HashDAG** in `crates/voxel-svo` + `crates/voxel-render` (needed for M6 large mutable planets & high-detail cities):
   - Pre-allocated GPU brick pool with LRU eviction + capped GPU missing-brick request queue (`256–1024/frame`) + delta overlay map for edited bricks.
   - Symmetry-aware World HashDAG (SSVDAG) with decoupled structural occupancy vs. material attribute array and 3–4 frame deferred ring-buffer GC.
5. **Screen-Space Projected-Size LOD Budget & Secondary-Ray Bias** in `crates/voxel-render`:
   - Adaptive PID frustum budget dial (GPU atomic visited-leaf counter nudging `lod_pixel_threshold` smoothly), conservative parent coverage filtering for thin props, and wider cone/pixel thresholds (`3–6 px`) on shadow/reflection/GI rays.
6. **Segmented Bone Animation Rigs, Analytical Ray Bending, Macro-Cell Fracture & Batched Destruction** (builds on Phase 2 [Task 2.7b](../02-level-asset-editor-debugger/task-2-7b/README.md)'s `VoxelVolumeInstance` + GPU Instance TLAS):
   - Socket-driven skeletal animation with overlapping rounded SDF joint caps and swaying-tree analytical ray bending.
   - `16³` macro-cell connectivity splitting into dynamic debris, per-frame edit budgets with coarse blast-sphere octant collapse, and a `200–500` active rigid-body debris cap (tiny splinters → GPU particles).
   - Coarse 1/4-res beam pre-pass for M6 deep-world primary ray acceleration.
7. **Audio & Lightweight VFX/Particle Kernel Contract** (needed for M1 personal roguelike shooter combat feel):
   - Spatialized/2D sound-effect playback and lightweight ballistic muzzle/impact/splinter particle + decal emitters behind a Web + Native compatible kernel facade (no blocking audio stalls on WASM autoplay unlock).
8. **Task `1B.8` — Shared Asset Store, `.svob` `AssetLoader` & Reference-Based `.ctxscene` v2** ([07-task-1b8-asset-store-and-ctxscene-v2.md](./07-task-1b8-asset-store-and-ctxscene-v2.md), shared by `apps/level-editor` and `apps/strategy-rpg` M1+):
   - Upgrade `SceneManifest` (`.ctxscene`) to v2 referencing external `.svob` URIs (`SceneAssetRef`) instead of embedding duplicate blueprint blobs, with strict missing-asset load validation and CoW-dirty asset save handling.
   - Add a Bevy `.svob` `AssetLoader`, unified `StorageBackend` (`std::fs` on Native; Trunk-served `assets/` + OPFS/IndexedDB + download/upload on `wasm32`), standalone `.svob` Asset Browser save/load, retirement of user-facing `.svo`, and migration of hardcoded procedural assets/presets into a shared workspace `assets/` directory.
9. **Headless `wgpu` Compute Readback Tests** (automated GPU pixel/depth assertions without a browser).
10. **N-Dimensional / SVDAG Bridge (`SvdagBuilder` / `ContainmentVolume`)** (long-term convergence once `context-stack`'s dD Hasse/SVDAG research matures).

---

*Back to [Phase 1 Index](./README.md) · [04-phase-1a-task-breakdown.md](./04-phase-1a-task-breakdown.md)*
