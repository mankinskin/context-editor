# Task 1A.5.3 — Cross-Platform Tooltips, Hint Bar & In-Game UI Scene Primitives (`crates/ui-shell`)

> Parent: [Phase 1A.5 Index](./README.md) · Previous: [Task 1A.5.2](./02-task-1a5-2-kernel-input-and-keymaps.md) · Next: [Task 1A.5.4](./04-task-1a5-4-level-editor-workbench-and-play-hud.md)

---

## Objective

Equip `crates/ui-shell` with:
1. **Cross-platform tooltips & a slim `DockLayout` Hint Bar** (working identically on Native Blitz/Vello and Web DOM) so every button, slider, and toggle explains what it does and displays its live `kernel-input` shortcut.
2. **Standalone `FieldControl` and `ActionButton` components** so promoted parameters and actions can be placed in toolbars or in-game HUDs with the same schema metadata as `PropertyGrid`.
3. **`HudOverlayLayout` — a first-class in-game UI scene shell** so our UI system powers final in-game HUDs (hotbars, crosshairs, corner telemetry, pause/settings modals) across `apps/level-editor` (`PLAY` mode), `apps/graph-editor`, and `apps/strategy-rpg`.

---

## Target Files (`crates/ui-shell`)

| Path | Action | Responsibility |
|---|---|---|
| `crates/ui-shell/Cargo.toml` | Update | Add dependencies on `kernel-introspect` (unify schema types directly, removing duplicate `Property*` structs) and `kernel-input` (update `UiInputGate` & propose `CaptureTargetId::UI_WIDGET`) |
| `crates/ui-shell/src/bridge.rs` | Update | Mirror `set_ui_keyboard_captured` onto `document.body.dataset.uiKeyboardCaptured` on `wasm32`; track `ui_pointer_dragging` for DOM drags across panel boundaries; sync into `kernel_input::UiInputGate` |
| `crates/ui-shell/src/components/hint.rs` | Create | `HoverHint` struct (`label`, `description`, `shortcut: Option<String>`), Dioxus `use_context_provider` / `use_hover_hint()` hook, and `HintBar` footer component |
| `crates/ui-shell/src/components/action_button.rs` | Create | `ActionButton` widget binding label, tooltip, optional shortcut badge (`[Tab]`), active/disabled styling, HTML `title` attribute, and hover `HoverHint` updates |
| `crates/ui-shell/src/components/hud_layout.rs` | Create | `HudOverlayLayout` full-viewport click-through in-game UI shell with safe-area anchor slots + modal overlay |
| `crates/ui-shell/src/components/property_grid.rs` | Update | Unify directly on `kernel_introspect::{InspectorField, InspectorFieldKind, InspectorSection, InspectorValue, InspectorEdit}` (removing duplicate `Property*` types); render `IntStepper` & `Vec3` controls; extract reusable `FieldControl` component; wire `tooltip` (`title` + `HoverHint`) on label hover |
| `crates/ui-shell/src/components/command_palette.rs` | Update | Add `description: Option<String>` to `PaletteAction`; render description subline + live shortcut pill |
| `crates/ui-shell/src/components/dock.rs` | Update | Provide `HoverHint` context at root, wire DOM `onpointerdown` UI-drag tracking on interactive regions, and render slim bottom `HintBar` (`24px` height) showing hovered control description + shortcut or default idle hint |
| `crates/ui-shell/src/native_ui.css` | Update | Add matching CSS rules for `.hint-bar`, `.action-btn`, `.hud-overlay`, `.hud-anchor-*`, `.hud-modal-backdrop` so Native Blitz/Vello and Web DOM render identically |
| `crates/ui-shell/src/components.rs` & `src/lib.rs` | Update | Export `HoverHint`, `HintBar`, `ActionButton`, `FieldControl`, `HudOverlayLayout`, and re-export unified `kernel-introspect` schema types |

---

## Detailed Design

### 0. Native Blitz Pre-Flight Check (First Step of Task `1A.5.3`)
Before wiring every widget in `ui-shell`, run a minimal headless `native-ui` test verifying:
1. Whether `blitz-dom 0.2.4` + `dioxus-native-dom 0.7` dispatches `onmouseenter`/`onmouseleave` (if not, use `onmousemove`/`onpointerenter` + root container clear as the unified cross-platform hover hook inside `HoverHint`).
2. Whether `HudOverlayLayout`'s 3×3 CSS Grid (`1fr auto 1fr` × `auto 1fr auto`) lays out cleanly in Taffy/Blitz without collapsing empty cells.

### 1. Cross-Platform Tooltip & Hint Bar Architecture (`hint.rs`)

HTML `title="..."` gives native hover popups in Web browsers, **but Blitz/Vello on Native does not render OS tooltip popups**. Relying solely on `title` would leave Native builds without tooltips.

