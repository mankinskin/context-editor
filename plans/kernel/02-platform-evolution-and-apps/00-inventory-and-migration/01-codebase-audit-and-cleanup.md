# 01 — Codebase Audit & Immediate Cleanup

> Parent: [Phase 0 Index](./README.md) · [Plan 02 Index](../README.md)

---

## 1. Current Workspace Structure

`context-editor` is a Cargo workspace (`resolver = "2"`) with **5 library crates** and **4 binary apps** (Native + Web `wasm32` via Trunk):

### Core Library Crates (`crates/`)

| Crate | Dependencies | What Is Implemented Today | Maturity |
|---|---|---|---|
| `crates/ui-shell` | Bevy, Dioxus 0.7, Blitz + Vello CPU (native), `web-sys` (wasm32) | Reusable 2D-Dioxus-over-3D-Bevy app host (`launch_app`, `AppShellConfig`). Native renders Dioxus DOM via Blitz/Vello CPU into a transparent Bevy `Sprite` on `RenderLayers::layer(31)`. Web mounts into DOM over `#bevy-canvas` with `sync_canvas_resolution`. Typed lock-free `UiCommands<T>` / `UiState<T>` bridges, `UiInputState` (`pointer_over_ui`, `keyboard_captured`), and starter `GlassPanel` / `TreeSection` components. | **Solid foundation** — needs richer widget kit, layout/docking, and inspector primitives. |
| `crates/voxel-svo` | Pure CPU (optional `rapier` feature) | 3D Sparse Voxel Octree (`VoxelWorld`, `OctreeNode`, `VoxelMaterial` with RGB + roughness + metallic + 4 `sdf_type` meshlets), popcount-packed **Block-DAG** compression (`CompressedSvo`, `CompressionStats`), binary `.svo` I/O (`to_bytes` / `from_bytes`), dirty-page tracking (`paging`), traversal, LOD color propagation (`svo_lod`), `ThemePalette` + `MaterialRefMap`, procedural noise & templates (`world_gen`: `tree_template`, `boulder_template`), and optional 16³ chunk Rapier colliders (`physics`). | **Solid core** — dense `4³`/`8³` leaf bricks, streaming `BrickPool`, and N-D / SVDAG generalization are still future work. |
| `crates/voxel-render` | `voxel-svo`, Bevy Render (`Core3d`), `naga` (tests) | Direct GPU SVO ray-marcher (`svo_ray_march.wgsl`) writing `rgba16float` storage texture + NDC depth, parametric 3D octree DDA traversal, Block-DAG popcount indexing (`compact_dag`), 4 SDF meshlet types (Box, Sphere, Rounded-Box, Torus), cone-widened shadow/reflection rays, incremental dirty-range double-buffered GPU uploads, `DepthBridge` (writes SVO depth into Bevy's hardware `Depth32Float` for hybrid PBR+voxel compositing), `VoxelRenderSettings` + `DebugViewMode` (Lit, Normals, Depth, TraversalSteps, LodLevel) + split-screen debug ratio, static `naga` WGSL validation tests, and Criterion `cpu_prepare` bench. | **Strong v1** — missing 1/4-res beam pre-pass, GPU compute readback tests, and instanced dynamic voxel entities. |
| `crates/editor-tools` | `ui-shell`, `voxel-svo`, `voxel-render` | Opt-in authoring & debugging bundle (`EditorToolsPlugin`): `EditorState` / paint & carve tools, `VoxelUndoStack` (undo/redo), `advanced_tools`, `sdf_cutting`, `ux`, `character` (FPS/kinematic `CharacterController` + `CharacterPlugin`), `presets` registry, `debug_overlay` (`DebugPanel` + wireframe generation), and `WireframeOverlayRenderPlugin` (depth-tested SVO wireframe pass in `Core3d`). | **Functional v1** — missing orbit/ortho camera modes, generic entity/voxel selection, transform gizmos, and entity inspector. |
| `crates/experimental` | Re-exports core crates + parked prototypes | Parked opt-in ECS prototypes (not depended on by core crates or apps): `multiplayer` (`backend`, `chars`, `combat`, `latency_comp`, `net`), `simulation` (`context_graph` voxel-cluster prototype, `llm_integration`), `ui` (`code_viewer`, `doc_editor`, `inventory`, `skill`, `ticket_editor`, `world_panel`, `interaction`, `panel_interaction`), `splat/particle_splat`, `render/glass`. | **Quarantined archive** — mix of useful domain seeds (`combat`, `inventory`, `skill`, `multiplayer/net`, `context_graph`) and obsolete splat/3D-panel experiments. |

### Starter Blueprint Applications (`apps/` & `sandbox-app/`)

| App | Role Today | What It Exercises | Gaps vs. Target App |
|---|---|---|---|
| `sandbox-app` | Original sandbox evolved into minimal Level Editor & Graphics Debugger | `ui-shell` + `voxel-svo` (`rapier`) + `voxel-render` + `editor-tools`. Default scene (tower, arch, pyramid, water pool, SDF showcase, trees/boulders), 4 terrain presets, paint/carve brush, Undo/Redo, `.svo` save/load, `DebugPanel`, `e2e/verify-visual-baseline.mjs` Playwright visual check. | Still lives outside `apps/` (`sandbox-app/`), has stale doc comments referencing `context_editor_kernel`, lacks orbit/strategic camera, entity selection, gizmos, asset blueprints, and full parameter inspector. |
| `apps/svo-demo` | Minimal Graphics Demo | `ui-shell` + `voxel-svo` + `voxel-render` (zero physics, zero editor-tools). 64³ colonnade scene compressed into Block-DAG (`CompressedSvo`), all 4 SDF meshlets, orbital camera rail, live FPS/MRays/sec + compression stats + split-screen `DebugViewMode` toggles. | Good lightweight renderer benchmark/showcase; keep as a dedicated graphics testbed alongside `level-editor`. |
| `apps/graph-editor` | Minimal 3D Force-Directed Graph Editor | `ui-shell` + standard Bevy PBR (`Mesh3d` spheres/cylinders) + projected 2D Dioxus node labels. 3 toy presets (dual cluster, ring, binary tree), add/delete node/edge, force simulation toggle. | Completely decoupled from `context-stack`: no containment DAG model, no strict command API, no `graph-replay/v1` playback, no 3D containment/SVDAG layout. |
| `apps/strategy-rpg` | Minimal 16×16 Turn-Based Tactical Prototype | `ui-shell` + `voxel-svo` (CPU `VoxelWorld` rendered via Bevy `Mesh3d` cubes, not `voxel-render`). 4-connected A* pathfinding over mutable voxel height, Crater Blast & Raise Stone Wall abilities, basic turn HUD. | Turn-based toy board, not real-time; does not use `voxel-render` yet; lacks FPS/top-down/RTS camera mode switching, view-shadow fog of war, ballistic projectiles, flow/local-stock economy, agents, and procedural worlds. |

---

## 2. Immediate Cleanup & Consolidation Changes (Do Now)

These low-risk housekeeping changes clean up the workspace before Phase 1 feature work starts:

1. **Stop committing Trunk `dist/` build outputs:**
   - Currently `apps/graph-editor/dist/`, `apps/strategy-rpg/dist/`, `apps/svo-demo/dist/`, and `sandbox-app/dist/` contain committed `.wasm` and `.js` bundles (~45 tracked build artifacts).
   - Remove them from git tracking (`git rm -r --cached */dist apps/*/dist`) and add `dist/` to `.gitignore`.
2. **Promote `sandbox-app/` → `apps/level-editor/`:**
   - Aligns the workspace layout with `plans/kernel/01-modular-platform-refactoring` and puts all applications uniformly under `apps/`.
   - Fix stale doc-comment references to `context_editor_kernel` (e.g., `sandbox-app/src/presets.rs`) and keep `e2e/` visual baseline tooling intact.
3. **Triage `crates/experimental/`:**
   - Delete genuinely dead/superseded splat/glass archaeology (`splat/particle_splat.rs`, `render/glass.rs`, `ui/world_panel.rs` if superseded by `ui-shell` Dioxus overlay) once verified unused.
   - Document which modules are **idea seeds** to mine later:
     - `multiplayer/{net,backend,latency_comp,combat}` → Strategy RPG multiplayer & combat reference
     - `ui/{inventory,skill}` → Strategy RPG character inventory/skill reference
     - `simulation/context_graph` → Context Graph Viewer voxel-cluster reference
     - `ui/{code_viewer,doc_editor,ticket_editor}` → Future workspace/editor panel widgets if needed
4. **Consolidate `.workflow-tools` tickets and specs:**
   - Execute the migration & triage decisions in [02-tickets-specs-and-transcripts.md](./02-tickets-specs-and-transcripts.md) so `context-editor/.workflow-tools` is the single source of truth for all active `context-editor` work.
5. **Preserve Global Verification Gates:**
   - `cargo test --workspace`
   - `cargo test -p ui-shell --features native-ui`
   - `cargo check --workspace --target wasm32-unknown-unknown`
   - Visual baseline verification (`verify-visual-baseline.mjs`) when renderer changes.

---

*Next: [02-tickets-specs-and-transcripts.md](./02-tickets-specs-and-transcripts.md)*
