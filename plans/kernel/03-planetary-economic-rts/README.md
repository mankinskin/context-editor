# Plan 03 — Planetary Economic RTS (`crates/sim-core`, `apps/econ-rts` & `apps/level-editor`)

> **Status: Active**
>
> Follows [02-platform-evolution-and-apps](../02-platform-evolution-and-apps/README.md) (Completed & Closed — shared kernel `1A`/`1A.5`/`1B.8`, Level & Asset Editor `2.1`–`2.8`, `apps/turnbased-rpg` rebrand, and the initial `sim-core`/`econ-rts` R0 bootstrap in commit `379c0bf`).
> Non-RTS deferred work (`apps/graph-editor`, `apps/turnbased-rpg`, `crates/kernel-replay`, and optional post-prototype polish) lives in [04-post-rts-platform-and-apps](../04-post-rts-platform-and-apps/README.md).

---

## Goal

> **Deliver a deterministic, theme-agnostic, Earth-scale Planetary Economic Strategy & Living-World Game (`crates/sim-core` + `apps/econ-rts`) co-developed with its live simulation debugger (`apps/level-editor`), running at parity on Native desktop and Web (`wasm32` / WebGPU). Starting as a single directly controllable protagonist—surviving in a realistic geological, hydrological, and ecological biosphere, living or trading inside foreign settlements, or gathering loyal followers—players seamlessly zoom out to build physical supply-chain & coin-market economies, command armies, and shape an entire destructible voxel planet (`0.25m–0.5m` surface resolution) scaling to millions of autonomous units via camera-independent 3-tier deterministic simulation LOD (`Micro / Meso / Macro`) with read-only full-detail visual rehydration.**

---

## Execution Sequence (Phases `P0`–`P7`)

Every phase delivers a **playable, deterministic vertical slice** across `crates/sim-core`, `apps/econ-rts`, and `apps/level-editor` on both Native and Web (`wasm32`), verified with the 4-layer pyramid in [VERIFICATION-STRATEGY.md](../02-platform-evolution-and-apps/VERIFICATION-STRATEGY.md). Living-world depth (protagonist possession, biosphere, citizen needs, wages/markets, social assimilation, and volumetric water/atmosphere) is proven at valley/regional scale first (`P1`–`P4`) on planetary-ready data structures before unlocking full Earth-scale streaming (`P6`) and million-unit macro LOD (`P7`).

