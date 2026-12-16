# 4.2 — Economic RTS Architecture, Core Mechanics & Test Scenarios

> Parent: [Phase 4 Index](./README.md) · [Plan 02 Index](../README.md)

---

## 1. Locked Architectural Decisions

These 7 decisions are locked for `crates/sim-core`, `apps/econ-rts`, and `apps/level-editor` (Phase 2+):

1. **Hybrid CPU/GPU Architecture with Strict Separation of Rendering LOD vs. Deterministic Simulation LOD:**
   - **Camera-Independent Deterministic Simulation LOD (3-Tier Conservation Model):** Simulation accuracy and state transitions are **100% world-state-driven**, never camera-driven, so zooming in or out never alters simulation outcomes or lockstep hashes:
     - **Tier 0 — Micro (`20 Hz`, `~1k–50k` active agents):** Full individual agent SoA simulation, spatial-hash steering, physical ballistics, individual `ItemStack` hauling, and fine terrain interaction in sectors with active combat, player micro-commands, or active projectiles.
     - **Tier 1 — Meso (`2–5 Hz`, `~50k–500k` equivalent units):** Squads, platoons, and discrete interceptable logistics convoys routing across the coarse planetary sector graph.
     - **Tier 2 — Macro (`0.2–1 Hz`, `1M–100M+` equivalent units):** Steady-state planetary sectors running deterministic stock-and-flow rate equations derived from the exact same `EntityArchetype` recipes, inventories, and local cycle multipliers—keeping WASM32 memory bounded (`< 15 MB` for global macro state).
     - **Read-Only Deterministic Visual Rehydration:** When the camera zooms into a peaceful Tier 1/2 sector, the presentation layer deterministically synthesizes full-detail surface visuals (workers walking between actual building footprints and stockpiles matching live flow rates) as a *read-only projection* without mutating `SimWorld`. If a world-state event occurs there, Tier 0 promotion uses the same deterministic seed & layout for zero pop-in.
   - **GPU Compute SIMD & WebGPU Safety Split:**
     - Authoritative deterministic GPU compute passes (R6) are restricted to **integer / fixed-point (`i32`/`u32`) double-buffered gather passes** (bit-exact across GPU vendors; no blocking `20 Hz` CPU↔GPU readbacks).
     - Camera-centric visual passes (`f32` ray-marching, frustum-culled TLAS instance budgets capped at `16k–65k` near-camera entities, impostors/icons at orbital zoom, particles/VFX) run freely on GPU within WebGPU's guaranteed `128 MB` storage-buffer limit.
2. **Physics Split (Custom Fast Integrator vs. Rapier):**
   - Mobile units and projectiles use a **custom lightweight deterministic physics integrator** (continuous ray/sphere-sweep against layered terrain occupancy, spatial-hash entity/projectile interception, and radial explosion knockback impulses).
   - `bevy_rapier3d` (`crates/voxel-svo/src/physics.rs`) is reserved for optional hero rigid bodies and fractured macro-debris.
3. **Earth-Scale Planetary Topology, Fixed-Point Precision & Multi-Scale Destructible Terrain:**
   - **Target Scale:** Design for **Earth-sized planets** (`R ≈ 6,371 km`, diameter `~12,742 km`, configurable down to small bounded skirmish maps) with configurable surface voxel scale (`0.25m–0.5m` default for `apps/econ-rts`).
   - **Topology & Coordinates:** `SurfaceTopology` supports both **`FlatPlane`** (bounded/open-world skirmish & editor presets) and **`CubeSpherePlanet`** (6 pole-free quadtree faces). Authoritative positions use **`i64` fixed-point world coordinates** (`1 unit = 1/1024 m ≈ 1 mm`, range `±9×10¹² km`, bit-exact across CPUs) paired with **camera-relative floating-origin `f32` transforms** on the GPU so shaders always operate near `(0, 0, 0)` from `1m` surface detail to orbital altitude.
   - **Multi-Scale Destructible Terrain (`Base + EditStack + Fine Deltas`):** Never materialize the whole planet at leaf voxel resolution. Terrain is evaluated lazily at any streaming LOD as:
     1. **Base Procedural Planet** (deterministic seed: continents, elevation, crust layers, biomes), plus
     2. **Compact Spatial `TerrainEditOp` Log** (parametric SDF/CSG primitives such as `CraterImpact`, `SphereCarve`, `TunnelSegment`, `FlattenPad` indexed in a spatial BVH—so an orbital asteroid appends one ~64-byte op and immediately carves both orbital coarse bricks and zoomed-in `0.25m` surface bricks without touching `10¹²` leaf voxels), plus
     3. **Fine Sparse Delta Bricks** (`8³` bricks for fine voxel edits, deduplicated via HashDAG inside a fixed-VRAM `64–96 MB` LRU `BrickPool` in R5).
