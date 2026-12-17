# Phase 1 (`P1`) — Unified Entity Lifecycle & Physical Local-Stock Economy

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md) · [Phase 0 (`P0` Complete)](./01-phase-0-baseline-and-planetary-foundations.md)
> **Status: Complete (`P1.0`–`P1.6` · L1–L3 Verified · Awaiting L4 Human Checkpoint · `P2` Next After L4 Sign-Off)**

---

## Objective

Prove the **Protagonist + Pioneer physical supply-chain loop** on top of `P0`'s fixed-point, sector-aware simulation core (`crates/world-geo` + `crates/sim-core`) and seamless 3rd-person ↔ Strategic RTS camera: **start as 1 directly controllable protagonist (`#1 Pioneer`) with modest gear → forage 0-tech scatter, finite mineral outcrops, and replenishable flora (`#2 TimberTree`, `#3 BerryBush`, `#5 FarmPlot`) → hand-craft foundational tools and build `#10 Campfire` / `#14 Workbench` / `#12 Handcart` → place blueprints (rotation `R`, Free vs. Grid-Snap `G`, terrain suitability tinting) → hand off seamlessly to autonomous workers hauling conserved physical `ItemStack`s along trampled desire-paths (`SurfaceWearMap`)**—all inspectable in `apps/econ-rts` and live-debuggable in `apps/level-editor` at bit-exact Native == Browser WASM parity.

---

## Locked Gate A Decisions (`P1`)

1. **Embedded RON Archetype Loading (`include_str!` + `ron::from_str`):**
   - Seed `P1`'s **16-role subset** and dual-theme **`ItemKind`s** from an embedded RON manifest parsed via `ron::from_str` on both Native and `wasm32` (zero `std::fs`):
     - **16-Role Subset:** `#1 Pioneer` (`SentientUnit`), `#2 TimberTree` (+ `Sapling` / `TreeStump` lifecycle variants), `#3 BerryBush`, `#4a StoneOutcrop` / `#4b IronOutcrop` (→ `ExhaustedVein`), 0-tech scatter (`LooseStone`, `FallenBranch`, `Reeds`), `#5 FarmPlot`, `#9 Well`, `#10 Campfire`, `#11 Stockpile`, `#12 Handcart`, `#13 Shelter`, `#14 Workbench`, and `#200 GroundPile`.
     - **Dual-Theme `ItemKind`s:** 11 materials & consumables (`Timber`, `Firewood`, `Plank`, `RawStone`, `RawOre`, `MetalIngot`, `PlantFiber`, `Water`, `Berries`, `Grain`, `Rations`) plus 5 durability-tracked tools (`StoneAxe`, `StonePick`, `IronAxe`, `IronPick`, `Hoe`) — mapping cleanly to both Medieval Frontier and Futuristic Colony themes.
2. **`SurfaceWearMap` (`2m` Cells) & `FlattenPad` Timing:**
   - Store `trample_wear_q8` in `crates/world-geo` at **`2m × 2m` cell resolution** (`32×32 = 1 KB` per active `64m` `SectorId` inside a deterministic `BTreeMap<SectorId, [u8; 1024]>`).
   - `voxel-svo`'s `RegionPager` applies quantized 4-tier visual updates (`wear >> 6`) budgeted at **`<= 64` columns/frame**.
   - Emit `TerrainEditOp::FlattenPad` on the **first construction work tick** (preventing free terraforming via place-and-cancel blueprint spam), while preserving `instant: true` for `P0` lockstep (`0x94119e1ba1ce9a8d`) and sandbox placement.
3. **Hitchable `#12 Handcart` Entity & 5-Tool Durability Loop:**
   - `#12 Handcart / Utility Rover` is an independent mobile `SimEntityId` with `hitch_holder: Option<SimEntityId>`, **`160` mass / `8` slots** capacity, **`+35%` movement speed** on compacted `trample_wear_q8` paths, and can be unhitched/parked at build sites as a mobile depot.
   - The 5 tools (`StoneAxe`, `StonePick`, `IronAxe`, `IronPick`, `Hoe`) multiply gather/build rates, wear durability on use, enter **`Broken` (`1.0×` bare-hand rate, never deleted)** at `0` durability, and repair at `#14 Workbench` for exact **`25%` primary material** (`1 RawStone` for stone tools or `1 MetalIngot` for iron tools).
4. **Economic `RMB` Orders vs. `DirectSquad` Retinue Cap (`5`):**
   - Strategic `RMB` economic orders (`Harvest`, `Haul`, `Build`, `AssignWorker`, `AttachCart`) assign prioritized `ContractLedger` tasks to `Autonomous` workers **without** consuming the 5-slot `DirectSquad` Influence cap, reserving the 5-slot cap strictly for direct tactical `MoveUnits`.
