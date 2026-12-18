# 1.3 — Entity Introspection, Structured Logging & Deterministic Replay

> Parent: [Phase 1 Index](./README.md) · [Plan 02 Index](../README.md) · Execution Split: [Phase 1A Tasks](./04-phase-1a-task-breakdown.md) | [Phase 1B Deferred](./05-phase-1b-deferred-scope.md)

---

## Goal

Provide first-class **introspection**, **structured logging**, and **deterministic log/command replay** in the shared kernel so every app can inspect its own internal state, record operations, and scrub through execution history.

---

## 1. Entity & Parameter Introspection (`crates/kernel-introspect` or module)

- **Bevy Reflect-Driven Inspector:** Leverage Bevy's `Reflect` registry to inspect and edit registered `Resource`s and `Component`s dynamically via `ui-shell`'s `PropertyGrid` — no hand-coded UI boilerplate per parameter.
- **Explicit Inspectable Registration:** Apps register domain resources (`VoxelRenderSettings`, `ThemePalette`, lighting, physics params, graph layout params, economy/AI tuning) into an `InspectableRegistry` with min/max bounds, step sizes, and categories.
- **Live Entity Hierarchy & Selection:** Unified `SelectedEntities` resource shared between 3D picking, transform gizmos, scene tree UI, and the inspector panel.
- **Performance Telemetry:** Standardized `FrameMetrics` resource (FPS, frame ms, CPU prepare ms, GPU ray-march MRays/sec, SVO node count, DAG compression ratio, active entity/agent count).

---

## 2. Structured Logging & Observability

Align with `context-engine`'s observability contract (ticket `84673399`):
- **Structured `tracing` Capture:** In-app ring-buffer `tracing` layer feeding `ui-shell`'s `LogConsole` widget (filter by level, target crate, entity/node ID, or operation ID).
- **Native + Web Parity:** Works with `tracing-subscriber` on native and `tracing-wasm` / ring-buffer on `wasm32`.

---

## 3. Deterministic Command Journal & Log Replay Engine (`crates/kernel-replay`)

Align with `context-stack`'s `graph-replay/v1` specification (ticket `1dffcf23` in `meta-workspace/.workflow-tools`):

- **Generic Replay Envelope:**
  - Ordered `step: u64`, `run_id` / `op_id`, `path_id`, timestamp/tick, `kind` (observation-only vs. state-mutating), structured payload, and optional periodic keyframe snapshot for O(1) scrubbing.
- **Playback Controller Resource (`ReplayController`):**
  - States: `Live`, `Paused`, `Playing { speed: f32 }`, `Stepping`.
  - Operations: `seek(step)`, `step_forward()`, `step_backward()`, `jump_to_marker(id)`, `diff(step_a, step_b)`.
  - Driven directly by `ui-shell`'s `TimelineScrubber`.
- **Three App Consumers:**
  1. **Context Graph Viewer:** Replays `GraphOpEvent` (`graph-replay/v1`) search/read/insert/split traces step-by-step, highlighting active traversal paths and applying `GraphMutation` (`AddNode`, `RemoveNode`, `AddEdge`, `RemoveEdge`, `UpdateNode`) deltas.
  2. **Level & Asset Editor:** Records and replays voxel edit strokes (unifying with `VoxelUndoStack`), camera paths, and visual-regression scenarios.
  3. **Strategy RPG Game:** Records deterministic simulation ticks / player commands for battle replays, economic bottleneck debugging, and multiplayer desync diagnostics.