**Solution — Dual-Output Hover Hints:**
```rust
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HoverHint {
    pub label: String,
    pub description: String,
    pub shortcut: Option<String>,
}
```
- `DockLayout` (and `HudOverlayLayout`) provide a `Signal<Option<HoverHint>>` via Dioxus context.
- Every `ActionButton` and `InspectorRow` sets **both**:
  1. HTML `title: "{description} [{shortcut}]"` (instant browser popup on Web).
  2. `onmouseenter` → sets `HoverHint` signal; `onmouseleave` → clears it if matching.
- The slim bottom **`HintBar`** renders:
  - When hovering: **`Label`** — `Description text` · `[Shortcut]` pill.
  - When idle: subtle default hint (e.g., `Ctrl+K Command Palette · Tab Toggle Edit / Play`).
- Result: **100% Native + Web parity** with zero floating-popup clipping or z-index bugs.

---

### 2. `ActionButton` & Standalone `FieldControl`

#### `ActionButton` (`action_button.rs`)
```rust
#[component]
pub fn ActionButton(
    label: String,
    description: String,
    #[props(default)] shortcut: Option<String>,
    #[props(default = false)] active: bool,
    #[props(default = false)] disabled: bool,
    onclick: EventHandler<MouseEvent>,
) -> Element
```
- Automatically sets `.ui-interactive`, `title`, and `HoverHint` callbacks.
- Keeps toolbar buttons, HUD hotbar buttons, and pause-menu buttons visually and behaviorally consistent across all 3 apps.

#### `FieldControl` (`property_grid.rs`)
- Extracts the control body (`Toggle`, `Slider`, `FloatScrubber`, `Select`, `ColorSwatch`, `ReadOnlyBadge`) from `PropertyGrid` into a standalone `FieldControl` component.
- Allows a promoted field from a compile-time-validated `UiSceneSpec` (e.g., `EditorState::FIELD_ENABLED` in the top toolbar, or a future Strategy RPG speed/tax slider in an in-game HUD) to render with the exact same bounds, tooltip, and `InspectorEdit` callback as inside `PropertyGrid`.

---

### 3. `HudOverlayLayout` — In-Game UI Scene Shell (`hud_layout.rs`)

Designed so UI scenes work directly as **final in-game UIs**, not just developer workbenches:

```rust
#[component]
pub fn HudOverlayLayout(
    #[props(default)] top_left: Option<Element>,
    #[props(default)] top_center: Option<Element>,
    #[props(default)] top_right: Option<Element>,
    #[props(default)] bottom_left: Option<Element>,
    #[props(default)] bottom_center: Option<Element>,
    #[props(default)] bottom_right: Option<Element>,
    #[props(default)] center: Option<Element>,     // crosshair / reticle (pointer-events: none)
    #[props(default)] modal: Option<Element>,      // pause / settings / inventory overlay
    #[props(default = false)] show_hint_bar: bool,
) -> Element
```

#### Key In-Game Invariants
1. **Click-through by default:** The root `.hud-overlay` and all empty anchor containers use `pointer-events: none`. Only populated interactive child widgets carry `.ui-interactive` (`pointer-events: auto`), so the 3D game viewport receives 100% of clicks and mouse look without obstruction.
2. **Safe-area responsive anchors:** Uses a 3×3 CSS Grid (`1fr auto 1fr` × `auto 1fr auto`) with configurable edge padding (`12px` safe margin) so HUD elements stay anchored cleanly across `960×640`, `1280×720`, `1920×1080`, and ultrawide resizes — supported cleanly by both Taffy/Blitz (Native) and browser CSS Grid (Web).
3. **Modal input isolation:** When `modal.is_some()`, renders a dimmed `.ui-interactive` backdrop that sets `set_ui_keyboard_captured(true)` + `set_ui_pointer_over(true)` and triggers `LAYER_MODAL_UI` in `kernel-input` so gameplay keys cannot leak through a pause or settings menu.
4. **Composable with `DockLayout`:** Any app (including `apps/strategy-rpg` later) can run `HudOverlayLayout` as its primary in-game scene and toggle a live `DockLayout` debugger/editor overlay on demand using the exact same `Inspectable` schemas and `kernel-input` bindings.

---

## Verification Matrix

- **L1 Headless Native UI Tests (`cargo test -p ui-shell --features native-ui`):**
  - `HoverHint` updates `HintBar` text on hover and restores idle text on leave.
  - `PropertyGrid` & standalone `FieldControl` render tooltips and emit clamped edits.
  - `HudOverlayLayout` renders all anchor slots without overlap and **passes center-viewport hit-tests through** (`pointer_over_ui == false` at viewport center when `modal` is `None`, and `pointer_over_ui == true` when `modal` is `Some`).
- **L1 WASM Gate:** `cargo check -p ui-shell --target wasm32-unknown-unknown`.
- **L3 (Agent Browser Test):**
  - Hover toolbar buttons and `PropertyGrid` rows; verify `HintBar` shows exact doc-comment descriptions and active shortcuts.
  - Switch to `HudOverlayLayout` (`PLAY` mode); verify center-screen clicks pass through to the 3D canvas with zero layout clipping.
