# Phase 4 — Open-World Economic RTS (`apps/econ-rts`) & Rebranded Turn-Based Track (`apps/turnbased-rpg`)

> Part of [Plan 02 — Platform Evolution & Target Applications](../README.md).
> **Status: Active Priority (co-evolving with `apps/level-editor` Phase 2+ Live Simulation Debugger).**

A generic, deterministic, real-time open-world **Economic RTS** built on a headless simulation kernel (`crates/sim-core`) and the shared `context-editor` voxel/UI platform. Players manage a physical local-stock economy of AI units and stationary structures, balance production and logistics across day/night and seasonal cycles, and outpace or militarily conquer opponents using physically simulated projectiles and area effects.

> **App Rebrand Note:** The existing tile-grid tactical prototype in `apps/strategy-rpg` is being rebranded to `apps/turnbased-rpg` (paused secondary track, retaining its M0 multi-app kernel smoke test). The new real-time economic RTS prototype lives in `apps/econ-rts` and shares `crates/sim-core` and `.ctxscene` scenarios directly with `apps/level-editor`.

---

## Documents

| Document | Focus |
|---|---|
| [01-inspirations-and-vision.md](./01-inspirations-and-vision.md) | Classification of the 8 inspiration games, design tensions, and the refined planetary Economic RTS vision |
| [02-gameplay-loops-and-mechanics.md](./02-gameplay-loops-and-mechanics.md) | Locked architectural decisions (1–7: Earth-scale Cube-Sphere + `i64` fixed-point, layered `TerrainEditOp` destruction, camera-independent 3-tier LOD + visual rehydration), unified entity lifecycle, physical economy, ballistics, spatial fields & 2-level flow-field reachability, theme packs, and the 9 canonical test scenarios |
| [03-incremental-milestones.md](./03-incremental-milestones.md) | Phased incremental roadmap (**R0, R0.5, R1–R6**) co-evolving `crates/sim-core`, `apps/econ-rts`, and `apps/level-editor` |
| [04-r0-task-breakdown.md](./04-r0-task-breakdown.md) | **Completed R0 Execution Plan (`R0.1`–`R0.6`):** `turnbased-rpg` rebrand, headless deterministic `crates/sim-core`, region-paged open world, day/night lighting bridge, `level-editor` sim controls, and `apps/econ-rts` scaffold |

---

## Just-in-Time Deepening Note

**R0** (`R0.1`–`R0.6`) is implemented and L1-verified. Next up is deepening & executing **R0.5** (planetary & multi-scale structural foundations: `WorldPos` `i64` fixed-point, `SurfaceTopology`/`SurfaceFrame`, `SectorId` + spatial hash, `TerrainEditOp` log, local solar `SimClock`) before deepening **R1** (unified `EntityArchetype`, physical `ItemStack` economy, and blueprint construction). Keep **R2–R6** at roadmap altitude until **R1** is verified.

See also: [Phase 2+ Level Editor Live Sim Debugger](../02-level-asset-editor-debugger/README.md) · [Phase 1B Deferred Scope](../01-shared-kernel-and-platform/05-phase-1b-deferred-scope.md) · [Verification Strategy](../VERIFICATION-STRATEGY.md).
