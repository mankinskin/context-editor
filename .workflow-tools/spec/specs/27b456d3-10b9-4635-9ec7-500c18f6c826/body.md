# crates/ui-shell — Unified Functional UI Kit

## Behavioral Contract
- Provides shared Dioxus 0.7 UI components for both Native (`native-ui` Blitz/Vello) and Web (`wasm32`): `DockLayout`, `HudOverlayLayout`, `PropertyGrid`, `CommandPalette` (`Ctrl+K`), `LogConsole`, `Tooltip`, `HintBar`, `ActionButton`, `DataTable`, and `ProjectedOverlayLayer`.
- **Reactive & Polling State Bridge (`crates/ui-shell/src/bridge.rs`):**
  - `UiStateInner` tracks registered async `wakers` notified on `UiState::set` / `UiState::update`.
  - `UiStateHandle::snapshot_with_version` atomically returns `(version, snapshot)` under the same read lock, and `UiStateHandle::wait_for_change` awaits version changes without losing cross-thread wakeups.
  - `use_ui_state_reactive` drives 0 ms waker-driven Dioxus signal updates (used for same-frame projected overlays), while `use_ui_state` preserves timer-based polling for throttled HUD snapshots.
- **Interactive, Tabular & Projected Overlay Components (`crates/ui-shell/src/components/{action_button.rs,data_table.rs,projected_overlay.rs}`):**
  - `ActionButton` supports `#[props(extends = GlobalAttributes)] attributes` for forwarding `data-*` and ARIA attributes alongside integrated hover hints and shortcut badges.
  - `DataTable` renders sortable, aligned tabular views (`TableColumn`, `TableRow`, `sort_table_rows`) used by `econ-rts` (Selection Roster, Stockpiles, Contracts) and `level-editor` (`#sim-archetype-table`).
  - `ProjectedOverlayLayer` renders click-through world-to-screen HUD badges using 1-CSS-px `project_world_to_screen_px` (or grid-quantized `project_world_to_screen_quantized`) and dirty-gated updates via `badges_meaningfully_changed`. Exposes optional `projection_frame` (`data-projection-frame`) on the layer root and `data-badge-id`, `data-anchor-x`, `data-anchor-y` on every badge.
- Enforces single-owner parameter placement via `UiSceneSpec::validate()` (compile-time/startup check preventing duplicated controls across panels).
- Correctly reports `pointer_over_ui` and `keyboard_captured` so UI interactions never leak into 3D viewport controls.
- **Native Adapter & Dirty-Gated Paint (`crates/ui-shell/src/{lib.rs,native_ui.rs,perf.rs}`):**
  - `NativeUiSet::Paint` is unconditionally exported on both native and `wasm32` targets so apps can order `PostUpdate` overlay projection `.before(NativeUiSet::Paint)` cleanly across targets.
  - `launch_app` configures native `RenderPlugin` with `PowerPreference::HighPerformance` so discrete/hardware GPUs are preferred over software adapters.
  - `NativeUi` schedules dirty-gated `paint` in `PostUpdate` under `NativeUiSet::Paint`, gates `MouseMove` dirty marking on `over_panel || was_over_panel || mouse_captured` (preventing 3D viewport cursor motion from triggering full Blitz/Vello repaints), reuses a persistent `pixel_buf` swapped with the overlay `Image`, and fast-paths `alpha == 255` and `alpha == 0` during alpha un-premultiplication.
  - Opt-in native frame-time telemetry (`CONTEXT_LOG_PERF=1`) emits `PERF_TELEMETRY fps=... frame_ms=...` at 1 Hz via `perf::update_frame_metrics`.

- **Shared Build-Time Tailwind CSS (`crates/ui-shell/styles/{tailwind.css,tailwind.config.js}`):**
  - `tailwind.css` pins `@config "./tailwind.config.js";`, `@tailwind base/components/utilities;`, and `@layer components { .ui-interactive { pointer-events: auto; } }`.
  - `tailwind.config.js` scans `crates/ui-shell/src/**/*.rs`, `crates/editor-tools/src/**/*.rs`, `apps/econ-rts/{src/**/*.rs,index.html}`, and `apps/level-editor/{src/**/*.rs,index.html}`. Web hosts (`apps/econ-rts/index.html`, `apps/level-editor/index.html`) compile this local stylesheet at build time via `<link data-trunk rel="tailwind-css" href="../../crates/ui-shell/styles/tailwind.css" />` with zero external CDN runtime dependency.

## Verification
- `cargo test -p ui-shell --features native-ui`
- `cargo check -p ui-shell --target wasm32-unknown-unknown`
