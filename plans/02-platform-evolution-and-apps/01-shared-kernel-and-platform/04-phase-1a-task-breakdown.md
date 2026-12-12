# 1.4 — Phase 1A Task Breakdown (Core Kernel for Level Editor)

> Parent: [Phase 1 Index](./README.md) · [Plan 02 Index](../README.md) · [Verification Strategy](../VERIFICATION-STRATEGY.md)

Phase 1A extracts the **minimum shared kernel slice** required to unblock [Phase 2 — Level & Asset Editor and Debugger](../02-level-asset-editor-debugger/README.md) cleanly. Longer-horizon kernel capabilities (`TimelineScrubber`, `kernel-replay`, dense leaf bricks, SVDAG bridge) are tracked separately in [05-phase-1b-deferred-scope.md](./05-phase-1b-deferred-scope.md).

---

## Task 1A.1 — `crates/ui-shell` Core Functional Widgets

- **Target files:**
  - `crates/ui-shell/src/components.rs` (or split into `crates/ui-shell/src/components/{mod,dock,property_grid,command_palette,log_console}.rs`)
  - `crates/ui-shell/src/native_ui.css`
  - `crates/ui-shell/src/bridge.rs` (ensure `UiInputState` covers pointer + keyboard focus for all new widgets)
- **Concrete APIs to add:**
  - `DockLayout`: top toolbar slot, collapsible left/right sidebars, collapsible bottom drawer, center transparent 3D viewport pass-through with `pointer-events: none`.
  - `PropertyGrid` & `InspectorRow`: label + typed control (`FloatScrubber`, `Slider`, `Toggle`, `Select`, `ColorSwatch`, `ReadOnlyBadge`).
  - `CommandPalette`: modal fuzzy-filtered action launcher triggered by `Ctrl+K` / `/`, emitting typed `UiCommands<C>` and setting `keyboard_captured = true` while open.
  - `LogConsole`: scrollable structured log viewer with level filter (`INFO`/`WARN`/`ERROR`) and text filter.
- **Verification:**
  - **L1:** `cargo test -p ui-shell --features native-ui` (add headless Blitz/Vello render + hit-test tests for `DockLayout`, `PropertyGrid`, `CommandPalette`, `LogConsole`) + `cargo check -p ui-shell --target wasm32-unknown-unknown`.
  - **L3 (Agent Browser Test):** Open `apps/level-editor` via `trunk serve`, toggle dock panels, drag a slider, open `CommandPalette` and type a query, confirm zero camera leak and zero console errors.
  - **L4 (Human):** Quick check of typography, spacing, and Native (`native-ui`) vs. Web parity.

---

## Task 1A.2 — Shared Multi-Mode Camera Rig & Viewport Resize Plumbing

- **Target files:**
  - `crates/editor-tools/src/character.rs` → evolve or extract into `crates/editor-tools/src/camera_rig.rs` (re-exported cleanly so `svo-demo`, `graph-editor`, and `strategy-rpg` can adopt it).
  - `crates/voxel-render/src/svo_ray_march/svo_ray_march.rs` & `crates/voxel-render/src/runtime_params/runtime_params.rs` (render-scale & swapchain resize safety for ticket `20670af1`).
- **Concrete APIs to add:**
  - `CameraRigMode` enum: `FreeFly`, `FpsCharacter`, `OrbitFocus { target: Vec3, distance: f32 }`, `Orthographic { axis: OrthoAxis, scale: f32 }`.
  - `CameraRigSettings` resource: `mode`, `fov_degrees`, `render_scale` (`0.25 | 0.5 | 0.75 | 1.0`), `move_speed`, `bookmarks: Vec<CameraBookmark>`.
  - `CameraRigPlugin` respecting `UiInputState` (`!pointer_over_ui && !keyboard_captured`).
- **Verification:**
  - **L1:** Unit tests for Orbit spherical math, Ortho projection switching, and render-scale dimension clamping (`>= 1x1`).
  - **L3 (Agent Browser Test):** Resize browser window and cycle render scales + camera modes in `apps/level-editor`; assert zero WebGPU buffer/texture size mismatch errors.

