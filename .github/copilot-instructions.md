# Repository Agent Workflow Instructions — `context-editor`

> Living playbook of high-confidence build, test, architecture, and verification rules for `mankinskin/context-editor` (Bevy 0.18 + Dioxus 0.7 + SVO/Block-DAG shared-kernel platform).

---

## 1. Build, Test & Verification Commands (L1–L4)

Follow the 4-layer verification pyramid in `plans/02-platform-evolution-and-apps/VERIFICATION-STRATEGY.md`:

- **L1 (Targeted Rust & WASM Gates — run on every code change):**
  - `cargo test -p voxel-svo --features rapier`
  - `cargo test -p voxel-render --features voxel-svo/rapier` *(note: `--features voxel-svo/rapier` is required)*
  - `cargo test -p editor-tools --features voxel-svo/rapier` *(note: `--features voxel-svo/rapier` is required)*
  - `cargo test -p kernel-input`
  - `cargo test -p kernel-introspect`
  - `cargo test -p ui-shell --features native-ui`
  - `cargo check --workspace --target wasm32-unknown-unknown`
- **L2 (Automated Browser Behavioral E2E & Visual Baselines):**
  - Behavioral E2E suite (fast mechanical regression check):
    `node apps/level-editor/e2e/verify-behavioral.mjs --url http://127.0.0.1:8090`
    *(Omit `--url` to spawn an isolated `trunk serve` automatically. Requires `apps/level-editor/e2e/node_modules` with `@playwright/test`; on WSL, prefer Linux `node` directly since `npm` on PATH may resolve to Windows `npm.cmd`. When `node_modules` is not installed locally, agents with integrated browser tools can run the same T1–T7 checks via `runPlaywrightCode`.)*
  - Visual pixel-diff baseline:
    `node apps/level-editor/e2e/verify-visual-baseline.mjs`
- **L3 (Live Agent Browser Verification):**
  - For every UI- or render-visible change, verify interactively in Chromium/Playwright: zero console errors, zero WASM panics, zero WebGPU validation errors, and visual screenshot confirmation.
- **L4 (Human Checkpoint):**
  - Pause at milestone boundaries for hands-on testing on Web (`wasm32`) and Native (`native-ui`).

---

## 2. `trunk serve` & WASM Rebuild Quirks

- `trunk serve` in `apps/level-editor/` watches files under `apps/level-editor/` (including `index.html`).
- **Important:** Edits under `crates/` do **not** always trigger an automatic rebuild in a running `trunk serve`. After editing files under `crates/`, trigger an `IN_CLOSE_WRITE` event on `apps/level-editor/src/main.rs` (e.g., read & rewrite `main.rs` unchanged) or restart `trunk serve`, and confirm the new WASM bundle finished compiling before testing in the browser.
- When launching `trunk serve` for a live check, prefer keeping it attached unless the user needs it across turns; never kill processes by name (`pkill`/`killall`) — always use specific PIDs.

---

## 3. Hard Architectural & Kernel Invariants

1. **WebGPU Storage Buffer Budget (`≤ 8` per shader stage):**
   - `crates/voxel-render/src/svo_ray_march.wgsl` `group(0)` must stay within WebGPU's guaranteed `maxStorageBuffersPerShaderStage = 8` minimum (currently 3; Task 2.7b adds 3 for TLAS = 6 total).
2. **Ray-Marching `f32` Precision (Orthographic & Distant Origins):**
   - Never evaluate analytical ray–sphere intersections from an unshifted origin (orthographic `near = -1000` causes catastrophic cancellation of `b² - c`). Always shift to `p_enter = ro + rd * t_enter` and use the perpendicular-distance discriminant `disc = r² - dot(perp, perp)`.
3. **Scroll Normalization & Camera Controls:**
   - Normalize `MouseScrollUnit::Pixel` by `/ 100.0` in `crates/kernel-input/src/lib.rs` (browsers emit `±100–120 px` per notch). Use symmetric exponential zoom (`(-scroll_y * k).exp()`).
   - Keep `camera_rig` systems taking `time: Option<Res<Time>>` where practical so minimal ECS unit-test apps without `TimePlugin` continue passing.
4. **Web Viewport Pointer Capture & Stuck-Key Prevention:**
   - `apps/level-editor/index.html` must maintain `setPointerCapture` on `#bevy-canvas`, `body[data-canvas-dragging="true"] .ui-interactive { pointer-events: none !important; }` (cleared on `setTimeout(..., 0)` after `pointerup`/`pointercancel` and `blur`), and window-level `contextmenu` suppression outside true text inputs.
   - `flush_core_on_focus_loss` in `crates/kernel-input/src/lib.rs` must reset raw `ButtonInput<KeyCode>` and `ButtonInput<MouseButton>` on `WindowFocused(false)`.
5. **Single-Owner Introspection & Compile-Time Keymaps:**
   - Every `#[derive(Inspectable)]` field requires a doc-comment tooltip and must pass `UiSceneSpec::validate()` (zero duplicated controls across panels).
   - Every keymap profile in `crates/editor-tools/src/input_actions.rs` must pass `const fn` collision checking.
6. **Hybrid Voxel Architecture (No Per-Frame Revoxelization):**
   - Static aligned terrain stays in `VoxelWorld` (evolving to World HashDAG); dynamic, rotated, sub-meter, and segmented-bone entities live as rest-pose `VoxelVolumeInstance` local volumes in the GPU TLAS with Copy-on-Write (CoW) edits, 4-frame deferred slab reclamation, and coarse greedy-merged Rapier colliders.
7. **Rust & Git Conventions:**
   - Workspace uses Rust `edition = "2021"`.
   - Prefer `rtk`-prefixed CLI commands when available.
   - Include `Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>` on commits unless asked otherwise.

---

## 4. Living Specification & Behavioral E2E Definition of Done

Every feature or bug-fix task that changes observable behavior **must**:
1. **Update `.workflow-tools/spec/`** via the `spec` CLI (`spec list`, `spec get <slug>`, `spec update <id> ...`, `spec create ...`) so the behavioral contract, code anchors, and verification commands stay accurate for future agents.
2. **Add or update a behavioral E2E test** in `apps/level-editor/e2e/` (or the relevant app's `e2e/` folder) for mechanical UI, input, camera, editing, or physics features — and run it to green before marking the task complete.
3. **Keep `plans/` status in sync** when completing a milestone or changing a task breakdown.

---

## 5. Human-Reviewed Rule Promotion Protocol

When you discover a new recurring pitfall, non-obvious build/runtime quirk, or high-confidence workflow practice during a task:
- **Do not** silently rewrite this file with speculative rules.
- Instead, at the next human checkpoint or task summary, **propose** the specific concise rule to add to `.github/copilot-instructions.md` and apply it once the user approves.
