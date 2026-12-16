# Plan 03 — Planetary Economic RTS (`crates/sim-core`, `apps/econ-rts` & `apps/level-editor`)

> **Status: Active**
>
> Follows [02-platform-evolution-and-apps](../02-platform-evolution-and-apps/README.md) (Completed & Closed — shared kernel `1A`/`1A.5`/`1B.8`, Level & Asset Editor `2.1`–`2.8`, `apps/turnbased-rpg` rebrand, and the initial `sim-core`/`econ-rts` R0 bootstrap in commit `379c0bf`).
> Non-RTS deferred work (`apps/graph-editor`, `apps/turnbased-rpg`, `crates/kernel-replay`, and optional post-prototype polish) lives in [04-post-rts-platform-and-apps](../04-post-rts-platform-and-apps/README.md).

---

## Goal

> **Deliver a deterministic, theme-agnostic, Earth-scale Planetary Economic RTS (`crates/sim-core` + `apps/econ-rts`) co-developed with its live simulation debugger (`apps/level-editor`), running at parity on Native desktop and Web (`wasm32` / WebGPU). Starting from a single unit and modest supplies, players grow physical local-stock economies and military forces on fully destructible voxel worlds (`0.25m–0.5m` surface resolution) that scale seamlessly from close-up surface combat to orbital space—supporting planetary-scale terrain destruction (such as orbital asteroid craters) and millions of autonomous units via strictly camera-independent 3-tier deterministic simulation LOD (`Micro / Meso / Macro`) with read-only full-detail visual rehydration.**

---

## Execution Sequence (Phases `P0`–`P6`)

Every phase delivers a **playable, deterministic vertical slice** across `crates/sim-core`, `apps/econ-rts`, and `apps/level-editor` on both Native and Web (`wasm32`), verified with the 4-layer pyramid in [VERIFICATION-STRATEGY.md](../02-platform-evolution-and-apps/VERIFICATION-STRATEGY.md).

| Phase | Document | Status | Focus |
|---|---|---|---|
| **Architecture** | [00-architecture-and-invariants.md](./00-architecture-and-invariants.md) | Locked | The 7 architectural invariants, unified `EntityArchetype` model, dual-theme core slice, and the 9 canonical deterministic test scenarios (`01`–`09`) |
| **Phase 0 (`P0`)** | [01-phase-0-baseline-and-planetary-foundations.md](./01-phase-0-baseline-and-planetary-foundations.md) | **Next (Active)** | Close R0 L2/L3 browser & spec sign-off; lock planetary structural invariants (`i64` fixed-point `WorldPos`, `SurfaceTopology`/`SurfaceFrame`, `SectorId` + deterministic spatial hash, layered `TerrainEditOp` log, local planetary `SimClock::multipliers_at`) before R1 economy tables are built |
| **Phase 1 (`P1`)** | [02-phase-1-unified-entities-and-physical-economy.md](./02-phase-1-unified-entities-and-physical-economy.md) | Planned | Unified `EntityArchetype` lifecycle, per-sector `SectorSummary`, finite & replenishable/farmable deposits, physical `ItemStack` hauling & stockpiles, blueprint construction, 1-unit start, `ui-shell::DataTable`/`ProjectedOverlayLayer`, and `level-editor` entity/flow inspectors (`01_bootstrap_loop`, `02_depletion_and_farming`) |
| **Phase 2 (`P2`)** | [03-phase-2-ballistics-destruction-and-victory.md](./03-phase-2-ballistics-destruction-and-victory.md) | Planned | Custom deterministic ballistic & radial-impulse integrator, surface destructible craters via `TerrainEditOp`, military AI, raid looting of spilled/stored items, win conditions (Goal / Regicide / Annihilation), and `level-editor` combat/crater debugger (`04_ballistics_and_knockback`, `05_raid_and_loot`, `06_win_conditions`) |
| **Phase 3 (`P3`)** | [04-phase-3-spatial-fields-and-hierarchical-navigation.md](./04-phase-3-spatial-fields-and-hierarchical-navigation.md) | Planned | Dissipating spatial area-effect fields (light, sound, power/morale; night mitigation), 2-level hierarchical flow-field navigation (coarse sector graph + pooled local `64×64` fine tiles), reachability metrics, and `level-editor` heatmap/contour overlays (`03_logistics_and_reachability`, `07_day_night_fields`) |
| **Phase 4 (`P4`)** | [05-phase-4-data-driven-theme-packs.md](./05-phase-4-data-driven-theme-packs.md) | Planned | Declarative RON/JSON `ThemeRegistry` shipping two complete, playable mirror packs (**Medieval** & **Futuristic**) on one `sim-core` binary + `level-editor` theme hot-reload & recipe ledger |
| **Phase 5 (`P5`)** | [06-phase-5-earth-scale-planet-and-orbital-destruction.md](./06-phase-5-earth-scale-planet-and-orbital-destruction.md) | Planned | Earth-sized `CubeSpherePlanet` (`R ≈ 6,371 km`), camera-relative floating-origin GPU transforms, logarithmic `CameraRigMode::PlanetaryZoom` (Reverse-Z), fixed-VRAM LRU `BrickPool` (`64–96 MB`) + HashDAG + `TerrainEditOp` BVH streaming, and orbital-scale `CraterImpact` (`09_planetary_orbital_impact`) |
| **Phase 6 (`P6`)** | [07-phase-6-three-tier-lod-and-million-unit-scale.md](./07-phase-6-three-tier-lod-and-million-unit-scale.md) | Planned | Camera-independent 3-tier deterministic LOD (`Micro / Meso / Macro`) with lossless promotion/demotion, read-only deterministic visual rehydration, fixed-point integer GPU compute SIMD passes, frustum-culled TLAS budgets (`16k–65k`) + impostors, and `100k → 1M+` planetary scale (`08_scale_open_world`) |

---

## Just-in-Time Deepening Rule

- **Phase 0 (`P0`)** is deepened and ready for immediate execution in [01-phase-0-baseline-and-planetary-foundations.md](./01-phase-0-baseline-and-planetary-foundations.md).
- Deepen **Phase 1 (`P1`)** right after **P0** passes L1–L4 verification. Keep **P2–P6** at milestone specification altitude until their preceding phase is verified so concrete lessons from `sim-core` and `level-editor` inform each breakdown.

---

*Back to [All Plans](../README.md)*