| Phase | Document | Status | Focus |
|---|---|---|---|
| **Architecture** | [00-architecture-and-invariants.md](./00-architecture-and-invariants.md) | Locked | The 7 architectural invariants, `crates/world-geo` acyclic DAG, protagonist-to-empire control & UX model, trophic biosphere, 4-chain & unified Day-1 contract economy, paper-playthrough validation, 16 canonical roles, and 10 scenarios (`01`–`10`) |
| **Phase 0 (`P0`)** | [01-phase-0-baseline-and-planetary-foundations.md](./01-phase-0-baseline-and-planetary-foundations.md) | **Complete (`P0.0`–`P0.6` · L1–L4 Signed Off)** | Zero-Bevy `crates/world-geo` (`fixed_math`, `i64` `WorldPos`, `ProceduralGeology` + upland rivers + aquifer/soil depth, `TerrainEditOp`, `SectorId`, `SectorWeather`), `sim-core` `SpatialHashGrid` & planetary `SimClock`, `0.5m` default surface voxel scale, cursor-aimed Protagonist (`V` 1st-person) ↔ `MMB`-orbit RTS controls (`B` Build Drawer, `1–9` Control Groups) & true 3D `PickTarget` raycasting, plus living specs & Native==WASM hash/E2E gates (`P0.0`–`P0.6`) |
| **Phase 1 (`P1`)** | [02-phase-1-unified-entities-and-physical-economy.md](./02-phase-1-unified-entities-and-physical-economy.md) | **Implemented (`P1.0`–`P1.6` · L4 Findings Open · `P1.7` Planned)** | Protagonist + Pioneer loop: embedded-RON `EntityArchetype` registry (16-role subset + dual-theme `ItemKind`s), private-qty `ItemStack` mass conservation, `SurfaceWearMap` (`2m` cells) & first-work-tick `FlattenPad`, hitchable `#12 Handcart` & 5-tool durability/repair, Day-1 `ContractLedger` (RMB economic orders bypassing 5-slot `DirectSquad` cap), `u128` flora/farm growth, Selection Context Inspector, `level-editor` live economy debugger (`01_bootstrap_loop`, `02_depletion_and_farming`), plus **`P1.7`** L4 interaction remediation & real-pointer gates (picking, RMB orders, blueprint placement, same-frame labels, `CommandLog` hash fix) |
| **Phase 2 (`P2`)** | [03-phase-2-biosphere-needs-markets-and-assimilation.md](./03-phase-2-biosphere-needs-markets-and-assimilation.md) | Planned *(Next after `P1.7` QA PASS & L4 repeat)* | Trophic biosphere (grass, `Deer`, `Wolf`, `Bear`, `River Fish`, pollinators/carrion swarms), citizen needs & spoilage/preservation, physical coins/barter/wages/leases on the unified `ContractLedger`, foreign-faction life, witness-based property/crime, Influence cap & 4-path assimilation (`10_frontier_valley_ecology_and_assimilation`), plus **embeddable level editor crate (`crates/editor-workbench`)**, toggleable `econ-rts` editor overlay, and Sandbox-gated entity editing (validated editor `SpawnEntity` path + move/teleport & delete `SimCommand`s) |
| **Phase 3 (`P3`)** | [04-phase-3-ballistics-destruction-and-victory.md](./04-phase-3-ballistics-destruction-and-victory.md) | Planned | Custom deterministic ballistic & radial-impulse integrator, surface destructible craters via `TerrainEditOp`, **player Dig & inventory-backed Place Block (`DigVoxel`/`PlaceVoxel`) on a sparse 3D fine delta layer** (tunnels/overhangs, incremental chunk invalidation, mass conservation), military AI, Selection-Dependent stance drawer (*Lethal vs. Subdue/Capture*), morale-break surrender, raid looting, settlement conquest/assimilation, and ambition/win goals (`04_ballistics_and_knockback`, `05_raid_and_loot`, `06_win_conditions`) |
| **Phase 4 (`P4`)** | [05-phase-4-fields-hydrology-volumetrics-and-navigation.md](./05-phase-4-fields-hydrology-volumetrics-and-navigation.md) | Planned | Pooled `64×64` spatial fields (light, heat, sound, scent), **dedicated sparse 3D Eulerian GPU pressure fluid volume** (separate from terrain SVO; pressure/advection/viscosity/density/IOR refraction, canals, dug channels, crater flooding, waterwheels; Gate B fluid authority & coupling contract), **weather-independent aerial distance fog** eliminating visible terrain borders, coarse weather/wind forces, 2-level flow-field navigation, and volumetric fog, rain, wind-sway flora & sun/water caustics (`03_logistics_and_reachability`, `07_day_night_fields`) |
| **Phase 5 (`P5`)** | [06-phase-5-data-driven-theme-packs.md](./06-phase-5-data-driven-theme-packs.md) | Planned | Declarative RON/JSON `ThemeRegistry` shipping two complete playable mirror packs (**Medieval Frontier** & **Futuristic Colony**) + **animated segmented voxel bone rigs** (`.svob` assets + SDF voxels/rounded caps replacing all provisional `procedural_meshes.rs` models; `level-editor` theme hot-reload & recipe/ecology ledger) |
| **Phase 6 (`P6`)** | [07-phase-6-earth-scale-planet-and-orbital-destruction.md](./07-phase-6-earth-scale-planet-and-orbital-destruction.md) | Planned | **Interim infinite `FlatPlane`** (rolling floating origin, `RegionPager` ring recycling + octree node reclamation, lazy per-sector ecology via `SimRng::sector_rng`, far-horizon terrain LOD) followed by Earth-sized `CubeSpherePlanet` (`R ≈ 6,371 km`), camera-relative floating-origin GPU transforms, logarithmic `CameraRigMode::PlanetaryZoom` (Reverse-Z), fixed-VRAM LRU `BrickPool` (`64–96 MB`) + HashDAG + `TerrainEditOp` BVH streaming, and orbital-scale `CraterImpact` (`09_planetary_orbital_impact`) |
| **Phase 7 (`P7`)** | [08-phase-7-three-tier-lod-and-million-unit-scale.md](./08-phase-7-three-tier-lod-and-million-unit-scale.md) | Planned | Camera-independent 3-tier deterministic LOD (`Micro / Meso / Macro`) with lossless ecological/economic/social promotion & demotion, read-only deterministic visual rehydration, fixed-point GPU compute SIMD passes, frustum-culled TLAS budgets (`16k–65k`) + impostors, and `100k → 1M+` scale (`08_scale_open_world`) |

