# Phase 1 — Shared Kernel & Platform Capabilities

> Part of [Plan 02 — Platform Evolution & Target Applications](../README.md).

All three target applications — **Level & Asset Editor and Debugger**, **Context Graph Viewer & Editor**, and **Strategy RPG Game** — share a common set of platform capabilities. Rather than building ad-hoc UI panels, debuggers, diagram renderers, or replay systems inside each app, Phase 1 defines the shared kernel contracts and crate boundaries.

---

## Documents

### Architecture & Design
| Document | Focus |
|---|---|
| [01-ui-shell-and-design-system.md](./01-ui-shell-and-design-system.md) | Unified functional UI design system in `crates/ui-shell` (docking/panels, inspector widgets, command palette, keyboard focus & input capture) |
| [02-rendering-svdag-and-diagrams.md](./02-rendering-svdag-and-diagrams.md) | Shared 3D rendering in `crates/voxel-svo` and `crates/voxel-render` (SVO → SVDAG & dense bricks, SDF meshlets, hybrid PBR+voxel depth bridge, GPU 3D diagram/edge/label primitives) |
| [03-entity-introspection-and-replay.md](./03-entity-introspection-and-replay.md) | Entity/parameter introspection, structured tracing/logging, deterministic command journal, and timeline log replay engine |

### Execution Split (Phase 1A vs. Phase 1A.5 vs. Phase 1B)
| Document | Focus |
|---|---|
| [04-phase-1a-task-breakdown.md](./04-phase-1a-task-breakdown.md) | **Completed (`4a30b5f`):** Core `1A.1` (`ui-shell` widgets), `1A.2` (camera rig + resize), `1A.3` (`diagram-render`), and `1A.4` (`kernel-introspect`) |
| [06-phase-1a5-schema-introspection-and-keymaps.md](./06-phase-1a5-schema-introspection-and-keymaps.md) | **Completed (`8e511f0`):** Exhaustive `#[derive(Inspectable)]` with compile-time `UiSceneSpec::validate()` ownership, dedicated standalone `crates/kernel-input/` layered keymaps with `const fn` collision checking, in-game `HudOverlayLayout` + tooltips, and deduplicated `level-editor` panels |
| [05-phase-1b-deferred-scope.md](./05-phase-1b-deferred-scope.md) | **Deferred Just-in-Time (for Phases 3 & 4):** `TimelineScrubber`, `ProjectedOverlayLayer`, `kernel-replay`, instanced 3D diagram hulls, dense leaf bricks / `BrickPool`, and SVDAG bridge |
| [07-task-1b8-asset-store-and-ctxscene-v2.md](./07-task-1b8-asset-store-and-ctxscene-v2.md) | **Planned (Pre-Phase 4 M1):** Shared workspace `assets/` store, Bevy `.svob` `AssetLoader`, cross-platform `StorageBackend`, reference-based `.ctxscene` v2, and migration of hardcoded procedural assets to persistent `.svob`/`.ctxscene` files |

See also: [Verification Strategy](../VERIFICATION-STRATEGY.md).

---

## Shared Requirement Matrix Across Target Apps

| Shared Capability | Level & Asset Editor | Context Graph Viewer | Strategy RPG Game | Owning Crate |
|---|---|---|---|---|
| Functional 2D UI kit (workbench docks, in-game HUD scenes, single-owner parameter controls, command palette) | Inspector, scene tree, toolbars, `PLAY` HUD | Query bar, node inspector, playback scrubber | Tactical HUD, hotbars, economy charts, production queues, character sheet | `crates/ui-shell` |
| Layered input & keymap profiles (compile-time collision-checked) | `EDIT` Free-Fly/Orbit/Ortho vs `PLAY` FPS profiles | Graph navigation, strict command & replay shortcuts | FPS shooter, top-down stealth, RTS command queuing & hotkeys | `crates/kernel-input` |
| Multi-mode camera rig (FPS, Orbit, Ortho, Strategic Zoom) | Free-fly, FPS, Orbit, Ortho | Orbit, Focus-on-Node, 2D/3D Ortho | FPS / Top-Down View-Shadow / RTS Strategic Zoom | `crates/camera-rig` (zero-voxel; optional voxel/character hooks in `crates/editor-tools`) |
| Voxel SVO / SVDAG storage & ray-marching | Scene & asset editing, LOD/heatmap debugging | Future 3D SVDAG induction & volumetric cluster view | Destructible voxel terrain, planetary LOD, buildings | `crates/voxel-svo` + `crates/voxel-render` |
| 3D Diagram / Line / Overlay primitives (depth-tested & screen-space) | Wireframes, gizmos, light/collider bounds | DAG edges, containment boxes, traversal paths, 3D labels | Ballistic arcs, supply-chain flow lines, command queues, view-shadow | `crates/voxel-render` / new `crates/diagram-render` |
| Entity & parameter introspection | Live Bevy entity/component & shader param editing | Vertex/token/pattern metadata & trace state inspection | Unit/citizen stats, stock levels, AI state debugging | New `crates/kernel-introspect` |
| Structured logging & deterministic log replay | Edit history, benchmark/perf traces, regression replay | `graph-replay/v1` algorithm step playback & diffing | Deterministic sim replay, battle/economy post-mortem | New `crates/kernel-replay` |
