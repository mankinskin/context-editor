# Task 1A.5.2 — Dedicated `crates/kernel-input/` Layered Keymaps, `PointerCapture` & Cross-Platform Input

> Parent: [Phase 1A.5 Index](./README.md) · Previous: [Task 1A.5.1](./01-task-1a5-1-inspectable-and-ui-scenes.md) · Next: [Task 1A.5.3](./03-task-1a5-3-tooltips-and-in-game-hud.md)

---

## Objective

Create a standalone **`crates/kernel-input/`** workspace crate that owns all action bindings, layered compile-time-verified keymaps, pointer-drag capture, focus-loss flushing, cross-platform pointer lock, normalized analog axes, and `FixedUpdate`-safe edge latching. Migrate `crates/editor-tools` (`character.rs`, `camera_rig.rs`, `core.rs`) off raw `KeyCode`/`MouseButton` polling so the `E` conflict and `LMB` camera-hijack bugs are permanently eliminated across all apps.

---

## Crate & File Layout

| Path | Action | Responsibility |
|---|---|---|
| `Cargo.toml` | Update | Add `crates/kernel-input` to workspace members |
| `crates/kernel-input/Cargo.toml` | Create | **Strictly standalone (zero `ui-shell` / `kernel-introspect` deps):** depends only on minimal `bevy` (input, window, ecs) + `web-sys` on `wasm32` |
| `crates/kernel-input/src/lib.rs` | Create | `KernelInputCorePlugin` (idempotent non-generic shared resources so apps without a custom `AppAction` never panic), `KernelInputPlugin<A>`, `AppAction` projection trait (`GlobalAction`, `CameraAction`), `InputSet` schedule sets in `PreUpdate` & `FixedPostUpdate`, re-exports |
| `crates/kernel-input/src/chord.rs` | Create | `const`-comparable `#[repr(u16)] Key` & `#[repr(u8)] MouseBtn` (with runtime `From` conversions to Bevy `KeyCode`/`MouseButton`), `InputCode::const_eq`, `Modifiers` bitmask, `ModifierMatch` (`Exact`, `AllowShift`), `KeyChord` + human-readable badge formatting (e.g. `"Ctrl+K"`, `"Tab"`) |
| `crates/kernel-input/src/keymap.rs` | Create | `GlobalAction`, `CameraAction`, `ActionMeta`, `TriggerKind`, `KeyBinding<A>`, `KeymapLayer<A>`, `KeymapProfile<A>`, `const fn validate_profile`, `KeymapConflict`, and fallible runtime override merging |
| `crates/kernel-input/src/state.rs` | Create | `ActionState<A>` (dual `Update` + `FixedUpdate` edge buffers), mirrored `ActionState<CameraAction>` / `ActionState<GlobalAction>`, `AxisState` (`move_2d`, `vertical`, `look_delta`, `zoom_delta`), `ActiveProfile<A>` |
| `crates/kernel-input/src/capture.rs` | Create | `UiInputGate` (`pointer_over_ui`, `pointer_dragging_ui`, `keyboard_captured` — written by `ui-shell`), open `CaptureTargetId(&'static str)`, `const CaptureChain` (`validate()`), claim-and-resolve `PointerCaptureState`, and focus-loss / profile-switch flush system |
| `crates/kernel-input/src/pointer_lock.rs` | Create | `PointerLockController` (Native `CursorOptions` + defensive `wasm32` `web_sys` wrapper handling browser user-gesture rejections cleanly) |
| `crates/editor-tools/src/input_actions.rs` | Create | `EditorToolAction`, `LevelEditorAction` (`Global \| Camera \| Editor`), `LEVEL_EDITOR_CAPTURE_CHAIN`, `const` layers (`LAYER_GLOBAL`, `LAYER_PLAY_FPS`, `LAYER_EDIT_FREEFLY`, `LAYER_EDIT_ORBIT`, `LAYER_MODAL_UI`) + `const _: () = ...validate();` |
| `crates/editor-tools/src/{character,camera_rig,core}.rs` | Update | Register `KernelInputCorePlugin` idempotently; read shared `ActionState<CameraAction>`, `AxisState`, `PointerCaptureState` (`CaptureTargetId::CAMERA_RIG`), and `PointerLockController` — zero app-specific action coupling |
| `apps/level-editor/index.html` | Update | Prevent browser `contextmenu` on `#bevy-canvas`; `preventDefault()` on `Tab`/`Ctrl+K`/`Space` only when `document.body.dataset.uiKeyboardCaptured !== "true"` and `document.activeElement` is not an `input`/`textarea`/`select` |

