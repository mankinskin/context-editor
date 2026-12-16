# 0.0 — Architecture, Locked Invariants & Canonical Scenarios

> Parent: [Plan 03 Index](./README.md) · [All Plans](../README.md)

---

## 1. The 7 Locked Architectural Invariants

These 7 invariants govern `crates/sim-core`, `apps/econ-rts`, `apps/level-editor` (Live Sim Debugger), and all RTS-related kernel upgrades in `crates/voxel-svo`, `crates/voxel-render`, `crates/camera-rig`, and `crates/ui-shell`:

1. **Camera-Independent 3-Tier Deterministic Simulation LOD + Read-Only Visual Rehydration:**
   - Authoritative simulation fidelity is **100% world-state-driven**, never camera-driven. Zooming in, panning, or orbiting never alters simulation results or lockstep state hashes.
   - **Tier 0 — Micro (`20 Hz`, `~1k–50k` active agents):** Full individual agent SoA simulation, deterministic spatial-hash steering, physical ballistics, individual `ItemStack` hauling, and fine terrain interaction in sectors with active combat, explicit player micro-commands, or active projectiles.
   - **Tier 1 — Meso (`2–5 Hz`, `~50k–500k` equivalent units):** Squads, platoons, and discrete interceptable logistics convoys routing across the coarse planetary sector graph.
   - **Tier 2 — Macro (`0.2–1 Hz`, `1M–100M+` equivalent units):** Steady-state planetary sectors running deterministic stock-and-flow equations derived from the exact same `EntityArchetype` recipes, inventories, and local cycle multipliers (keeping WASM32 global macro memory `< 15 MB`).
   - **Read-Only Deterministic Visual Rehydration:** When a player zooms into a peaceful Tier 1/2 sector, the presentation layer deterministically synthesizes full-detail surface visuals (workers walking between actual building footprints and stockpiles matching live flow rates) as a *read-only projection* without mutating `SimWorld`. If a world-state event triggers Tier 0 promotion, it uses the exact same deterministic sector sub-RNG & layout for zero pop-in.
   - **GPU Compute SIMD & WebGPU Safety Split:** Authoritative deterministic GPU compute passes (`P6`) are restricted to **integer / fixed-point (`i32`/`u32`) double-buffered gather passes** (bit-exact across GPU vendors; no blocking `20 Hz` CPU↔GPU readbacks). Camera-centric visual passes (`f32` ray-marching, frustum-culled TLAS instance budgets capped at `16k–65k` near-camera entities, mid/orbital impostors, VFX) run freely on GPU within WebGPU's guaranteed `128 MB` storage-buffer limit.

2. **Physics Split (Custom Lightweight Deterministic Integrator vs. Rapier):**
   - Mobile units and projectiles use a **custom lightweight deterministic physics integrator** (continuous ray/sphere-sweep against layered terrain occupancy, spatial-hash entity/projectile interception, and radial explosion knockback impulses).
   - `bevy_rapier3d` (`crates/voxel-svo/src/physics.rs`) is reserved for optional post-prototype hero rigid bodies and fractured macro-debris.

3. **Earth-Scale Planetary Topology, `i64` Fixed-Point Precision & Layered Multi-Scale Destructible Terrain:**
   - **Target Scale:** Earth-sized planets (`R ≈ 6,371 km`, diameter `~12,742 km`, configurable down to small bounded skirmish maps) with configurable surface voxel scale (`0.25m–0.5m` default for `apps/econ-rts`).
   - **Topology & Precision:** `SurfaceTopology` supports both **`FlatPlane`** (bounded/open-world skirmishes & editor presets) and **`CubeSpherePlanet`** (6 pole-free quadtree faces). Authoritative positions use **`i64` fixed-point world coordinates** (`1 unit = 1/1024 m ≈ 1 mm`, range `±9×10¹² km`, bit-exact across CPUs) paired with **camera-relative floating-origin `f32` transforms** on the GPU so shaders always operate near `(0, 0, 0)` from `1m` surface detail to orbital space.
   - **Layered Multi-Scale Destruction (`Base + TerrainEditOp + Fine Deltas`):** Never materialize the whole planet at leaf voxel resolution. Terrain is evaluated lazily at any streaming LOD as:
     1. **Base Procedural Planet** (deterministic seed: continents, elevation, crust layers, biomes), plus
     2. **Compact Spatial `TerrainEditOp` Log** (parametric SDF/CSG primitives such as `CraterImpact`, `SphereCarve`, `TunnelSegment`, `FlattenPad` indexed in a spatial BVH—so an orbital asteroid appends one ~64-byte op and immediately carves both orbital coarse bricks and zoomed-in `0.25m` surface bricks without touching `10¹²` leaf voxels), plus
     3. **Fine Sparse Delta Bricks** (`8³` bricks for fine voxel edits, deduplicated via HashDAG inside a fixed-VRAM `64–96 MB` LRU `BrickPool` in `P5`).

