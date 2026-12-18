# 02 — Classification of Tickets, Specs & Transcripts

> Parent: [Phase 0 Index](./README.md) · [Plan 02 Index](../README.md)

This document inventories and classifies all `context-editor`-related tickets, specs, and planning dossiers across:
1. `context-editor/.workflow-tools` (local store)
2. `../.workflow-tools` (`context-engine` parent store)
3. `../../.workflow-tools` (`meta-workspace` root store)
4. `../../transcripts/` and `../doc/`

---

## 1. Local Store: `context-editor/.workflow-tools`

### Tickets (11 total)

| ID | State | Title | Target Area | Classification & Recommended Action |
|---|---|---|---|---|
| `7205c1e1-273e-46f8-afd1-bf599a50e344` | `done` | context-editor kernel: characterize module architecture and boundaries | Kernel | **Keep (Archive/Reference)** — Completed baseline before Plan 01 split. |
| `26105679-6b9b-4e0f-b950-87fcf743e492` | `done` | context-editor: evidence-driven architecture restructure of kernel module boundaries | Kernel | **Keep (Archive/Reference)** — Completed; superseded by Plan 01 modular split. |
| `17100339-4786-4044-aa40-cebaa3019099` | `done` | context-editor: author Bevy/Dioxus/WGSL skill guidance and update agent instructions | Tooling | **Keep (Reference)** — Useful contributor/agent guidance. |
| `d320e80d-1430-4f66-a3e3-520825262de9` | `done` | context-editor: stand up Criterion benchmark and visual-regression capture harness | Shared / Debugger | **Keep (Reference)** — Basis for `cpu_prepare` bench & `e2e/` visual baseline. |
| `9d754852-42f7-49cd-a631-d399699ca9d0` | `in-implementation` | context-editor: capture and fix reported sandbox-app visual defects (voxel overlap, interior visibility, lighting, sliders) | Level Editor / Renderer | **Continue (Re-verify)** — Re-check which defects are already fixed by Plan 01's DDA ray-marcher & `DebugPanel`, close resolved items, keep remaining ones for Phase 2. |
| `20670af1-abcf-4c2c-9e6f-4b881604131b` | `planning` | context-editor: add camera resolution controls and resize plumbing | Shared / Level Editor | **Continue** — Directly needed by `ui-shell` / `voxel-render` and Level Editor debugger. |
| `bf84b044-403a-48ec-be25-96569c64603f` | `planning` | context-editor: camera projection controls and alternate orbit camera mode | Shared / Level Editor | **Continue** — Core requirement for Level Editor, Graph Viewer, and Strategy RPG camera modes. |
| `c826b457-4226-4142-b1c8-9aa5fe7ced99` | `planning` | context-editor: transform gizmo for selected entities | Level Editor | **Continue** — Essential for scene/asset editing in Phase 2 (and node dragging in Graph Viewer). |
| `95416cf9-41c2-4dc3-8a2f-3a8999271908` | `planning` | context-editor: generic voxel/entity selection and group-editing tooling | Level Editor | **Continue** — Directly enables scene editing, blueprint extraction, and RTS box-selection patterns. |
| `76f0bfec-83cf-400e-ac67-61ad4d2f6dbc` | `planning` | context-editor: movable-entity physics and world-entity/camera collision | Shared / Level Editor / RPG | **Continue (Refine)** — Needed for dynamic entities in Level Editor and physical actors/projectiles in Strategy RPG. |
| `e4ff45b1-996c-4de5-889c-d694c757708c` | `planning` | context-editor: feasibility gate and stretch prototype exploration (voxel editing, skeletons, selection/light tools, entity editor) | Level Editor | **Split / Cancel** — Too broad as an old monolith gate. Useful ideas (light tools, entity editor, voxel skeletons/blueprints) are absorbed into Phase 1 & Phase 2 plans; cancel once split. |

### Specs (7 total — all `draft`)

