# Phase 1 (`P1`) — Unified Entity Lifecycle & Physical Local-Stock Economy

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md) · [Phase 0 (`P0` Complete)](./01-phase-0-baseline-and-planetary-foundations.md)
> **Status: Implemented (`P1.0`–`P1.6` Complete · L4 Playtest Findings Open · `P1.7` Remediation Planned Before L4 Re-Check & `P2`)**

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

## L4 Playtest Findings (2026-12-18)

During the `P1` L4 human playtest, 10 concerns were reported. Read-only specialist audits traced **4 interaction defects (Concerns 6–9)** plus a **`CommandLog` hashing gap** to `P1` code, keeping `P1` open for targeted remediation slice **`P1.7`** (`P1.0`–`P1.6` remain complete; L4 repeats after `P1.7` QA PASS):

- **Concern 6 — Floating labels ("Harvesting") lag and jump:** `compute_projected_badges` (`apps/econ-rts/src/interaction.rs`) runs in `Update` with previous-frame `GlobalTransform`, unordered against camera-rig systems, and is throttled to `8 Hz` (`0.125 s`) because camera pose is omitted from `interactive_changed`; the Dioxus bridge (`crates/ui-shell/src/bridge.rs`) then polls `use_ui_state(..., 60)` every `60 ms`, projecting raw uninterpolated `20 Hz` simulation positions.
- **Concern 7 — Click selection misses or picks the wrong entity:** `crates/sim-core/src/picking.rs` gives every stationary entity a hardcoded minimum `3 m × 3.5 m × 3 m` AABB (small stones, branches, and `GroundPile`s steal clicks while `4 m` trees miss above `3.5 m`); meanwhile `apps/econ-rts/src/interaction.rs` reads a stale camera `GlobalTransform` for `viewport_to_world` and drops same-frame press/release clicks because `marquee_start` remains `None`.
- **Concern 8 — `RMB` contextual commands do not execute:** In `apps/econ-rts/src/interaction.rs`, the `RMB` handler is guarded by `if let Some(target_wp) = sel.hover_pick.world_pos()`, but `PickTarget::world_pos()` returns `None` for `PickTarget::Entity`, so entity-targeted `ContextualOrder`s are never emitted. Additionally, `handle_contextual_order` (`crates/sim-core/src/world.rs`) leaves previously moved units in `ControlMode::DirectSquad`, and `step_worker_jobs` skips non-`Autonomous` units.
- **Concern 9 — Build drawer never places blueprints:** Same-frame quick clicks are dropped by the marquee state machine; `Possessed` / `ThirdPersonFollow` mode never executes placement even while displaying a green ghost; scatter entities under the cursor cause `world_pos()` to return `None`; the ghost validator checks `1 m` half-extents whereas `PlaceBlueprint` validates archetype `footprint_half_extents_fp` (`1.5–2 m`) and silently rejects; and while paused, commands are not drained yet the placement ghost is cleared.
- **`CommandLog` Identity Gap (Determinism Hygiene):** `CommandLog::hash_into` (`crates/sim-core/src/command.rs`) hashes `ApplyTerrainEdit` without its edit payload and `ContextualOrder` without selected `unit_ids` generations, `target_entity` generation, or `target_pos.y` (note: `SimWorld::state_hash()` already hashes terrain edits).

**Why `P1` L2/L3 Gates Passed (Reopened Scope) & Native GPU Context:**
- `apps/econ-rts/e2e/` previously exercised DOM buttons (`Select All`, build-then-cancel, debug crater) and never tested real 3D pointer picking, `RMB` contextual orders, world-click blueprint placement, or same-frame projected-label accuracy. Those specific `P1` L2/L3 verification claims are reopened and gated under `P1.7-L2-01..04`.
- On WSL2, Native runs on the discrete RTX 5070 Ti only via the opt-in experimental user-local Mesa Dozen Vulkan launcher (short diagnostic runs observed `econ-rts` ≈ `68–90 FPS`, `level-editor` ≈ `61–62 FPS`); default/fallback WSL2 runs use CPU software Vulkan (`llvmpipe`, where the `>= 40 FPS` guardrail was verified).

