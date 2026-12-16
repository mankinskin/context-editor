# 4.3 — Incremental Milestone Roadmap (R0–R5)

> Parent: [Phase 4 Index](./README.md) · [Plan 02 Index](../README.md)

Each milestone delivers a **playable, deterministic vertical slice** across `crates/sim-core`, `apps/econ-rts`, and `apps/level-editor` (Native + Web). Complex scale optimizations (GPU SIMD multi-mechanic simulation, HashDAG + LRU `BrickPool`) are cleanly staged in **R5** while keeping the data layout (SoA + deterministic lockstep + flow fields) ready for them from **R0**.

---

## Milestone Overview

| Milestone | Name | Core Game & `sim-core` Deliverable | Coupled `apps/level-editor` Debugger Deliverable | Shared Kernel Dependency |
|---|---|---|---|---|
| **R0** | **Rebrand, Headless Sim Core, Procedural Open World & Clock** | Rebrand `apps/strategy-rpg` → `apps/turnbased-rpg` (paused track). Create `crates/sim-core` (deterministic lockstep fixed-tick loop, seeded RNG, `SimClock` with Day/Night + Year cycle & economic multiplier hooks) and `apps/econ-rts`. Region-paged `64³`/`128³` procedural open-world terrain + bounded small-map mode (`0.25m–0.5m` configurable voxel scale). Free-moving units + free/grid-snapped stationary structures. | Play / Pause / Single-Tick / Speed toolbar, procedural seed & map-mode generator, voxel-scale selector, and live Day/Night + Year-Cycle scrubber. | `voxel-svo` region-paged world gen & surface queries, `voxel-render` sun/sky clock sync, `camera-rig` |
| **R1** | **Unified Entity Lifecycle & Physical Local-Stock Economy** | Unified `EntityArchetype` (mobile units & stationary structures share lifecycle: cost, ingredients, build time, active rules, per-instance stats). Finite & replenishable/farmable resource deposits (driven by Day/Night & Year multipliers). Physical `ItemStack`s carried by units or stored in structures/stockpiles. Blueprint placement → worker auto-hauling → build-power construction. 1-unit + starter-resources game start. Scenarios `01_bootstrap_loop` & `02_depletion_and_farming`. | Archetype & blueprint placement palette (free/grid snap), per-instance `PropertyGrid` inspector (stats, inventories, active job, faction), and `diagram-render` resource-flow / haul-route lines. | `ui-shell::DataTable`, `ui-shell::ProjectedOverlayLayer`, `.svob` `AssetStore` |
| **R2** | **Physical Ballistics, Combat, Looting & Win Conditions** | Custom lightweight deterministic physics integrator for projectiles (velocity, gravity, drag, SVO/entity ray-sweep, mid-flight interception, evasion by fast movers) and radial explosion knockback impulses + structural/terrain damage. Military unit behaviors, raid looting of spilled/stored physical items, and configurable win conditions (unit goals, King elimination, faction annihilation). Scenarios `04_ballistics_and_knockback`, `05_raid_and_loot`, `06_win_conditions`. | Ballistic trajectory & intercept debug arcs, explosion impulse vectors, faction/ownership switcher, and victory-condition inspector/trigger. | `diagram-render` ballistic arcs, `voxel-svo` fast ray/sphere-sweep occupancy |
| **R3** | **Spatial Area Effects & Flow-Field Reachability** | Dissipating 2D/3D spatial fields (light, sound, morale/power auras) applying rule-driven effects to units (including night-penalty mitigation inside light radius). Flow-field integration grids unifying massive-scale RTS pathfinding + hierarchical coarse sectors + reachability cost metrics (e.g., cost to reach food or stockpile). Scenarios `03_logistics_and_reachability` & `07_day_night_fields`. | Live field heatmap & flow-field reachability contour overlays, emitter radius/falloff editing, and dynamic obstacle/wall breach testing. | `CameraRigMode::StrategicZoom`, `voxel-render` / `diagram-render` field heatmap overlays |
| **R4** | **Data-Driven Theme Portability (Medieval + Futuristic)** | Extract all resources, archetypes, recipes, utility-AI weights, stat formulas, field defs, and win rules into declarative **RON/JSON** theme packs. Ship two complete, distinct playable theme packs (**Medieval** & **Futuristic**) running on the exact same `sim-core` binary. | Theme-pack hot-reload & switcher (`Medieval` ↔ `Futuristic`), live archetype & recipe table inspector. | `ui-shell::AssetStore` manifest loader |
| **R5** | **Camera-Centric LOD, GPU SIMD Simulation & Massive Scale** | Hybrid CPU/GPU SIMD compute passes for multi-mechanic parallel processing (field diffusion, flow-field relaxation, crowd steering, projectile sweeps, direct GPU TLAS instance-buffer updates). Camera-centric calculation LOD with smooth transitions between close-up detail and high-altitude strategic viewports. Upgrade terrain to World HashDAG + fixed-VRAM LRU streaming `BrickPool`. Target thousands → hundreds of thousands of simultaneous entities. Scenario `08_scale_open_world`. | Simulation LOD tier heatmap, GPU compute & tick-budget profiler in Graphics Debugger HUD, and 10k–100k+ stress-test preset. | Phase 1B GPU compute, HashDAG + LRU `BrickPool`, adaptive PID frustum LOD |

---

## Immediate Focus (R0 → R1)

Do **not** implement R5 GPU compute shaders or R4 dual-theme polish before **R0 + R1** are rock-solid:
- **R0** ([04-r0-task-breakdown.md](./04-r0-task-breakdown.md)) establishes the clean boundary: `apps/turnbased-rpg` archived cleanly, `crates/sim-core` stepping deterministically on both Native and Web, region-paged procedural open world + bounded map rendering through `voxel-render`, and `apps/level-editor` driving the live clock and ticks.
- **R1** proves the heart of the game: 1 starter unit + starter resources → gathering → physical hauling → blueprint construction → growing economy, all inspectable live in `apps/level-editor`.

---

*Back to [Phase 4 Index](./README.md) · [Plan 02 Master Index](../README.md)*
