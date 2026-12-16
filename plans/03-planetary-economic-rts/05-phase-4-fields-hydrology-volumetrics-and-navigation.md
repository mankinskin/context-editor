# Phase 4 (`P4`) — Spatial Fields, Shallow-Water Hydrology, Volumetric Atmosphere & 2-Level Navigation

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Unify large-scale unit navigation, logistics reachability, **dynamic shallow-water physics**, dissipating environmental/aura fields (light, heat, sound, wind-borne scent), and **volumetric natural rendering** (fog, rain, wind-sway flora, water physics & sun/water caustics) on a **2-level hierarchical grid** that scales cleanly to Earth-sized worlds without ever allocating a planet-wide fine grid.

---

## Deliverables

### 1. `crates/sim-core`
- **Dissipating Spatial Area-Effect & Weather Fields (`EmitterSpec`):**
  - Pooled `64×64` local fixed-point field tiles for active sectors supporting light, hearth heat, sound, morale/power, and wind-advected scent propagation with distance decay and terrain/structure occlusion.
  - Coarse sector weather state (`wind_vec`, `precipitation`, `fog_density`, `ambient_temp`) driving gameplay modifiers (night/cold productivity & warmth mitigation inside torch/hearth radius, wind power, mud movement cost, fog sight reduction, downwind wildlife scent detection).
- **Pooled `64×64` Shallow-Water Hydrology Tiles:**
  - Deterministic fixed-point shallow-water height/flux relaxation on active sectors where craters, dug irrigation canals, or dam breaches alter terrain near `water_surface_y`.
  - Drives soil moisture irrigation around waterways, wading/boat buoyancy & flow forces, waterwheel power output, and dynamic aquatic (`River Fish`) habitat connectivity.
- **2-Level Hierarchical Flow-Field Navigation & Reachability:**
  - **Global Coarse Sector Graph:** Every `SectorId` tracks land/water neighbor traversability costs; wall placement, canals, or `TerrainEditOp` craters dirty only overlapping sector edges.
  - **Local Pooled Fine Flow Fields:** Active Tier 0 sectors lease `64×64` Dijkstra/Eikonal integration grids from the **Tile Pool** per destination category (food, water, stockpile, workplace, rally point), exposing exact reachability travel-cost metrics.
- **Canonical Scenarios:** `03_logistics_and_reachability` and `07_day_night_fields`.

### 2. Shared Kernel & Apps (`crates/voxel-render`, `crates/camera-rig`, `crates/diagram-render`)
- **Volumetric Environment, Wind Forces & Water Caustics (`crates/voxel-render`):**
  - Ray-marched height/valley fog + volumetric sun shafts (god-rays) through forest canopies and terrain ridges, plus wind-driven rain/snow streaks.
  - Analytical wind-sway vertex/ray deformation on instanced grass blades, crops, and tree canopies driven by the sector `wind_vec`.
  - Animated water surface normals, depth absorption/refraction, and **projected sun & underwater water caustics** onto riverbeds and shorelines.
- **Strategic Zoom & Overlays:** Initial `CameraRigMode::StrategicZoom` smooth altitude transition + toggleable field heatmap, wind/water vector, and reachability contour compositing.
- **`apps/level-editor` (Live Sim Debugger):** Live area-effect heatmap, shallow-water depth/flow, weather/wind scrubber, volumetric/caustics render toggles, and dynamic wall/canal/crater breach testing.
