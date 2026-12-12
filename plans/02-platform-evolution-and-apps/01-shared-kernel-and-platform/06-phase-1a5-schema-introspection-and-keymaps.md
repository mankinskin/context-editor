# 1.6 — Phase 1A.5: Schema-Driven Introspection, Compile-Time Keymaps & Workbench UX

> Parent: [Phase 1 Index](./README.md) · [Plan 02 Index](../README.md) · [Verification Strategy](../VERIFICATION-STRATEGY.md)
>
> **Status: Next Stage** (follows completed Phase 1A `4a30b5f`; prerequisite for [Phase 2 Tasks 2.4–2.8](../02-level-asset-editor-debugger/03-execution-tasks-and-blueprint-spec.md))

This stage addresses four structural issues uncovered during the Phase 1A live workbench review:
1. **Duplicated settings** between the left (`Scene & Debug`) and right (`Inspector`) panels.
2. **Input hijacking** where Left-click in the viewport grabs camera pointer-lock instead of letting the user interact with gizmos, selection, or brushes.
3. **Keybinding collisions** (such as `KeyE` both toggling Edit mode and flying up in Free-Fly mode).
4. **Missing descriptions/tooltips** on buttons and inspector parameters, and manual per-field UI wiring that risks falling out of sync when structs change.

---

## Task 1A.5.1 — Exhaustive `#[derive(Inspectable)]` & `#[derive(InspectEnum)]` Proc-Macro

- **Target crates/files:**
  - New proc-macro crate `crates/kernel-introspect-derive/` (`syn` + `quote`, registered in workspace `Cargo.toml`)
  - `crates/kernel-introspect/src/inspector.rs` (add `Inspectable`, `InspectValue`, `InspectEnum` traits, `tooltip: String` on `InspectorField`, and `AppIntrospectExt::register_inspectable_resource::<T>()` / `register_inspectable_component::<T>()`)
  - Derive `Inspectable` / `InspectEnum` on:
    - `voxel_render::{VoxelRenderSettings, DebugViewMode}`
    - `editor_tools::camera_rig::{CameraRigSettings, OrthoAxis}`
    - `editor_tools::core::{EditorState, EditorTool}`
    - `kernel_introspect::FrameMetrics`
- **Compile-time guarantees:**
  - **Exhaustive by default:** Every struct field (unless explicitly annotated `#[inspect(skip)]`) is emitted into `schema()`, `snapshot_fields()`, and `apply_field()`. Adding a field to a parameter struct automatically exposes it in `PropertyGrid`.
  - **Mandatory tooltips:** Every non-skipped field must have a `///` Rust doc comment or `#[inspect(desc = "...")]`; missing documentation is a **compile error** (`compile_error!`).
  - **Type-driven UI widget selection (`InspectValue`):**
    - `bool` → `Toggle`
    - `f32`/`f64` → `Slider` (with `#[inspect(slider(min = ..., max = ..., step = ...))]`) or `FloatScrubber`
    - `u32`/`i32`/`usize` → integer stepper or `ReadOnlyBadge` (`#[inspect(read_only)]`)
    - `enum` deriving `InspectEnum` → `Select` with all variants and per-variant descriptions
    - `[f32; 4]` / `LinearRgba` → `ColorSwatch`
    - `Vec3` → 3-axis scrubber row
    - Nested `Inspectable` structs → nested collapsible sub-sections
  - **Unique global schema IDs:** Startup registration checks that no two sections collide on `section_id`.
- **Verification:**
  - **L1:** Unit tests verifying exhaustive field snapshots, doc-comment tooltip extraction, enum variant round-trips, out-of-range clamping, and `trybuild`/macro tests confirming missing doc comments or unsupported types fail compilation.

---

## Task 1A.5.2 — Layered Keymap System with Compile-Time Collision Checking

- **Target crates/files:**
  - New module `crates/kernel-introspect/src/keymap.rs` (or `crates/kernel-input/` if kept separate from introspection)
  - Migrate raw `KeyCode` / `MouseButton` checks in:
    - `crates/editor-tools/src/character.rs`
    - `crates/editor-tools/src/camera_rig.rs`
    - `crates/editor-tools/src/core.rs`
