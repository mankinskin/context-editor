# 1.5 — Phase 1B Deferred Kernel Scope (Just-in-Time for R0–R5 RTS & Phase 3)

> Parent: [Phase 1 Index](./README.md) · [Plan 02 Index](../README.md)

To avoid over-engineering before each feature is needed, the following Phase 1 capabilities are **scheduled just-in-time**. With the active roadmap reprioritized to the Open-World Economic RTS (`apps/econ-rts`, **R0–R5**) + `apps/level-editor` Live Simulation Debugger ahead of Phase 3 (`apps/graph-editor`), RTS-critical kernel items come first.

---

## Completed in Phase 1B

- **Task `1B.8` — Shared Asset Store, `.svob` `AssetLoader` & Reference-Based `.ctxscene` v2** ([07-task-1b8-asset-store-and-ctxscene-v2.md](./07-task-1b8-asset-store-and-ctxscene-v2.md)): Completed and shared across `apps/level-editor` and game apps.

---

## Active Priority: Pulled Forward for Phase 4 (`apps/econ-rts` R0–R6 & `apps/level-editor` Phase 2+)

1. **`crates/sim-core` (Headless Deterministic Simulation Kernel — R0 / R0.5+):**
   - Fixed-tick deterministic lockstep simulation (`SimWorld`, `i64` fixed-point `WorldPos`, `SurfaceTopology`/`SurfaceFrame` for `FlatPlane` + `CubeSpherePlanet`, `SectorId` + spatial hash, `TerrainEditOp` log, local planetary `SimClock::multipliers_at(normal)`, seeded RNG, sorted iteration).
   - Declarative data-driven `ThemeRegistry` (RON/JSON first; optional scripting/Rust hooks later), unified `EntityArchetype` (stationary structures + mobile units), physical `ItemStack` economy, custom lightweight ballistic/impulse physics integrator, and 2-level flow-field + area-effect spatial grids.
2. **Layered Destructible Open-World & Planetary Terrain (`crates/voxel-svo` — R0 / R0.5 / R5):**
   - Region-paged procedural terrain (`0.25m–0.5m` configurable voxel scale) + layered `Base + TerrainEditOp + Fine Delta` evaluation supporting both surface craters and orbital-scale asteroid impacts.
   - Fast walkability, `SurfaceFrame`, placement-footprint, and ballistic ray/sphere-sweep occupancy queries.
3. **`ui-shell::DataTable`, `ui-shell::SplitPane` & `ui-shell::ProjectedOverlayLayer` (R1–R3):**
   - Tabular economy/stockpile/archetype ledgers (`DataTable`) and batched 3D-to-2D projected overlays for unit health bars, carried-item badges, construction progress, and stockpile labels.
4. **`CameraRigMode::PlanetaryZoom` & Camera-Relative Floating Origin (R0.5 / R3 / R5):**
   - Logarithmic altitude zoom from `1m` surface detail to orbital space with Reverse-Z infinite projection and camera-relative `f32` GPU offsets (zero `f32` precision loss across an Earth-sized planet).
5. **Dynamic Planetary Day/Night Lighting & Spatial Field Heatmap Compositing (`crates/voxel-render` + `crates/diagram-render` — R0/R3/R5):**
   - Sun vector, hemisphere daylight/ambient tint, and local light-emitter fields driven by `SimClock`; toggleable heatmap/contour overlays for area-effect fields and flow-field reachability.
6. **Fixed-VRAM LRU Streaming `BrickPool` (`64–96 MB`), World HashDAG & Fixed-Point GPU Compute SIMD (R5–R6):**
   - Pre-allocated GPU `BrickPool` strictly under WebGPU's `128 MB` storage-buffer limit with LRU eviction + capped missing-brick queue (`256–1024/frame`) + `TerrainEditOp` BVH + fine delta bricks + World HashDAG (SSVDAG) + adaptive PID pixel-cone LOD.
   - Fixed-point integer GPU compute SIMD passes (bit-exact across GPU vendors, no blocking `20 Hz` CPU↔GPU readbacks) for flow-field relaxation and spatial diffusion, paired with frustum-culled near-camera TLAS budgets (`16k–65k`) and mid/orbital impostors for 3-tier `100k–1M+` unit scale.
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
