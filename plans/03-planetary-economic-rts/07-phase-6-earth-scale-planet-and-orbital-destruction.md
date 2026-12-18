# Phase 6 (`P6`) — Earth-Scale Planetary Topology, Cube-Sphere Streaming & Orbital Destruction

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Remove the bounded valley walls—first via an **interim infinite `FlatPlane` with rolling floating origin, octree node reclamation, lazy per-sector ecology, and far-horizon terrain LOD**, and then by unlocking the full **Earth-scale (`R ≈ 6,371 km`) destructible `CubeSpherePlanet`**—enabling seamless zoom from 3rd-person protagonist level (`0.25m–0.5m` surface detail) all the way into orbital space, dropping an asteroid to carve a giant planetary crater, and zooming back down to the opposite hemisphere with remaining citizens, wildlife, and opposite local daylight/seasons.

---

## Deliverables

### 1. Interim Infinite `FlatPlane` & Far-Horizon LOD (Prerequisite Milestone Before `CubeSpherePlanet`)
- **Problem Anchor:** `apps/econ-rts` currently allocates a static `VoxelWorld::new(8)` (`256³` voxels = `128 m` cube at `0.5 m`) with fixed `svo_origin (128, 4, 128)` and fixed `FloatingOrigin = WorldPos::ZERO`, causing `RegionPager::fill_column_geology` to silently drop voxels outside `±64 m`; `RegionPager` eviction calls `VoxelWorld::remove_voxel`, which zeroes color without reclaiming octree nodes (a real memory leak once the origin rolls); `populate_valley_ecology(&terrain, 48)` eagerly spawns flora/minerals/scatter only within `±48 m` while `SimRng::sector_rng` is unused; `OpenWorld { region_size: 32, active_radius_regions: 2 }` renders only `5×5` regions (`≈40 m` radius) with `LodParams.far_distance` / `SvoLodPlugin` unwired; and `ProceduralGeology` maps each face to a `4096 m` placeholder around one valley.
- **Rolling Floating Origin & Octree Node Reclamation:** Roll `FloatingOrigin` in deterministic `SectorId` quanta as the player/camera moves; upgrade `RegionPager` ring recycling with true **octree node reclamation** (fixing the `VoxelWorld::remove_voxel` leak so resident SVO/brick memory stays strictly bounded).
- **Lazy Deterministic Per-Sector Ecology & Extended `ProceduralGeology`:** Replace eager `populate_valley_ecology(..., 48)` with lazy deterministic per-sector spawning seeded via `SimRng::sector_rng`, and extend `ProceduralGeology` continuously beyond the `4096 m` single-valley placeholder.
- **Coarse Far-Horizon Terrain LOD:** Wire `LodParams.far_distance` / `SvoLodPlugin` with coarse distant terrain LOD rings so distant mountain tops, ridges, and landmarks remain visible across the horizon while `P4`'s weather-independent aerial distance fog smoothly fades geometry to full sky opacity at the far cutoff. *(Exact view-distance target and LOD ring radii remain **TBD** and will be locked at `P6` Stage 1; `>= 800 m` is recorded as the candidate horizon target from the Gate A prompt.)*
- **Acceptance Gate (Interim Infinite `FlatPlane`):** Traverse `>= 100` contiguous sectors along a continuous path without hitting a bounded-map stop/edge, without any visible streaming seam, and without resident SVO/octree or `BrickPool` memory growing beyond the fixed `BrickPool` budget (`64–96 MB`); under clear skies, verify a distant ridge remains visible **before** the aerial-fog cutoff (horizon target TBD; candidate `>= 800 m`) while distant geometry fades cleanly to full sky opacity with zero exposed terrain border.

### 2. Planetary Topology & Floating-Origin Rendering (`crates/world-geo`, `crates/sim-core`, `crates/camera-rig`, `crates/voxel-render`)
- **Active `CubeSpherePlanet` Topology (`crates/world-geo`):** 6 pole-free quadtree faces (`R ≈ 6,371 km` default, configurable) driving `SurfaceFrame` normals, local gravity `-normal_up`, and per-hemisphere `SimClock::multipliers_at(normal)` daylight/seasons—shared acyclically by `crates/voxel-svo` (`BrickPool` / `TerrainEditOp` BVH) and `crates/sim-core`.
- **Camera-Relative Floating-Origin GPU Pipeline:** Subtract `camera_world_pos` in `i64`/`f64` before GPU upload so ray-marching and instanced transforms always run in high-precision camera-local `f32` space.
- **Logarithmic `CameraRigMode::PlanetaryZoom`:** Exponential altitude scaling from `1m` surface detail to `50,000+ km` orbit with Reverse-Z infinite projection (zero Z-fighting).

### 3. Fixed-VRAM LRU `BrickPool`, World HashDAG & `TerrainEditOp` BVH (`crates/voxel-svo`, `crates/voxel-render`)
- **WebGPU-Safe Fixed-VRAM `BrickPool` (`64–96 MB`):** Strictly under WebGPU's `128 MB` `maxStorageBufferBindingSize` minimum; holds coarse orbital bricks and fine `0.25m–0.5m` camera-local bricks simultaneously via LRU eviction + capped missing-brick upload queue (`256–1024/frame`).
- **World HashDAG (SSVDAG) + `TerrainEditOp` Spatial BVH:** Procedural base planet + compact `TerrainEditOp` BVH + fine sparse `8³` delta bricks evaluated lazily at the requested brick LOD, with adaptive PID pixel-cone LOD termination.
- **Orbital-Scale `CraterImpact`:** Dropping a giant asteroid from space appends one parametric `CraterImpact` op (~64 bytes), immediately destroys/impulses entities in overlapping `SectorId`s across the blast radius, invalidates resident bricks, renders the giant crater from orbit, and streams pre-carved `0.25m` bricks whenever the player zooms into the crater rim.

### 4. Verification & `apps/level-editor`
- **Canonical Scenario `09_planetary_orbital_impact`:** Opposite hemispheres (day vs. night), surface battle with local craters → zoom to orbit → giant asteroid impact → zoom to opposite hemisphere → verify remaining units, unaffected local economy, and bit-identical replay hash.
- **`apps/level-editor`:** Orbital camera bookmarks (North/South/Antipodal), hemisphere daylight/season visualizer, and `BrickPool` residency / `TerrainEditOp` BVH inspector in the Graphics Debugger HUD.
