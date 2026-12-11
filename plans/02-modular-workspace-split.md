# Phase 2: Modular Workspace Split

## Goal

Break `context-editor-kernel` (currently 29 unconditionally registered plugins in `build_kernel_app()`) into small, independent workspace crates so every application only compiles and runs the subsystems it actually uses.

---

## Target Crate Layout

### 1. `crates/ui-shell`
**Purpose:** Reusable **2D Dioxus UI over 3D Bevy** host for both Native (Blitz + Vello CPU) and Web (DOM overlay + canvas sync). Zero knowledge of voxels, SVOs, RPG mechanics, or editors.

**Moves from `kernel/src/`:**
- `native_ui.rs` + `native_ui.css`
- `render/canvas.rs` (`canvas_window_plugin`, `sync_canvas_resolution`)
- Generic UI primitives from `ui/mod.rs` (`GlassPanel`, `TreeSection`, and shared theme/layout helpers)
- New typed UI↔ECS bridge (see [03-ui-shell-and-app-host.md](./03-ui-shell-and-app-host.md))

**Public API:**
- `UiShellPlugin` (configures window + native Blitz/Vello overlay or Web DOM mount)
- `UiShellAppBuilder` (takes any `fn() -> dioxus::prelude::Element` root component)

---

### 2. `crates/voxel-svo`
**Purpose:** Pure CPU voxel world data structures, editing primitives, world generation, theming, and physics collider generation. No GPU or UI dependencies.

**Moves from `kernel/src/`:**
- `svo/mod.rs`, `svo/types.rs`, `svo/traversal.rs`, `svo/interior.rs`, `svo/paging.rs`, `svo/tests.rs`
- `world/svo_lod.rs` (CPU color/LOD propagation)
- `world/theme.rs` (`ThemePalette`, `MaterialRefMap`)
- `world/world_gen.rs` (procedural noise, templates, material constants)
- `physics/mod.rs` (optional feature `rapier` for `PhysicsPlugin` greedy box-merge chunk colliders)
- `benches/cpu_prepare.rs`

**Why separate from `voxel-render`?**
- Enables fast headless unit tests, server-side simulation, procedural terrain generation, and reuse in the Strategy RPG even if the RPG renders voxels via meshed chunks instead of ray marching.

---

### 3. `crates/voxel-render`
**Purpose:** GPU representation and rendering of `voxel-svo` worlds inside Bevy's render graph.

**Moves from `kernel/src/`:**
- `gpu/` (`SvoDoubleBuffer`, `SvoPageTableBuffer`, `SvoTransformBuffer`, `DoubleBindGroups`)
- `svo/upload.rs` (`SvoUploadPlugin`)
- `render/mod.rs` (`VoxelRenderPlugin`)
- `render/svo_ray_march.rs` + `svo_ray_march/` + `svo_ray_march.wgsl`
- `render/depth_bridge.rs` + `depth_bridge.wgsl`
- `render/runtime_params.rs`

**Design rule:**
- Does **not** depend on Dioxus or `editor-tools`.
- Reads render settings (LOD threshold, shadow/reflection flags, debug modes) from a normal Bevy `Resource` (`VoxelRenderSettings`) instead of reaching into `debug_overlay`'s static atomics!

---

### 4. `crates/editor-tools`
**Purpose:** Opt-in authoring and graphics-debugging toolkit for the Level Editor & Graphics Debugger (and optionally toggleable in dev builds of any other app).

**Moves from `kernel/src/`:**
- `editor/core.rs` (`EditorPlugin`, paint/carve raycast tools)
- `editor/advanced_tools.rs`
- `editor/sdf_cutting.rs`
- `editor/ux.rs`
- `editor/debug_overlay/` (`DebugOverlayPlugin`, `DebugPanel` Dioxus component)
- `render/wireframe_overlay.rs` + `wireframe_overlay/` + `wireframe_overlay.wgsl`
- `simulation/character.rs` (free-fly / FPS debug camera controller, or move camera controllers to a small `crates/camera-controllers` crate)

**Design rule:**
- `DebugPanel` syncs with `VoxelRenderSettings` via `ui-shell`'s typed bridge rather than global atomics scattered across crates.

---

### 5. `crates/experimental` (or separate opt-in crates)
**Purpose:** Preserve all existing tested prototypes without forcing them into every app's compile time or ECS schedule.

Group cleanly by domain:
- `experimental-rpg`: `multiplayer/combat.rs`, `ui/inventory.rs`, `ui/skill.rs`
- `experimental-multiplayer`: `multiplayer/backend.rs`, `multiplayer/net.rs`, `multiplayer/chars.rs`, `multiplayer/latency_comp.rs` (keep `spacetimedb-sdk` behind a Cargo feature)
- `experimental-graph`: `simulation/context_graph.rs` (starting point for the 3D Graph Editor)
- `experimental-workspace-ui`: `ui/code_viewer.rs`, `ui/doc_editor.rs`, `ui/ticket_editor.rs`, `ui/world_panel.rs`, `ui/panel_interaction.rs`, `ui/interaction.rs`, `simulation/llm_integration.rs`

---

## Migration Strategy (Incremental, Always-Green)

1. Add `crates/*` to workspace `members` in root `Cargo.toml`.
2. Extract `crates/ui-shell` first; have `kernel` re-export it temporarily so `sandbox-app` doesn't break.
3. Extract `crates/voxel-svo` next; break the circular dependency where `svo/upload.rs` calls `world::svo_lod::propagate_lod_colors` (both live in `voxel-svo` or `upload.rs` lives in `voxel-render`).
4. Extract `crates/voxel-render`; replace `debug_overlay::ray_march_feature_flags()` calls in `svo_ray_march.rs` with a `Res<VoxelRenderSettings>` resource.
5. Extract `crates/editor-tools` and move the remaining prototypes into `crates/experimental/*`.
6. Retire the monolithic `context-editor-kernel` crate once `sandbox-app` (renamed/evolved to `apps/level-editor`) wires only the crates it needs.

---

## Verification

- `cargo test --workspace` passes after each crate extraction.
- `cargo tree -p ui-shell` confirms zero dependency on `voxel-svo`, `bevy_rapier3d`, or `spacetimedb-sdk`.
- `cargo tree -p voxel-svo` confirms zero dependency on `dioxus`, `wgpu`, or `blitz-dom`.
- `cargo check --workspace --target wasm32-unknown-unknown` succeeds.
