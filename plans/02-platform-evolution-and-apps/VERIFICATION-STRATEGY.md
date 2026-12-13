# Verification Strategy — Automated, Agent Browser & Human User Tests

> Part of [Plan 02 — Platform Evolution & Target Applications](./README.md).

This document defines **how** changes are verified across Phases 1–4 and **when** to run automated Rust gates, scripted visual baselines, **live agent-driven browser tests**, and **human user tests**.

---

## 1. The Four-Layer Verification Pyramid

| Layer | Mechanism | Cadence | What It Catches |
|---|---|---|---|
| **L1 — Rust, Native & WASM Gates** | `cargo test --workspace`, `cargo test -p ui-shell --features native-ui`, `cargo check -p level-editor` (native desktop parity), `cargo check --workspace --target wasm32-unknown-unknown` | Every task / commit | Logic bugs, SVO/physics/replay regressions, Blitz/Vello widget hit-testing breaks, Native vs. WASM compile drift |
| **L2 — Scripted Behavioral E2E, Visual & Perf Regression** | `apps/level-editor/e2e/verify-behavioral.mjs` (and multi-app E2E smoke tests for `graph-editor` & `strategy-rpg` starting in Task `2.7c`) + `verify-visual-baseline.mjs` (`dist/` + headless Chromium pixel-diff) + Criterion benchmarks | Every feature/UI task (`verify-behavioral.mjs`) + end of rendering milestones (`verify-visual-baseline.mjs`) | Mechanical input/camera/UI/undo/preset regressions, visual regressions across presets & debug modes, WebGPU shader errors, CPU/GPU frame-time regressions |
| **L3 — Live Agent-Driven Browser Tests** | Start `trunk serve` and interactively drive the WASM app via Playwright / browser tools (click panels, drag sliders, resize window, type commands, inspect console & screenshots) | End of every UI- or render-visible task | Broken DOM/WASM bindings, `pointer_over_ui`/`keyboard_captured` leaks into 3D canvas, layout clipping, console/WebGPU runtime errors |
| **L4 — Human User Tests** | Hands-on session by the user on **Native (`native-ui`)** and **Web (`wasm32`)** | Major milestone boundaries | Camera & movement feel, gizmo drag ergonomics, visual hierarchy/DPI readability, Native vs. Web parity, 3D graph legibility, Strategy RPG game feel & fun |

---

## 2. Milestone Verification Matrix

