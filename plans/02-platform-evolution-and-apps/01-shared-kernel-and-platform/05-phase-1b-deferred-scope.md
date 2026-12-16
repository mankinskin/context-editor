# 1.5 — Phase 1B Deferred Kernel Scope (Just-in-Time for R0–R5 RTS & Phase 3)

> Parent: [Phase 1 Index](./README.md) · [Plan 02 Index](../README.md)

To avoid over-engineering before each feature is needed, the following Phase 1 capabilities are **scheduled just-in-time**. With the active roadmap reprioritized to the Open-World Economic RTS (`apps/econ-rts`, **R0–R5**) + `apps/level-editor` Live Simulation Debugger ahead of Phase 3 (`apps/graph-editor`), RTS-critical kernel items come first.

---

## Completed in Phase 1B

- **Task `1B.8` — Shared Asset Store, `.svob` `AssetLoader` & Reference-Based `.ctxscene` v2** ([07-task-1b8-asset-store-and-ctxscene-v2.md](./07-task-1b8-asset-store-and-ctxscene-v2.md)): Completed and shared across `apps/level-editor` and game apps.

---

## Active Priority: Pulled Forward for Phase 4 (`apps/econ-rts` R0–R5 & `apps/level-editor` Phase 2+)

1. **`crates/sim-core` (Headless Deterministic Simulation Kernel — R0+):**
   - Fixed-tick deterministic lockstep simulation (`SimWorld`, `SimClock` with Day/Night + Year cycle & economic multipliers, seeded RNG, sorted iteration).
   - Declarative data-driven `ThemeRegistry` (RON/JSON first; optional scripting/Rust hooks later), unified `EntityArchetype` (stationary structures + mobile units), physical `ItemStack` economy, custom lightweight ballistic/impulse physics integrator, and flow-field + area-effect spatial grids.
2. **Region-Paged Open-World Terrain & Surface Queries (`crates/voxel-svo` — R0):**
   - Stream a grid of `64³`/`128³` world regions around camera/active zones (plus bounded small-map mode) with configurable per-game voxel scale (`0.25m`–`0.5m` default for `econ-rts`).
   - Fast walkability, surface height, placement-footprint, and ballistic ray/sphere-sweep occupancy queries.
3. **`ui-shell::DataTable`, `ui-shell::SplitPane` & `ui-shell::ProjectedOverlayLayer` (R1–R3):**
   - Tabular economy/stockpile/archetype ledgers (`DataTable`) and batched 3D-to-2D projected overlays for unit health bars, carried-item badges, construction progress, and stockpile labels.
4. **`CameraRigMode::StrategicZoom` (R0/R3/R5):**
   - Smooth, continuous zoom transition between close-up detail inspection and high-altitude strategic map/icon viewports, driving camera-centric calculation & rendering LOD.
5. **Dynamic Day/Night Lighting & Spatial Field Heatmap Compositing (`crates/voxel-render` + `crates/diagram-render` — R0/R3):**
   - Sun vector, sky/ambient tint, and local light-emitter fields driven by `SimClock`; toggleable heatmap/contour overlays for area-effect fields and flow-field reachability.
6. **GPU Compute SIMD Simulation, Direct TLAS Buffer Updates, Dense Leaf Bricks (`4³`/`8³`), Fixed-VRAM LRU Streaming `BrickPool` & World HashDAG (R5):**
   - Hybrid CPU/GPU simulation maximizing GPU SIMD parallelism for multi-mechanic updates (field diffusion, flow-field relaxation, crowd steering, projectile sweeps, direct GPU TLAS transform writes) with camera-centric LOD tiers and smooth transitions.
   - Pre-allocated GPU `BrickPool` with LRU eviction + capped missing-brick queue (`256–1024/frame`) + delta overlay map + symmetry-aware World HashDAG (SSVDAG).
   - Adaptive PID projected-size LOD budget dial + wider secondary-ray bias (`3–6 px`).
7. **Headless `wgpu` Compute Readback Tests (R3/R5):**
   - Automated GPU compute & pixel/depth assertions without a browser.
8. **Optional Later (Post-R5 / Polish):**
   - Segmented bone animation rigs, analytical ray bending, macro-cell Rapier debris fracture, view-shadow fog-of-war pass, and spatialized audio/VFX kernel facade.

---

## Deferred Until Phase 3 Resumes (`apps/graph-editor`)

1. **`ui-shell::TimelineScrubber` & `VirtualTree`** ([01-ui-shell-and-design-system.md](./01-ui-shell-and-design-system.md)):
   - Play/pause, step forward/back, speed selector, event marker track, keyframe jump, and virtualized tree/list for thousands of DAG vertices.
2. **`crates/kernel-replay`** ([03-entity-introspection-and-replay.md](./03-entity-introspection-and-replay.md)):
   - Generic `ReplayEnvelope` / `ReplayController` (`Live`, `Paused`, `Playing`, `Stepping`, `seek`, `diff`) aligned with `graph-replay/v1` (can also host lockstep command-log replay for `sim-core`).
3. **`diagram-render` Instanced 3D Primitives & Translucent Hulls** ([02-rendering-svdag-and-diagrams.md](./02-rendering-svdag-and-diagrams.md)):
   - Instanced spheres, rounded boxes, and translucent containment volumes for DAG parent-contains-child visualization.
4. **N-Dimensional / SVDAG Bridge (`SvdagBuilder` / `ContainmentVolume`)** (long-term convergence once `context-stack`'s dD Hasse/SVDAG research matures).

---

*Back to [Phase 1 Index](./README.md) · [04-phase-1a-task-breakdown.md](./04-phase-1a-task-breakdown.md)*
