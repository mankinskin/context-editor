# Task 1A.5.4 — Deduplicated `apps/level-editor` Workbench & `PLAY`-Mode HUD Integration

> Parent: [Phase 1A.5 Index](./README.md) · Previous: [Task 1A.5.3](./03-task-1a5-3-tooltips-and-in-game-hud.md) · Next: [Phase 2 Tasks 2.4–2.8](../../02-level-asset-editor-debugger/03-execution-tasks-and-blueprint-spec.md)

---

## Objective

Wire Tasks `1A.5.1`–`1A.5.3` together in `apps/level-editor/src/world.rs` so the Level Editor becomes the reference consumer of the entire shared kernel:
- **Zero duplicated controls** enforced at compile time via `const LEVEL_EDITOR_EDIT_SCENE.validate()` and `const LEVEL_EDITOR_PLAY_SCENE.validate()`.
- **Clean separation of responsibilities** between the Left panel (`Scene & World`), Right panel (exhaustive `PropertyGrid`), Top toolbar (promoted `ActionButton`s & `FieldControl`s), and Bottom (`LogConsole` + `HintBar`).
- **Seamless `Tab` switching** between **`EDIT` mode (`DockLayout` workbench)** and **`PLAY` mode (`HudOverlayLayout` in-game HUD)**, dogfooding the exact in-game UI scene architecture we will use in `apps/strategy-rpg`.

---

## Target Files

| Path | Action | Responsibility |
|---|---|---|
| `apps/level-editor/Cargo.toml` | Update | Add `kernel-input` dependency |
| `apps/level-editor/src/world.rs` | Update | Define `LEVEL_EDITOR_EDIT_SCENE` & `LEVEL_EDITOR_PLAY_SCENE`, register `Inspectable` resources via `AppIntrospectExt` (plus explicit `Transform`/`DirectionalLight` component section adapters), remove `to_property_section` boilerplate (consuming `InspectorSection` directly), wire `KernelInputPlugin<LevelEditorAction>` + `LEVEL_EDITOR_CAPTURE_CHAIN`, replace legacy `DebugPanel` in Left sidebar with `Scene & World` tree + presets, and toggle `DockLayout` vs `HudOverlayLayout` on `EditorState::enabled` |
| `apps/level-editor/index.html` | Verify | Confirm `contextmenu` suppression and `Tab`/`Ctrl+K`/`Space` Web guards (`data-ui-keyboard-captured` + `document.activeElement`) work cleanly with `CommandPalette` and text inputs |

---

## Detailed Design

### 1. Compile-Time Validated UI Scenes

```rust
const LEVEL_EDITOR_EDIT_SCENE: UiSceneSpec = UiSceneSpec {
    scene_id: "level_editor_edit",
    slots: &[
        // Promoted top-toolbar control:
        UiSlotSpec::fields("toolbar", &[EditorState::FIELD_ENABLED]),
        // Right-hand Inspector owns all remaining EditorState fields + all global parameter structs:
        UiSlotSpec::section_except(
            "right_inspector",
            EditorState::SCHEMA,
            &[EditorState::FIELD_ENABLED],
        ),
        UiSlotSpec::section("right_inspector", VoxelRenderSettings::SCHEMA),
        UiSlotSpec::section("right_inspector", CameraRigSettings::SCHEMA),
        UiSlotSpec::section("right_inspector", FrameMetrics::SCHEMA),
        // Explicit read-only telemetry mirror in Left panel header:
        UiSlotSpec::duplicate_fields("left_badges", &[FrameMetrics::FIELD_FPS, FrameMetrics::FIELD_SVO_NODE_COUNT]),
    ],
};

const LEVEL_EDITOR_PLAY_SCENE: UiSceneSpec = UiSceneSpec {
    scene_id: "level_editor_play",
    slots: &[
        UiSlotSpec::fields("hud_top_left", &[FrameMetrics::FIELD_FPS, FrameMetrics::FIELD_FRAME_MS]),
    ],
};

const _: () = {
    LEVEL_EDITOR_EDIT_SCENE.validate();
    LEVEL_EDITOR_PLAY_SCENE.validate();
};
```

- Adding a new field to `VoxelRenderSettings`, `CameraRigSettings`, `EditorState`, or `FrameMetrics` automatically appears in `"right_inspector"` with its `///` doc-comment tooltip — zero edits to `world.rs`.
- Attempting to place any parameter in both Left and Right panels without `duplicate_fields` fails to compile.
- **Snapshot & Telemetry Performance Rule:** Throttle `FrameMetrics` UI updates to ~4–5 Hz (`200ms` timer) and only bump `UiState` when the snapshot actually changes (`next != prev`), or keep high-frequency HUD telemetry on its own lightweight `UiState<TelemetrySnapshot>` channel separate from `UiState<InspectorSnapshot>` so Dioxus never re-renders `<select>` dropdowns or sliders at 60+ FPS.

