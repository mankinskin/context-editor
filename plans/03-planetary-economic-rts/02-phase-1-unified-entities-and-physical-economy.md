# Phase 1 (`P1`) — Unified Entity Lifecycle & Physical Local-Stock Economy

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned (Deepen immediately after `P0` L4 sign-off)**

---

## Objective

Prove the heart of the Economic RTS loop on top of `P0`'s sector-aware, fixed-point simulation core: **1 starter unit + starter supplies → gather finite & replenishable deposits → place blueprints (free or grid-snapped) → autonomous workers haul physical `ItemStack`s & spend build power → active structures produce/refine/train new units**—all inspectable live in `apps/level-editor`.

---

## Deliverables

### 1. `crates/sim-core`
- **Unified `EntityArchetype` Registry (Code-Seeded Bootstrap for `P1`, Extracted to RON/JSON in `P4`):**
  - Capability blocks: `BuildSpec`, `MobilitySpec`, `StorageSpec`, `ProductionSpec`, `BehaviorSpec`.
  - Structures are stationary `EntityArchetype` instances sharing the exact same lifecycle (`Blueprint` / `UnderConstruction` → `Active` → `Destroyed`).
- **Physical Local-Stock Economy (`ItemStack`):**
  - Resources exist solely as physical `ItemStack`s inside natural deposits, ground piles, unit carry slots, and structure/stockpile storage buffers (no magic global pool).
  - Deterministic reservation system preventing multiple haulers from double-claiming the same stack or blueprint slot.
- **Finite vs. Replenishable/Farmable Deposits:**
  - Finite deposits (stone, ore) deplete permanently.
  - Replenishable/farmable deposits (forests, crops, solar) regrow/yield according to local `SimClock::multipliers_at(normal)`.
- **Autonomous Worker Utility-AI & Blueprint Construction:**
  - Workers autonomously gather from deposits, haul physical items to stockpiles or `UnderConstruction` blueprints, and spend `build_power * dt` to complete structures.
- **Per-Sector `SectorSummary` Bookkeeping:**
  - Maintain lightweight per-sector counts of structures, workers, and stockpiled items from day 1 so `P6`'s Tier 2 Macro promotion/demotion shares the exact same accounting contract.
- **Canonical Scenarios:** `01_bootstrap_loop` and `02_depletion_and_farming` as deterministic L1 tests + `.ctxscene` presets.

### 2. Shared Kernel (`crates/ui-shell`)
- `ui-shell::DataTable` for tabular stockpile/economy/archetype ledgers.
- `ui-shell::ProjectedOverlayLayer` for batched 3D-to-2D unit health bars, carried-item badges, construction progress bars, and stockpile summaries.

### 3. `apps/econ-rts` & `apps/level-editor`
- **`apps/econ-rts`:** Playable 1-unit + starter-supplies match start, blueprint build menu (free vs. grid-snap toggle), stockpile zone placement, live economy ledger (`DataTable`), and projected progress/carry overlays.
- **`apps/level-editor` (Live Sim Debugger):** Archetype & blueprint placement palette, per-instance `PropertyGrid` inspector/editor (stats, inventories, active job, faction, construction progress), and `diagram-render` resource-flow / active haul-route lines.