| Milestone / Gate | L1–L2 Automated Gates | L3 Live Agent Browser Test | L4 Human User Test |
|---|---|---|---|
| **Phase 1A.1 — `ui-shell` Core Widgets** (`DockLayout`, `PropertyGrid`, `CommandPalette`, `LogConsole`) | `cargo test -p ui-shell --features native-ui` + WASM check | **Required:** Resize dock splitters, scrub numeric sliders, open `CommandPalette` (Ctrl+K), type filter text, assert zero camera movement leak & zero console errors | **Light check:** Confirm visual density, typography, and Native vs. Web parity |
| **Phase 1A.2–1A.4 — Camera Rig, `diagram-render`, `kernel-introspect`** | Unit tests (camera projections, reflection registry round-trips, ring-buffer `tracing` capture) | **Required:** Verify X-ray 3D gizmo/diagram lines composite cleanly over SVO depth and `LogConsole` displays live entries | Deferred to Phase 1A.5 / Phase 2 checkpoints |
| **Phase 1A.5 — `#[derive(Inspectable)]` Scene Specs, `kernel-input` Keymaps, In-Game HUD & Panel Dedup** | Macro/schema + `const UiSceneSpec::validate()` tests, `const fn` keymap collision checks, `native-ui` tooltip & `HudOverlayLayout` click-through tests | **Required:** Verify zero duplicated settings between Left/Right panels, hover Hint Bar descriptions + live shortcuts, `Tab` switching between `EDIT` (`DockLayout`) and `PLAY` (`HudOverlayLayout`), `E` fly-up without conflict, and `LMB` not stealing camera in `EDIT` mode | **Required:** Confirm workbench clarity, in-game `PLAY` HUD cleanliness, tooltip usefulness, and `EDIT` vs `PLAY` control ergonomics |
| **Phase 1B — `TimelineScrubber`, `kernel-replay`, Dense Bricks** | Deterministic replay step/rewind tests + SVO brick tests | **Required:** Scrub `TimelineScrubber` forward/back and verify state updates cleanly | Covered during Phase 3 & Phase 4 M0 |
| **Phase 2.1–2.2 — Visual Defect Triage, Resize & Camera Modes** (`9d754852`, `20670af1`, `bf84b044`) | Multi-preset visual baseline diff | **Required:** Toggle Perspective/Ortho, change render scale (`0.25x`–`1.0x`), resize browser viewport, verify no distortion or WebGPU panic | **Required:** Test Free-Fly, FPS, and Orbit camera feel & mouse sensitivity |
| **Phase 2.3–2.5 — Inspector, Selection & Transform Gizmo** (`95416cf9`, `c826b457`) | Raycast picking, group-op, and undo/redo unit tests | **Required:** Pick entities & voxel regions, drag gizmo handles, edit light/transform in `PropertyGrid`, assert screenshot reflects edits | **Required:** Verify gizmo drag ergonomics, grid/angle snapping feel, and scene-tree workflow |
| **Phase 2.6–2.8 — Physics, `.svo` Blueprints & Debugger HUD** (`76f0bfec`) | Rapier chunk-collider rebuild tests + `.svo` blueprint serialize/deserialize tests | **Required:** Switch debug modes (`Lit`/`Normals`/`Depth`/`TraversalSteps`), stamp a `.svo` blueprint, run dynamic physics drop preset | **Required (Phase 2 Sign-off):** Full authoring & debugging session on Native + Web |
| **Phase 3A — 3D Graph Layout & Strict Commands** (`apps/graph-editor`) | `ContextGraphBackend` command & containment layout unit tests | **Required:** Run `insert`/`search`/`read` via `CommandPalette`, verify 3D containment pyramid updates and node inspector populates | **Required:** Inspect a real `context-stack` graph to judge 3D legibility and overlap |
| **Phase 3B — `graph-replay/v1` Playback & Diff** | `DeltaOp` apply/revert & replay determinism tests | **Required:** Load a trace, play/pause/step forward & backward via `TimelineScrubber`, verify visual diff coloring | **Required (Phase 3 Sign-off):** Step through a real `context-insert` / `split` trace to validate debugging value |
| **Phase 4 M0–M1 — Voxel Mode Switch & Personal Shooter Slice** | Ballistic trajectory, voxel crater, and view-shadow unit tests | **Required:** Switch FPS / Top-Down / RTS cameras, fire projectile at voxel cover, verify crater & view-shadow render | **Required (Critical Gate):** Evaluate controls, view-shadow tension, combat feel, and frame rate |
| **Phase 4 M2–M3 — Squad RTS & Local-Stock Economy** | Pathfinding, command queue, and local-stock flow tests | **Required:** Box-select units, issue queued move/build commands, verify flow HUD & `.svo` blueprint construction | **Required:** Evaluate RTS responsiveness, unit possession transition, and economic readability |
| **Phase 4 M4–M8 — Automation → Multi-Planet** | Determinism/replay tests, soak & perf benchmarks | **Selective:** Smoke-test HUD, strategic zoom transitions, and visual baselines per milestone | **Required at each milestone boundary:** Gameplay pacing, balance, and visual clarity at scale |

---

## 3. Standard Checklist for Live Agent Browser Tests (L3)

Whenever an L3 checkpoint is reached:
1. Build and serve the target app cleanly (`trunk serve` on its configured port).
2. Open the app in a browser at the standard viewport (`960x640` or `1280x720`) and wait for canvas readiness + initial frame settle.
3. Assert **zero** uncaught JS exceptions, WASM panics, or WebGPU validation errors in the browser console.
4. Execute the task's scripted UI interactions (clicks, drags, text input, viewport resize, hotkeys).
5. Capture a screenshot after state transitions and verify visually that the rendered 3D scene and 2D UI match expectations.
6. Stop the temporary `trunk serve` process cleanly before finishing the task.

---

*Back to [Plan 02 Master Index](./README.md)*