4. **2-Level Hierarchical Flow-Field Navigation & Reachability:**
   - **Global Coarse Sector Graph:** Cube-Sphere hierarchical sectors (`6 × 64×64 = 24,576` base sectors or quadtree subdivisions) store traversability edges dirtied only when craters/obstacles overlap them, serving Tier 1/2 planetary routing and macro reachability.
   - **Local Pooled Fine Flow Fields:** Active Tier 0 Micro sectors lease `64×64` fine flow-field & area-effect tiles from a fixed-size **Tile Pool**, unifying massive-scale local steering, reachability overlays, and fixed-point GPU SIMD relaxation.
5. **Theme-Agnostic Rules (Data-First, Scripting Later):**
   - **Phase 1 (R0–R4):** Pure declarative data (**RON/JSON**) defining resources, unified entity archetypes, recipes, utility-AI weights, state transitions, stat formulas, and win conditions—serializable, WASM-native, and live-inspectable in `apps/level-editor`.
   - **Phase 2 (Post-R4):** Optional embedded scripting (e.g., Rhai) or Rust trait hooks for exotic mechanics.
6. **Planetary Local Day/Night & Year Cycle with Immediate Economic Multipliers:**
   - `SimClock` evaluates `multipliers_at(surface_normal)` so diurnal sunlight varies by longitude (noon on one hemisphere = midnight on the opposite side) and seasonal curves vary by latitude + axial tilt on `CubeSpherePlanet`, while degenerating cleanly to a uniform normal `(0, 1, 0)` on `FlatPlane`.
7. **Deterministic Lockstep Simulation:**
   - Strict deterministic fixed-tick simulation from R0: `i64` fixed-point coordinates, seeded RNG (with deterministic per-sector sub-RNGs), deterministic sorted iteration order, fixed `dt`, deterministic `TerrainEditOp` log, and command-log replayability so identical seeds + inputs produce bit-identical world state hashes regardless of camera movement.

---

## 2. Core Gameplay Loop & Win Conditions

### Core Loop
`Start (1 Unit + Starter Resources) → Gather Natural Resources (Finite & Replenishable) → Place Blueprints (Free or Grid-Snapped) → Workers Haul Physical Items & Apply Build Power → Active Structures Produce / Refine / Train Units → Expand Economy & Manage Reachability / Cycles → Outpace or Conquer Opponents`

- **Free Real-Time Movement:** No turns—only deterministic fixed simulation ticks. Units move continuously in 3D/2.5D world space; structures place freely or snap to a configurable grid.
- **Win Conditions (Configurable per Scenario/Theme):**
  1. **Target Goal:** Reach preset counts of specific unit/structure archetypes or stored resources.
  2. **Regicide:** Destroy a designated enemy King / Command unit.
  3. **Annihilation:** Eliminate all units and structures belonging to opposing factions.

---

## 3. Unified Entity Lifecycle & Mechanics Specification

### A. Unified Entity Model (Structures Are Stationary Units)
Every unit and stationary structure is an instance of a data-defined `EntityArchetype` composed of optional capability blocks:

| Capability Block | Stationary Structure Example | Mobile Unit Example |
|---|---|---|
| **`BuildSpec`** | Ingredients, build time / build power, footprint, grid-snap rules | Ingredients, build time / build power, training/spawning source |
| **`MobilitySpec`** | `None` (stationary) | Max speed, acceleration, turn rate, collision radius, mass |
| **`StorageSpec`** | Stockpile zone / warehouse / input-output buffers, lootable flag | Personal carry slots (`ItemStack`s), lootable on death |
| **`ProductionSpec`** | Passive upkeep, input→output recipes, unit spawning, seasonal/diurnal curves | Gathering rate, build power, repair/farming rate |
| **`CombatSpec`** | Turret weapon, structural integrity (HP), armor | Weapon/projectile spec, HP, armor, interception capability |
| **`EmitterSpec`** | Torch/floodlight, bell/radar, morale/power/pollution aura | Carried lantern, engine noise, unit aura |
| **`BehaviorSpec`** | Auto-request haulers, recipe priority, auto-fire targeting | Utility-AI job weights (gather, haul, build, patrol, attack, raid, flee) |

Each **instance** carries mutable runtime parameters (health/structural integrity, effective speed, firepower, productivity, carried items, active job, faction, position/velocity) stored in cache-friendly SoA tables.

### B. Physical Local-Stock Economy & Blueprints
- **Physical Items Only:** Resources exist solely as physical `ItemStack`s in natural deposits, on the ground, carried by units, or inside storage/structure buffers. No magic global pool.
- **Blueprint Construction:** Placed structures start in `UnderConstruction` state with an ingredient buffer. Workers autonomously reserve items from deposits or stockpiles, physically haul them to the blueprint, and spend `build_power * dt` to raise the structure.
- **Raids & Looting:** Destroying a carrier or storage structure spills or exposes its physical items so raiding factions can haul looted resources back to their own stockpiles.
- **Finite vs. Replenishable Deposits:** Minerals/ores deplete permanently; forests, crops, solar, and animals replenish or can be systematically farmed according to the Day/Night and Year cycle.