5. **Possessed Action Grammar (`PROFILE_POSSESSED`):**
   - **`LMB` hold:** Continuously harvests targeted node/scatter or builds targeted `ConstructionSite` (auto-depositing matching carried `ItemStack`s on `ConstructionSite` contact).
   - **`E` tap:** Contextually picks up `GroundPile`, deposits into `Stockpile` / `ConstructionSite` / `Workbench`, or hitches/unhitches `#12 Handcart`.
   - **`Q` tap:** Drops carried stack into a physical `#200 GroundPile` at feet.
   - **`C` tap:** Toggles the 0-tech Hand-Craft popover (keeping `RMB` clean for blueprint cancel and `P3` combat).
6. **Batch-Stepped Browser Lockstep & Perf Gates:**
   - Preserve `P0` lockstep (`0x94119e1ba1ce9a8d`) alongside batch-stepped Native == Browser WebGPU `state_hash()` parity for `01_bootstrap_loop` and `02_depletion_and_farming`, Criterion mixed-economy `<= 4.0 ms/tick`, and Native `econ-rts` `llvmpipe >= 40 FPS` (`P1-L1-01..07`, `P1-L2-01..03`).

---

## Deadlock-Free Bootstrap Rules & Integer Growth Formula

### Deadlock-Free 0-Tech Bootstrap Invariants
- **Bare-Hand Floor (`1.0×`):** Any empty-handed `SentientUnit` (`0` tools, `0` structures, `0` coins) can always harvest 0-tech scatter (`LooseStone`, `FallenBranch`, `Reeds`), forage `#3 BerryBush`, and draw `Water` from upland streams or `#9 Well`.
- **0-Tech Hand-Craft (`C` Popover, No Workshop Required):** Bare-hand materials craft directly into starter tools (`StoneAxe`, `StonePick`, `Hoe`) and starter structure blueprints (`#10 Campfire`, `#14 Workbench`, `#11 Stockpile`, `#13 Shelter`), eliminating any tool↔workshop circular dependency.
- **No Tool Erasure:** Tools at `0` durability enter `Broken` (`1.0×` bare-hand fallback, never deleted) and repair at `#14 Workbench` for exact `25%` primary material (`1 RawStone` or `1 MetalIngot`).
- **Lossless Blueprint Cancellation:** Canceling a `Blueprint` or `UnderConstruction` site refunds `100%` of delivered `ItemStack`s into `#200 GroundPile`(s) (preserving mass conservation) and, because `FlattenPad` fires only on the first work tick, unworked blueprint cancellation leaves terrain untouched.
- **Mass Conservation Ledger:** Private-qty `ItemStack` API enforces that every unit of matter passes through audited transitions verified by `SimWorld::verify_mass_conservation()`:
  $$\text{minted} + \text{recipe\_produced} = \text{inventories} + \text{ground\_piles} + \text{construction} + \text{recipe\_consumed} + \text{sunk\_structures} + \text{decayed}$$

### Deterministic `u128` Crop & Flora Growth Formula
All flora (`Sapling` → `#2 TimberTree`, `#3 BerryBush` berry yield) and `#5 FarmPlot` crops accumulate growth in fixed-point Q16 (`growth_q16: u32`, maturing at `65_536`) using strictly integer `u128` arithmetic with zero floats and zero platform divergence:

$$\Delta g_{q16} = \left\lfloor \frac{\text{base\_rate\_q16} \times \text{fertility\_q8} \times \text{moisture\_q8} \times \text{soil\_depth\_q8} \times \text{season\_growth\_q15} \times \text{sunlight\_q15}}{255^3 \times 32768^2} \right\rfloor$$

- Inputs come directly from `SurfaceSample` (`soil_fertility_q8`, `moisture_q8`, `soil_depth_q8`, with `#5 FarmPlot` tilling/irrigation bonuses clamped to `0..=255`) and `SimClock::multipliers_at(normal)` (`season_growth_q15`, `sunlight_q15` in `0..=32768`).
- Peak `u128` numerator is $\approx 1.17 \times 10^{21} \ll \text{u128::MAX}$ ($3.4 \times 10^{38}$), guaranteeing zero overflow. Zero `moisture_q8`, `soil_depth_q8`, or winter `season_growth_q15` yields exact `0` growth; finite mineral outcrops (`#4a StoneOutcrop`, `#4b IronOutcrop`) never regrow and transition permanently to `ExhaustedVein` when depleted.

---

## Serialized Slice Breakdown (`P1.0`–`P1.6`)

> Obeys the Studio Charter's exclusive `WRITE_SCOPE` boundaries and single-checkout Cargo-lock serialization rule.

