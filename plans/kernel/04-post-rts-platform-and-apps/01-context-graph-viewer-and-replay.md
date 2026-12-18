# 4.1 — Context Graph Viewer & Editor (`apps/graph-editor`) + `crates/kernel-replay`

> Parent: [Plan 04 Index](./README.md) · [Kernel Track](../README.md)
> **Status: Deferred (Previously Plan 02 Phase 3 + Phase 1B Replay/UI widgets)**

---

## Scope Carried Forward

Full architectural notes remain archived in [Plan 02 Phase 3](../02-platform-evolution-and-apps/03-context-graph-viewer-editor/README.md) ([01-graph-model-and-3d-layout.md](../02-platform-evolution-and-apps/03-context-graph-viewer-editor/01-graph-model-and-3d-layout.md), [02-commands-and-log-replay.md](../02-platform-evolution-and-apps/03-context-graph-viewer-editor/02-commands-and-log-replay.md)) and [03-entity-introspection-and-replay.md](../02-platform-evolution-and-apps/01-shared-kernel-and-platform/03-entity-introspection-and-replay.md).

### 1. Pre-3A Integration Decision Gate (`context-stack` Transport)
- Verify whether `../context-stack` core crates (`context-trace`, `context-search`, `context-read`, `context-insert`) compile cleanly for `wasm32-unknown-unknown` (enabling direct in-process path dependencies on Native + Web) or whether Web must talk to a native daemon/WebSocket/MCP server behind an app-facing `GraphBackend` trait.

### 2. Shared Kernel Prerequisites
- **`crates/ui-shell`:** `TimelineScrubber` (play/pause, step forward/back, speed selector, event marker track, keyframe jump) and `VirtualTree` (virtualized tree/list for thousands of DAG vertices).
- **`crates/kernel-replay`:** Generic `ReplayEnvelope` / `ReplayController` (`Live`, `Paused`, `Playing`, `Stepping`, `seek`, `diff`) aligned with `graph-replay/v1` (also reusable for `sim-core` lockstep `CommandLog` replay).
- **`crates/diagram-render`:** Instanced 3D spheres, rounded boxes, and translucent containment hulls for DAG parent-contains-child visualization.

### 3. `apps/graph-editor` Execution Phases
- **Track A (3D Containment Layout & Strict Command Editing):** Positioned 1D containment DAG mapped into 3D spatial layers + `GraphBackend` strict command execution (`read`, `search`, `insert`, `split`) + `GraphEditorAction` keymap profile.
- **Track B (`graph-replay/v1` Trace Playback & Diffing):** Upstream tracing bridge (`context-engine` tickets `61f78a57`, `1dffcf23`), `TimelineScrubber` playback, and visual workspace diffing (`19990e37`).
- **Long-Term Research:** N-dimensional Hasse / `SvdagBuilder` / `ContainmentVolume` convergence once `context-stack`'s dD SVDAG research matures.