**Routing of Non-Blocking L4 Concerns (1–5 & 10) to Later Phases:**
- **Concern 1 (World ends after a short walk — static `VoxelWorld::new(8)` `256³` / `±64 m` cube, fixed `FloatingOrigin`, eager `±48 m` ecology, `remove_voxel` node leak):** Routed to **[`P6`](./07-phase-6-earth-scale-planet-and-orbital-destruction.md)** (Interim Infinite `FlatPlane` rolling origin, node reclamation & lazy sector ecology via `SimRng::sector_rng` before `CubeSpherePlanet`).
- **Concern 2 (Render distance too small / visible terrain border — `5×5` regions ≈ `40 m` radius, unwired `SvoLodPlugin`, weak weather-only fog strength at midday plus `0.92` max opacity clamp):** Split across **[`P4`](./05-phase-4-fields-hydrology-volumetrics-and-navigation.md)** (weather-independent Aerial Distance Fog hiding the terrain cutoff) and **[`P6`](./07-phase-6-earth-scale-planet-and-orbital-destruction.md)** (far-horizon terrain LOD & streaming).
- **Concern 3 (Provisional rigid `8³–16³` models in `crates/sim-core/src/procedural_meshes.rs`, unused `.svob` loader, no SDF primitives or bone driver):** Routed to **[`P5`](./06-phase-5-data-driven-theme-packs.md)** (animated `.svob` segmented voxel bone rigs + SDF voxels/rounded caps; skinned SDF ray-warping stays in Plan 04).
- **Concern 4 (No player Dig/Place Block, heightmap-only `ProceduralGeology::apply_edits`, mass-ledger bypass, whole `32×32` re-stream, `~2 m` dig headroom; `SimCommand::SpawnEntity` exists, but no in-game editor workflow or sandbox-gated move/teleport/delete):** Terrain Dig/Place Block & sparse 3D deltas routed to **[`P3`](./04-phase-3-ballistics-destruction-and-victory.md)**; in-game editor entity workflow (reusing `SpawnEntity` via a validated sandbox path without breaking normal sim spawning, plus sandbox-gated move/teleport & delete `SimCommand`s) routed to **[`P2`](./03-phase-2-biosphere-needs-markets-and-assimilation.md)**.
- **Concern 5 (Static opaque `RIVER_WATER_MATERIAL` terrain voxels, dead refraction path, no flow):** Routed to **[`P4`](./05-phase-4-fields-hydrology-volumetrics-and-navigation.md)** (dedicated sparse 3D Eulerian GPU pressure fluid volume separate from terrain SVO; Gate B fluid authority & coupling contract).
- **Concern 10 (Monolithic `apps/level-editor` with global `EDITOR_BRIDGE: OnceLock` & hardcoded capture chain):** Routed to **[`P2`](./03-phase-2-biosphere-needs-markets-and-assimilation.md)** (extract embeddable `crates/editor-workbench` + toggleable `econ-rts` overlay).

---

## Serialized Slice Breakdown (`P1.0`–`P1.7`)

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
| **`P1.7` — L4 Interaction Remediation & Real-Pointer Gates** | Planned | `Simulation & Gameplay Engineer` → `Editor & UI Engineer` → `QA, Determinism & Perf Director` *(serialized)* | `crates/sim-core/src/{picking.rs,world.rs,command.rs,bevy_bridge.rs}`, `apps/econ-rts/src/{interaction.rs,ui.rs,main.rs}`, `crates/ui-shell/src/bridge.rs`, `apps/econ-rts/e2e/` | **(a)** `RMB` entity-target economic `ContextualOrder`s (preserving bare-ground `MoveUnits` & the 5-slot `DirectSquad` retinue cap) + entity economic orders return previously moved units to `Autonomous` job execution without consuming `DirectSquad` slots; **(b)** single-click blueprint placement in both `Strategic` and `Possessed`/`ThirdPersonFollow`, terrain-ray fallback under scatter, one shared validator for ghost & `PlaceBlueprint` (archetype `footprint_half_extents_fp` + water-table requirement), visible invalid reason, and *(proposed default)* paused placement shown as pending and applied deterministically on resume; **(c)** archetype/visual-accurate pick bounds, nearest-hit ordering, current-frame camera `GlobalTransform` after camera-rig systems, and same-frame click handling; **(d)** labels projected after camera update & transform propagation every frame while camera/anchors move, using interpolated render positions and `<= 16 ms` or event-driven UI bridge push; **(e)** `CommandLog::hash_into` hashes full `ApplyTerrainEdit` payload and full `ContextualOrder` payload (including selected `unit_ids` & `target_entity` generations plus `target_pos.y`). |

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
- [x] **L3 Live Browser Check & Specs (`P1.6` Baseline — Real-Pointer Claims Reopened in `P1.7`):** `econ-rts` **`5/5` E2E gates PASS** (DOM-button baseline) and `level-editor` `T1/T8/T10` **`3/3` PASS** (`0` JS/WASM/WebGPU errors); `.workflow-tools/spec/` passes `spec_health` **`14/14`** (`0` issues, `98/98` `code_refs` valid). Real-pointer picking, `RMB` orders, world-click placement, and same-frame label tracking are reopened under `P1.7-L2-01..04`.

