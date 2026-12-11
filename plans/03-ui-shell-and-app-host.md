# Phase 3: Decoupled 2D UI Shell & App Host

## Problem Today

1. `kernel/src/lib.rs` stores the app in a global `OnceLock<Arc<dyn SandboxWorld>>` and presets in a global `Mutex<Vec<...>>`.
2. `kernel/src/ui/mod.rs` hardcodes `root_app()` to a 3-column layout (`sidebar_content`, `DebugPanel`, center crosshair, `inventory_content`, `LiquidTerminal` titled `"Nexus Terminal"`).
3. `editor/debug_overlay.rs` uses ~20 module-level `static Atomic*` globals to pass values between Dioxus and Bevy, which couples `svo_ray_march.rs` directly to `debug_overlay`.
4. `build_kernel_app()` hardcodes all 29 plugins; an app cannot choose its own renderer, camera, or UI layout.

---

## Target Design for `crates/ui-shell`

### 1. App-Owned Root Component & Bevy Builder
Replace `SandboxWorld` + `launch::<W>()` with a composable builder:

```rust
pub struct AppShellConfig {
    pub title: String,
    pub initial_size: (f32, f32),
    pub canvas_selector: String, // e.g. "#bevy-canvas" on WASM
    pub native_stylesheet: Option<&'static str>,
}

pub fn launch_app(
    config: AppShellConfig,
    root_ui: fn() -> dioxus::prelude::Element,
    configure_bevy: impl FnOnce(&mut bevy::prelude::App),
)
```

- **Web (`wasm32`)**: Calls `dioxus::launch(root_ui)`, creates the Bevy `App` with `DefaultPlugins.set(canvas_window_plugin(&config))` + `sync_canvas_resolution`, invokes `configure_bevy(&mut app)`, and calls `app.run()`.
- **Native (`native-ui`)**: Creates the Bevy `App` with `DefaultPlugins.set(window_plugin(&config))` + `NativeUiPlugin::new(root_ui, config.native_stylesheet)`, invokes `configure_bevy(&mut app)`, and calls `app.run()`.
- Each app owns its entire 2D UI tree:
  - **Level Editor**: top toolbar + scene hierarchy + inspector + graphics debugger drawer.
  - **Strategy RPG**: turn order bar + unit card + action hotbar + minimap.
  - **Graphics Demo**: minimal floating stats & shader parameter HUD.
  - **3D Graph Editor**: search bar + node inspector + graph filter panel.

### 2. Typed Bidirectional UI ↔ ECS Bridge
Replace ad-hoc `static Atomic*` globals with a small, reusable channel/snapshot bridge in `ui-shell`:

- **ECS → UI (`UiState<T>`)**:
  - Backed by `Arc<RwLock<T>>` (or a versioned triple-buffer / `ArcSwap`) registered as a Bevy `Resource` and also provided to Dioxus via `use_context::<UiStateHandle<T>>()`.
  - Bevy writes snapshots at a configurable cadence (e.g., every frame or 10 Hz for stats); Dioxus subscribes via a lightweight hook `use_ecs_state::<T>()` that only re-renders when the version counter increments (instead of polling unconditionally every 500 ms).
- **UI → ECS (`UiCommandQueue<C>`)**:
  - Backed by a thread-safe `Mutex<VecDeque<C>>` (or lock-free queue) provided to Dioxus via `use_context::<UiCommandSender<C>>()` and drained by Bevy systems via `ResMut<UiCommands<C>>` (or forwarded into Bevy `EventWriter<C>` / `MessageWriter<C>`).
  - Eliminates global `PRESET_REGISTRY`, `SandboxWorld::process_event`, and `SandboxWorld::trigger_generation`.

### 3. Input Capture & Pointer Routing Polish
In `crates/ui-shell/src/native_ui.rs` (and Web CSS):
- Expose a clean Bevy resource `UiInputState { pub pointer_over_ui: bool, pub keyboard_captured: bool }`.
- Camera controllers, voxel picking, and 3D graph selection all check `!ui_input.pointer_over_ui` and `!ui_input.keyboard_captured` instead of ad-hoc event suppression.
- Support native custom CSS per app (layered on top of a minimal base reset stylesheet) so apps aren't locked into `native_ui.css`'s glassmorphism theme (e.g., pixel-art RPG UI vs. dark technical debugger UI).

### 4. Native UI Rendering Performance
Currently `NativeUi` uses `VelloCpuImageRenderer` (CPU rasterization into a full-window RGBA texture uploaded each dirty frame):
- Keep dirty-rect / dirty-flag gating so idle UI does **zero** CPU rasterization and **zero** texture upload.
- Add optional UI resolution scaling / throttled repaint rate for animated widgets.
- Keep `anyrender` abstraction intact so a GPU Vello backend can be swapped in later if native UI complexity grows.

---

## Verification

- Write a minimal smoke test app in `ui-shell/examples/minimal_cube.rs` (just a Bevy rotating cube + a Dioxus button that changes its color via `UiCommandQueue` and displays its angle via `UiState`).
- Verify `minimal_cube` works identically on Native (`cargo run --example minimal_cube --features native-ui`) and Web (`wasm32`).
- Migrate `DebugPanel` to `UiState<DebugStats>` + `UiCommandQueue<DebugCommand>`, deleting all `static Atomic*` globals in `debug_overlay.rs`.