4. **2-Level Hierarchical Flow-Field Navigation & Reachability:**
   - **Global Coarse Sector Graph:** Cube-Sphere hierarchical sectors (`6 × 64×64 = 24,576` base sectors or quadtree subdivisions) store traversability edges dirtied only when craters/obstacles overlap them, powering Tier 1/2 planetary routing and macro reachability.
   - **Local Pooled Fine Flow Fields:** Active Tier 0 Micro sectors lease `64×64` fine flow-field & area-effect tiles from a fixed-size **Tile Pool**, unifying massive-scale local steering, reachability overlays, and fixed-point GPU SIMD relaxation.

5. **Theme-Agnostic Data-Driven Rules (RON/JSON First, Scripting Later):**
   - Pure declarative **RON/JSON** theme packs define resources, unified `EntityArchetype`s, recipes, utility-AI weights, stat formulas, field defs, and win conditions—serializable, WASM-native, and live-inspectable in `apps/level-editor`. Optional embedded scripting / Rust hooks are deferred to [Plan 04](../04-post-rts-platform-and-apps/03-rts-post-prototype-extensions.md).

6. **Planetary Local Day/Night & Year Cycle with Immediate Economic Multipliers:**
   - `SimClock` evaluates `multipliers_at(surface_normal)` so diurnal sunlight varies by longitude (noon on one hemisphere = midnight on the opposite side) and seasons vary by latitude + axial tilt on `CubeSpherePlanet`, while degenerating cleanly to `(0, 1, 0)` on `FlatPlane`.

7. **Strict Deterministic Lockstep Simulation:**
   - Fixed-tick deterministic execution from `P0`: `i64` fixed-point coordinates, seeded RNG (with deterministic per-sector sub-RNGs), sorted iteration order, deterministic `TerrainEditOp` log, and `CommandLog` replayability so identical seeds + commands produce bit-identical `state_hash()` values on Native and Web regardless of camera movement.

---

## 2. Core Gameplay Loop & Unified Entity Model

### Core Loop
`Start (1 Unit + Starter Supplies) → Gather Natural Resources (Finite & Replenishable) → Place Blueprints (Free or Grid-Snapped) → Workers Haul Physical ItemStacks & Spend Build Power → Active Structures Refine / Produce / Train Units → Expand Economy & Manage Reachability / Planetary Cycles → Outpace or Conquer Opponents`

- **Win Conditions (Configurable per Scenario/Theme):**
  1. **Target Goal:** Reach preset counts of specific unit/structure archetypes or stored resources.
  2. **Regicide:** Destroy a designated enemy King / Command unit.
  3. **Annihilation:** Eliminate all units and structures belonging to opposing factions.

### Unified `EntityArchetype` (Structures Are Stationary Units)
Every mobile unit and stationary structure shares the same lifecycle and is composed of optional capability blocks:

| Capability Block | Stationary Structure Example | Mobile Unit Example |
|---|---|---|
| **`BuildSpec`** | Ingredients, build time / build power, footprint, grid-snap rules | Ingredients, build time / build power, training/spawning source |
| **`MobilitySpec`** | `None` (stationary) | Max speed, acceleration, turn rate, collision radius, mass |
| **`StorageSpec`** | Stockpile zone / warehouse / input-output buffers, lootable flag | Personal carry slots (`ItemStack`s), lootable on death |
| **`ProductionSpec`** | Passive upkeep, input→output recipes, unit spawning, seasonal/diurnal curves | Gathering rate, build power, repair/farming rate |
| **`CombatSpec`** | Turret weapon, structural integrity (HP), armor | Weapon/projectile spec, HP, armor, interception capability |
| **`EmitterSpec`** | Torch/floodlight, bell/radar, morale/power/pollution aura | Carried lantern, engine noise, unit aura |
| **`BehaviorSpec`** | Auto-request haulers, recipe priority, auto-fire targeting | Utility-AI job weights (gather, haul, build, patrol, attack, raid, flee) |

