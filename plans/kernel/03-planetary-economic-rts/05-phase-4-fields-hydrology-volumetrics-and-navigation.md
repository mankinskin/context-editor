# Phase 4 (`P4`) — Spatial Fields, Sparse 3D GPU Fluid, Aerial Fog, Volumetric Atmosphere & 2-Level Navigation

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Unify large-scale unit navigation, logistics reachability, **full sparse 3D Eulerian GPU pressure fluid** (stored in a dedicated sparse voxel/brick volume separate from the terrain SVO), dissipating environmental/aura fields (light, heat, sound, wind-borne scent), **weather-independent aerial distance fog** eliminating exposed terrain borders, and **volumetric natural rendering** (valley mist, rain, wind-sway flora, IOR fluid refraction & sun/water caustics) on a hierarchical architecture that scales cleanly to Earth-sized worlds without ever allocating a planet-wide fine grid.

---

## Deliverables

### 1. `crates/sim-core` & Dedicated Sparse 3D GPU Fluid Volume (`crates/voxel-svo`, `crates/voxel-render`)
- **Dissipating Spatial Area-Effect & Weather Fields (`EmitterSpec`, `P2 → P4` Field Bridge):**
  - Pooled `64×64` local fixed-point field tiles for active sectors supporting light, hearth heat, sound, morale/power, and wind-advected scent propagation with distance decay and terrain/structure occlusion—plugging seamlessly into the same `FieldQuery` trait backed by analytic wind-cone/radial queries in `P2`.
  - Coarse `world_geo::SectorWeather` state (`wind_dir_bam`, `wind_speed_q8`, `precipitation_q8`, `fog_density_q8`, `ambient_temp_c_q8`) driving gameplay modifiers (night/cold productivity & warmth mitigation inside torch/hearth radius, wind power, mud movement cost, fog sight reduction, downwind wildlife scent detection).
- **Dedicated Sparse 3D Eulerian GPU Pressure Fluid Volume (Replaces 2D Shallow-Water Tiles):**
  - **Problem Anchor:** Water is currently baked from static analytic `water_surface_y` as opaque `RIVER_WATER_MATERIAL` voxels inside the terrain SVO, the refraction path is dead code, and water physics is limited to wading drag.
  - **Separate Sparse 3D Fluid Structure:** Remove static water voxels from the opaque terrain SVO and store dynamic fluid in its own dedicated **sparse voxel (SVO / brick) structure**, seeded from `ProceduralGeology`'s analytic `water_surface_y` & `water_flow_dir_bam`.
  - **GPU Eulerian Pressure Simulation:** Simulate 3D pressure, velocity/advection, viscosity, density, and per-fluid refractive index (`IOR`) on the GPU so fluid flows naturally through rivers, `P3` dug irrigation channels/tunnels, dam breaches, and craters—driving buoyancy, wading drag, flow forces, soil moisture irrigation, waterwheel power output, and dynamic `River Fish` habitat connectivity.
  - **WebGPU Hardware Limits & Compute Pass Split:** Strictly respect WebGPU guaranteed limits (`maxStorageBufferBindingSize = 128 MB`, `maxBufferSize = 256 MB`, `maxStorageBuffersPerShaderStage = 8`, `maxComputeWorkgroupStorageSize = 16 KB`). Because the primary `SvoRayMarch` shader already binds `6` storage buffers, fluid simulation **must execute in separate compute passes** using `16×16`(+halo) or `8³` workgroup sub-tiling. *(Fluid grid/brick resolution, active-brick cap, and VRAM/compute-tick budgets remain **open (TBD)** to be sized and locked at `P4` Stage 1/2 within these WebGPU limits.)*
  - **Explicit `P4` Stage 2 Gate B Open Decision — Fluid Authority & Coupling Contract:** Because GPU fluid touches locked Invariants 1, 2, 4, and 7, lock one of two authority models at `P4` Stage 2 Human Gate B before implementation:
    - **Option (a) — Authoritative Bit-Exact Integer/Fixed-Point GPU Compute:** Deterministic `i32`/`u32` GPU compute passes guaranteed bit-exact across GPU vendors and Native/WASM, with fixed-latency asynchronous readback consumed at a deterministic future tick (never a blocking `20 Hz` CPU↔GPU readback), paired with a bit-identical CPU reference implementation for headless L1 tests and software fallback, with fluid state hashed in `SimWorld::state_hash()`.
    - **Option (b) — GPU Fluid Presentation + Deterministic Coarse CPU Coupling:** GPU 3D Eulerian pressure simulation drives volumetric fluid motion and visual surface detail while deterministic coarse CPU fixed-point sector volumes/levels remain authoritative for gameplay coupling (buoyancy, irrigation, waterwheel torque, `state_hash()`).