| Slice | Status | Owner | Write Scope | Key Deliverables |
|---|---|---|---|---|
| **`P1.0` — Architecture, Spec & Crate Contracts (Stage 2)** | Complete | `Engine & Systems Architect` | `plans/03-planetary-economic-rts/`, `.workflow-tools/spec/` (`spec-mcp`), `Cargo.toml`, minimal cross-crate trait/type stubs (`crates/world-geo/`, `crates/sim-core/`, `crates/ui-shell/`) | Lock `SurfaceWearMap` (`world-geo`), embedded RON `ArchetypeDef` + private-qty `ItemStack` + `ContractLedger` + `SectorSummary` schemas (`sim-core`), `DataTable` & `ProjectedOverlayLayer` contracts (`ui-shell`), and `P1` specs (`spec_health` green). |
| **`P1.1` — `SurfaceWearMap`, Embedded RON Registry & Mass-Conserved `ItemStack`** | Complete | `Simulation & Gameplay Engineer` | `crates/world-geo/src/`, `crates/sim-core/Cargo.toml`, `crates/sim-core/src/{archetype.rs,item.rs,inventory.rs,assets/p1_archetypes.ron}` | Implement `world_geo::SurfaceWearMap` (`2m` cells in `BTreeMap<SectorId, [u8; 1024]>`, hashed in `state_hash()`), embedded `include_str!` + `ron::from_str` loader for the 16-role subset & dual-theme `ItemKind`s, private-qty `ItemStack`, `Inventory` / `#200 GroundPile` / equipment slots, and `SimWorld::verify_mass_conservation()`. |
| **`P1.2` — `ContractLedger`, `FlattenPad`-on-First-Work, `#12 Handcart` & 5-Tool Loop** | Complete | `Simulation & Gameplay Engineer` | `crates/sim-core/src/{contract.rs,construction.rs,handcart.rs,craft.rs,sector.rs,world.rs,command.rs}` | Implement Day-1 `ContractLedger` (implicit/derived haul, build, harvest, craft, attach-cart contracts + deterministic reservations), `FlattenPad` emission on first construction work tick (`instant: true` preserved for `P0`), hitchable `#12 Handcart` (`160` mass / `8` slots / `+35%` wear speed / mobile depot), 5-tool durability → `Broken` → `#14 Workbench` `25%` repair, 0-tech hand-craft, and `SectorSummary` bookkeeping. |
| **`P1.3` — Finite Outcrops, `u128` Flora/Farm Growth & Canonical Scenarios** | Complete | `Simulation & Gameplay Engineer` | `crates/sim-core/src/{ecology.rs,scenarios.rs,world.rs}`, `crates/sim-core/tests/`, `crates/sim-core/benches/` | Implement finite `#4a StoneOutcrop`/`#4b IronOutcrop` → `ExhaustedVein`, `#9 Well` aquifer tap (`water_table_depth_q8`), deterministic `u128` flora/crop growth (`Sapling`/`#2 TimberTree`/`TreeStump`, `#3 BerryBush`, `#5 FarmPlot`), canonical scenarios `01_bootstrap_loop` & `02_depletion_and_farming`, `P1-L1-01..07` tests, and Criterion mixed-economy bench. |
| **`P1.4` — `voxel-svo` 4-Tier Wear Visuals & `ui-shell` Ledger/Overlay Widgets** | Complete | `Voxel & Graphics Engineer` → `Editor & UI Engineer` *(serialized)* | `crates/voxel-svo/src/world/`, `crates/ui-shell/src/` | Wire `RegionPager` quantized 4-tier `trample_wear_q8` (`wear >> 6`) updates budgeted `<= 64` columns/frame + blueprint ghost/suitability tinting (`INST_FLAG_GHOST`, `INST_FLAG_HIGHLIGHT`); implement `ui-shell::DataTable` and `ui-shell::ProjectedOverlayLayer`. |
| **`P1.5` — `apps/econ-rts` Pioneer Economy UX & `apps/level-editor` Live Economy Debugger** | Complete | `Simulation & Gameplay Engineer` → `Editor & UI Engineer` *(serialized)* | `crates/sim-core/src/bevy_bridge.rs`, `apps/econ-rts/src/`, `apps/level-editor/src/` | Wire `PROFILE_POSSESSED` (`LMB` hold harvest/build + auto-deposit, `E` pickup/deposit/hitch, `Q` drop `GroundPile`, `C` 0-tech Hand-Craft popover) & `PROFILE_STRATEGIC_RTS` (economic `RMB` orders bypassing 5-slot `DirectSquad` cap, `Double-Click` role select, `Tab` subgroup cycle, Selection Context Inspector, Categorized Build Drawer `B`/`R`/`G` with slope/fertility/water tinting, `DataTable` economy/contract ledger); upgrade `level-editor` with archetype/blueprint palette, `PropertyGrid` inventory/contract editor, and `diagram-render` haul-route overlays. |
| **`P1.6` — Spec Reconciliation + L1/L2/L3 Verification & Batch-Stepped Browser Lockstep** | Complete | `Engine & Systems Architect` → `QA, Determinism & Perf Director` | `.workflow-tools/spec/` (`spec-mcp`), `apps/econ-rts/e2e/`, `apps/level-editor/e2e/` | Reconcile all `P1` `SPEC_DELTA`s (`spec_health` green) and execute `P1-L1-01..07`, `P1-L2-01..03`, `level-editor` E2E regression, and L3 live browser verification on Native & WebGPU. |

