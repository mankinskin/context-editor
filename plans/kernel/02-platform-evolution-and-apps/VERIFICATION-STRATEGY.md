# Verification Strategy — Automated, Agent Browser & Human User Tests

> Part of [Plan 02 — Platform Evolution & Target Applications](./README.md).
>
> **Plan 03 Precedence Notice:** The 4-layer verification methodology (`L1`–`L4`) and L3 browser checklist in this document remain active for [Plan 03 — Planetary Economic RTS](../03-planetary-economic-rts/README.md). However, the legacy `Phase 4 R0–R5` RTS milestone rows below are **superseded** by Plan 03's locked invariants in [00-architecture-and-invariants.md](../03-planetary-economic-rts/00-architecture-and-invariants.md) (specifically **Camera-Independent 3-Tier Deterministic LOD**, canonical scenarios `01`–`10` including `09_planetary_orbital_impact` and `10_frontier_valley_ecology_and_assimilation`, Earth-scale `P6` `BrickPool`/VRAM budgets, and `1M+` `P7` scale) and each active Plan 03 phase's explicit exit criteria.

This document defines **how** changes are verified across Phases 1–4 and **when** to run automated Rust gates, scripted visual baselines, **live agent-driven browser tests**, and **human user tests**.

---

## 1. The Four-Layer Verification Pyramid

| Layer | Mechanism | Cadence | What It Catches |
|---|---|---|---|
| **L1 — Rust, Native, WASM & Headless Sim Gates** | `cargo test --workspace`, `cargo test -p sim-core` (deterministic lockstep scenarios `01`–`08`, economy conservation, ballistics/interception, field monotonicity), `cargo test -p ui-shell --features native-ui`, `cargo check -p level-editor -p econ-rts`, `cargo check --workspace --target wasm32-unknown-unknown` | Every task / commit | Logic bugs, economy conservation leaks, lockstep nondeterminism, SVO/physics/ballistics regressions, Blitz/Vello hit-testing breaks, Native vs. WASM compile drift |
| **L2 — Scripted Behavioral E2E, Visual & Perf Regression** | `apps/level-editor/e2e/verify-behavioral.mjs` + `apps/econ-rts` E2E tests (and retained `turnbased-rpg` / `graph-editor` smoke tests) + `verify-visual-baseline.mjs` (`dist/` + headless Chromium pixel-diff) + Criterion / headless tick-budget benchmarks (`100` → `100k+` entities) | Every feature/UI task (`verify-behavioral.mjs`) + end of rendering/scale milestones | Mechanical input/camera/UI/undo/blueprint/order regressions, visual regressions across day/night & field heatmaps, WebGPU shader errors, CPU/GPU tick-time regressions |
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
| **Phase 4 R0 — Rebrand, Headless `sim-core`, Open World & Clock** | `turnbased-rpg` smoke test + `sim-core` deterministic lockstep hash tests + region-paged open-world & bounded-map unit tests | **Required:** Step/pause/speed simulation in `level-editor`, switch `OpenWorld` vs `BoundedMap`, scrub Day/Night + Year clock, verify free unit movement & grid-snapped placement in `econ-rts` | **Required:** Evaluate open-world camera feel, voxel scale (`0.25m–0.5m`), lighting cycle, and `level-editor` sim controls |
| **Phase 4 R1 — Unified Entity Lifecycle & Physical Economy** | Scenarios `01_bootstrap_loop` & `02_depletion_and_farming`, strict physical resource conservation & seasonal multiplier tests | **Required:** Place stockpile & structure blueprints in `econ-rts` & `level-editor`, watch workers haul physical items and build, inspect live entity stats/inventories in `PropertyGrid` | **Required (Critical Gate):** Evaluate core gather→haul→build loop readability, blueprint ergonomics, and inspector clarity |
| **Phase 4 R2 — Physical Ballistics, Looting & Win Conditions** | Scenarios `04_ballistics_and_knockback`, `05_raid_and_loot`, `06_win_conditions` (evasion, mid-flight interception, radial knockback, raid looting, all 3 victory rules) | **Required:** Trigger artillery/interception & raid scenarios in `level-editor` with ballistic arc & impulse overlays; verify win-condition banner in `econ-rts` | **Required:** Evaluate projectile/explosion physical feel, combat readability, and raid/loot loop |
| **Phase 4 R3 — Spatial Area Effects & Flow-Field Reachability** | Scenarios `03_logistics_and_reachability` & `07_day_night_fields` (field decay, wall-breach flow-field update, light mitigation at night) | **Required:** Toggle light/sound/reachability heatmaps in `level-editor`, place/destroy a wall blocking food access, assert live overlay & unit routing update | **Required:** Evaluate heatmap visual clarity, strategic zoom readability, and emitter tuning ergonomics |
| **Phase 4 R4 — Dual-Theme Portability (Medieval + Futuristic)** | Theme-pack schema validation + running scenarios `01`–`07` under both `Medieval` and `Futuristic` RON/JSON packs | **Required:** Hot-swap between `Medieval` and `Futuristic` packs in `level-editor` and launch both themes in `econ-rts` with zero console/WASM errors | **Required:** Verify both themes feel distinct while sharing identical core mechanics |
| **Phase 4 R5 — Camera-Centric LOD, GPU SIMD & Massive Scale** | Scenario `08_scale_open_world`, GPU compute readback tests, tick-budget benchmarks (`1k` → `100k+` entities), HashDAG/`BrickPool` tests | **Required:** Zoom continuously from close-up worker view to theater-scale city view in `econ-rts` & `level-editor`, inspect LOD heatmap & GPU profiler counters | **Required (Phase 4 Sign-off):** Verify smooth LOD zoom transitions, frame-rate stability at scale, and Native + Web parity |
| **Phase 3A (Deferred) — 3D Graph Layout & Strict Commands** (`apps/graph-editor`) | `ContextGraphBackend` command & containment layout unit tests | **Required:** Run `insert`/`search`/`read` via `CommandPalette`, verify 3D containment pyramid updates and node inspector populates | **Required:** Inspect a real `context-stack` graph to judge 3D legibility and overlap |
| **Phase 3B (Deferred) — `graph-replay/v1` Playback & Diff** | `DeltaOp` apply/revert & replay determinism tests | **Required:** Load a trace, play/pause/step forward & backward via `TimelineScrubber`, verify visual diff coloring | **Required (Phase 3 Sign-off):** Step through a real `context-insert` / `split` trace to validate debugging value |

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