### `P1.7` — L4 Interaction Remediation & Real-Pointer Gates (Open — Proposed Targets)
> *Note: Numeric thresholds and paused-placement pending/resume behavior below are **proposed `P1.7` acceptance targets** (not past passes or already human-approved defaults); completed `P1.0`–`P1.6` passes and measurements remain recorded above.*

- [ ] **`P1.7-L1-01` (`CommandLog` Hash Sensitivity):** `CommandLog::hash_into` distinguishes all `ApplyTerrainEdit` payload mutations and full `ContextualOrder` payload mutations (including selected `unit_ids` generations, `target_entity` generation, and `target_pos.y`).
- [ ] **`P1.7-L2-01` (Real-Pointer 3D Pick Accuracy):** Proposed target: `100` seeded camera/target poses driven by real pointer events achieve `>= 99%` correct entity IDs and `100%` nearest-occluder ordering (accurate archetype/visual bounds in `picking.rs`, current-frame camera transform & same-frame click handling in `apps/econ-rts/src/interaction.rs`).
- [ ] **`P1.7-L2-02` (Same-Frame Projected Label Tracking):** Proposed target: projected screen-space label anchor error `<= 2 CSS px` in the same frame during scripted pan, orbit, and zoom trajectories (interpolated render positions, post-camera/transform-propagation projection, `<= 16 ms` or event-driven UI bridge).
- [ ] **`P1.7-L2-03` (Real `RMB` Move & Entity Economic Orders):** Real `RMB` click on bare terrain emits `MoveUnits` (preserving the `5`-slot `DirectSquad` retinue cap) within `1` tick; a subsequent real `RMB` click on a known resource/work entity target with that same moved worker emits `ContextualOrder` within `1` tick, returns the worker to `Autonomous` job execution without consuming `DirectSquad` slots, and produces the expected contract/state change within proposed `40`-tick target.
- [ ] **`P1.7-L2-04` (Real-Click Blueprint Placement):** `B` → select blueprint → real valid world click spawns `ConstructionSite` at the expected position across both running and paused states *(proposed default: pending visual while paused, applied deterministically on resume)* and both `Strategic` & `Possessed`/`ThirdPersonFollow` modes (with terrain-ray fallback under scatter); invalid clicks surface a clear invalid reason with zero state or inventory mutation.
- [ ] **`P1.7-N1-01` (Native Perf Adapter/Driver Telemetry):** Native performance gate records active GPU adapter and driver string: when launched on a discrete GPU (e.g., via the opt-in WSL2 Mesa Dozen launcher on RTX 5070 Ti), proposed threshold is `p95` frame time `<= 16.6 ms`, while default/fallback CPU software Vulkan (`llvmpipe`) retains the verified `>= 40 FPS` guardrail from `P1-L2-03`.
- [ ] **L4 Human Milestone Checkpoint:** Blocked on `P1.7` QA PASS, then repeat L4 human playtest before deepening [Phase 2 (`P2`)](./03-phase-2-biosphere-needs-markets-and-assimilation.md).
