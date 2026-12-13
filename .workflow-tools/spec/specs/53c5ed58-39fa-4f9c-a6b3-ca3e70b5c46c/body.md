# crates/kernel-input — Layered Keymaps, Scroll Normalization & Focus Flush

## Behavioral Contract
- Compile-time `const fn` collision-checked layered keymap profiles (`crates/editor-tools/src/input_actions.rs` defines `LAYER_EDIT_FREEFLY`, `LAYER_EDIT_ORBIT`, `LAYER_PLAY_FPS`, etc.).
- `normalized_wheel_y` (`crates/kernel-input/src/lib.rs`) converts browser `MouseScrollUnit::Pixel` by `/ 100.0` so web and native scroll-wheel zoom match.
- `flush_core_on_focus_loss` resets both logical action states AND raw `ButtonInput<KeyCode>` / `ButtonInput<MouseButton>` on `WindowFocused(false)` so held keys never stick after focus loss.

## Verification
- `cargo test -p kernel-input`
- `cd apps/level-editor/e2e && npm run test:behavioral` (scroll zoom symmetry & focus-loss/RMB-drag key release).
