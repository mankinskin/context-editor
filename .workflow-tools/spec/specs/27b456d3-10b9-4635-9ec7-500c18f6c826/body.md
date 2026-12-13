# crates/ui-shell — Unified Functional UI Kit

## Behavioral Contract
- Provides shared Dioxus 0.7 UI components for both Native (`native-ui` Blitz/Vello) and Web (`wasm32`): `DockLayout`, `HudOverlayLayout`, `PropertyGrid`, `CommandPalette` (`Ctrl+K`), `LogConsole`, `Tooltip`, and `HintBar`.
- Enforces single-owner parameter placement via `UiSceneSpec::validate()` (compile-time/startup check preventing duplicated controls across panels).
- Correctly reports `pointer_over_ui` and `keyboard_captured` so UI interactions never leak into 3D viewport controls.

## Verification
- `cargo test -p ui-shell --features native-ui`
- `cargo check -p ui-shell --target wasm32-unknown-unknown`