### C. Physical Ballistics & Explosions
- Projectiles (arrows, cannonballs, artillery shells, missiles) simulate true velocity, gravity, and drag per tick.
- Fast-moving targets can evade unled or slow projectiles; point-defense units/turrets can intercept projectiles mid-flight.
- Explosions apply radial knockback impulse (scaled by distance and unit mass), structural/entity damage, and optional voxel terrain deformation.

### D. Dissipating Area Effects & Reachability Fields
- **Area-Effect Fields:** 2D/3D spatial grids for light, sound, morale, power, or environmental hazards that dissipate with distance/occlusion and apply rule-driven modifiers to units inside them.
- **Reachability Metrics:** Flow-field integration grids compute travel cost/time from every cell to key destinations (food, stockpiles, workplaces), powering both unit steering and live `level-editor` reachability visualizations.

---

## 4. Data-Driven Theme Packs (Minimal Canonical Core Slice)

All rules live in declarative RON/JSON theme packs referencing `.svob` blueprints. Two mirror packs validate zero hardcoded setting assumptions:

| Generic Role | Medieval Pack | Futuristic Pack | Capabilities Exercised |
|---|---|---|---|
| **Starter / King Unit** | Commander / Settler | Command Drone | Starting unit, builds first blueprint, optional King win target |
| **Worker Unit** | Villager / Builder | Utility Bot | Gather, haul physical items, spend build power on blueprints |
| **Finite Deposit** | Iron Ore Vein / Boulder | Raw Metal Deposit | Limited extraction, permanent depletion |
| **Replenishable / Farm** | Forest / Wheat Farm | Biomass / Solar Array | Regrows/produces with Day/Night & Year multipliers |
| **Storage Structure** | Stockpile Yard / Granary | Logistics Depot | Holds physical `ItemStack`s, haul hub & raid loot target |
| **Production / Housing** | House / Woodcutter / Barracks | Power Plant / Fabricator / Factory | Consumes inputs, produces refined items or new units |
| **Military / Ranged** | Archer / Cannon / Catapult | Rail Tank / Missile Turret | Physical ballistics, interception, radial knockback |
| **Field Emitter** | Watchtower Torch / Bell | Floodlight Pylon / Radar | Dissipating light/sound/sensor area effects |

---

## 5. Canonical Test Scenarios (L1 Headless Tests + `.ctxscene` Editor Presets)

Each scenario serves both as an automated deterministic L1 test in `crates/sim-core` and as a loadable `.ctxscene` preset in `apps/level-editor`:

1. **`01_bootstrap_loop`:** 1 starter unit + starter supplies near trees/stone → place stockpile, house, and workshop blueprints → verify autonomous gathering, physical hauling, construction completion, and training a second worker.
2. **`02_depletion_and_farming`:** Finite ore vein alongside replenishable forest and seasonal farm across multiple day/night & year cycles → verify permanent ore exhaustion vs. seasonal regrowth.
3. **`03_logistics_and_reachability`:** Worker hub separated from food source by terrain/walls with a choke point → verify flow-field reachability cost updates when walls are built or breached and renders in the editor overlay.
4. **`04_ballistics_and_knockback`:** (a) Cannon vs. fast lateral mover (miss/lead), (b) point-defense intercepting an incoming missile mid-flight, (c) explosion inside a cluster verifying radial knockback impulse and damage.
5. **`05_raid_and_loot`:** Opposing factions; attackers destroy defender storage and carriers → physical items spill/expose → attacker workers haul loot back to their own stockpile.
6. **`06_win_conditions`:** Deterministic sub-scenarios for unit-goal victory, enemy King elimination, and full faction annihilation.
7. **`07_day_night_fields`:** Light & sound emitters across a 24h cycle → verify monotonic distance decay, night penalty mitigation inside light radius, and editor heatmap visualization.
8. **`08_scale_open_world`:** Procedurally generated open-world / planetary scenario with multiple growing settlements (`1k → 100k → 1M+` equivalent entities across Tier 0/1/2) verifying camera-independent deterministic state hashes, lossless promotion/demotion, visual rehydration, and GPU TLAS/BrickPool budgets.
9. **`09_planetary_orbital_impact`:** Earth-scale `CubeSpherePlanet` with active settlements on opposite hemispheres (different local day/night phases) → battle with local surface explosions carving terrain → zoom out to orbit and drop an asteroid (`CraterImpact`) creating a giant planetary crater → zoom in to the opposite hemisphere and verify remaining units, unaffected local economy, and bit-identical replay hash.