---

## Verification Gates & Exit Criteria (`P1`)

### L1 — Deterministic Unit & Invariant Gates (`P1-L1-01..07`)
- [x] **`P1-L1-01` (Private-Qty `ItemStack`):** `ItemStack` quantity field is private; zero-quantity stacks are unrepresentable; all creation/transfer/split/merge/consume paths enforce audited invariants.
- [x] **`P1-L1-02` (Mass Conservation):** `SimWorld::verify_mass_conservation()` passes at every tick checkpoint across harvest, haul, handcart transfer, craft, build, blueprint cancel, and decay (`minted + recipe_produced == inventories + ground_piles + construction + recipe_consumed + sunk_structures + decayed`).
- [x] **`P1-L1-03` (`01_bootstrap_loop`):** Canonical scenario proves deadlock-free bare-hand forage → 0-tech hand-craft → `#10 Campfire` / `#14 Workbench` / `#11 Stockpile` / `#13 Shelter` → `#12 Handcart` hitch & autonomous haul/build completion without soft-locks, with `FlattenPad` firing strictly on first construction work tick.
- [x] **`P1-L1-04` (`02_depletion_and_farming`):** Canonical scenario proves permanent mineral depletion (`StoneOutcrop`/`IronOutcrop` → `ExhaustedVein`) alongside multi-season `u128` integer flora & `#5 FarmPlot` regrowth driven by `SurfaceSample` fertility/moisture/soil depth and `SimClock` seasonal multipliers.
- [x] **`P1-L1-05` (5-Tool Durability & Repair):** All 5 tools (`StoneAxe`, `StonePick`, `IronAxe`, `IronPick`, `Hoe`) wear to `Broken` (`1.0×` rate, never deleted) and repair at `#14 Workbench` for exact `25%` primary material (`1 RawStone` or `1 MetalIngot`).
- [x] **`P1-L1-06` (`state_hash()` Perturbation Sensitivity):** Perturbing any `P1` table (archetype instances, inventories, `GroundPile`s, `ConstructionSite`s, `ContractLedger`, `ResourceNode`s, `SectorSummary`, or `SurfaceWearMap`) produces a distinct `SimWorld::state_hash()`.
- [x] **`P1-L1-07` (Zero Authoritative Floats & WASM Parity):** Zero `f32`/`f64` in authoritative `P1` simulation state/math; `cargo check --workspace --target wasm32-unknown-unknown` (`0` warnings) and `cargo test --workspace` (`542` tests, `0` failures) pass cleanly.

### L2 / L3 / L4 — Browser Lockstep, Performance & Sign-Off Gates (`P1-L2-01..03`)
- [x] **`P1-L2-01` (P0 Regression + Batch-Stepped Browser WebGPU == Native Lockstep):** Bit-exact Native CLI == Browser WASM `state_hash()` parity verified across:
  - `p0_canonical_lockstep` (180 ticks): `0x94119e1ba1ce9a8d`
  - `01_bootstrap_loop` (1000 ticks): `0x9be7d65729dff0f7`
  - `02_depletion_and_farming` (4000 ticks): `0x78d869bd211ae7bd`
- [x] **`P1-L2-02` (Criterion Mixed Economy Benchmark):** `p1_mixed_economy_2000_workers_500_nodes` = **`1.20 ms/tick`** (`<= 4.0 ms/tick` budget) and **`261.9 us/hash`** across 2,500 active entities.
- [x] **`P1-L2-03` (Native `econ-rts` `llvmpipe` Perf Guardrail):** Native `econ-rts` on CPU software Vulkan (`llvmpipe`) with 183 active 3D valley instances = **`42.14 FPS` sustained mean** (`>= 40 FPS` software-adapter budget).
- [x] **L3 Live Browser Check & Specs:** `econ-rts` **`5/5` E2E gates PASS** and `level-editor` `T1/T8/T10` **`3/3` PASS** (`0` JS/WASM/WebGPU errors); `.workflow-tools/spec/` passes `spec_health` **`14/14`** (`0` issues, `98/98` `code_refs` valid).
- [ ] **L4 Human Milestone Checkpoint:** Awaiting sign-off before deepening [Phase 2 (`P2`)](./03-phase-2-biosphere-needs-markets-and-assimilation.md).
