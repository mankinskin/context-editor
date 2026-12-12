# Plan 02 — Platform Evolution & Target Applications

> **Status: Active Planning**
>
> Follows [01-modular-platform-refactoring](../01-modular-platform-refactoring/README.md) (Completed & Closed).
> Consolidates the current starter prototypes and legacy backlog into a cohesive, shared-kernel roadmap for three distinct target applications.

---

## Navigation Index

| Phase | Sub-Folder Index | Focus |
|---|---|---|
| **Phase 0** | [00-inventory-and-migration](./00-inventory-and-migration/README.md) | Current repository audit, immediate cleanup/consolidation, and classification/migration of `.workflow-tools` tickets, specs, and `transcripts/` |
| **Phase 1** | [01-shared-kernel-and-platform](./01-shared-kernel-and-platform/README.md) | Common platform requirements across all apps: unified functional UI shell, SVO/SVDAG + 3D diagram rendering, entity introspection, structured logging, and deterministic replay |
| **Phase 2** | [02-level-asset-editor-debugger](./02-level-asset-editor-debugger/README.md) | **App 1: Level & Asset Editor and Debugger** — evolving `sandbox-app` into the primary authoring, scene-editing, and graphics-debugging workbench |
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

1. **Execute Phase 0 cleanup** ([01-codebase-audit-and-cleanup.md](./00-inventory-and-migration/01-codebase-audit-and-cleanup.md)):
   - Remove committed `dist/` build artifacts from `apps/*` and `sandbox-app` (add `dist/` to `.gitignore`).
   - Rename/relocate `sandbox-app/` → `apps/level-editor/` (keeping `apps/svo-demo/` as a lightweight renderer benchmark/showcase).
   - Triage `crates/experimental/` to separate reusable seeds from obsolete splat/UI archaeology.
2. **Migrate & triage `.workflow-tools` backlog** ([02-tickets-specs-and-transcripts.md](./00-inventory-and-migration/02-tickets-specs-and-transcripts.md)):
   - Move `e7da478e` and `c945101a` from `context-engine/.workflow-tools` into `context-editor/.workflow-tools` using `ticket move`.
   - Close/archive superseded tickets and update the 7 draft specs in `context-editor/.workflow-tools/spec` to reflect the modular crate layout.
3. **Start Phase 1 + Phase 2 in tandem**:
   - Build out the shared functional UI kit (`ui-shell`) and entity/parameter introspection while closing the open Level Editor tickets (`20670af1`, `bf84b044`, `c826b457`, `95416cf9`, `76f0bfec`, `9d754852`).

---

*Back to [All Plans](../README.md)*
