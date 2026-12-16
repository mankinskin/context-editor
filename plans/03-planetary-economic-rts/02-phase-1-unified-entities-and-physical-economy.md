# Phase 1 (`P1`) — Unified Entity Lifecycle & Physical Local-Stock Economy

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned (Deepen immediately after `P0` L4 sign-off)**

---

## Objective

Prove the **Protagonist + Pioneer physical supply-chain loop** on top of `P0`'s fixed-point, sector-aware simulation core and seamless 3rd-person ↔ RTS camera: **start as 1 directly controllable protagonist (`SentientUnit`) with modest gear → forage/gather finite mineral outcrops & replenishable flora (`Timber Tree`, `Berry Bush`, `Farm Plot`) → craft tools & handcarts that physically multiply gathering/hauling → place blueprints (with rotation, Free vs. Grid-Snap, and terrain suitability feedback) → hand off seamlessly to autonomous workers hauling physical `ItemStack`s & spending build power**—all inspectable via a rich Selection Context Card and live in `apps/level-editor`.

---

## Deliverables

### 1. `crates/sim-core`
- **Unified `EntityArchetype` Registry (Code-Seeded Bootstrap for `P1`–`P4`, Extracted to RON/JSON in `P5`):**
  - Single unified **`SentientUnit` (`Human`)** differentiated by equipped tools/carts, faction, and `ControlMode` (`Possessed | DirectSquad | Autonomous`), plus stationary structures, flora, and mineral deposits sharing the same lifecycle (`Blueprint` / `UnderConstruction` → `Active` → `Destroyed`).
  - Capability blocks active in `P1`: `BuildSpec` (incl. `FlattenPad` foundation prep), `MobilitySpec`, `StorageSpec` (carry slots + equipped tool/cart slots + owned structure buffers), `ProductionSpec`, `BehaviorSpec`, and basic `EcologySpec` regrowth for flora.
- **Physical Local-Stock Economy (`ItemStack`) & Tool/Cart Multipliers:**
  - Resources and crafted tools/carts exist solely as physical `ItemStack`s inside natural flora/deposits, ground piles, unit carry/equipment slots, and structure/stockpile buffers (zero magic global pool).
  - Equipped tools (e.g., stone/iron axe, pickaxe) multiply gather/build rates and wear down; handcarts multiply carry capacity and road haul throughput.
  - Deterministic reservation system preventing multiple haulers from double-claiming the same stack or blueprint slot.
- **Finite Mineral Outcrops vs. Moisture/Season-Driven Flora & Farms:**
  - Finite mineral outcrops (stone, iron ore) deplete permanently.
  - Replenishable flora (`Timber Tree`, `Berry Bush`) and constructed `Farm Plot`s regrow/yield according to local `SimClock::multipliers_at(normal)` and `SurfaceSample::moisture_q8`.
- **Protagonist Direct Interaction + Autonomous Worker Handoff:**
  - In `Possessed` mode, the protagonist can directly gather, craft, haul, and build; zooming out transitions the protagonist to smart self-preserving/task completion while `Autonomous` followers gather, haul, craft, and build blueprints.
- **Per-Sector `SectorSummary` Bookkeeping:**
  - Maintain lightweight per-sector counts of structures, workers, flora biomass, and stockpiled items from day 1 so `P2` market scarcity pricing and `P7`'s Tier 2 Macro promotion/demotion share the exact same accounting contract.
- **Canonical Scenarios:** `01_bootstrap_loop` and `02_depletion_and_farming` as deterministic L1 tests + `.ctxscene` presets.

### 2. Shared Kernel (`crates/ui-shell`)
- `ui-shell::DataTable` for tabular stockpile/economy/archetype ledgers.
- `ui-shell::ProjectedOverlayLayer` for batched 3D-to-2D unit/structure bars, carried-item badges, construction progress bars, and strategic tactical banners.

### 3. `apps/econ-rts` & `apps/level-editor`
- **`apps/econ-rts`:** Playable 1-protagonist pioneer start, marquee box-select + `Double-Click` role select + `Tab` subgroup cycling, **Selection Context Inspector** (unit role, active task, equipped tool/cart, carry slots; structure recipe buffers, construction progress & missing materials; deposit remaining yield/regrowth), **Categorized Build Drawer (`B`)** with yaw rotation (`R`), Free vs. Grid-Snap (`G`), terrain suitability tinting, smart context-sensitive RMB orders, and live economy ledger (`DataTable`).
- **`apps/level-editor` (Live Sim Debugger):** Archetype & blueprint placement palette, per-instance `PropertyGrid` inspector/editor (stats, inventories, equipped items, active job, faction, construction progress), and `diagram-render` resource-flow / active haul-route lines.