---

## Detailed Design

### 1. `KeyChord`, `Modifiers` & `ModifierMatch` (`chord.rs`)

Because stable Rust `edition = "2021"` does not allow calling non-`const` `PartialEq::eq` on `bevy::input::keyboard::KeyCode` (which also contains non-primitive variants like `Unidentified(NativeKeyCode)`) or on generic `A: Eq`, `chord.rs` defines lightweight `#[repr(u16)]` `Key` and `#[repr(u8)]` `MouseBtn` enums with runtime `From` conversions to Bevy's `KeyCode` / `MouseButton`:

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum Key {
    KeyA, KeyB, /* ... */ KeyZ,
    Digit0, Digit1, /* ... */ Digit9,
    Tab, Space, Escape, Enter, BracketLeft, BracketRight,
    ArrowUp, ArrowDown, ArrowLeft, ArrowRight,
    ShiftLeft, ShiftRight, ControlLeft, ControlRight, AltLeft, AltRight,
    F1, /* ... */ F12,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum MouseBtn { Left, Right, Middle }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InputCode {
    Key(Key),
    Mouse(MouseBtn),
    ScrollUp,
    ScrollDown,
}

impl InputCode {
    pub const fn const_eq(self, other: Self) -> bool { /* repr tag + value match */ }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(pub u8);
impl Modifiers {
    pub const NONE:  Self = Self(0);
    pub const CTRL:  Self = Self(1 << 0);
    pub const SHIFT: Self = Self(1 << 1);
    pub const ALT:   Self = Self(1 << 2);
    pub const META:  Self = Self(1 << 3);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModifierMatch {
    /// Exact bitmask match (e.g., `Ctrl+Z`, `Tab`). Consumes `InputCode` for the frame
    /// so `Ctrl+S` never also fires bare `S`.
    Exact,
    /// Matches with `mods` OR `mods | SHIFT` (e.g., `WASD` movement while holding `Shift`
    /// to sprint). Still rejects `Ctrl+W` / `Alt+W`.
    AllowShift,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChord {
    pub input: InputCode,
    pub mods: Modifiers,
    pub match_mode: ModifierMatch,
}
```

#### Precedence & Collision Rules in `const fn validate_profile`
Two bindings `a` and `b` **collide** if `a.chord.input.const_eq(b.chord.input)` and their accepted modifier sets intersect (checked unconditionally without requiring `const` equality on generic `A`):
- `Exact(m1)` vs `Exact(m2)` → collides iff `m1.0 == m2.0`.
- `AllowShift(m1)` vs `Exact(m2)` → collides iff `m2.0 == m1.0 || m2.0 == (m1.0 | Modifiers::SHIFT.0)`.
- `AllowShift(m1)` vs `AllowShift(m2)` → collides iff `(m1.0 & !Modifiers::SHIFT.0) == (m2.0 & !Modifiers::SHIFT.0)`.

Within a single `KeymapLayer<A>`, **any duplicate/overlapping chord is a compile-time error**.
Across stacked layers in a `KeymapProfile<A>` (ordered lowest → highest priority), a collision is a compile-time error **unless** the higher-priority binding explicitly sets `override_lower: true`.

At runtime, evaluation runs in two passes per frame:
1. **Pass 1 (`Exact` chords, highest layer → lowest):** If an `Exact` chord matches, trigger its action and mark its `InputCode` as consumed for this frame.
2. **Pass 2 (`AllowShift` holds, highest layer → lowest):** Evaluate only unconsumed `InputCode`s, so `Ctrl+S` never leaks into `MoveBackward`, while `Shift+W` triggers both `Sprint` and `MoveForward`.

---

### 2. Open `CaptureTargetId` & `const CaptureChain` Claim-and-Resolve (`capture.rs`)

Instead of a closed kernel enum (which would couple `kernel-input` to Level Editor concepts like gizmos or voxel brushes), pointer capture is **open and app-configurable**:

```rust
/// Open identifier for any pointer-capture consumer.
/// Kernel defines only universal targets; downstream apps define their own!
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CaptureTargetId(pub &'static str);

impl CaptureTargetId {
    pub const UI_WIDGET: Self = Self("kernel.ui_widget");
    pub const CAMERA_RIG: Self = Self("kernel.camera_rig");
}

/// Ordered priority chain (index 0 = highest priority), validated at compile time.
#[derive(Clone, Copy, Debug)]
pub struct CaptureChain(pub &'static [CaptureTargetId]);

impl CaptureChain {
    pub const fn validate(&self) {
        // Compile-time panic if any CaptureTargetId appears twice in the chain.
    }
}

#[derive(Resource, Default, Debug)]
pub struct PointerCaptureState {
    pub owner: Option<CaptureTargetId>,
    pub button: Option<MouseButton>,
    proposals: Vec<(CaptureTargetId, MouseButton)>,
}
```

#### Claim-and-Resolve Lifecycle (Zero Cross-App Coupling & Web DOM Parity)
1. **`InputSet::ProposeCapture` (`PreUpdate`):** On `pointerdown` while `owner.is_none()` (or while `UiInputGate::pointer_dragging_ui` is `true`), any subsystem whose hit-test / mode precondition succeeds calls `capture.propose(MY_TARGET_ID, button)`:
   - `ui-shell` only ever proposes `CaptureTargetId::UI_WIDGET`. **Web (`wasm32`) nuance:** because the Dioxus `#main` overlay sits above `#bevy-canvas`, DOM clicks on a slider/panel never reach `#bevy-canvas`'s `pointerdown`. `ui-shell` therefore sets `pointer_dragging_ui = true` on DOM `onpointerdown` over `.ui-interactive` and clears it on `window` `pointerup`/`pointercancel`, proposing `CaptureTargetId::UI_WIDGET` throughout the drag even if the pointer leaves the panel onto the canvas.
   - `camera_rig` only ever proposes `CaptureTargetId::CAMERA_RIG`.
   - `apps/level-editor` proposes `GIZMO_HANDLE` / `VOXEL_TOOL`; `apps/graph-editor` proposes `GRAPH_NODE_DRAG` / `GRAPH_LASSO`; `apps/strategy-rpg` proposes `MINIMAP` / `BLUEPRINT_PLACE` / `RTS_BOX_SELECT` / `WORLD_INTERACT`.
2. **`InputSet::ResolveCapture` (`PreUpdate`):** `kernel-input` looks up each proposal in the app's active `CaptureChain` (which can also switch per mode, e.g., `STRATEGY_RPG_FPS_CHAIN` vs. `STRATEGY_RPG_RTS_CHAIN`) and locks `owner = Some(winner)` to the earliest target in the chain.
3. **While held:** Only the subsystem matching `owner == Some(MY_TARGET_ID)` processes pointer motion/drag deltas — dragging a UI slider off-panel never leaks into the 3D viewport, and dragging a gizmo, graph node, RTS selection box, or RMB-orbit across a sidebar never stalls.
4. **Release:** When the captured `button` is released (and `!pointer_dragging_ui` for `UI_WIDGET`), `Esc` is pressed, or `WindowFocused(false)` fires, `owner` resets to `None`.

---

### 2b. Composable `AppAction` Sub-Domains (Reusable Shared Systems Across All Apps)

To keep shared crates (`camera_rig`, `character_controller`, `ui-shell`) decoupled from app-specific enums while still checking collisions across the **entire** app in one `const` pass:

```rust
/// Reusable shared action sub-domains provided by `kernel-input`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GlobalAction { OpenCommandPalette, Undo, Redo, ToggleMode, CloseModal, ConfirmModal }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CameraAction {
    MoveForward, MoveBackward, MoveLeft, MoveRight, FlyUp, FlyDown, Sprint, Jump,
    LookHold, LookLock, OrbitHold, PanHold, ZoomIn, ZoomOut, FocusSelection,
}

/// Human-readable metadata for any action (single source of truth for `ActionButton`, `HintBar`, and `CommandPalette`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionMeta {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

/// Implemented by every app's unified action enum (`LevelEditorAction`, `GraphEditorAction`, `StrategyRpgAction`).
pub trait AppAction: Copy + Eq + std::hash::Hash + Send + Sync + 'static {
    fn meta(self) -> ActionMeta;
    fn as_global(self) -> Option<GlobalAction>;
    fn as_camera(self) -> Option<CameraAction>;
}
```

- `KeymapProfile::shortcut_label(&self, action: A) -> Option<String>` (and `ResolvedProfile::shortcut_label`) formats the highest-priority active binding for `action` (e.g. `"Ctrl+K"`, `"Tab"`), so every `ActionButton`, `HintBar`, and `CommandPalette` item across all apps reads its label, tooltip, and live shortcut from one single source of truth.
- Each app embeds `GlobalAction` and `CameraAction` alongside its own domain actions (e.g. `LevelEditorAction::Editor(EditorToolAction)`, `GraphEditorAction::Graph(GraphAction)`, `StrategyRpgAction::Combat(CombatAction)` + `Rts(RtsAction)`).
- `const _: () = PROFILE.validate();` validates the **entire app's unified enum** in one pass — catching collisions between camera keys and gameplay/graph keys at compile time.
- `KernelInputPlugin<A>` automatically mirrors `GlobalAction` and `CameraAction` states into `Res<ActionState<GlobalAction>>`, `Res<ActionState<CameraAction>>`, and `Res<AxisState>` every `PreUpdate`, so `camera_rig` and `character_controller` work identically in all three apps with zero app-specific generics.

#### Multi-App Configuration Matrix

| Target App | Unified `AppAction` Enum | `const` Validated Profiles | App-Defined `const CaptureChain` |
|---|---|---|---|
| **`apps/level-editor`** | `LevelEditorAction` (`Global \| Camera \| Editor`) | `PLAY_FPS`, `EDIT_FREEFLY`, `EDIT_ORBIT`, `EDIT_ORTHO`, `MODAL_UI` | `[UI_WIDGET, GIZMO_HANDLE, VOXEL_TOOL, CAMERA_RIG]` |
| **`apps/graph-editor`** | `GraphEditorAction` (`Global \| Camera \| Graph`) | `GRAPH_ORBIT`, `GRAPH_ORTHO`, `REPLAY_PLAYBACK`, `MODAL_UI` | `[UI_WIDGET, GRAPH_NODE_DRAG, GRAPH_LASSO, CAMERA_RIG]` |
| **`apps/strategy-rpg`** | `StrategyRpgAction` (`Global \| Camera \| Combat \| Rts`) | `FPS_SHOOTER`, `TOPDOWN_STEALTH`, `RTS_STRATEGIC`, `BUILD_MODE`, `MODAL_UI` | `[UI_WIDGET, MINIMAP, BLUEPRINT_PLACE, RTS_BOX_SELECT, WORLD_INTERACT, CAMERA_RIG]` |

---

### 3. Focus-Loss & Profile-Switch Flushing (`capture.rs`, `state.rs`)

A `PreUpdate` flush system monitors:
- `WindowFocused` events with `focused == false`
- `ActiveProfile<A>` changes (`EDIT ↔ PLAY`, `FreeFly ↔ OrbitFocus ↔ Orthographic`, modal open/close)
- Pointer-lock external exit (browser `Esc`)

On any trigger:
- `ActionState<A>::clear_all()` resets `pressed`, `just_pressed_frame`, and `just_pressed_fixed`.
- `AxisState::reset()` zeroes `move_2d`, `vertical`, `look_delta`, `zoom_delta`.
- `PointerCaptureState` resets to `PointerCapture::None`.

---

### 4. Analog `AxisState` & `FixedUpdate`-Safe Latching (`state.rs`)

```rust
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct AxisState {
    /// Normalized WASD / Arrow movement in camera/character XZ plane.
    pub move_2d: Vec2,
    /// Vertical fly axis (`+1.0` FlyUp, `-1.0` FlyDown).
    pub vertical: f32,
    /// Pointer look delta in pixels for the current frame (only when `CameraLook` or pointer-locked).
    pub look_delta: Vec2,
    /// Scroll wheel zoom delta (only when `!ui_gate.pointer_over_ui && capture.owner != Some(CaptureTargetId::UI_WIDGET)`).
    pub zoom_delta: f32,
}
```

- Scroll-wheel bindings (`InputCode::ScrollUp` / `InputCode::ScrollDown`) and `AxisState::zoom_delta` are both gated on `!ui_gate.pointer_over_ui && capture.owner != Some(CaptureTargetId::UI_WIDGET)` so scrolling inside a `DockLayout` sidebar or `LogConsole` never zooms the 3D camera.

- `ActionState<A>` maintains two edge sets:
  - `just_pressed(action)` / `just_released(action)` — cleared every render frame (`PreUpdate`).
  - `just_pressed_fixed(action)` — latched in `PreUpdate` and cleared in `FixedPostUpdate`, ensuring `FixedUpdate` gameplay/physics systems (Jump, Fire, RTS commands) see every tap exactly once regardless of render FPS.

---

### 5. Unified Cross-Platform `PointerLockController` (`pointer_lock.rs`)

- **Native:** Mutates `CursorOptions::grab_mode` (`CursorGrabMode::Locked` vs `CursorGrabMode::None`) and `CursorOptions::visible`.
- **WASM (`wasm32`):** Calls `canvas.request_pointer_lock()` / `document.exit_pointer_lock()` defensively, handling missing elements or browser user-gesture rejection/cooldown without panicking, and always reading `document.pointer_lock_element().is_some()` as ground truth.
- **Policy:** Only `PLAY` mode (`PROFILE_PLAY_FPS`) requests pointer lock on `LMB` viewport click; `EDIT` profiles **never** request pointer lock.
- **Web keyboard guard bridge:** `ui-shell`'s `set_ui_keyboard_captured(bool)` mirrors its state onto `document.body.dataset.uiKeyboardCaptured = "true" | "false"` on `wasm32`, so `apps/level-editor/index.html` can safely gate `preventDefault()` on `Tab` / `Ctrl+K` / `Space` without needing direct JS access to Rust's `AtomicBool` (and also skips `preventDefault()` whenever `document.activeElement` is an `input`, `textarea`, or `select`).

---

### 6. `EditorAction` Layers & Compile-Time Verified Profiles (`crates/editor-tools/src/input_actions.rs`)

| Layer | Bindings (Chord → Action) |
|---|---|
| `LAYER_GLOBAL` | `Ctrl+K` → `OpenCommandPalette`, `Ctrl+Z` → `Undo`, `Ctrl+Y` → `Redo`, `Tab` → `ToggleEditMode` |
| `LAYER_PLAY_FPS` | `W/A/S/D` (`AllowShift`) → Move, `ShiftLeft` → `Sprint`, `Space` → `Jump`, `LMB` → `CameraLookLock`, `Esc` → `ReleasePointerLock` |
| `LAYER_EDIT_FREEFLY` | `W/A/S/D` (`AllowShift`) → Move, `Q`/`E` (`AllowShift`) → `FlyDown`/`FlyUp`, `ShiftLeft` → `Sprint`, `RMB` → `CameraLookHold`, `LMB` → `PrimaryToolOrGizmo`, `1`/`2` → `ToolPaint`/`ToolCarve`, `[`/`]` → `BrushSmaller`/`BrushLarger`, `G`/`R`/`S` → `GizmoTranslate`/`GizmoRotate`/`GizmoScale` |
| `LAYER_EDIT_ORBIT` | `RMB` → `CameraOrbitHold`, `MMB` → `CameraPanHold`, `ScrollUp`/`ScrollDown` → `CameraZoomIn`/`CameraZoomOut`, `LMB` → `PrimaryToolOrGizmo`, `F` → `FocusSelection` |
| `LAYER_MODAL_UI` | `Esc` (`override_lower: true`) → `CloseModal`, `Enter` → `ConfirmModal` |

Verified at compile time:
```rust
const _: () = {
    PROFILE_PLAY_FPS.validate();
    PROFILE_EDIT_FREEFLY.validate();
    PROFILE_EDIT_ORBIT.validate();
    PROFILE_EDIT_ORTHO.validate();
    PROFILE_MODAL_UI.validate();
};
```

---

### 7. Fallible Runtime Rebinding (Future-Proofing)

```rust
pub struct KeymapOverrides {
    pub bindings: Vec<(&'static str, KeyChord)>, // (action_id, custom_chord)
}

pub fn apply_overrides<A: Copy + Eq>(
    base: &KeymapProfile<A>,
    overrides: &KeymapOverrides,
) -> Result<ResolvedProfile<A>, KeymapConflict>
```
- Uses the exact same collision logic as `const fn validate_profile`.
- Never calls `unwrap()` — on conflict or unknown `action_id`, logs `tracing::warn!` and preserves the safe compile-time default.

---

### 8. Bevy Schedule Ordering

```text
PreUpdate:
  1. sync_ui_input_state                   (ui-shell)
  2. flush_on_focus_loss_or_profile_change (kernel-input)
  3. InputSet::ProposeCapture              (ui-shell, camera_rig, + app-specific tools/gizmos/RTS)
  4. InputSet::ResolveCapture              (kernel-input — picks highest-priority target in CaptureChain)
  5. evaluate_keymap_profile               (kernel-input — populates ActionState<A>, mirrored CameraAction/GlobalAction, AxisState)
  6. sync_pointer_lock                     (kernel-input)

Update / FixedUpdate:
  - Shared camera_rig / character_controller read ActionState<CameraAction>, AxisState, PointerCaptureState (CAMERA_RIG).
  - App systems read ActionState<AppAction> and their own CaptureTargetId constants.

FixedPostUpdate:
  - clear_fixed_input_latches              (kernel-input)
```

---

## Verification Matrix

- **L1 Unit Tests (`crates/kernel-input` & `crates/editor-tools`):**
  - Compile-time `const _: () = PROFILE.validate();` for all 5 editor profiles.
  - Collision rejection tests: same-layer duplicate, cross-layer duplicate without `override_lower`, and `AllowShift` vs `Exact` overlap.
  - Runtime precedence test: `Ctrl+S` triggers `Save` (or suppresses `S`) without setting `MoveBackward`; `Shift+W` sets both `Sprint` and `MoveForward`.
  - `PointerCapture` test: `UiWidget` drag stays captured even if `pointer_over_ui` turns `false` mid-drag; `CameraLook` stays captured across hover changes until `pointerup`.
  - Focus-loss flush test: `WindowFocused(false)` clears held actions, axes, and pointer capture.
  - `FixedUpdate` latch test: press latched in `PreUpdate` survives until `FixedPostUpdate`.
  - Runtime override test: colliding override returns `Err(KeymapConflict)` without panicking.
- **L3 (Agent Browser Test):**
  - `Tab` switches `EDIT`/`PLAY` without shifting DOM focus.
  - `E` flies up in Free-Fly without toggling Edit mode.
  - `RMB` drag rotates camera in `EDIT` mode with no browser context menu.
  - `LMB` in `EDIT` mode does not lock pointer or rotate camera.
  - Dragging a `PropertyGrid` slider off-panel does not move the camera.