---

### 2. Panel Responsibilities in `EDIT` Mode (`DockLayout`)

| Region | Content | Notes |
|---|---|---|
| **Top Toolbar** | `ActionButton` for `Toggle Edit / Play [Tab]`, Camera Mode quick switcher (`FreeFly`, `Orbit`, `Ortho`), `Undo [Ctrl+Z]` / `Redo [Ctrl+Y]`, `Command Palette [Ctrl+K]` | All labels, tooltips, and shortcut badges read directly from `kernel-input` `ActionMeta` + active `KeymapProfile` |
| **Left Sidebar (`Scene & World`)** | 1. **Scene Tree** (selectable entities wired to `SelectedEntities`: Main Camera, Sun Light, Voxel World, dynamic props)<br>2. **World Presets** (`Default Scene`, `Terrain`, `Flat`, `Caves`, `Empty`)<br>3. **Compact Telemetry Badges** (`FPS`, `SVO Nodes` — explicit `duplicate_fields`) | Legacy `DebugPanel` removed from `apps/level-editor` (retained only for standalone demos like `apps/svo-demo`) |
| **Right Sidebar (`Inspector`)** | Exhaustive `PropertyGrid` rendering `"right_inspector"` slot (`Voxel Render`, `Camera Rig`, `Editor State`, `Frame Metrics`) + selected entity's registered `Inspectable` components (`Transform`, `DirectionalLight`) | Zero overlap with Left sidebar; every row has tooltip + bounds clamping |
| **Bottom Dock** | Collapsible `LogConsole` (`ALL`/`INFO`/`WARN`/`ERROR` + text filter) | Unchanged from Phase 1A |
| **Bottom Footer (`HintBar`)** | Slim `24px` status/hint bar showing hovered control description + active keybinding | Guaranteed Native + Web parity |

---

### 3. `PLAY` Mode (`HudOverlayLayout` In-Game Scene)

When `EditorState::enabled == false` (toggled via `Tab` or toolbar button):
- Active `kernel-input` profile switches to `PROFILE_PLAY_FPS` (flushing held keys & `PointerCapture`).
- UI switches from `DockLayout` to `HudOverlayLayout`:
  - **`top_left`:** Compact translucent FPS / frame-time pill (`LEVEL_EDITOR_PLAY_SCENE` `"hud_top_left"` slot).
  - **`center`:** Minimal non-interactive reticle (`pointer-events: none`).
  - **`bottom_center`:** Subtle control hint pill (`[LMB] Look · [WASD] Move · [Space] Jump · [Esc] Unlock · [Tab] Edit Mode`).
  - **`modal`:** `CommandPalette` if opened via `Ctrl+K`.
- All editor sidebars and toolbars disappear, giving a clean, full-viewport in-game experience.

---

## Verification Matrix

- **L1 Automated Gates:**
  - `cargo test --workspace` (all unit & macro tests green)
  - `cargo test -p ui-shell --features native-ui` (all headless Blitz/Vello tests green)
  - `cargo check --workspace --target wasm32-unknown-unknown` (0 errors, 0 warnings)
- **L3 Live Agent Browser Test (`trunk serve` + Chromium WebGPU):**
  1. Launch in `EDIT` mode (`DockLayout`): verify Left sidebar contains only Scene Tree + World Presets + compact telemetry badges, and Right sidebar contains exhaustive `Voxel Render`, `Camera Rig`, `Editor State`, and `Frame Metrics` sections with zero duplicated editable controls.
  2. Hover toolbar buttons and `PropertyGrid` labels: assert `HintBar` updates with doc-comment descriptions and active shortcuts (`[Tab]`, `[Ctrl+K]`, etc.).
  3. Left-click viewport in `EDIT` mode: assert pointer is **not** locked and camera does **not** rotate.
  4. Right-drag viewport in `EDIT` mode: assert camera rotates smoothly and no browser context menu appears.
  5. Hold `E` in Free-Fly: assert camera flies up without toggling Edit mode.
  6. Press `Tab`: assert UI switches cleanly to `PLAY` mode (`HudOverlayLayout` with reticle + minimal HUD) and pressing `Tab` again returns to `EDIT` mode (`DockLayout`).
  7. Assert **zero** JS exceptions, WASM panics, or WebGPU validation errors in console.
- **L4 Human User Test:**
  - Hands-on review on Native (`native-ui`) and Web (`wasm32`) confirming workbench clarity, tooltip usefulness, in-game `PLAY` HUD feel, and `EDIT` vs `PLAY` camera/input ergonomics before proceeding to [Phase 2 Tasks 2.4–2.8](../../02-level-asset-editor-debugger/03-execution-tasks-and-blueprint-spec.md).
