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
| **Phase 1** | [01-shared-kernel-and-platform](./01-shared-kernel-and-platform/README.md) | Common platform requirements split into **Phase 1A** (**Completed `4a30b5f`**), **Phase 1A.5** (**Completed** — `#[derive(Inspectable)]`, compile-time keymaps, tooltips & panel dedup), and **Phase 1B** (deferred JIT for Phases 3–4) |
| **Phase 2** | [02-level-asset-editor-debugger](./02-level-asset-editor-debugger/README.md) | **App 1: Level & Asset Editor and Debugger** — Tasks `2.1`–`2.8` **Completed** (ready for L4 Phase 2 Human Sign-off) |
| **Phase 3** | [03-context-graph-viewer-editor](./03-context-graph-viewer-editor/README.md) | **App 2: Context Graph Viewer & Editor** — 3D visualization, strict command editing, `graph-replay/v1` trace playback, and dD / SVDAG convergence with `context-stack` |
| **Phase 4** | [04-strategy-rpg-game](./04-strategy-rpg-game/README.md) | **App 3: Strategy RPG Game** — classification of 8 inspiration games, unified vision, core gameplay loops & mechanics, and an incremental milestone roadmap (M0–M8) |

---

## Guiding Principles

1. **One Shared Kernel, Multiple Distinct Apps:** Every capability built for one app (functional UI panels, entity/parameter inspectors, 3D diagram/edge drawing, deterministic command/log replay, SVO/SVDAG voxel rendering) should live in reusable workspace crates rather than app-local silos.
2. **Functional Visuals Driven by World Information:** Graphics do not need high-poly photorealism. Visual richness emerges from real underlying world state (voxel materials, view-shadow fog of war, ballistic trajectories, resource flow lines, DAG containment depth, LOD heatmaps).
3. **Dogfood the Editor First:** The **Level & Asset Editor and Debugger** exercises the exact same UI shell, entity inspector, camera controls, and voxel/SDF renderer needed by the other two apps. Maturing it first accelerates both the **Context Graph Viewer** and the **Strategy RPG Game**.
4. **Incremental Milestones Over Big-Bang Scope:** Especially for the Strategy RPG Game and N-dimensional SVDAG induction, every milestone must produce a runnable, testable artifact on both Native (`native-ui`) and Web (`wasm32`).

---

## Cross-Phase Dependency Graph

```text
Phase 0: Inventory, Cleanup & Ticket Migration
   │
   ▼
Phase 1: Shared Kernel & Platform
   ├── 1.1 Unified UI Shell & Design System (crates/ui-shell)
   ├── 1.2 Rendering, SVO/SVDAG & 3D Diagrams (crates/voxel-svo, crates/voxel-render)
   └── 1.3 Entity Introspection, Logging & Replay (new shared crate(s))
   │
   ├──────────────────────────────┬──────────────────────────────┐
   ▼                              ▼                              ▼
Phase 2:                       Phase 3:                       Phase 4:
Level & Asset Editor           Context Graph Viewer           Strategy RPG Game
& Debugger                     & Editor                       (Milestones M0–M8)
(apps/level-editor)            (apps/graph-editor)            (apps/strategy-rpg)
   │                              │                              ▲
   └────── shared UI / inspector / blueprint / debug tools ──────┘
                                  │
                                  └── future dD SVDAG induction ─┘ (feeds voxel-svo)
```

---

## Recommended Immediate Next Steps

1. ~~**Execute Phase 0 cleanup & `.workflow-tools` migration**~~ — **Completed (`e722e95`)** ([00-inventory-and-migration/README.md](./00-inventory-and-migration/README.md)).
2. ~~**Execute Phase 1A (`1A.1`–`1A.4`) core kernel & initial `apps/level-editor` integration**~~ — **Completed (`4a30b5f`)** ([04-phase-1a-task-breakdown.md](./01-shared-kernel-and-platform/04-phase-1a-task-breakdown.md)).
3. ~~**Execute Phase 1A.5**~~ — **Completed** ([06-phase-1a5-schema-introspection-and-keymaps.md](./01-shared-kernel-and-platform/06-phase-1a5-schema-introspection-and-keymaps.md)).
4. ~~**Execute Phase 2 (`2.1`–`2.8`)**~~ — **Completed (L4 Human Sign-off ready)** ([03-execution-tasks-and-blueprint-spec.md](./02-level-asset-editor-debugger/03-execution-tasks-and-blueprint-spec.md)):
   - Tasks `2.1`–`2.8` are complete (viewport resize, camera rig, workbench UI, unified selection, X-ray transform gizmo, mutable `16³` SVO Rapier physics, `.svo` blueprints, 4-step [Task 2.7b](./02-level-asset-editor-debugger/task-2-7b/README.md) `VoxelVolumeInstance` + CoW + GPU Instance TLAS + Detach/Bake, Task `2.7c` Multi-App Kernel Adoption across `apps/graph-editor` & `apps/strategy-rpg` M0, and Task `2.8` Graphics Debugger HUD, `SceneManifest` `.ctxscene` persistence & multi-scenario visual regression suite).
5. ~~**Execute Phase 1B Task `1B.8`**~~ — **Completed** ([07-task-1b8-asset-store-and-ctxscene-v2.md](./01-shared-kernel-and-platform/07-task-1b8-asset-store-and-ctxscene-v2.md)): `.ctxscene` v2 with external `.svob` URI references (`SceneAssetRef`), Bevy `SvobAssetLoader`, cross-platform `AssetStore` / `StorageBackend`, standalone `.svob` Asset Browser export/import, retirement of standalone `.svo`, and 13 persistent `.svob` files in workspace `assets/blueprints/` loaded by both `apps/level-editor` and `apps/strategy-rpg`.
6. **Deepen Phase 1B + Phase 3 (3A/3B) and Phase 4 (M1+)** once L4 Phase 2 sign-off is complete.

---

*Back to [All Plans](../README.md)*
