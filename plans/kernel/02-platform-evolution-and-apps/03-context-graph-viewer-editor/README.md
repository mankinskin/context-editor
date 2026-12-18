# Phase 3 — Context Graph Viewer & Editor (`apps/graph-editor`)

> Part of [Plan 02 — Platform Evolution & Target Applications](../README.md).

The **Context Graph Viewer & Editor** visualizes, inspects, replays, and interactively edits the positioned containment DAG implemented in `../context-stack/`. Unlike a generic force-directed graph, every vertex represents a token/pattern with an exact span (`TokenWidth`) whose ordered children are strictly contained within their parents while being freely reused across multiple parents (an SVDAG-like containment DAG).

---

## Documents

| Document | Focus |
|---|---|
| [01-graph-model-and-3d-layout.md](./01-graph-model-and-3d-layout.md) | Mapping `context-stack`'s 1D positioned containment DAG (and future dD Hasse/SVDAG) into 3D spatial layouts and high-scale GPU/voxel rendering |
| [02-commands-and-log-replay.md](./02-commands-and-log-replay.md) | Strict command boundary (`context-search`, `context-read`, `context-insert`, daemon/MCP), `graph-replay/v1` trace playback, visual graph diffing, and long-term 3D SVDAG induction |

---

## Just-in-Time Deepening Note

Before starting Phase 3 implementation:
1. **Pre-3A Integration Decision Gate (`context-stack` transport):** Verify whether `../context-stack` core crates (`context-trace`, `context-search`, `context-read`, `context-insert`) compile cleanly for `wasm32-unknown-unknown` (allowing direct in-process path dependencies on both Native and Web) or whether Web must talk to a native daemon/WebSocket/MCP server behind an app-facing `GraphBackend` trait.
2. Split [02-commands-and-log-replay.md](./02-commands-and-log-replay.md) into two concrete task files:
   - **Phase 3A:** 3D Containment Layout + `GraphBackend` strict command execution (`read`, `search`, `insert`, `split`).
   - **Phase 3B:** `graph-replay/v1` upstream tracing bridge (aligned with `context-engine` tickets `61f78a57` and `1dffcf23`), `TimelineScrubber` playback, and visual workspace diffing (`19990e37`).

See also: [Phase 1A.5 Kernel Input & UI Scenes](../01-shared-kernel-and-platform/phase-1a5/README.md) (`GraphEditorAction` + `CaptureChain` `[UI_WIDGET, GRAPH_NODE_DRAG, GRAPH_LASSO, CAMERA_RIG]`) · [Phase 1B Deferred Scope](../01-shared-kernel-and-platform/05-phase-1b-deferred-scope.md) · [Verification Strategy](../VERIFICATION-STRATEGY.md).

---

## Cross-Repository References

- `../context-stack/crates/context-trace/src/graph/vertex/` (`Token`, `Wide`, `Atom`)
- `../context-stack/crates/context-search/`, `context-read/`, `context-insert/`
- `../context-stack/research/20261127_HASSE_RESEARCH/` (`README.md`, `DECISIONS.md`, `DESIGN_OPTIONS.md`)
- `../context-stack/legacy/context-trace-legacy/src/graph/visualization.rs` (`GraphOpEvent`, `GraphMutation`, `DeltaOp`, `graph-replay/v1`)
- Related upstream tickets: `1dffcf23` (replayable graph-operation journal), `61f78a57` (per-command tracing log capture), `19990e37` (graph diff command)
