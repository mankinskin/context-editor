# 3.2 — Strict Command Boundary, Log Replay & SVDAG Convergence

> Parent: [Phase 3 Index](./README.md) · [Plan 02 Index](../README.md)

---

## 1. Strict Command Editing & Query Boundary

The graph must **never** be mutated via arbitrary ad-hoc node/edge edits that violate `context-stack` invariants. All queries and mutations pass through a typed `ContextGraphBackend` trait with two implementations:
1. **In-Process Rust Backend (Native / WASM):** Directly wraps `context_search`, `context_read`, `context_insert` (`insert`, `insert_match`, `insert_next_match`, `split`), and `context_trace`.
2. **Daemon / API Client Backend:** Connects to `context-api` / `context-mcp` (over stdio or HTTP) for inspecting live external workspaces.

### Interactive Commands Exposed in UI (`ui-shell::CommandPalette` + Toolbar)
- **Read / Query:** `read(text)`, `search(sequence)` (`find_sequence`, `find_parent`, `find_ancestor`), `vertex(id)`, `render(id)`.
- **Strict Mutations:** `insert(sequence)`, `insert_match`, `split` — each executed atomically, returning both the updated graph delta and its emitted trace log for immediate playback.
- **Workspace Diffing (Ticket `19990e37`):** Load two graph states (e.g., `context-read` vs. `ngrams` oracle, or before/after an insert) and color-code added, removed, and shared vertices/patterns in 3D.

---

## 2. Algorithm Log Trace Playback (`graph-replay/v1`)

Built on the shared `kernel-replay` engine and `ui-shell::TimelineScrubber`:

- **Schema Alignment:** Consume `GraphReplayEnvelope` / `GraphOpEvent` (`step`, `op_type`, `transition`, `location`, `query`, `description`, `path_id`, `path_graph`, optional `graph_mutation` with ordered `AddNode`, `RemoveNode`, `AddEdge`, `RemoveEdge`, `UpdateNode` `DeltaOp`s).
- **Observation vs. Mutation Replay:**
  - *Search / Read traces* animate traversal cursors, candidate queues, active `path_id` branches, and matched prefixes/postfixes over a static graph.
  - *Insert / Split traces* additionally apply `GraphMutation` deltas step-by-step so the user can watch vertices split, merge, and re-parent in slow motion or scrub backward.
- **Important Caveat to Address:** `GraphOpEvent` currently lives in `legacy/context-trace-legacy`. An early Phase 3 milestone is wiring or bridging current `context-search` / `context-insert` tracing instrumentation (aligned with `context-engine` ticket `61f78a57`) to emit `graph-replay/v1` JSON/NDJSON streams.

---

## 3. Long-Term Convergence: 3D SVDAG Induction → Graphics Kernel

Once `context-stack` extends to 2D/3D positioned containment:
1. `apps/graph-editor` becomes the visual debugger for testing 2D/3D pattern induction algorithms.
2. Induced 3D containment DAGs compile into `voxel-svo::CompressedSvo` (Block-DAG / SVDAG), allowing `voxel-render` to ray-march procedurally induced voxel worlds with extreme structural deduplication — directly benefiting both the **Level Editor** and the **Strategy RPG Game**.