| ID | State | Title | Classification & Recommended Action |
|---|---|---|---|
| `485b8943-101e-4a5d-a5ba-4e42252991c7` | `draft` | `context-editor sandbox` | **Revise → `apps/level-editor`** — Update from old sandbox monolith to the modular Level & Asset Editor spec. |
| `0e60344a-09bf-4c6f-b3da-c734429f7991` | `draft` | `context-editor/sandbox/svo` | **Keep & Update → `crates/voxel-svo`** — Align with Block-DAG, `.svo` I/O, and planned brick/SVDAG model. |
| `3cc5d6d0-a0ad-4450-8383-c42e9b72a2ba` | `draft` | `context-editor/sandbox/gpu-upload` | **Keep & Update → `crates/voxel-render/upload`** — Align with incremental dirty-range double-buffer uploads. |
| `b8dd56f7-1636-4703-b49f-b0fceeda8ef9` | `draft` | `context-editor/sandbox/render` | **Keep & Update → `crates/voxel-render`** — Align with direct `rgba16float` DDA ray-marcher, SDF meshlets, and `DebugViewMode`. |
| `c20f86e1-259e-4851-8ec2-414b6a9ee3ca` | `draft` | `context-editor/sandbox/ui-bridge` | **Keep & Update → `crates/ui-shell`** — Align with `UiCommands<T>` / `UiState<T>` and Native Blitz/Vello + Web DOM host. |
| `99475153-b5b7-49e0-bec0-7cb0b318cc5a` | `draft` | `context-editor/sandbox/editor` | **Keep & Update → `crates/editor-tools`** — Align with opt-in authoring, undo/redo, selection, and gizmos. |
| `d06d7673-ddcc-4f77-9724-3d130e0c6636` | `draft` | `context-editor/sandbox/world-materials` | **Keep & Update → `crates/voxel-svo/world`** — Align with `VoxelMaterial`, `ThemePalette`, and procedural world gen. |

---

## 2. Parent Store: `context-engine/.workflow-tools`

Out of 62 tickets and 6 specs in `context-engine/.workflow-tools`, the following are directly or closely related to `context-editor`:

| ID | State | Title | Relation to `context-editor` | Recommended Action |
|---|---|---|---|---|
| `e7da478e-b18e-4551-a385-d39e81d09a41` | `planning` | **Plan: context-editor — unified GPU-accelerated 3D world editor tool** | **Direct owner: `context-editor`** — Original epic envisioning a single-binary Bevy/Dioxus/WebGPU 3D editor merging log/doc/ticket/graph viewers. | **Migrate to `context-editor`, then Close/Supersede** — Move here for history, then supersede by Plan 02 (multi-app shared-kernel direction instead of one monolithic app). |
| `c945101a-68b3-48a8-9b03-051241fa2683` | `done` | **Context Graph 3D: Hypergraph Nodes as Voxel Clusters Generating Splats** | **Direct owner: `context-editor`** — Prototype ticket for `crates/experimental/src/simulation/context_graph`. | **Migrate to `context-editor` (Archive/Reference)** — Keep historical record alongside `context-editor` code; ideas about voxelized graph clusters remain relevant for SVDAG visualization. |
| `61f78a57-6896-4ad7-9daa-0e9e805aa397` | `planning` | Plan: Context API phase 3.1 — per-command tracing log capture + log query tools | **Upstream dependency (`context-stack`)** — Produces the per-command tracing logs that `apps/graph-editor` will replay. | **Leave in `context-engine`** — Cross-reference from Phase 3 (`apps/graph-editor`). |
| `19990e37-b5c2-41bc-af39-d649559a8885` | `planning` | Plan: graph diff command — diff two graph states | **Upstream dependency (`context-stack`)** — Enables visual graph diffing in `apps/graph-editor`. | **Leave in `context-engine`** — Cross-reference from Phase 3. |
| `84673399-75e6-4f36-8a17-4c666001e530` | `done` | `[observability]` Resolve logging, journaling, and replay architecture boundaries | **Shared observability contract** — Defines boundaries between logs, operation journals, and replay events. | **Leave in `context-engine`** — Adopt its contract in Phase 1.3 (`Entity Introspection, Logging & Replay`). |
| `c179ef57-6866-451d-ba7f-f7923ad1374b` | `done` | `[LOG-5a]` Scaffold `log-viewer-dioxus` crate with trunk build and API client | **Sibling Dioxus viewer reference** — Prior Dioxus 0.7 + Trunk viewer work. | **Leave in `context-engine`** — Reference only. |
| `0d205a9e-3add-40e7-a148-b7e2e65b260f` (Spec) | — | `workspace-ownership/viewer-and-peek-crates` | **Workspace ownership policy** — Defines which repos own viewer crates. | **Leave in `context-engine`** — Respect ownership boundaries. |

*(All other ~55 tickets in `context-engine/.workflow-tools` concern `workflow-tools`, instruction governance, presentations, `memory-viewers`, `memory-api`, or `context-stack` internals and should stay in `context-engine`.)*

---

## 3. Root Store: `meta-workspace/.workflow-tools`

Out of the large root store, the following items intersect with `context-editor`:

