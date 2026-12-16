# Phase 4 (`P4`) — Data-Driven Theme Packs (Medieval & Futuristic)

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Prove zero hardcoded setting assumptions in `crates/sim-core` by moving all game rules into declarative **RON/JSON theme packs** and shipping two distinct, fully playable mirror experiences (**Medieval** and **Futuristic**) on the exact same simulation binary.

---

## Deliverables

### 1. `crates/sim-core` & `assets/themes/`
- **Declarative `ThemeRegistry` (RON/JSON):**
  - Resources, finite/replenishable deposit definitions, unified `EntityArchetype` tables (linking `.svob` blueprints via `AssetStore`), production recipes, utility-AI weights, stat formulas, emitter/field definitions, diurnal/seasonal response curves, and win conditions.
  - Strict load-time schema validation (missing blueprint refs, negative costs, cyclic recipe checks) with deterministic ordering so theme-pack hashing feeds into lockstep verification.
- **Two Complete Playable Theme Packs:**
  - **Medieval Pack:** Commander/Settler, Villager/Builder, Iron Ore Vein, Forest & Wheat Farm, Stockpile Yard / Granary, House / Woodcutter / Barracks, Archer / Cannon / Catapult, Watchtower Torch & Bell.
  - **Futuristic Pack:** Command Drone, Utility Bot, Raw Metal Deposit, Biomass & Solar Array, Logistics Depot, Power Plant / Fabricator / Factory, Rail Tank / Missile Turret, Floodlight Pylon & Radar.

### 2. `apps/econ-rts` & `apps/level-editor`
- **`apps/econ-rts`:** Theme selector at match launch running all core gameplay loops cleanly under either pack.
- **`apps/level-editor` (Live Sim Debugger):** Theme-pack switcher & live hot-reload (`Medieval` ↔ `Futuristic`), plus live `DataTable` inspection of loaded archetypes, recipes, and resource graphs.
