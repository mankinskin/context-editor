# crates/ui-shell — Unified Functional UI Kit

## Behavioral Contract
- Provides shared Dioxus 0.7 UI components for both Native (`native-ui` Blitz/Vello) and Web (`wasm32`): `DockLayout`, `HudOverlayLayout`, `PropertyGrid`, `CommandPalette` (`Ctrl+K`), `LogConsole`, `Tooltip`, `HintBar`, `DataTable`, and `ProjectedOverlayLayer`.
- **Tabular & Projected Overlay Components (`crates/ui-shell/src/components/{data_table.rs,projected_overlay.rs}`):**
  - `DataTable` renders sortable, aligned tabular views (`TableColumn`, `TableRow`, `sort_table_rows`) used by `econ-rts` (Selection Roster, Stockpiles, Contracts) and `level-editor` (`#sim-archetype-table`).
  - `ProjectedOverlayLayer` renders world-to-screen HUD badges using `project_world_to_screen_quantized` and dirty-gated updates via `badges_meaningfully_changed` to avoid unnecessary Blitz/Vello repaints on sub-pixel camera jitter.
- Enforces single-owner parameter placement via `UiSceneSpec::validate()` (compile-time/startup check preventing duplicated controls across panels).
- Correctly reports `pointer_over_ui` and `keyboard_captured` so UI interactions never leak into 3D viewport controls.
- **Native Adapter & Dirty-Gated Paint (`crates/ui-shell/src/{lib.rs,native_ui.rs,perf.rs}`):**
  - `launch_app` configures native `RenderPlugin` with `PowerPreference::HighPerformance` so discrete/hardware GPUs are preferred over software adapters.
  - `NativeUi` gates `MouseMove` dirty marking on `over_panel || was_over_panel || mouse_captured` (preventing 3D viewport cursor motion from triggering full Blitz/Vello repaints), reuses a persistent `pixel_buf` swapped with the overlay `Image`, and fast-paths `alpha == 255` and `alpha == 0` during alpha un-premultiplication.
  - Opt-in native frame-time telemetry (`CONTEXT_LOG_PERF=1`) emits `PERF_TELEMETRY fps=... frame_ms=...` at 1 Hz via `perf::update_frame_metrics`.

## Verification
- `cargo test -p ui-shell --features native-ui`
- `cargo check -p ui-shell --target wasm32-unknown-unknown`
