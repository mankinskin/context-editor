# Phase 3 (`P3`) — Spatial Area Effects & 2-Level Flow-Field Reachability

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Unify large-scale unit navigation, logistics reachability analysis, and dissipating environmental/aura effects (light, sound, power, morale) on a **2-level hierarchical grid** that scales cleanly to Earth-sized worlds without ever allocating a planet-wide fine grid.

---

## Deliverables

### 1. `crates/sim-core`
- **Dissipating Spatial Area-Effect Fields (`EmitterSpec`):**
  - Pooled `64×64` local field tiles for active sectors supporting light, sound, morale, power, and hazard propagation with distance decay and terrain/structure occlusion.
  - Rule-driven modifiers on entities inside fields (e.g., night-time productivity penalty mitigated inside a watchtower torch or floodlight pylon radius).
- **2-Level Hierarchical Flow-Field Navigation & Reachability:**
  - **Global Coarse Sector Graph:** Every `SectorId` tracks neighbor traversability costs; wall placement or `TerrainEditOp` craters dirty only overlapping sector edges.
  - **Local Pooled Fine Flow Fields:** Active Tier 0 sectors lease `64×64` Dijkstra/Eikonal integration grids from a fixed-size **Tile Pool** per destination category (food, stockpile, workplace, rally point).
  - Exposes exact **reachability cost metrics** (travel cost/time from any cell to the nearest food source or stockpile) used both for steering and for economy/logistics diagnostics.
- **Canonical Scenarios:** `03_logistics_and_reachability` and `07_day_night_fields`.

### 2. Shared Kernel & Apps
- **Kernel (`crates/camera-rig`, `crates/voxel-render`, `crates/diagram-render`):** Initial `CameraRigMode::StrategicZoom` smooth altitude transition + toggleable field heatmap & reachability contour overlay compositing.
- **`apps/level-editor` (Live Sim Debugger):** Live area-effect heatmap & flow-field reachability contour toggles, emitter radius/falloff editing, and dynamic wall/crater breach testing.