---

## 3. Dual-Theme Core Slice (Zero Hardcoded Setting Assumptions)

| Generic Role | Medieval Pack | Futuristic Pack | Capabilities Exercised |
|---|---|---|---|
| **Starter / King Unit** | Commander / Settler | Command Drone | Starting unit, builds first blueprint, optional King win target |
| **Worker Unit** | Villager / Builder | Utility Bot | Gather, haul physical items, spend build power on blueprints |
| **Finite Deposit** | Iron Ore Vein / Boulder | Raw Metal Deposit | Limited extraction, permanent depletion |
| **Replenishable / Farm** | Forest / Wheat Farm | Biomass / Solar Array | Regrows/produces with local Day/Night & Year multipliers |
| **Storage Structure** | Stockpile Yard / Granary | Logistics Depot | Holds physical `ItemStack`s, haul hub & raid loot target |
| **Production / Housing** | House / Woodcutter / Barracks | Power Plant / Fabricator / Factory | Consumes inputs, produces refined items or new units |
| **Military / Ranged** | Archer / Cannon / Catapult | Rail Tank / Missile Turret | Physical ballistics, interception, radial knockback, craters |
| **Field Emitter** | Watchtower Torch / Bell | Floodlight Pylon / Radar | Dissipating light/sound/sensor area effects |

---

## 4. The 9 Canonical Test Scenarios

Each scenario runs both as an automated deterministic L1 test in `crates/sim-core` and as a loadable `.ctxscene` preset in `apps/level-editor`:

1. **`01_bootstrap_loop`** (`P1`): 1 starter unit + starter supplies near trees/stone → place stockpile, house, and workshop blueprints → verify autonomous gathering, physical hauling, construction completion, and training a second worker.
2. **`02_depletion_and_farming`** (`P1`): Finite ore vein alongside replenishable forest and seasonal farm across multiple day/night & year cycles → verify permanent ore exhaustion vs. seasonal regrowth.
3. **`03_logistics_and_reachability`** (`P3`): Worker hub separated from food source by terrain/walls with a choke point → verify 2-level flow-field reachability cost updates when walls are built or breached and renders in the editor overlay.
4. **`04_ballistics_and_knockback`** (`P2`): (a) Cannon vs. fast lateral mover (miss/lead), (b) point-defense intercepting an incoming missile mid-flight, (c) explosion inside a cluster verifying radial knockback impulse, damage, and `TerrainEditOp` crater carving.
5. **`05_raid_and_loot`** (`P2`): Opposing factions; attackers destroy defender storage and carriers → physical items spill/expose → attacker workers haul loot back to their own stockpile.
6. **`06_win_conditions`** (`P2`): Deterministic sub-scenarios for unit-goal victory, enemy King elimination, and full faction annihilation.
7. **`07_day_night_fields`** (`P3`): Light & sound emitters across a 24h cycle → verify monotonic distance decay, night penalty mitigation inside light radius, and editor heatmap visualization.
8. **`08_scale_open_world`** (`P6`): Planetary / open-world scenario with multiple growing settlements (`1k → 100k → 1M+` equivalent entities across Tier 0/1/2) verifying camera-independent deterministic state hashes, lossless promotion/demotion, visual rehydration, and GPU TLAS/BrickPool budgets.
9. **`09_planetary_orbital_impact`** (`P5`): Earth-scale `CubeSpherePlanet` with active settlements on opposite hemispheres (opposite local day/night phases) → surface battle with local explosion craters → zoom out to orbit and drop a giant asteroid (`CraterImpact`) → zoom in to the opposite hemisphere and verify remaining units, unaffected local economy, and bit-identical replay hash.
