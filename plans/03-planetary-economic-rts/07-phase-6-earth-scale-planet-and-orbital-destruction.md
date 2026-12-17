# Phase 6 (`P6`) — Earth-Scale Planetary Topology, Cube-Sphere Streaming & Orbital Destruction

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Unlock the full **Earth-scale (`R ≈ 6,371 km`) destructible voxel planet**—enabling seamless zoom from 3rd-person protagonist level (`0.25m–0.5m` surface detail) all the way into orbital space, dropping an asteroid to carve a giant planetary crater, and zooming back down to the opposite hemisphere with remaining citizens, wildlife, and opposite local daylight/seasons.

---

## Deliverables

### 1. Planetary Topology & Floating-Origin Rendering (`crates/world-geo`, `crates/sim-core`, `crates/camera-rig`, `crates/voxel-render`)
- **Active `CubeSpherePlanet` Topology (`crates/world-geo`):** 6 pole-free quadtree faces (`R ≈ 6,371 km` default, configurable) driving `SurfaceFrame` normals, local gravity `-normal_up`, and per-hemisphere `SimClock::multipliers_at(normal)` daylight/seasons—shared acyclically by `crates/voxel-svo` (`BrickPool` / `TerrainEditOp` BVH) and `crates/sim-core`.
- **Camera-Relative Floating-Origin GPU Pipeline:** Subtract `camera_world_pos` in `i64`/`f64` before GPU upload so ray-marching and instanced transforms always run in high-precision camera-local `f32` space.
- **Logarithmic `CameraRigMode::PlanetaryZoom`:** Exponential altitude scaling from `1m` surface detail to `50,000+ km` orbit with Reverse-Z infinite projection (zero Z-fighting).

### 2. Fixed-VRAM LRU `BrickPool`, World HashDAG & `TerrainEditOp` BVH (`crates/voxel-svo`, `crates/voxel-render`)
- **WebGPU-Safe Fixed-VRAM `BrickPool` (`64–96 MB`):** Strictly under WebGPU's `128 MB` `maxStorageBufferBindingSize` minimum; holds coarse orbital bricks and fine `0.25m–0.5m` camera-local bricks simultaneously via LRU eviction + capped missing-brick upload queue (`256–1024/frame`).
- **World HashDAG (SSVDAG) + `TerrainEditOp` Spatial BVH:** Procedural base planet + compact `TerrainEditOp` BVH + fine sparse `8³` delta bricks evaluated lazily at the requested brick LOD, with adaptive PID pixel-cone LOD termination.
- **Orbital-Scale `CraterImpact`:** Dropping a giant asteroid from space appends one parametric `CraterImpact` op (~64 bytes), immediately destroys/impulses entities in overlapping `SectorId`s across the blast radius, invalidates resident bricks, renders the giant crater from orbit, and streams pre-carved `0.25m` bricks whenever the player zooms into the crater rim.

### 3. Verification & `apps/level-editor`
- **Canonical Scenario `09_planetary_orbital_impact`:** Opposite hemispheres (day vs. night), surface battle with local craters → zoom to orbit → giant asteroid impact → zoom to opposite hemisphere → verify remaining units, unaffected local economy, and bit-identical replay hash.
- **`apps/level-editor`:** Orbital camera bookmarks (North/South/Antipodal), hemisphere daylight/season visualizer, and `BrickPool` residency / `TerrainEditOp` BVH inspector in the Graphics Debugger HUD.
