# apps/level-editor — Web/Native Host, UI Bridge & Viewport Input

## Behavioral Contract
- **Dual-Scene Workbench (`apps/level-editor/src/`):**
  - `EDIT` mode renders `DockLayout` (Scene Tree, `PropertyGrid`, `LogConsole`, Toolbar, `CommandPalette`, Hint Bar).
  - `PLAY` mode (`Tab` toggle) renders `HudOverlayLayout` with FPS `PlayerPawn` control.
- **Web Viewport Pointer Capture & Context Menu (`apps/level-editor/index.html`):**
  - Pointer down on `#bevy-canvas` calls `setPointerCapture` and sets `body[data-canvas-dragging="true"]`, which applies `pointer-events: none !important` to `.ui-interactive` so dragging RMB onto sliders (`input[type="range"]`), color pickers (`input[type="color"]`), or dropdowns (`select`) cannot steal focus or trigger the browser context menu.
  - `data-canvas-dragging` clears on `setTimeout(..., 0)` after `pointerup`/`pointercancel` and on `window` `blur`.
  - Window-level `contextmenu` is suppressed outside true editable text fields (`TEXTAREA`, `contentEditable`, text/search/url/email/password/number `<input>`).

- **Graphics Debugger HUD & Telemetry (`apps/level-editor/src/world/`):**
  - Exposes `VoxelRenderSettings` (`debug_view_mode`, `split_screen_ratio`, `lod_enabled`, `lod_threshold`, `lod_softness`, `secondary_lod_bias`, `svo_wireframe`, `svo_wireframe_depth`, `render_scale`), `FrameMetrics` (including cached Block-DAG `dag_dedup_ratio`), and `TlasStats` (`instance_count`, `unique_assets`, `pool_nodes_used`, `pool_high_water`, `tlas_node_count`, `tlas_build_us`) in `LEVEL_EDITOR_EDIT_SCENE` with 200ms telemetry throttling.
  - Bounded `draw_svo_wireframe_overlay` renders up to 1024 occupied SVO node AABBs at `svo_wireframe_depth` around the active camera.
- **Scene Persistence Contract (`SceneManifest`, `.ctxscene`):**
  - `Save` / `Load` / `Export .ctxscene` / `Import .ctxscene` serialize/restore the full versioned `SceneManifest` (world SVO, deduplicated `AssetBlueprint` table, `VoxelVolumeInstance` transforms + `ChildOf` socket links, lights, camera bookmarks, `PlayerPawn` spawn) via `ui_shell::file_io` (`std::fs` on Native, Blob download / `FileReader` upload on `wasm32`), with legacy `.svo` fallback. Scenes exported from `level-editor` load directly in `apps/strategy-rpg`.

## Verification
- `cargo test -p kernel-introspect -p voxel-svo -p voxel-render -p level-editor -p strategy-rpg`
- `cargo check --workspace --target wasm32-unknown-unknown`
- `cd apps/level-editor/e2e && npm run test:behavioral` (T1–T9 including Graphics Debugger HUD & `SceneManifest` Save/Load round-trip)
- `node apps/level-editor/e2e/verify-visual-baseline.mjs` (multi-scenario visual baselines: `sandbox-default-scene`, `calibration-grid`, `dynamic-entities`, `physics-drop`, `debug-normals`, `debug-lod`).
