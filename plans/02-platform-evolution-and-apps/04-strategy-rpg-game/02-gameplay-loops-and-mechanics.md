# 4.2 — Economic RTS Architecture, Core Mechanics & Test Scenarios

> Parent: [Phase 4 Index](./README.md) · [Plan 02 Index](../README.md)

---

## 1. Locked Architectural Decisions

These 7 decisions are locked for `crates/sim-core`, `apps/econ-rts`, and `apps/level-editor` (Phase 2+):

1. **Hybrid CPU/GPU Architecture with Camera-Centric LOD:**
   - Deterministic CPU SoA / spatial-grid simulation owns authoritative economy, job allocation, recipes, and rule transitions.
   - Maximize **GPU compute SIMD parallelism** across multiple mechanics (spatial field diffusion, flow-field relaxation, crowd steering, projectile sweeps, and direct GPU TLAS instance-buffer updates).
   - Exploit camera-centric LOD: compute full micro-detail near the active camera viewport and smoothly reduce calculation LOD at greater distances, supporting seamless zoom transitions between small-scale and large-scale viewports.
2. **Physics Split (Custom Fast Integrator vs. Rapier):**
   - Mobile units and projectiles use a **custom lightweight deterministic physics integrator** (continuous ray/sphere-sweep against SVO occupancy, spatial-hash entity/projectile interception, and radial explosion knockback impulses).
   - `bevy_rapier3d` (`crates/voxel-svo/src/physics.rs`) is reserved for optional hero rigid bodies and fractured macro-debris.
3. **Open-World Terrain Streaming & Configurable Voxel Scale:**
   - For **R0–R2**, stream a grid of `64³`/`128³` world regions around camera/active zones (plus a bounded small-map mode for skirmishes and focused tests). Upgrade to World HashDAG + fixed-VRAM LRU `BrickPool` in **R5**.
   - Voxel scale is configurable per game; for `apps/econ-rts` the target scale is **`0.25m–0.5m` per voxel**, with coarser LODs actively used at strategic zoom levels.
4. **Unified Flow-Field Navigation & Reachability:**
   - **Flow fields** (Dijkstra/Eikonal integration grids per resource category or destination) + local separation steering + hierarchical coarse sectors for open-world distances unify massive-scale RTS pathfinding and spatial reachability metrics (e.g., travel cost from any cell to the nearest food source or stockpile), and map cleanly to GPU SIMD.
5. **Theme-Agnostic Rules (Data-First, Scripting Later):**
   - **Phase 1 (R0–R4):** Pure declarative data (**RON/JSON**) defining resources, unified entity archetypes, recipes, utility-AI weights, state transitions, stat formulas, and win conditions—serializable, WASM-native, and live-inspectable in `apps/level-editor`.
   - **Phase 2 (Post-R4):** Optional embedded scripting (e.g., Rhai) or Rust trait hooks for exotic mechanics.
6. **Day/Night & Year Cycle with Immediate Economic Multipliers:**
   - `SimClock` drives both lighting/sky visuals **and** economic multipliers from R0/R1 onward (e.g., diurnal solar output / worker rest penalties mitigated by light emitters, and seasonal crop/forest regrowth multipliers).
7. **Deterministic Lockstep Simulation:**
   - Strict deterministic fixed-tick simulation from R0: seeded RNG, deterministic sorted iteration order, fixed `dt`, and command-log replayability so identical seeds + inputs produce bit-identical world state hashes (unlocking reliable L1 tests, replays, and future multiplayer).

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
8. **`08_scale_open_world`:** Procedurally generated open-world map with multiple growing settlements (`1k → 10k → 100k+` entities) profiling tick time, flow-field updates, GPU TLAS uploads, and smooth camera-centric LOD transitions.