| ID | State | Title | Relation to `context-editor` | Recommended Action |
|---|---|---|---|---|
| `1dffcf23-8a95-4f45-8163-27e4e58048c7` | `done` | **`[context-stack]` Define replayable graph-operation journal format for log-viewer** | **Key contract for Phase 3 (`apps/graph-editor`)** — Defines `GraphOpEvent`, `GraphMutation`, `Transition`, `path_id`, and observation vs. mutation replay rules. | **Leave in `meta-workspace` (Reference)** — Directly governs our `graph-replay/v1` playback engine in Phase 1.3 & Phase 3.2. |
| `e07eb28b-77e8-44bf-86eb-d3b43c17a61c` | — | Align ticket and session graph renderers with graph presentation contract | **Reference** — Graph labeling/presentation conventions. | **Leave in `meta-workspace`** — Consult when designing 3D graph labels/edges in Phase 1.2 & Phase 3. |

*(No `context-editor`-owned tickets remain in `meta-workspace/.workflow-tools`; previous moves already landed in `context-editor/.workflow-tools/ticket/move-journals/`.)*

---

## 4. Transcripts (`../../transcripts/`) & Research Docs (`../doc/`)

| Path | Date / Topic | Useful Ideas to Carry Forward | Status / Disposition |
|---|---|---|---|
| `../../transcripts/18-09-2026_context-editor-sandbox-architecture/` | 18 Sep 2026 — Sandbox architecture, benchmarks, visual capture, feasibility gate | Architecture/benchmark/visual-capture gates; explicit GPU/WebGPU verification criteria. | **Superseded by Plan 01 & Plan 02** — Keep as historical archive; carry forward its verification discipline. |
| `../../transcripts/19-09-2026_context-editor-voxel-physics-camera/` | 19 Sep 2026 — Voxel physics, selection, camera projection/orbit, transform gizmo | Dependency ordering between camera modes, entity selection, gizmos, and physics collision (`76f0bfec`, `95416cf9`, `bf84b044`, `c826b457`). | **Active ideas → Phase 2** — Fold directly into [Phase 2 (Level Editor)](../02-level-asset-editor-debugger/README.md). |
| `../../transcripts/15-09-2026_entity-kernel-spacetimedb-bevy/` | 15 Sep 2026 — Shared entity kernel & Bevy/SpacetimeDB backend evaluation | Staged multi-backend evaluation for multiplayer/persistent worlds. | **Defer → Strategy RPG M7/M8** — Relevant only when scaling Strategy RPG to persistent PvP/Co-op multiplayer. |
| `../../transcripts/18-10-2026_context-agent-domain-ui/` | 18 Oct 2026 — Domain-owned Rust/Dioxus UI & UI/CLI parity | Principle of UI/CLI command parity (mirrors our strict command boundary for Context Graph Editor). | **Reference only** — Do not couple `context-editor` to `context-agent`. |
| `../doc/research/RESEARCH_VIEWER_ARCHITECTURE.md` | Hybrid GPU-DOM/UI architecture research | Historical rationale behind Dioxus + Bevy/wgpu; superseded by `ui-shell` (Blitz/Vello CPU + Web DOM). | **Historical archive** — Superseded by `crates/ui-shell`. |
| `../doc/hypergraph-context-model/hypergraph-model-overview.md` | Recursive directed hypergraph model | Conceptual foundation for `context-stack` parent/child/context containment. | **Reference → Phase 3** — Useful vocabulary for Context Graph Viewer UI. |

---

## 5. Migration Commands (When Ready to Execute)

Both `ticket move` and `spec move` CLIs are installed. When you confirm the migration, run dry-run/plan first from `context-engine`:

```bash
# Move the 2 context-editor-owned tickets from context-engine → context-editor
ticket move --help   # verify exact flags for source/dest store paths
# Targets:
#   e7da478e-b18e-4551-a385-d39e81d09a41  (Plan: context-editor epic → move & supersede)
#   c945101a-68b3-48a8-9b03-051241fa2683  (Context Graph 3D voxel clusters → move & archive)
```

After moving:
1. Close/supersede `e7da478e` pointing to `plans/kernel/02-platform-evolution-and-apps/README.md`.
2. Split & cancel `e4ff45b1` into focused Phase 2 tickets (light tools, entity inspector, asset blueprints).
3. Re-triage `9d754852` against the current DDA ray-marcher.
4. Keep `20670af1`, `bf84b044`, `c826b457`, `95416cf9`, `76f0bfec` active as the first Phase 2 implementation backlog.

---

*Back to [Phase 0 Index](./README.md) · Next Phase: [Phase 1 — Shared Kernel & Platform](../01-shared-kernel-and-platform/README.md)*
