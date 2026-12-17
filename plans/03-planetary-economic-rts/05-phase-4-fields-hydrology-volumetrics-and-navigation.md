# Phase 4 (`P4`) — Spatial Fields, Shallow-Water Hydrology, Volumetric Atmosphere & 2-Level Navigation

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Unify large-scale unit navigation, logistics reachability, **dynamic shallow-water physics**, dissipating environmental/aura fields (light, heat, sound, wind-borne scent), and **volumetric natural rendering** (fog, rain, wind-sway flora, water physics & sun/water caustics) on a **2-level hierarchical grid** that scales cleanly to Earth-sized worlds without ever allocating a planet-wide fine grid.

---

## Deliverables

### 1. `crates/sim-core`
- **Dissipating Spatial Area-Effect & Weather Fields (`EmitterSpec`, `P2 → P4` Field Bridge):**
  - Pooled `64×64` local fixed-point field tiles for active sectors supporting light, hearth heat, sound, morale/power, and wind-advected scent propagation with distance decay and terrain/structure occlusion—plugging seamlessly into the same `FieldQuery` trait backed by analytic wind-cone/radial queries in `P2`.
  - Coarse `world_geo::SectorWeather` state (`wind_dir_bam`, `wind_speed_q8`, `precipitation_q8`, `fog_density_q8`, `ambient_temp_c_q8`) driving gameplay modifiers (night/cold productivity & warmth mitigation inside torch/hearth radius, wind power, mud movement cost, fog sight reduction, downwind wildlife scent detection).
- **Pooled `64×64` Shallow-Water Hydrology Tiles:**
  - Deterministic fixed-point shallow-water height/flux relaxation on active sectors where craters, dug irrigation canals, or dam breaches alter terrain near `water_surface_y` (using `16×16`+halo sub-tiling on GPU to stay strictly within WebGPU's `16 KB` `maxComputeWorkgroupStorageSize` and `8` storage-buffer/stage minimums).
  - Drives soil moisture irrigation around waterways, wading/boat buoyancy & flow forces, waterwheel power output, and dynamic aquatic (`River Fish`) habitat connectivity.
- **2-Level Hierarchical Flow-Field Navigation & Reachability:**
  - **Global Coarse Sector Graph:** Every `SectorId` tracks land/water neighbor traversability costs; wall placement, canals, or `TerrainEditOp` craters dirty only overlapping sector edges.
  - **Local Pooled Fine Flow Fields:** Active Tier 0 sectors lease `64×64` Dijkstra/Eikonal integration grids from the **Tile Pool** per destination category (food, water, stockpile, workplace, rally point), exposing exact reachability travel-cost metrics.
- **Canonical Scenarios:** `03_logistics_and_reachability` and `07_day_night_fields`.

### 2. Shared Kernel & Apps (`crates/voxel-render`, `crates/camera-rig`, `crates/diagram-render`)
- **Analytical `SvoRayMarch` Groundcover + Dedicated `VolumetricAndWaterPass` (`crates/voxel-render`):**
  - Shade grass/groundcover analytically inside `SvoRayMarch` from `soil_fertility_q8` / `moisture_q8` / `trample_wear_q8`, reserving TLAS instance slots (`16k–65k`) for trees, shrubs, fauna, units, and structures (`VOLUME_FLAG_ENABLE_RAY_BEND` analytical height ray-bending wind sway + `INST_FLAG_GHOST` / `INST_FLAG_HIGHLIGHT`).
  - Dedicated **`VolumetricAndWaterPass`** implementing animated water surface normals & depth absorption/refraction, **projected sun & underwater water caustics**, ray-marched height/valley fog, sun-shaft god-rays, wind-driven rain/snow streaks, and GPU-billboarded insect swarms—staying strictly within WebGPU's 8 storage-buffer/stage & `16 KB` workgroup limits via `16×16`+halo sub-tiling.
- **Strategic Zoom & Overlays:** Initial `CameraRigMode::StrategicZoom` smooth altitude transition + toggleable field heatmap, wind/water vector, and reachability contour compositing.
- **`apps/level-editor` (Live Sim Debugger):** Live area-effect heatmap, shallow-water depth/flow, weather/wind scrubber, volumetric/caustics render toggles, and dynamic wall/canal/crater breach testing.
