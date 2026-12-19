# 02 — Cross-Driver Scenario Contract & DAG Runner

> **Status: Gate A Scope Approved (`2026-12-18`) — Partially Landed (`IT-2`/`IT-4`/`IT-4b` live & `QA_VERIFIED`; Performance Thresholds Pending per `G-A5`)**
> Part of the [Interaction Testing Track](./README.md). Defines the shared scenario schema, worked E2E flows across all 5 apps, build caching, isolation proofs, DAG execution, and proposed performance/reliability criteria.

---

## 1. Cross-Driver Scenario Contract

One typed/declarative Rust scenario contract drives **In-Process Rust (`cargo test`)**, **Browser Playwright (`?e2e=1`)**, and **`tools/context-test-mcp`** (Native BRP Adapter, narrow loopback/stdio fallback, and In-Process/CLI backends) with identical semantics:

| Field | Contract Specification |
|---|---|
| **`id` & `app`** | Stable scenario ID (e.g. `econ-rts/worker-harvest`, `econ_rts.pointer_orders_cap5`) + target app + required driver capabilities (`in_process`, `web_dom`, `webgpu_visual`, `native_ui`) |
| **`fixture`** | Named production factory or preset (`sandbox_valley_6units`, `level_editor.dynamic_entities`, etc.) + fixed seed + explicit viewport & `scale_factor` (DPR) + independent authored visibility/target expectations. **No shadow world builders.** |
| **`aliases`** | Stable semantic aliases (`worker_0..worker_5`, `worker_1`, `deposit_1`, `tree_near`, `hill_occluder`, `hud_build_drawer`) bound at fixture load to live runtime IDs (`SimEntityId { index, generation }` or Bevy `Entity`), proving generation-safe targeting |
| **`interaction_level`** | Explicit [3-level interaction fidelity](./01-driver-architecture-and-boundaries.md#22-explicit-3-level-interaction-fidelity-contract) per step: **`physical_input`** (explicit viewport `(x, y)`), **`semantic_input`** (resolves alias viewport coordinate via camera projection and injects real pointer move + mouse button messages through normal Bevy systems — **never** mutating selection resources directly), or **`domain_command`** (explicit opt-in direct command enqueue for isolated sim checks only). Independent authored expectations prevent projection/picking self-validation. |
| **`ready_barrier`** | Required initial fingerprint (`build_fingerprint`, expected initial `state_hash`, active entity count, `camera_revision >= 1`, UI mounted) before step 1 executes |
| **`preconditions`** | Explicit assertions verified after ready barrier (e.g., `retinue_cap == 5`, `selected_units.is_empty()`, placement inactive, zero console/WASM errors) |
| **`steps`** | Ordered local actions (`click`, `right_click`, `drag`, `wheel`, `key_chord`, `assert`, `domain_command`, `wait_until(predicate, max_ticks, max_frames, timeout_ms)`) executed locally inside the driver/app (zero per-frame RPC round-trips) |
| **`diagnostic_channels`** | Structured subsystem probes recorded per step (`input_capture`, `raycast`, `commands`, `worker_task`, `inventory`, `selection`) so any failing step emits a boundary-isolating report without screenshot scraping |
| **`expected_deltas`** | Final semantic state changes (exact selected IDs, `ControlMode`, `DirectSquad` membership, entity/site spawn coordinates within tolerance, transform delta, undo stack depth) |
| **`negative_assertions`** | Explicit non-mutation checks (invalid click leaves `state_hash` & entity table unchanged; UI-covered click does not select 3D entity; occluded entity not selected; zero stray selections; zero console/WebGPU errors) |
| **`budgets` & `retry`** | Hard tick, frame, and wall-clock budgets. **`retries = 0` by default**—retries must never mask flaky input/timing bugs |
| **`cleanup`** | Explicit reset mode (`in_process_drop`, `fresh_page`, or `fixture_reset` proven by A–B–A isolation) |

---

## 2. Worked End-to-End Scenarios

### 2.1 Worked Flow A — `econ-rts` Real-Pointer Orders, Occlusion, Cap Saturation & Placement

- **Fixture (`econ_rts.valley_pointer_suite`, seed `0x17C0FFEE`, viewport `1280×720`, DPR `1.0` & `2.0`):** Built via production `setup_econ_rts` factory extended with a deterministic **6-mobile-unit** spawn (`protagonist` + `worker_0..worker_4`, exceeding `DEFAULT_RETINUE_CAP = 5`), a recycled-generation `tree_near` (`generation >= 2`), an overlapping `worker_front` / `worker_back` pair along one camera ray, a terrain-occluded `tree_behind_ridge`, a dry valid pad, and a river water cell.
- **Step Sequence:**
  1. **Ready Barrier:** `build_fingerprint` matches current source *(enforced once `IT-2` wires `tools/xtask` input-content fingerprinting / `dist/.build-fingerprint.json` + runtime field; in `IT-1b` in-process `cargo test`, Cargo compiles current source directly and Step 1 verifies `camera_revision >= 1`, viewport/DPR, `state_hash`, `DirectSquad` empty, and `retinue_cap == 5`)*; `camera_revision >= 1`; `state_hash` matches fixture fingerprint; `DirectSquad` empty; `retinue_cap == 5`.
  2. **UI Click-Through Negative Check:** Project `worker_0` behind an active HUD region (or `UiInputGate.pointer_over_ui = true` in headless tier) → real `LMB` click → assert `selected_units == []` and `PointerCaptureState` respected.
  3. **Nearest-Occluder & Occlusion Selection:**
     - Real `LMB` click at shared ray pixel of `worker_front` / `worker_back` → assert **exact** `selected_units == [worker_front]` (not mere membership).
     - Real `LMB` click at projected screen coord of `tree_behind_ridge` → assert `tree_behind_ridge` is **not** selected (`hover_pick` hits terrain first).
  4. **Marquee Projection & `DirectSquad` Cap=5 Saturation:**
     - Real `LMB` drag marquee across all 6 friendly mobiles (verifying documented screen-space projection policy, **not** changing it) → assert all 6 selected.
     - Real `RMB` click on bare dry terrain → wait `<= 1` sim tick → assert `MoveUnits` enqueued, **exactly 5** units enter `DirectSquad`, and the 6th stays `Autonomous` with `move_targets == None`.
  5. **Entity `ContextualOrder` + Real Economic Progress:**
     - Real `LMB` select `worker_0` (currently `DirectSquad`) → real `RMB` click on `tree_near` (`generation >= 2`) → wait `<= 1` sim tick → assert `ContextualOrder` carries exact `(index, generation)`, `worker_0` returns to `Autonomous`, and leaves `DirectSquad`.
     - Step up to `40` sim ticks (condition wait, zero `sleep`) → assert **actual progress** (`tree_near.remaining_yield` decreased, OR `worker_0.inventory_total > 0`, OR active non-`Idle` harvest/haul task progression)—proving orders progress, not merely enqueue.
  6. **Blueprint Placement (Valid, Invalid, Paused, Possessed):**
     - `B` → select `Stockpile` → real `LMB` click on river water while paused → assert `invalid` reason surfaced and **`state_hash` + `entities` + `construction_sites` unchanged**.
     - Real `LMB` click on dry valid cell while paused → assert `pending_blueprint_count == 1`, `construction_sites` unchanged → unpause & step → assert deterministic `ConstructionSite` spawn within `<= 0.05` render units; repeat one valid click in `ThirdPersonFollow` (`Possessed`) mode.
- **Local Execution & Boundary Diagnostics:** Every step executes locally inside the driver/app (never via per-frame RPCs) and records structured diagnostic channels (`input_capture`, `raycast`, `commands`, `worker_task`, `inventory`) so any failure pinpoints the exact broken subsystem boundary (concrete `econ-rts/worker-harvest` payload and failure report in [§3](#3-worked-agent-repro-to-one-focused-rust-regression-loop)).

### 2.2 Worked Flow B — `level-editor` Dynamic Instance Pick, Gizmo Drag & Undo

- **Fixture (`level_editor.dynamic_entities_gizmo`, viewport `960×540`):** Loads production `Dynamic Entities` preset (`Shared Crate A (1.0x)` `VoxelVolumeInstance`), asserting structured readiness (active `VoxelVolumeInstance` count, non-zero SVO nodes, camera settled—no fragile HUD text scraping).
- **Step Sequence:**
  1. Project `Shared Crate A` visible voxel surface → real `LMB` click → assert exact entity hit via `resolve_pick_with_instances` (distinct DDA + local-SVO hit, not hollow AABB center miss) and `SelectedEntities == [crate_a]`.
  2. Project active transform gizmo X-axis handle → real `LMB` drag `+60 px` along projected X screen vector → release → wait 1 frame → assert `Transform.translation.x` moved in expected direction within tolerance and `Undo` depth incremented by `1`.
  3. Trigger `Undo` → assert `Transform.translation` restored bit-identically (within epsilon) and `Redo` depth `== 1`; trigger `Redo` → assert dragged transform restored.
  4. Negative check: in headless Rust (`IT-3`), `UiInputGate` (`pointer_over_ui`/`pointer_dragging_ui`) blocks viewport LMB click, gizmo drag, and RMB orbit with clean post-release capture recovery; on Web DOM (`T5` parity), `RMB` drag from canvas onto slider/select causes zero `contextmenu` leak, zero DOM focus steal, and clears `data-canvas-dragging`.

### 2.3 Minimal Per-App Onboarding Scenarios (Uncovered Apps)

| App | Fixture / Preset | Minimal First Scenario (Thin Smoke) |
|---|---|---|
| `apps/graph-editor` | Default sample context graph | Ready barrier → open `CommandPalette` / click node → assert `SelectedEntities` & `GraphSnapshot` selection delta + `MMB`/`RMB` camera orbit with zero UI leak & zero console errors |
| `apps/turnbased-rpg` | Default tactical battlefield | Ready barrier → select friendly unit via pointer → hover/click valid tile → verify A* path & unit tile coordinate delta + turn state update with zero console errors |
| `apps/svo-demo` | Default Block-DAG showcase | Ready barrier → toggle `DebugViewMode` (`Lit` → `Normals` → `Lit`), `LOD`, and `Orbit` via UI commands → assert `DemoSnapshot` state delta & zero WebGPU validation errors |

---

## 3. Worked Agent Repro to One Focused Rust Regression Loop

> **The agent orchestrates experiments, not the simulation/frame loop.** Compound interaction sequences (`interaction_run`) and bounded predicates (`wait_until`) execute locally inside the driver/app in a single request and return structured step-indexed boundary diagnostics. Every confirmed agent repro minimizes into a readable, self-contained pure-Rust regression test (`cargo test`) with **zero** MCP, browser, or LLM dependency.

### 3.1 Local Compound Execution (`econ-rts/worker-harvest`) & Structured Boundary Diagnostics

1. **Agent submits one compound `interaction_run` sequence via `tools/context-test-mcp`:**
   The driver resolves semantic aliases (`worker_1`, `deposit_1`) at **Level 2 (`semantic_input`)**, injects real pointer move + mouse button messages through normal Bevy `InputSystems` → `KernelInputPlugin` → picking/command systems, and evaluates `wait_until` locally with bounded `max_ticks`:
   ```json
   {
     "scenario": "econ-rts/worker-harvest",
     "seed": "0x17C0FFEE",
     "viewport": { "width": 1280, "height": 720, "dpr": 1.0 },
     "diagnostics": ["input_capture", "raycast", "commands", "worker_task", "inventory"],
     "steps": [
       { "op": "click", "level": "semantic_input", "target": "worker_1", "button": "LMB" },
       { "op": "assert", "predicate": "selection.equals", "expected": ["worker_1"] },
       { "op": "right_click", "level": "semantic_input", "target": "deposit_1" },
       {
         "op": "wait_until",
         "predicate": "worker.harvest_progress(worker_1, deposit_1)",
         "max_ticks": 40,
         "max_frames": 120,
         "timeout_ms": 5000
       }
     ]
   }
   ```
2. **Structured Step-Indexed Failure Report (No Screenshot Scraping):**
   If the run fails (for example, `right_click` hits a HUD capture gate, misses raycast, drops a recycled generation, or fails to transition the worker task), the driver returns a compact, step-indexed diagnostic report pinpointing the exact subsystem boundary:
   ```json
   {
     "status": "FAIL",
     "failed_step": 3,
     "reason": "wait_until timed out after 40 sim ticks (predicate: worker.harvest_progress)",
     "build_fingerprint": "sha256:...",
     "initial_state_hash": "0x9b41...",
     "steps": [
       {
         "index": 0,
         "op": "click(worker_1)",
         "pointer_capture": "WORLD_3D",
         "raycast_target": "worker_1",
         "selected": ["worker_1"],
         "command_enqueued": null,
         "worker_task": "Idle"
       },
       {
         "index": 1,
         "op": "assert(selection.equals)",
         "selected": ["worker_1"]
       },
       {
         "index": 2,
         "op": "right_click(deposit_1)",
         "pointer_capture": "WORLD_3D",
         "raycast_target": "deposit_1 (gen=2)",
         "selected": ["worker_1"],
         "command_enqueued": null,
         "worker_task": "Idle"
       },
       {
         "index": 3,
         "op": "wait_until(worker.harvest_progress, max_ticks=40)",
         "pointer_capture": "WORLD_3D",
         "raycast_target": "deposit_1 (gen=2)",
         "selected": ["worker_1"],
         "command_enqueued": null,
         "worker_task": "Idle"
       }
     ],
     "trace_artifact": "target/e2e-traces/econ-rts_worker-harvest_0x17c0ffee.json"
   }
   ```
   Reading those five boundary fields immediately isolates where the pipeline broke—without inspecting screenshots:
   - `pointer_capture != "WORLD_3D"` → UI/input capture arbitration (`UiInputGate` / `PointerCaptureState`).
   - `raycast_target != "deposit_1"` → camera projection, viewport/DPR transform, or entity picking bounds.
   - `selected` mismatch after step 0 → selection system regression.
   - `raycast_target == "deposit_1"` yet `command_enqueued == null` (shown above) → contextual order dispatch / generation-ID handling between input and `SimSet::CommandEnqueue`.
   - `command_enqueued != null` yet `worker_task == "Idle"` → authoritative simulation task execution inside `SimSet::StepWorld`.

### 3.2 Agent Discovery → Trace Minimization → Pure-Rust Regression Test (`cargo test`)

1. **Deterministic Local Replay in the Headless Rust Driver:**
   Replay the exported trace JSON (`trace_replay`) directly inside the `IT-1a` in-process Rust driver (`ManualDuration`, real `InputSystems` → `KernelInputPlugin` → `CameraRigPlugin` → `SimSet`, zero Chromium/MCP/VLM). Confirm the exact failure reproduces with matching `state_hash()` and boundary diff.
2. **Minimize & Convert to One Ergonomic Pure-Rust `#[test]`:**
   Prune redundant cursor/camera steps while preserving the failure, bind runtime IDs to fixture aliases (`worker_1`, `deposit_1`), and commit a self-contained regression under `apps/econ-rts/tests/` executing via `cargo test` with **zero MCP, browser, or LLM dependency**. *(Illustrative target ergonomic API over the real production-schedule driver contract defined in `IT-1a`:)*
   ```rust
   #[test]
   fn repro_rmb_harvest_order_recycled_deposit_generation() {
       let mut app = EconRtsTestDriver::load("econ-rts/worker-harvest")
           .with_seed(0x17C0_FFEE)
           .with_viewport(1280, 720, 1.0)
           .boot_to_ready(); // real ManualDuration + InputSystems -> SimSet

       let before_hash = app.state_hash();
       app.click_semantic("worker_1").assert_ok(); // Level 2: projects & emits real pointer msgs
       app.assert_selection(["worker_1"]);

       app.right_click_semantic("deposit_1").assert_ok();
       app.wait_until_ticks(40, |s| s.worker_harvest_progress("worker_1", "deposit_1"))
           .expect("worker_1 should enqueue ContextualOrder and progress harvest on deposit_1");

       assert_ne!(app.state_hash(), before_hash);
   }
   ```
3. **Targeted Fix Verification:**
   - Confirm the single test fails before the fix (`cargo test -p econ-rts repro_rmb_harvest_order_recycled_deposit_generation`).
   - Apply the production fix, verify the focused test passes deterministically (`0 / 10` failures across repeated runs), and run targeted verification without triggering an automatic full slow-browser suite rerun.

---

## 4. Build Cache, Warm Reuse & State Isolation Proofs

### 4.1 Input-Content Fingerprinted Build Cache (Replacing Static `-p1.7` Suffix)

- Compute `build_fingerprint = sha256(...)` once per runner invocation over the **actual content of all build inputs** (normalized relative path + file bytes + config tuple), keyed by `(target, target_triple)` (`<target>@<triple>`, e.g. `host` vs `wasm32-unknown-unknown`) so headless Rust L1 nodes/scenarios and browser WASM `dist/` artifacts never alias:
  - All tracked build-input files across the target crate/app workspace dependency closure, reflecting current working-tree bytes (**staged and unstaged** edits).
  - All **untracked** non-ignored input files inside build input trees (`crates/`, `apps/<target>/`, `Cargo.toml`, `Cargo.lock`, `Trunk.toml`, `index.html`, web JS/CSS, and shipped `assets/` / shaders).
  - Build-affecting configuration & environment inputs: Cargo `--profile`, `--features`, `--target`, `rustc` toolchain version, and build-affecting env vars (`RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS`, `CARGO_TARGET_*`, `TRUNK_*`, `CTX_BUILD_MODE_*`, `ECON_RTS_FEATURE_*`).
  - **Exclusions (`is_excluded_output_path`, `is_app_e2e_runner_path`):** Exclude generated build outputs (`target/`, `apps/*/dist/`, `QA_SCREENSHOT_DIR`, test reports, temporary logs) and exclude `apps/*/e2e/**` runner files from the **WASM build fingerprint** so E2E runner edits invalidate V3 browser receipts (`runner_inputs_sha256`) without forcing redundant WASM rebuilds—never exclude compiled Rust, WGSL, `crates/ui-shell/src/gpu-policy.mjs`, asset, config, or untracked build inputs.
- Embed `build_fingerprint` (or sidecar `dist/.build-fingerprint.json` + runtime snapshot field) so stale `dist/` or unbuilt local edits (staged, unstaged, or untracked) **never** silently pass against an old bundle; `verify_dist_fingerprint` surfaces a `triple mismatch` hint if the sidecar triple differs from the expected target triple. Under `--no-rebuild`, `dist/.build-fingerprint.json` verification applies only to browser/WASM nodes and scenarios—headless host `--scenario` runs do not depend on browser `dist/` artifacts.
- **Immutable Build Caches & V3 Per-PASS Browser Receipts:** Cache compiled Rust test binaries, `p0_lockstep_hash` output per `(fingerprint, scenario)`, and `dist/` WASM bundles. For routine browser nodes **`W1..W6` and `L1..L3`** only, `tools/xtask` also supports immutable per-PASS V3 receipts (`CTX_BROWSER_PASS_RECEIPT_V3` under `target/xtask-cache/browser-receipts/<node>.json`) keyed over the validated hardware probe digest, WASM `build_fingerprint`, `dist_content_sha256`, `runner_inputs_sha256` (including `probe-hardware.mjs`, `gpu-policy.mjs`, harness, and app e2e files), command/args/timeout/env, and (for `W2`) verified `sim-core` lockstep hashes. Receipt lookup runs **only after** a fresh hardware WebGPU probe (`probe-hardware.mjs`) succeeds and `dist/.build-fingerprint.json` verifies; **`W7`, `L4`, `--update`, `--scenario`, and `--check-isolation` are always live** (never receipt-cached), and `--force-rerun` (independent of `--no-rebuild`) invalidates prior receipts to force fresh live execution. Never cache mutable runtime state, browser profiles, or failed runs.
- **Hardware-Only Browser Execution & Explicit Lower Behavioral Render Quality:** All rendering hosts (native and browser) require a hardware GPU with zero CPU/software fallback (`ui-shell` enforces adapter+device checks; `voxel-render` CPU stepdown removed; `harness.mjs::getBrowserLaunchOptions` strips `--enable-unsafe-swiftshader`). Reuse one warm hardware-verified Chromium instance (fresh isolated `BrowserContext`/page per scenario via `harness.mjs::withWarmContext`, shared across `W1` and both browser suites) and warm static HTTP server across scenarios in one invocation. Both web apps compile local Tailwind CSS at build time via Trunk (`crates/ui-shell/styles/tailwind.css` with zero runtime CDN dependency), and `withWarmContext` enforces `installLoopbackOnlyNetworkGuard` (`EXTERNAL_NETWORK_REQUEST_BLOCKED` on external requests) plus runtime `HARDWARE_GPU_REQUIRED` aborts. Under `?e2e=1`, both `apps/level-editor` (`src/world/mod.rs`) and `apps/econ-rts` (`src/interaction.rs::apply_query_render_overrides` invoked via `apply_url_render_overrides` in `src/main.rs`) parse URL render overrides left-to-right (`e2e=1|true` explicitly lowers startup behavioral render quality to `render_scale = 0.25`, `shadow_rays = false`, `reflection_rays = false` on **hardware GPUs only**, unless overridden by subsequent `render_scale`/`shadows`/`reflections` query parameters). Headless Rust tests require no GPU.

### 4.2 Mandatory Finite-Sample Isolation Proof Protocol

Before any scenario is cleared for warm reuse or parallel execution, run an explicit finite-sample isolation verification (`retries = 0`, reporting exact `failures / total_runs` and seeds):
1. **A–B–A Equivalence (`3` runs):** Run `A (fresh)` → `B` → `A (reused/reset)`; assert identical `state_hash`, entity deltas, and zero error drift across both `A` runs.
2. **Shuffled / Reverse Order (`5` orderings):** Run selected scenarios in forward order, reverse order, and `3` explicit seeded permutations (`seeds = [0xA11CE, 0xB0B0, 0xCAFE]`); assert `0 / 5` ordering discrepancies.
3. **Focused Single-Scenario Run (`1` isolated run per scenario):** Run `--scenario <id>` alone from a clean process/page with zero prior tests; assert it passes without relying on state seeded by earlier tests (fixes `level-editor` `T1–T10` sequential bleed).

---

## 5. DAG Runner, Scheduling & Actionable Reporting

### 5.1 Example Execution DAG (with Prerequisite Closure)

```
 [B1: build_sim_core_bevy] ──┬──► [T1: sim_core_bounds_audit]
                             ├──► [T2: lockstep_hashes_all] ──────────────┐
                             └──► [T3: econ_rts_inproc_pointer_suite]     │
                                                                          ▼
 [B2: build_econ_rts_wasm] ──► [W1: econ_rts_boot_check] ──┬──► [W2: econ_rts_legacy_parity]
                                                           ├──► [W3: econ_rts_picking_smoke]
                                                           ├──► [W4: econ_rts_orders_cap5]
                                                           ├──► [W5: econ_rts_badges_same_frame]
                                                           ├──► [W6: econ_rts_placement]
                                                           └──► [W7: econ_rts_picking_stress (opt-in)]

 [B3: build_level_editor_wasm] ──► [L1: level_editor_boot] ──┬──► [L2: level_editor_gizmo_undo]
                                                             ├──► [L3: level_editor_ui_capture_t5]
                                                             └──► [L4: level_editor_visual_7 (opt-in/milestone)]
```

- **Selection Modes & Prerequisite Closure:**
  - **Bare `cargo xtask test` (or `--headless-only`):** Runs headless Rust non-opt-in nodes only (`B1, T1..T7`) with zero browser/WebGPU/Trunk probes.
  - **`--browser`:** Selects the former default non-opt-in set (`B1, T1..T7, B2, W1..W6, B3, L1..L3`).
  - **`--include-opt-in` alone / `--all`:** Selects the full DAG including browser nodes and explicit opt-in always-live `W7` and `L4`.
  - **`--filter W4`:** Computes exact transitive prerequisite closure `[B2, W1, W4]`—never broadening selection—building/verifying `dist/` once and skipping unrelated branches.
- **Fresh Hardware GPU Preflight & Static Pre-Flight Validation (before any build or receipt lookup):**
  - Static DAG checks reject missing node IDs, dependency cycles, unknown fixture names, duplicate scenario IDs, conflicting CLI modes (`--headless-only` with `--browser`/`--all`/browser `--filter`), missing/invalid `--compare-results <PATH>` files, or missing committed visual baselines without `--update` (exit `2`).
  - Whenever selected nodes or a `--scenario` require a real browser/WebGPU runtime, `xtask` resolves `--browser-backend auto|local|windows` (`auto` selects `windows` on WSL2, else `local`) and runs a fresh hardware preflight once **before** any WASM build or V3 receipt lookup (`node apps/level-editor/e2e/probe-hardware.mjs` on `local`, or `node apps/level-editor/e2e/wsl-win-runner.mjs --mode probe --script apps/level-editor/e2e/probe-hardware.mjs` on `windows`). Missing tooling (`WIN_TOOLING_REQUIRED`), unreachable WSL2 loopback (`LOOPBACK_UNREACHABLE`), or missing/software-backed adapters (including Linux Chromium SwiftShader, now unsupported; `HARDWARE_GPU_REQUIRED`) fail closed immediately with exit `3` (marking browser nodes `UNAVAILABLE`). Native Linux hardware browser verification remains pending; on WSL2, the Windows-native Playwright backend is `QA_VERIFIED` — see [§5.3](#53-wsl2-windows-native-browser-backend-it-4b) and [Slice `IT-4b`](./03-phased-implementation-and-verification-slices.md#slice-it-4b--wsl2-windows-native-browser-testing-backend-qa_verified).
  - Standalone leaf scripts (`apps/econ-rts/e2e/verify-boot.mjs`, `verify-behavioral.mjs`, `verify-visual-baseline.mjs`) retain direct CLI entry points (`--help`, `--list`, `--build`, `--url`, `--group`/`--only`/`--scenario`, `--update`) with fail-closed exit `2` on invalid flags/targets, fail-closed hardware WebGPU preflight before `--build` (exit `3` on `WIN_TOOLING_REQUIRED`/`LOOPBACK_UNREACHABLE`/`HARDWARE_GPU_REQUIRED`), and `?e2e=1` runtime fingerprint, structured readiness, and JS/WASM/WebGPU error parity (`verify-visual-baseline.mjs` orders `?e2e=1&render_scale=1&shadows=1&reflections=1` with no new visual baseline updates and no old CPU baseline equivalence claims).
- **Resource-Constrained Parallelism, Per-Node Watchdog Timeouts & Signal Propagation:** Nodes declare resource tokens (`cpu: N`, `browser_slot: 1`, `webgpu_slot: 1`, `native_paint_lock: exclusive`, `cargo_build: exclusive`). Independent branches run in parallel within token limits and **continue running** if an unrelated branch fails. Per-node watchdog timeout defaults to `300s`, with distinct `600s` defaults for long-running browser nodes `W2` and `W7` unless `--timeout-secs` is explicitly supplied on the CLI (explicit overrides apply to all nodes and relay `CTX_PICKING_STRESS_TIMEOUT_MS` to `W7` only). Watchdogs terminate isolated child process groups with `SIGTERM` grace (`3s` for `wsl-win-runner.mjs` Windows wrapper invocations so cross-OS PID-tree/profile teardown completes cleanly, vs. `80ms` default) before `SIGKILL`, and `xtask` propagates `SIGINT`/`SIGTERM` cleanly to active process groups (exiting `128 + sig`).
- **No Masking Retries:** `retries = 0`; failed nodes are reported immediately with diagnostics.

### 5.2 Terminal Statuses, Machine Reports & Exit Codes

| Node Status | Meaning |
|---|---|
| `PASS` | All preconditions, expected deltas, negative assertions, and budgets met (or valid V3 pass receipt reused for eligible routine browser nodes `W1..W6`, `L1..L3` after fresh hardware probe + `dist` fingerprint verification) |
| `FAIL` | Direct root-cause failure in this node (captures assertion diff, snapshot, `LogRingBuffer` tail, optional screenshot/trace) |
| `BLOCKED` | Skipped solely because an upstream prerequisite node ended in `FAIL` or `UNAVAILABLE` (lists root cause node ID) |
| `SKIPPED` | Excluded by default headless selection, user `--filter`, or opt-in tag (e.g., `W7`/`L4` when not requested) |
| `UNAVAILABLE` | Required capability missing in environment (e.g., `trunk`, Windows tooling / `WIN_TOOLING_REQUIRED`, WSL2 loopback / `LOOPBACK_UNREACHABLE`, hardware WebGPU adapter / `HARDWARE_GPU_REQUIRED`, `xvfb-run` on `local`, or `native-ui` feature). **Never treated as a passing check** for required gates |

- **Reports, Receipt Reporting & Explicit Timing Comparison:** Emit machine-readable JSON (`results.json` with node graph, `receipt_reused_nodes`, optional `hardware_probe` including `backend` and Windows `playwright.{version, inputsSha256}`, `"RECEIPT_REUSED"` summary count, per-node `receipt_reused`/`receipt_key` and `started_ms`/`finished_ms` offsets, timings, cold/warm cache flags, `<target>@<triple>` fingerprints, root causes) + JUnit XML (including `execution_mode="receipt_reused"` properties) + concise terminal summary. `timing_deltas` is emitted **only** when `--compare-results <PATH>` is explicitly provided (accepting a prior `results.json` or an explicit `historical_scope_baseline` JSON; no hardcoded auto-baselines). **Receipt-reuse comparison exclusion:** `--compare-results` excludes any node with `receipt_reused == true` from live per-node timing deltas and marks whole-run or historical-scope wall-clock comparisons `comparable = false` (`delta_ms = None`, directing `--force-rerun` for live timing) if either run reused receipts.
- **Actionable Exit Codes:** `0` all requested passed; `1` one or more `FAIL` (including partial failures with `BLOCKED` dependents); `2` invalid CLI / DAG validation error (cycle, conflicting flags, invalid `--browser-backend`, missing node/fixture/baseline/comparison file); `3` `UNAVAILABLE` required capability or preflight failure (`WIN_TOOLING_REQUIRED`, `LOOPBACK_UNREACHABLE`, or `HARDWARE_GPU_REQUIRED` — **not** successful); `4` stale/mismatched `build_fingerprint` (`STALE_FINGERPRINT`); `5` watchdog timeout / hung process terminated.

### 5.3 WSL2 Windows-Native Browser Backend (`IT-4b`)

> **Status: `QA_VERIFIED` — see [Slice `IT-4b`](./03-phased-implementation-and-verification-slices.md#slice-it-4b--wsl2-windows-native-browser-testing-backend-qa_verified).** On WSL2, browser testing tooling runs natively on Windows via `apps/level-editor/e2e/wsl-win-runner.mjs` (never CDP / remote debugging), provisioned once via `apps/level-editor/e2e/setup-win-playwright.mjs`.

- **CLI & Backend Selection (`--browser-backend auto|local|windows`):**
  - Default `auto` resolves to `windows` on WSL2 (`WSL_DISTRO_NAME`/`WSL_INTEROP` or `/proc/sys/kernel/{osrelease,version}` detection) and `local` on all non-WSL2 hosts. `--list` prints the resolved and requested backend.
  - Bare Rust-only runs (`cargo xtask test`, `--headless-only`, `--check-isolation`, headless `--filter`/`--scenario`) perform zero browser, Windows, or GPU probes.
  - On `windows`, `CapabilitySet::probe_for_backend` drops Linux `node_modules/@playwright/test` and `xvfb-run`/`$DISPLAY` requirements, verifying Linux `node` and `apps/level-editor/e2e/wsl-win-runner.mjs` locally and deferring Windows Node/Playwright/Chromium/loopback/GPU validation to the upfront Windows probe. There is **no silent fallback** to Linux Playwright/Xvfb.
- **Explicit Isolated Windows-Local Tooling (`apps/level-editor/e2e/setup-win-playwright.mjs`):**
  - Run `node apps/level-editor/e2e/setup-win-playwright.mjs [--check]` to provision or verify pinned Windows `@playwright/test` (from repo `apps/level-editor/e2e/package{.json,-lock.json}`) inside dedicated `%LOCALAPPDATA%\context-editor\playwright-e2e` (never sharing Linux `node_modules`) and the pinned Windows Chromium revision under `%LOCALAPPDATA%\ms-playwright`.
  - Test/probe invocations call read-only `checkWindowsTooling()` and **never** auto-install mid-test; missing or mismatched tooling fails closed with exit `3` (`WIN_TOOLING_REQUIRED`) and setup instructions.
- **Process Ownership & Linux→Windows Wrapper (`apps/level-editor/e2e/wsl-win-runner.mjs`):**
  - **Linux WSL2 (`tools/xtask` + `wsl-win-runner.mjs`):** Owns Rust/WASM builds (`cargo`, `trunk`), input-content fingerprinting and `dist/.build-fingerprint.json` verification, DAG closure/scheduling, `T2` lockstep cache generation, V3 receipt management, and `results.json`/JUnit reporting. `wsl-win-runner.mjs` runs `--mode probe --script apps/level-editor/e2e/probe-hardware.mjs` (serving a minimal loopback probe page via `--probe-url`) or `--mode test --app <econ-rts|level-editor> --script <leaf.mjs> -- <args...>` (verifying `dist/` + sidecar on Linux, serving `dist/` over Linux `127.0.0.1:<ephemeral>`, stripping `--build`, and forwarding `--url` + `CTX_EXPECTED_BUILD_FINGERPRINT`).
  - **Windows Host Processes:** Execute `probe-hardware.mjs`, `W1` (`apps/econ-rts/e2e/verify-boot.mjs`, replacing the former inline `W1_BOOT_CHECK_SCRIPT`), `W2..W7`, `L1..L4`, and browser `--scenario` runs via native Windows Playwright `chromium.launch(...)` (loaded from the isolated Windows directory via `importWindowsPlaywrightTest`; never `connectOverCDP`).
  - **Closed Cross-OS Handoff Invariants:**
    1. **Allowlisted env & path translation (`buildAllowlistedWinEnv`):** Translates path env keys (`CTX_LOCKSTEP_CACHE_FILE`, `QA_SCREENSHOT_DIR`, `TEMP`, `TMP`, etc.) via `wslpath -w` and `WSLENV`, strips Linux display/library vars (`DISPLAY`, `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR`, `LD_LIBRARY_PATH`, `NODE_OPTIONS`, ambient `WSLENV`), and injects `CTX_NO_CARGO_LOCKSTEP_FALLBACK=1`, `CTX_WIN_WATCH_STDIN_EOF=1`, and `CTX_WIN_RUNNER=1`.
    2. **Strict Windows lockstep in `W2` (`loadNativeLockstepHashes`):** Disables `cargo` fallback on `win32` or when `CTX_NO_CARGO_LOCKSTEP_FALLBACK=1`; missing/invalid `CTX_LOCKSTEP_CACHE_FILE` fails closed (`LOCKSTEP_CACHE_INVALID:`).
    3. **Strict loopback & runtime fingerprint parity:** `startServer` and `probe-hardware.mjs` verify Windows→WSL2 loopback reachability (`verifyLoopbackReachable`, failing exit `3` with `LOOPBACK_UNREACHABLE` if unreachable) while `installLoopbackOnlyNetworkGuard` blocks non-loopback requests (`EXTERNAL_NETWORK_REQUEST_BLOCKED`). Leaf scripts verify runtime `build_fingerprint` against `CTX_EXPECTED_BUILD_FINGERPRINT` (`checkSidecar: !url`, failing exit `4` with `STALE_FINGERPRINT:`).
- **Hardware Policy, V3 Receipt Identity & Bounded Cleanup:**
  - **Strict hardware policy:** Fresh Windows probe validates `backend == "windows"`, `platform.os == "win32"`, `platform.xvfb == false`, `playwright.{version, inputsSha256}`, hardware adapter + `deviceVerified == true`, and non-software launch args before any build or receipt lookup (exit `3` on `WIN_TOOLING_REQUIRED`/`LOOPBACK_UNREACHABLE`/`HARDWARE_GPU_REQUIRED`).
  - **V3 Receipt identity (`CTX_BROWSER_PASS_RECEIPT_V3`):** Binds `browser_backend`, wrapper/leaf args (excluding ephemeral loopback ports allocated inside `wsl-win-runner.mjs`), backend-scoped `runner_inputs_sha256` (including `wsl-win-runner.mjs` and `apps/level-editor/e2e/lib/**`, excluding Linux `node_modules`), and validated probe `digest` (capturing Windows `playwright.{version, inputsSha256}`, Node, Chromium, and hardware GPU).
  - **Owned profiles, PID-tree cleanup & `3s` SIGTERM grace:** Each run allocates a dedicated temp profile dir under `%LOCALAPPDATA%\context-editor\profiles\run-<pid>-<ts>-<uuid8>` (`TEMP`/`TMP`) and records the exact Windows Node PID. On exit, timeout (exit `5`), or `SIGINT`/`SIGTERM`, `xtask` grants `3s` SIGTERM grace (`WINDOWS_WRAPPER_SIGTERM_GRACE` vs. `80ms` default) so `wsl-win-runner.mjs` closes `stdin` (triggering graceful Windows browser close within `1.5s`), terminates the exact owned PID tree via `taskkill.exe /PID <pid> /T /F`, stops the Linux loopback server, and deletes the temp profile directory.

---

## 6. Proposed Performance & Reliability Criteria *(Baseline-First Approved via `G-A5` — Thresholds Unhardened)*

> **Note:** No fabricated baselines or global `0%` flake guarantees are claimed here. Per **`G-A5`** (approved `2026-12-18`), all budgets below remain **proposed targets pending measured cold/warm baselines** collected in `IT-1a`, `IT-1b`, and `IT-2` before hardening into enforced CI thresholds (no benchmark/threshold signoff yet).

| Workload / Metric | Cold Run Counter | Warm Run Counter | Proposed Gate (Baseline-First per `G-A5`; Unhardened) |
|---|---|---|---|
| **Build & Fingerprint Cache** | Full compile / `trunk build` | Cache hit on matching `build_fingerprint` | `0` redundant `trunk build` or duplicate `p0_lockstep_hash` invocations per runner invocation |
| **In-Process Rust E2E Suite** | Compile + execute (baseline recorded in `IT-1a`/`IT-1b`) | Binary cached (baseline recorded in `IT-1a`/`IT-1b`) | Hardening thresholds set **after** measured baseline; `0` wall-clock sleeps; identical `state_hash()` across repeated runs |
| **Browser Smoke Group (`econ-rts` / `level-editor`)** | Boot server + browser + run | Warm browser + cached `dist/` | Measured cold/warm delta logged in `results.json` before hardening wall-clock budgets; watchdog terminates hung scenarios cleanly |
| **Finite-Sample Isolation & Reliability** | Fresh page/process | `1` A–B–A (`3` runs) + `5` orderings (forward, reverse, `3` explicit seeds `[0xA11CE, 0xB0B0, 0xCAFE]`) + `K = 10` focused repeats (`retries = 0`) | Report explicit `failures / total_runs` and seeds; proposed gate is `0 / N` observed failures across the defined finite sample (without claiming an unbounded `0%` global guarantee) |
| **L3 / L4 Complementarity** | — | — | Automated passes **never** waive targeted visual ROI baselines or L4 human feel/ergonomics gates |
