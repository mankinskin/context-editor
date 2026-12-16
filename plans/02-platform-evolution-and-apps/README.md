# Plan 02 — Platform Evolution & Target Applications

> **Status: Active Planning**
>
> Follows [01-modular-platform-refactoring](../01-modular-platform-refactoring/README.md) (Completed & Closed).
> Consolidates the current starter prototypes and legacy backlog into a cohesive, shared-kernel roadmap for three distinct target applications.

---

## Navigation Index

| Phase | Sub-Folder Index | Focus |
|---|---|---|
| **Cross-Cutting** | [VERIFICATION-STRATEGY.md](./VERIFICATION-STRATEGY.md) | 4-layer verification pyramid (Rust/WASM gates, visual baselines, live agent browser tests, and human user test checkpoints) |
| **Phase 0** | [00-inventory-and-migration](./00-inventory-and-migration/README.md) | **Completed (`e722e95`)** — Current repository audit, cleanup/consolidation, and classification/migration of `.workflow-tools` tickets, specs, and `transcripts/` |
| **Phase 1** | [01-shared-kernel-and-platform](./01-shared-kernel-and-platform/README.md) | Common platform requirements split into **Phase 1A** (**Completed `4a30b5f`**), **Phase 1A.5** (**Completed** — `#[derive(Inspectable)]`, compile-time keymaps, tooltips & panel dedup), and **Phase 1B** (JIT for R0–R5 RTS + later Phase 3) |
| **Phase 2 / 2+** | [02-level-asset-editor-debugger](./02-level-asset-editor-debugger/README.md) | **App 1: Level & Asset Editor and Live Simulation Debugger** — Tasks `2.1`–`2.8` **Completed**; Phase 2+ co-evolves alongside **R0–R5** as the primary debugging & scenario-authoring workbench for the Economic RTS |
| **Phase 4 (Active Priority)** | [04-strategy-rpg-game](./04-strategy-rpg-game/README.md) | **App 2 (Active): Open-World Economic RTS (`apps/econ-rts`, Milestones R0–R5)** — generic, deterministic, data-driven physical economy & real-time simulation kernel (`crates/sim-core`) with hybrid CPU/GPU SIMD LOD. Existing `apps/strategy-rpg` is rebranded to `apps/turnbased-rpg` (paused secondary track). |
| **Phase 3 (Deferred)** | [03-context-graph-viewer-editor](./03-context-graph-viewer-editor/README.md) | **App 3 (Paused): Context Graph Viewer & Editor (`apps/graph-editor`)** — 3D visualization, strict command editing, `graph-replay/v1` trace playback, and dD / SVDAG convergence with `context-stack` (resumes after RTS core loop is proven) |

---

## Guiding Principles

1. **One Shared Kernel, Multiple Distinct Apps:** Every capability built for one app (functional UI panels, entity/parameter inspectors, 3D diagram/edge drawing, deterministic command/log replay, SVO/SVDAG voxel rendering) should live in reusable workspace crates rather than app-local silos.
2. **Functional Visuals Driven by World Information:** Graphics do not need high-poly photorealism. Visual richness emerges from real underlying world state (voxel materials, view-shadow fog of war, ballistic trajectories, resource flow lines, DAG containment depth, LOD heatmaps).
3. **Dogfood the Editor First:** The **Level & Asset Editor and Debugger** exercises the exact same UI shell, entity inspector, camera controls, and voxel/SDF renderer needed by the other two apps. Maturing it first accelerates both the **Context Graph Viewer** and the **Strategy RPG Game**.
4. **Incremental Milestones Over Big-Bang Scope:** Especially for the Strategy RPG Game and N-dimensional SVDAG induction, every milestone must produce a runnable, testable artifact on both Native (`native-ui`) and Web (`wasm32`).

---

## Cross-Phase Dependency Graph

```text
Phase 0: Inventory, Cleanup & Ticket Migration (Completed)
   │
   ▼
Phase 1: Shared Kernel & Platform (1A, 1A.5, 1B.8 Completed; 1B JIT)
   ├── 1.1 Unified UI Shell & Design System (crates/ui-shell)
   ├── 1.2 Rendering, SVO/SVDAG & 3D Diagrams (crates/voxel-svo, crates/voxel-render)
   ├── 1.3 Entity Introspection, Logging & Replay (crates/kernel-introspect)
   └── 1.4 Headless Deterministic Simulation Core (crates/sim-core — R0+)
   │
   ├──────────────────────────────┬──────────────────────────────┐
   ▼                              ▼                              ▼
Phase 2 / 2+:                  Phase 4 (ACTIVE PRIORITY):     Phase 3 (DEFERRED):
Level & Asset Editor           Open-World Economic RTS        Context Graph Viewer
& Live Sim Debugger            (apps/econ-rts, R0–R5)         & Editor (apps/graph-editor)
(apps/level-editor)            [apps/strategy-rpg →           │
   │                            apps/turnbased-rpg, paused]   │
   └── co-evolves every R0–R5 ────▲                           │
       milestone (inspector,      │                           │
       tick/clock, overlays)      └── future dD SVDAG ────────┘
```

---

## Recommended Immediate Next Steps

1. ~~**Execute Phase 0 cleanup & `.workflow-tools` migration**~~ — **Completed (`e722e95`)** ([00-inventory-and-migration/README.md](./00-inventory-and-migration/README.md)).
2. ~~**Execute Phase 1A (`1A.1`–`1A.4`) core kernel & initial `apps/level-editor` integration**~~ — **Completed (`4a30b5f`)** ([04-phase-1a-task-breakdown.md](./01-shared-kernel-and-platform/04-phase-1a-task-breakdown.md)).
3. ~~**Execute Phase 1A.5**~~ — **Completed** ([06-phase-1a5-schema-introspection-and-keymaps.md](./01-shared-kernel-and-platform/06-phase-1a5-schema-introspection-and-keymaps.md)).
4. ~~**Execute Phase 2 (`2.1`–`2.8`)**~~ — **Completed (L4 Human Sign-off ready)** ([03-execution-tasks-and-blueprint-spec.md](./02-level-asset-editor-debugger/03-execution-tasks-and-blueprint-spec.md)).
5. ~~**Execute Phase 1B Task `1B.8`**~~ — **Completed** ([07-task-1b8-asset-store-and-ctxscene-v2.md](./01-shared-kernel-and-platform/07-task-1b8-asset-store-and-ctxscene-v2.md)): `.ctxscene` v2, `SvobAssetLoader`, cross-platform `AssetStore`, and 13 shared `.svob` files in `assets/blueprints/`.
6. **Execute Phase 4 R0 + Phase 2+ Debugger Kickoff (Active Next Step):**
   - Rebrand `apps/strategy-rpg` → `apps/turnbased-rpg` (preserving its M0 smoke test on a paused track).
   - Stand up headless deterministic `crates/sim-core`, region-paged procedural open-world + bounded small-map terrain (`0.25m–0.5m` configurable voxel scale), day/night + year clock with economic multipliers, and `apps/econ-rts`.
   - Extend `apps/level-editor` with live simulation tick/speed/seed/time controls so every R0–R5 feature is inspectable and debuggable from day one.
7. **Progress incrementally through R1 → R5** (Unified Entity Lifecycle & Physical Economy → Physical Ballistics & Win Conditions → Spatial Area Effects & Flow-Field Reachability → Dual-Theme Portability → Massive-Scale Camera-Centric LOD & GPU SIMD).
8. **Resume Phase 3 (`apps/graph-editor` 3A/3B)** once the Economic RTS core loop is proven.

---

*Back to [All Plans](../README.md)*