- **2-Level Hierarchical Flow-Field Navigation & Reachability:**
  - **Global Coarse Sector Graph:** Every `SectorId` tracks land/water neighbor traversability costs; wall placement, canals, or `TerrainEditOp` craters dirty only overlapping sector edges.
  - **Local Pooled Fine Flow Fields:** Active Tier 0 sectors lease `64×64` Dijkstra/Eikonal integration grids from the **Tile Pool** per destination category (food, water, stockpile, workplace, rally point), exposing exact reachability travel-cost metrics.
- **Canonical Scenarios:** `03_logistics_and_reachability` and `07_day_night_fields`.

### 2. Shared Kernel & Apps (`crates/voxel-render`, `crates/camera-rig`, `crates/diagram-render`)
- **Aerial Distance Fog (Eliminating Exposed Terrain Borders):**
  - **Problem Anchor:** Current fog has two separate limitations: (1) fog extinction strength is purely weather-driven (`(fog_density_q8 / 255) × 0.004` in `bevy_bridge.rs`), leaving clear/midday skies near-invisible across the `5×5` active region footprint (`≈40 m` radius), and (2) the shader's maximum opacity clamp (`clamp(..., 0.0, 0.92)` in `svo_ray_march.wgsl`) prevents even dense weather fog from reaching `1.0` sky blend—exposing hard terrain borders against the sky.
  - Implement **weather-independent aerial-perspective distance fog** that smoothly blends distant geometry into the sky/horizon color and reaches **full opacity (`1.0`) strictly before the rendered-terrain cutoff** so no hard terrain border is visible at any allowed camera distance or time of day; layer weather-driven volumetric fog (`fog_density_q8`) on top.
- **Analytical `SvoRayMarch` Groundcover + Dedicated `VolumetricAndWaterPass` (`crates/voxel-render`):**
  - Shade grass/groundcover analytically inside `SvoRayMarch` from `soil_fertility_q8` / `moisture_q8` / `trample_wear_q8`, reserving TLAS instance slots (`16k–65k`) for trees, shrubs, fauna, units, and structures (`VOLUME_FLAG_ENABLE_RAY_BEND` analytical height ray-bending wind sway + `INST_FLAG_GHOST` / `INST_FLAG_HIGHLIGHT`).
  - Dedicated **`VolumetricAndWaterPass`** rendering the separate sparse 3D fluid volume with per-fluid **IOR refraction**, Beer-Lambert **depth absorption**, animated surface normals, and **projected sun & underwater caustics** (reviving and wiring the currently unused refraction path), alongside ray-marched valley mist, sun-shaft god-rays, wind-driven rain/snow streaks, and GPU-billboarded insect swarms—staying strictly within WebGPU's `8` storage-buffer/stage & `16 KB` workgroup limits via `16×16`(+halo) / `8³` sub-tiling.
- **Strategic Zoom & Overlays:** Initial `CameraRigMode::StrategicZoom` smooth altitude transition + toggleable field heatmap, wind/fluid velocity vector, and reachability contour compositing.
- **`apps/level-editor` (Live Sim Debugger):** Live area-effect heatmap, sparse 3D fluid depth/pressure/velocity inspector, weather/wind scrubber, aerial-fog & fluid refraction/caustics render toggles, and dynamic wall/canal/crater breach testing.

---

## Acceptance Gates (`P4`)

- **Fluid Volume Conservation & Hash Parity:** Automated verification of bounded fluid volume conservation across river flow, `P3` dug channels, and crater flooding; if Gate B selects Option (a), verify bit-exact Native == Browser WASM (and GPU == CPU reference) `state_hash()` parity across a multi-hundred-tick deterministic replay.
- **Far-View Aerial Fog Visual Baseline:** Automated visual screenshot/pixel gate at maximum allowed camera distance across clear midday and overcast presets confirming smooth sky fade with zero exposed hard terrain border.
