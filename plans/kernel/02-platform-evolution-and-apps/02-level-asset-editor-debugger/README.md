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

---

## Phase 2+ — Live Simulation Debugger & Scenario Workbench (Coupled with R0–R5)

With the plan reprioritized to focus on the Open-World Economic RTS (`apps/econ-rts`) first, `apps/level-editor` serves as the **primary inspection, authoring, and debugging workbench** for `crates/sim-core`. Every RTS milestone (`R0`–`R5` in [03-incremental-milestones.md](../04-strategy-rpg-game/03-incremental-milestones.md)) must ship its coupled `level-editor` controls in the same milestone:

- **R0 (Sim Clock & Procedural World):** Play / Pause / Single-Tick / Speed (`0.25x`–`10x`) toolbar, procedural seed & map-mode (`OpenWorld` vs. `BoundedMap`) generator, voxel-scale selector (`0.25m`–`0.5m`), and live Day/Night + Year-Cycle scrubber.
- **R1 (Unified Entity & Economy Inspector):** Archetype & blueprint placement palette (free or grid-snapped), per-instance `PropertyGrid` inspection/editing (health/integrity, speed, productivity, faction, carried `ItemStack`s, storage buffers, active job), and resource-flow / haul-route `diagram-render` lines.
- **R2 (Ballistics, Combat & Victory Debugger):** Ballistic trajectory preview & intercept arcs, explosion radial impulse vectors, faction/ownership switcher, and win-condition tracker/trigger controls.
- **R3 (Spatial Fields & Flow-Field Reachability Overlays):** Toggleable 2D/3D heatmaps and contours for dissipating area effects (light, sound, auras) and flow-field reachability cost (e.g., distance/cost to nearest food source or stockpile), plus live emitter falloff editing.
- **R4 (Data-Driven Theme Pack Workbench):** Declarative RON/JSON theme-pack switcher & hot-reload (`Medieval` ↔ `Futuristic`), live archetype/recipe table inspection.
- **R5 (Camera-Centric LOD & GPU SIMD Profiler):** Simulation LOD tier heatmap, GPU compute pass & tick-budget counters in the Graphics Debugger HUD, and 10k–100k+ entity stress-test scenario presets.
