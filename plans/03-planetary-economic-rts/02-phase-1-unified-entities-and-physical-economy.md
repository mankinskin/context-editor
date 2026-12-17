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
  - Single unified **`SentientUnit` (`Human`)** differentiated by equipped tools/carts, faction, and `ControlMode` (`Possessed | DirectSquad | Autonomous`), plus stationary structures, flora, mineral deposits, and physical **`GroundPile` / Dropped Loot** containers sharing the same lifecycle (`Blueprint` / `UnderConstruction` → `Active` → `Destroyed`).
  - **Bare-Hand Bootstrap (`0`-Tech Hand-Craft):** Empty-handed units can forage branches, loose stone, berries, and stream water, and hand-craft a `Crude Flint Tool`, `Torch`, or `Campfire` so no scenario can soft-lock without a workshop.
  - Capability blocks active in `P1`: `BuildSpec` (incl. `FlattenPad` foundation prep), `MobilitySpec` (incl. compacted desire-path speed bonus from `trample_wear_q8`), `StorageSpec` (carry slots + equipped tool/cart slots + owned structure buffers + `OwnerId`), `ProductionSpec`, `BehaviorSpec`, and `EcologySpec` regrowth for flora/grass.
- **Physical Local-Stock Economy (`ItemStack`), Day-1 `ContractLedger` Foundation & Tool/Cart Multipliers:**
  - Resources, coins, and crafted tools/carts exist solely as conserved physical `ItemStack`s inside natural flora/deposits, `GroundPile`s, unit carry/equipment slots, and owned structure/stockpile buffers (zero magic global pool).
  - Introduce the foundational **`ContractLedger`** supporting **implicit/derived haul, build, and retainer-provisioning contracts** alongside direct physical barter/item transfers from Day 1 (extended in `P2` with floating market bid-ask prices, wages, and leases).
  - Equipped tools (stone/iron axe, pickaxe, hoe) multiply gather/build rates, wear durability, and support **`25%`-cost repair** at a workshop; **`#12 Handcart / Mobile Depot`** multiplies carry capacity (`4×`), gains **`+35%` speed** along trampled desire-paths/roads, and acts as a mobile `Retainer` provisioning anchor; **`#9 Well / Aquifer Tap`** taps `SurfaceSample::water_table_depth_q8` for inland water.
  - Deterministic reservation system preventing multiple haulers from double-claiming the same stack, contract, or blueprint slot.
- **Finite Mineral Outcrops vs. Fertility/Moisture/Season-Driven Flora & Farms:**
  - Finite mineral outcrops (stone, iron ore) deplete permanently.
  - Replenishable flora (`Timber Tree`, `Berry Bush`, grass) and constructed `Farm Plot`s regrow/yield according to local `SimClock::multipliers_at(normal)`, `SurfaceSample::soil_depth_q8`, `soil_fertility_q8`, and `moisture_q8`.
- **Protagonist Direct Interaction + Autonomous Worker Handoff:**
  - In `Possessed` mode (`LMB` primary action, `RMB` secondary action, cursor-aimed camera with `MMB` free-look unlock), the protagonist can directly gather, hand-craft, haul, and build; zooming out transitions the protagonist to `AvatarStance` (*Self-Care & Local Lead*) while `Autonomous` followers fulfill implicit/explicit haul, craft, and blueprint sub-contracts.
- **Per-Sector `SectorSummary` Bookkeeping:**
  - Maintain lightweight per-sector counts of structures, workers, flora biomass, and stockpiled items from day 1 so `P2` market scarcity pricing and `P7`'s Tier 2 Macro promotion/demotion share the exact same accounting contract.
- **Canonical Scenarios:** `01_bootstrap_loop` and `02_depletion_and_farming` as deterministic L1 tests + `.ctxscene` presets.

### 2. Shared Kernel (`crates/ui-shell`)
- `ui-shell::DataTable` for tabular stockpile/contract/archetype ledgers.
- `ui-shell::ProjectedOverlayLayer` for batched 3D-to-2D unit/structure bars, carried-item badges, construction progress bars, and strategic tactical banners.

### 3. `apps/econ-rts` & `apps/level-editor`
- **`apps/econ-rts`:** Playable 1-protagonist pioneer start, `LMB` select/deselect/marquee + `Double-Click` role select + `Tab` subgroup cycling + `MMB` camera orbit + `RMB` orders, **Selection Context Inspector** (unit role, active task/contract, equipped tool/cart, carry slots; structure recipe buffers, construction progress & missing materials; deposit remaining yield/regrowth), **Selection-Dependent Command & Stance Drawer** paired with the **Categorized Build Drawer (`B`)** (yaw rotation `R`, Free vs. Grid-Snap `G`, slope/fertility/water suitability tinting), and live economy/contract ledger (`DataTable`).
- **`apps/level-editor` (Live Sim Debugger):** Archetype & blueprint placement palette, per-instance `PropertyGrid` inspector/editor (stats, inventories, equipped items, active contract/job, `OwnerId`, faction, construction progress), and `diagram-render` resource-flow / active haul-route lines.