---

## Task 1A.3 — Shared 3D Diagram & X-Ray Gizmo Renderer (`diagram-render`)

- **Target files:**
  - Promote/generalize `crates/editor-tools/src/wireframe_overlay/` into a reusable module or workspace crate `crates/diagram-render/` (depending only on `voxel-render::VoxelRenderLabel::DepthBridge`).
- **Concrete APIs to add:**
  - `DiagramDrawBuffer` resource (cleared each frame):
    - `line(start: Vec3, end: Vec3, color: LinearRgba, xray: bool)`
    - `arrow(start: Vec3, end: Vec3, head_len: f32, color: LinearRgba, xray: bool)`
    - `aabb(min: Vec3, max: Vec3, color: LinearRgba, xray: bool)`
    - `circle(center: Vec3, normal: Vec3, radius: f32, segments: u32, color: LinearRgba, xray: bool)`
  - Two render sub-passes after `VoxelRenderLabel::DepthBridge`:
    1. **Depth-tested pass** (occluded by SVO geometry).
    2. **X-ray pass** (always on top — used for transform gizmos, selection outlines, and active debug vectors).
- **Verification:**
  - **L1:** CPU vertex-packing unit tests (line/arrow/AABB/circle vertex counts & bounds) + `cargo check --workspace --target wasm32-unknown-unknown`.
  - **L3 (Agent Browser Test):** Render both a depth-occluded AABB and an X-ray 3-axis gizmo over the SVO world; verify via screenshot that occluded lines hide behind voxels while X-ray axes stay visible.

---

## Task 1A.4 — Minimal Entity/Parameter Introspection & Log Capture (`kernel-introspect`)

- **Target files:**
  - New workspace crate `crates/kernel-introspect/` (lightweight, Bevy `Reflect` + `tracing`, no rendering deps).
- **Concrete APIs to add:**
  - `InspectableRegistry`: register `Resource` or `Component` descriptors with category, display name, and numeric bounds/step metadata; produce serializable `InspectorSection` snapshots consumable directly by `ui-shell::PropertyGrid` and apply typed `InspectorEdit` mutations back to the Bevy `World`.
  - `SelectedEntities` resource: unified primary/multi selection of Bevy `Entity` IDs and optional voxel `IVec3` region bounds (`Option<(IVec3, IVec3)>`).
  - `FrameMetrics` resource: rolling FPS, frame ms, CPU prepare ms, SVO node/brick counts, active entity count.
  - `LogRingBuffer` + `tracing` Layer: captures recent structured log records (`level`, `target`, `message`, `timestamp`) for `ui-shell::LogConsole` on both Native and `wasm32`.
- **Verification:**
  - **L1:** Unit tests for `InspectableRegistry` snapshot → `InspectorEdit` → `World` mutation round-trips (including out-of-range clamping) and `LogRingBuffer` capacity/filtering.
  - **L3 (Agent Browser Test):** Verify `PropertyGrid` edits to `VoxelRenderSettings` and `DirectionalLight` take effect immediately in the running browser scene and log entries appear in `LogConsole`.

---

## Phase 1A Exit Criteria

- All 4 tasks pass L1 gates (`cargo test --workspace`, `cargo test -p ui-shell --features native-ui`, `cargo check --workspace --target wasm32-unknown-unknown`).
- `apps/level-editor` consumes `DockLayout`, `PropertyGrid`, `CommandPalette`, `LogConsole`, `CameraRigPlugin`, `DiagramDrawBuffer`, and `InspectableRegistry` cleanly with no app-local duplicates.
- L3 browser smoke test passes with zero console/WebGPU errors.

---

*Next: [05-phase-1b-deferred-scope.md](./05-phase-1b-deferred-scope.md) · [Phase 2 Execution Tasks](../02-level-asset-editor-debugger/03-execution-tasks-and-blueprint-spec.md)*