---

## L4 Playtest Concern Register (2026-12-18)

Human Gate A dispositions (`D1`–`D7`) for all 10 concerns reported during the `P1` L4 playtest:

| # | Playtest Concern | Root Cause Anchor | Target Phase / Slice | Status |
|---|---|---|---|---|
| 1 | World ends after a short walk | Static `VoxelWorld::new(8)` (`±64 m`), fixed `FloatingOrigin`, eager `±48 m` ecology, `remove_voxel` node leak | **`P6`** (Interim Infinite `FlatPlane` → `CubeSpherePlanet`) | Planned (`D2`) |
| 2 | Render distance too small / visible terrain border | `5×5` regions (`≈40 m` radius), unwired `SvoLodPlugin`, weak weather-only fog strength at midday plus `0.92` max opacity clamp | **`P4`** (Aerial Distance Fog) & **`P6`** (Far-Horizon LOD) | Planned (`D2`) |
| 3 | Models look provisional | Rigid `8³–16³` box assets in `crates/sim-core/src/procedural_meshes.rs`, unused `.svob` loader, no bone driver | **`P5`** (Segmented Voxel Bone Rigs + SDF Voxels) | Planned (`D7`) |
| 4 | No terrain or entity editing | Heightmap-only `ProceduralGeology::apply_edits`, mass bypass, `~2 m` dig headroom, no Dig/Place commands; `SimCommand::SpawnEntity` exists, but no in-game editor workflow or sandbox-gated move/teleport/delete commands | **`P3`** (Dig & Place Block) & **`P2`** (Editor Workflow + Sandbox Entity Edit) | Planned (`D3`, `D6`) |
| 5 | Water does not flow | Static opaque `RIVER_WATER_MATERIAL` voxels in terrain SVO; refraction path dead | **`P4`** (Sparse 3D Eulerian GPU Fluid Volume; Gate B) | Planned (`D4`) |
| 6 | Labels ("Harvesting") lag and jump | `compute_projected_badges` stale transform in `Update`, `8 Hz` throttle, `60 ms` bridge poll, uninterpolated `20 Hz` pos | **`P1.7`** | Planned — Blocks L4 (`D1`) |
| 7 | Click selection misses or picks wrong entity | Hardcoded `>= 3×3.5×3 m` AABBs in `crates/sim-core/src/picking.rs`; stale camera transform & dropped quick clicks in `apps/econ-rts/src/interaction.rs` | **`P1.7`** | Planned — Blocks L4 (`D1`) |
| 8 | `RMB` commands do not work | `PickTarget::Entity` yields `world_pos() == None` in `apps/econ-rts/src/interaction.rs`; moved units stuck in `DirectSquad` | **`P1.7`** | Planned — Blocks L4 (`D1`) |
| 9 | Build drawer never places | Dropped quick clicks, `Possessed` skipped, scatter blocks `world_pos()`, `1 m` vs. `1.5–2 m` validator mismatch, pause clears ghost | **`P1.7`** | Planned — Blocks L4 (`D1`) |
| 10 | Level editor not embeddable | Monolithic `apps/level-editor` (`EDITOR_BRIDGE: OnceLock`, `BootstrapPlugin`, hardcoded capture chain) | **`P2`** (`crates/editor-workbench` + `econ-rts` overlay) | Planned (`D5`) |

---

## Just-in-Time Deepening Rule

- **Phase 0 (`P0`, `P0.0`–`P0.6`)** is **complete and L1–L4 signed off** in [01-phase-0-baseline-and-planetary-foundations.md](./01-phase-0-baseline-and-planetary-foundations.md).
- **Phase 1 (`P1`, `P1.0`–`P1.6`)** is **implemented with L4 playtest findings open and `P1.7` remediation planned** in [02-phase-1-unified-entities-and-physical-economy.md](./02-phase-1-unified-entities-and-physical-economy.md). **Phase 2 (`P2`)** ([03-phase-2-biosphere-needs-markets-and-assimilation.md](./03-phase-2-biosphere-needs-markets-and-assimilation.md)) is next after **`P1.7` QA PASS and L4 repeat sign-off**. Keep **P2–P7** at milestone specification altitude until their preceding phase is signed off so concrete lessons from `sim-core`, live playtests, and `level-editor` inform each breakdown.

---

*Back to [Kernel Track](../README.md)*
