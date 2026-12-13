# Phase 2 — Level & Asset Editor and Debugger (`apps/level-editor`)

> Part of [Plan 02 — Platform Evolution & Target Applications](../README.md).

The **Level & Asset Editor and Debugger** is our primary dogfooding workbench for the shared kernel. Evolved directly from `sandbox-app/`, it lets us author voxel scenes and reusable asset blueprints, inspect and edit every internal entity and rendering parameter, test physics and lighting scenarios, and visually debug the SVO/SVDAG renderer.

---

## Documents

| Document | Focus |
|---|---|
| [01-architecture-and-ux.md](./01-architecture-and-ux.md) | Promotion of `sandbox-app` → `apps/level-editor`, workspace layout, camera modes, selection, transform gizmos, and entity/parameter inspector |
| [02-voxel-authoring-and-debugger.md](./02-voxel-authoring-and-debugger.md) | Voxel/SDF authoring tools, reusable asset blueprints, physics/collision test scenarios, graphics debugger HUD, and automated visual/perf verification |
| [03-execution-tasks-and-blueprint-spec.md](./03-execution-tasks-and-blueprint-spec.md) | Ordered execution plan (`2.1`–`2.8`), `.svo` `AssetBlueprint` schema, and L1–L4 automated/browser/human verification gates |
| [task-2-7b/README.md](./task-2-7b/README.md) | **Deepened 4-step breakdown for Task 2.7b:** `VoxelVolumeAsset`/CoW/Physics (`2.7b.1`), GPU `InstanceNodePool`/TLAS/WGSL (`2.7b.2`), Picking/CoW Editing/Gizmo (`2.7b.3`), Detach/Bake & Blueprint/Socket Spawning (`2.7b.4`) |

See also: [Phase 1A Task Breakdown](../01-shared-kernel-and-platform/04-phase-1a-task-breakdown.md) · [Phase 1A.5 — Schema Introspection, Compile-Time Keymaps & Workbench UX](../01-shared-kernel-and-platform/06-phase-1a5-schema-introspection-and-keymaps.md) · [Verification Strategy](../VERIFICATION-STRATEGY.md).

---

## Mapped Backlog Tickets (from `context-editor/.workflow-tools`)

- `9d754852` — Capture & fix reported visual defects (re-verify against current DDA ray-marcher)
- `20670af1` — Camera resolution controls and resize plumbing
- `bf84b044` — Camera projection controls and alternate orbit camera mode
- `c826b457` — Transform gizmo for selected entities
- `95416cf9` — Generic voxel/entity selection and group-editing tooling
- `76f0bfec` — Movable-entity physics and world-entity/camera collision
