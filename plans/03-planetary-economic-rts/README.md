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
| **Phase 1 (`P1`)** | [02-phase-1-unified-entities-and-physical-economy.md](./02-phase-1-unified-entities-and-physical-economy.md) | **Complete (`P1.0`–`P1.6` · L1–L3 Verified · Awaiting L4 Human Checkpoint)** | Protagonist + Pioneer loop: embedded-RON `EntityArchetype` registry (16-role subset + dual-theme `ItemKind`s), private-qty `ItemStack` mass conservation, `SurfaceWearMap` (`2m` cells) & first-work-tick `FlattenPad`, hitchable `#12 Handcart` & 5-tool durability/repair, Day-1 `ContractLedger` (RMB economic orders bypassing 5-slot `DirectSquad` cap), `u128` flora/farm growth, Selection Context Inspector & `level-editor` live economy debugger (`01_bootstrap_loop`, `02_depletion_and_farming`) |
| **Phase 2 (`P2`)** | [03-phase-2-biosphere-needs-markets-and-assimilation.md](./03-phase-2-biosphere-needs-markets-and-assimilation.md) | Planned *(Next after P1 L4 sign-off)* | Trophic biosphere (grass, `Deer`, `Wolf`, `Bear`, `River Fish`, pollinators/carrion swarms), citizen needs & spoilage/preservation, physical coins/barter/wages/leases on the unified `ContractLedger`, foreign-faction life, witness-based property/crime, Influence cap & 4-path assimilation (`10_frontier_valley_ecology_and_assimilation`) |
| **Phase 3 (`P3`)** | [04-phase-3-ballistics-destruction-and-victory.md](./04-phase-3-ballistics-destruction-and-victory.md) | Planned | Custom deterministic ballistic & radial-impulse integrator, surface destructible craters via `TerrainEditOp`, military AI, Selection-Dependent stance drawer (*Lethal vs. Subdue/Capture*), morale-break surrender, raid looting, settlement conquest/assimilation, and ambition/win goals (`04_ballistics_and_knockback`, `05_raid_and_loot`, `06_win_conditions`) |
| **Phase 4 (`P4`)** | [05-phase-4-fields-hydrology-volumetrics-and-navigation.md](./05-phase-4-fields-hydrology-volumetrics-and-navigation.md) | Planned | Pooled `64×64` spatial fields (light, heat, sound, scent), dynamic shallow-water physics tiles (canals, crater flooding, waterwheels), coarse weather/wind forces, 2-level flow-field navigation, and volumetric fog, rain, wind-sway flora & sun/water caustics (`03_logistics_and_reachability`, `07_day_night_fields`) |
| **Phase 5 (`P5`)** | [06-phase-5-data-driven-theme-packs.md](./06-phase-5-data-driven-theme-packs.md) | Planned | Declarative RON/JSON `ThemeRegistry` shipping two complete playable mirror packs (**Medieval Frontier** & **Futuristic Colony**) + segmented voxel bone volumes (`level-editor` theme hot-reload & recipe/ecology ledger) |
| **Phase 6 (`P6`)** | [07-phase-6-earth-scale-planet-and-orbital-destruction.md](./07-phase-6-earth-scale-planet-and-orbital-destruction.md) | Planned | Earth-sized `CubeSpherePlanet` (`R ≈ 6,371 km`), camera-relative floating-origin GPU transforms, logarithmic `CameraRigMode::PlanetaryZoom` (Reverse-Z), fixed-VRAM LRU `BrickPool` (`64–96 MB`) + HashDAG + `TerrainEditOp` BVH streaming, and orbital-scale `CraterImpact` (`09_planetary_orbital_impact`) |
| **Phase 7 (`P7`)** | [08-phase-7-three-tier-lod-and-million-unit-scale.md](./08-phase-7-three-tier-lod-and-million-unit-scale.md) | Planned | Camera-independent 3-tier deterministic LOD (`Micro / Meso / Macro`) with lossless ecological/economic/social promotion & demotion, read-only deterministic visual rehydration, fixed-point GPU compute SIMD passes, frustum-culled TLAS budgets (`16k–65k`) + impostors, and `100k → 1M+` scale (`08_scale_open_world`) |

---

## Just-in-Time Deepening Rule

- **Phase 0 (`P0`, `P0.0`–`P0.6`)** is **complete and L1–L4 signed off** in [01-phase-0-baseline-and-planetary-foundations.md](./01-phase-0-baseline-and-planetary-foundations.md).
- **Phase 1 (`P1`, `P1.0`–`P1.6`)** is **complete (`L1–L3 Verified · Awaiting L4 Human Checkpoint`)** in [02-phase-1-unified-entities-and-physical-economy.md](./02-phase-1-unified-entities-and-physical-economy.md). **Phase 2 (`P2`)** ([03-phase-2-biosphere-needs-markets-and-assimilation.md](./03-phase-2-biosphere-needs-markets-and-assimilation.md)) is next after L4 sign-off. Keep **P2–P7** at milestone specification altitude until their preceding phase is signed off so concrete lessons from `sim-core`, live playtests, and `level-editor` inform each breakdown.

---

*Back to [All Plans](../README.md)*
