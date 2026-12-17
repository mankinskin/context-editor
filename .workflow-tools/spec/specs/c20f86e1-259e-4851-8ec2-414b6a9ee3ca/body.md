# apps/level-editor — Web/Native Host, UI Bridge & Viewport Input

## Behavioral Contract
- **Dual-Scene Workbench (`apps/level-editor/src/`):**
  - `EDIT` mode renders `DockLayout` (Scene Tree, `PropertyGrid`, `LogConsole`, Toolbar, `CommandPalette`, Hint Bar).
  - `PLAY` mode (`Tab` toggle) renders `HudOverlayLayout` with FPS `PlayerPawn` control.
- **Preset 9 Live Sim Debugger (`apps/level-editor/src/{presets.rs,world/{state.rs,commands.rs,overlays.rs,ui.rs}}`):**
  - Preset 9 `"P0 Upland River Valley Sandbox"` (`paint_r0_rts_sandbox`) co-develops the live simulation debugger for `crates/sim-core` and `apps/econ-rts`, sampling `world_geo::ProceduralGeology` + `TerrainEditLog` at `0.5m` default surface voxel scale and populating `P1` valley flora, mineral outcrops, and scatter nodes.
  - Exposes transport controls (`#btn-sim-play`, `#btn-sim-step`, `#sim-tod-slider`, `#btn-sim-map-mode`), live `#sim-state-hash`, `#sim-conservation-status` mass-conservation telemetry, canonical scenario triggers (`#btn-sim-scenario-01`, `#btn-sim-scenario-02`), Sector Grid (`#btn-sim-sector-grid`), Trample Wear (`draw_sim_trample_overlay`) & Haul Route (`draw_sim_haul_routes_overlay`) 3D overlays, Test Crater (`#btn-sim-crater`) & Test Pad (`#btn-sim-flatten-pad`) debug actions via `SimCommand::ApplyTerrainEdit`, live `#sim-surface-readout`, and `#sim-archetype-table` (`DataTable` of RON archetypes with spawn control).
  - Bridges selected `SimWorld` entities into the `PropertyGrid` inspector via `sim_core::build_sim_entity_inspector_sections`.
- **Web Viewport Pointer Capture & Context Menu (`apps/level-editor/index.html`):**
  - Pointer down on `#bevy-canvas` calls `setPointerCapture` and sets `body[data-canvas-dragging="true"]`, applying `pointer-events: none !important` to `.ui-interactive` so dragging RMB onto sliders, color pickers, or dropdowns cannot steal focus or trigger the browser context menu.
  - `data-canvas-dragging` clears on `setTimeout(..., 0)` after `pointerup`/`pointercancel` and on `window` `blur`.
  - Window-level `contextmenu` is suppressed outside true editable text fields.
- **Graphics Debugger HUD & Telemetry (`apps/level-editor/src/world/`):**
  - Exposes `VoxelRenderSettings` (`debug_view_mode`, `split_screen_ratio`, `lod_enabled`, `lod_threshold`, `lod_softness`, `secondary_lod_bias`, `svo_wireframe`, `svo_wireframe_depth`, `render_scale`), `FrameMetrics` (including cached Block-DAG `dag_dedup_ratio`), and `TlasStats` in `LEVEL_EDITOR_EDIT_SCENE` with 200ms telemetry throttling.
  - Bounded `draw_svo_wireframe_overlay` renders up to 1024 occupied SVO node AABBs at `svo_wireframe_depth` around the active camera.
- **Scene Persistence Contract (`SceneManifest`, `.ctxscene`):**
  - `Save` / `Load` / `Export .ctxscene` / `Import .ctxscene` serialize/restore the full versioned `SceneManifest` via `ui_shell::file_io` (`std::fs` on Native, Blob download / `FileReader` upload on `wasm32`), with legacy `.svo` fallback. Scenes exported from `level-editor` load directly in `apps/turnbased-rpg` and `apps/econ-rts`.

## Verification
- `cargo test -p kernel-introspect -p voxel-svo -p voxel-render -p level-editor -p turnbased-rpg -p econ-rts`
- `cargo check --workspace --target wasm32-unknown-unknown`
- `cd apps/level-editor/e2e && npm run test:behavioral` (T1–T9 including Graphics Debugger HUD, Preset 9 Live Sim Debugger, & `SceneManifest` Save/Load round-trip)
- `node apps/level-editor/e2e/verify-visual-baseline.mjs`
