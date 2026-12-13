# apps/level-editor — Web/Native Host, UI Bridge & Viewport Input

## Behavioral Contract
- **Dual-Scene Workbench (`apps/level-editor/src/`):**
  - `EDIT` mode renders `DockLayout` (Scene Tree, `PropertyGrid`, `LogConsole`, Toolbar, `CommandPalette`, Hint Bar).
  - `PLAY` mode (`Tab` toggle) renders `HudOverlayLayout` with FPS `PlayerPawn` control.
- **Web Viewport Pointer Capture & Context Menu (`apps/level-editor/index.html`):**
  - Pointer down on `#bevy-canvas` calls `setPointerCapture` and sets `body[data-canvas-dragging="true"]`, which applies `pointer-events: none !important` to `.ui-interactive` so dragging RMB onto sliders (`input[type="range"]`), color pickers (`input[type="color"]`), or dropdowns (`select`) cannot steal focus or trigger the browser context menu.
  - `data-canvas-dragging` clears on `setTimeout(..., 0)` after `pointerup`/`pointercancel` and on `window` `blur`.
  - Window-level `contextmenu` is suppressed outside true editable text fields (`TEXTAREA`, `contentEditable`, text/search/url/email/password/number `<input>`).

## Verification
- `cargo check --workspace --target wasm32-unknown-unknown`
- `cd apps/level-editor/e2e && npm run test:behavioral` (EDIT↔PLAY switch, RMB drag-and-release onto slider/color/select).