- **Architecture:**
  - **Typed `Action` enum** with static metadata (`id`, `label`, `description`, `trigger: Press | Hold`) — no system reads raw `KeyCode::KeyE` directly; systems query `ActionState::pressed(Action::FlyUp)` / `just_pressed(Action::ToggleEditMode)`.
  - **`const`-comparable `KeyChord`** (`input: InputCode` covering keys + mouse buttons + scroll, `mods: Modifiers` bitmask `CTRL | SHIFT | ALT | META`).
  - **Composable `const` layers:**
    - `LAYER_GLOBAL`: `Ctrl+K` (Command Palette), `Ctrl+Z` (Undo), `Ctrl+Y` (Redo), `Tab` (Toggle Edit/Play Mode — freeing `E` for `FlyUp`).
    - `LAYER_PLAY_FPS`: `WASD`, `Space` (Jump), `LMB` (Pointer-Lock Look), `Esc` (Release Pointer Lock).
    - `LAYER_EDIT_FREEFLY`: `RMB` (Look), `WASD` (Move), `Q`/`E` (Fly Down/Up), `LMB` (Gizmo / Select / Active Tool — **never** pointer lock), `1`/`2` (Paint/Carve), `G`/`R`/`S` (Translate/Rotate/Scale Gizmo).
    - `LAYER_EDIT_ORBIT`: `RMB` (Orbit), `MMB` (Pan), `Scroll` (Zoom), `LMB` (Gizmo / Select / Active Tool), `F` (Focus Selection).
    - `LAYER_MODAL_UI`: `Esc` (Close), `Enter` (Confirm) — masks all lower layers while `CommandPalette` or text inputs are active.
  - **Explicit viewport input priority chain:**
    1. `UiInputState` (`pointer_over_ui || keyboard_captured`)
    2. `GizmoInteractionState` (hovering/dragging an active gizmo handle)
    3. Active Editor Tool (`Select`, `Paint`, `Carve`, `Region`)
    4. `CameraRig` (`RMB`/`MMB`/`Scroll`/`WASD` in `EDIT`, or `LMB` pointer-lock in `PLAY`)
  - **Compile-time collision check (`const fn validate_profile`):**
    - Every reachable `KeymapProfile` (`PROFILE_PLAY_FPS`, `PROFILE_EDIT_FREEFLY`, `PROFILE_EDIT_ORBIT`, `PROFILE_EDIT_ORTHO`) is validated in a `const _: () = { ... };` block at compile time.
    - Any two distinct actions bound to the same `KeyChord` within a layer or across simultaneously active layers (without explicit `override_lower: true`) triggers a **compile-time panic**.
    - The same `validate_profile` function is reused for future runtime user rebinding.
- **Verification:**
  - **L1:** `const` compile-time assertions for all active profiles + runtime unit tests asserting colliding test profiles are rejected and `ActionState` dispatches cleanly per active profile.
  - **L3 (Agent Browser Test):** Verify `Tab` switches `PLAY`/`EDIT`, `E` only flies up in Free-Fly, and Left-clicking the viewport in `EDIT` mode does **not** lock the pointer or rotate the camera while Right-drag rotates the camera.

---

## Task 1A.5.3 — Cross-Platform Tooltips & Dock Hint Bar (`crates/ui-shell`)

- **Target files:**
  - `crates/ui-shell/src/components/property_grid.rs` (`tooltip: Option<String>` on `PropertyField` & `InspectorRow`)
  - `crates/ui-shell/src/components/command_palette.rs` (`description: Option<String>` on `PaletteAction`)
  - `crates/ui-shell/src/components/dock.rs` (slim bottom **Status / Hint Bar** displaying hovered control description + active keybinding)
  - New `ActionButton` helper in `crates/ui-shell/src/components/` setting both HTML `title` (for Web browser popups) and updating the shared hover-hint signal (for guaranteed Native Blitz/Vello + Web parity).
- **Verification:**
  - **L1:** `cargo test -p ui-shell --features native-ui` covering hover-hint updates and `PropertyGrid` tooltip rendering + WASM check.
  - **L3 (Agent Browser Test):** Hover toolbar buttons and `PropertyGrid` labels in browser; assert the Hint Bar updates with descriptions and active shortcuts (e.g., `Toggle Edit / Play Mode [Tab]`).

---

## Task 1A.5.4 — Deduplicated `apps/level-editor` Workbench Split

- **Target files:**
  - `apps/level-editor/src/world.rs`
- **Scope:**
  - **Left Sidebar (`Scene & World`):** Scene Tree (selectable entities wired to `SelectedEntities`: Camera, Sun Light, Voxel World, dynamic props), World Presets (`Default Scene`, `Terrain`, `Flat`, `Caves`, `Empty`), and compact Performance/VRAM badges. Remove legacy `DebugPanel` from `apps/level-editor` (keep `DebugPanel` only for standalone demos like `apps/svo-demo`).
  - **Right Sidebar (`Inspector`):** Exhaustive `Inspectable`-driven `PropertyGrid` showing the selected entity's components plus global `Camera Rig`, `Voxel Render`, and `Editor State` sections — zero duplication with the Left panel.
  - **Toolbar & `CommandPalette`:** Read descriptions and live shortcut badges directly from the active `KeymapProfile`.
- **Verification:**
  - **L1:** Full workspace Rust tests + `native-ui` tests + `wasm32` check.
  - **L3 (Agent Browser Test):** Confirm zero duplicated settings between Left and Right panels, hover tooltips/Hint Bar working on every control, `Tab` mode switching, `RMB` camera rotation in `EDIT` mode, and zero console/WebGPU errors.
  - **L4 (Human):** Review workbench clarity, tooltips, and `EDIT` vs `PLAY` camera/input ergonomics before moving into Phase 2 Tasks `2.4`–`2.5` (Selection & Interactive Transform Gizmo).

---

*Back to [Phase 1 Index](./README.md) · [Phase 1A Breakdown](./04-phase-1a-task-breakdown.md) · [Phase 2 Execution Tasks](../02-level-asset-editor-debugger/03-execution-tasks-and-blueprint-spec.md)*
