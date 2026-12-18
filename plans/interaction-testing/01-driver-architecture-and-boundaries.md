# 01 — Driver Architecture & Boundaries

> **Status: Gate A Scope Approved (`2026-12-18`) — Unimplemented**
> Part of the [Interaction Testing Track](./README.md). Defines the smallest stable contract so simulation, UI, editor, and QA teams can write and run E2E interaction tests independently without coupling kernel crates to transport or product policy.

---

## 1. Core Architectural Principle, Topology & Workspace Boundaries

> **MCP is a thin adapter, not the test infrastructure itself.** Automated Rust tests (`cargo test`) and AI agents share the exact same underlying Rust scenario, 3-level interaction, introspection, and trace contracts.

### 1.1 End-to-End Topology

```
┌─────────────────────────────────────────────────────────────────────────────┐
│  AI Agent                                                                   │
│    │  MCP (evaluating official Rust MCP SDK: modelcontextprotocol/rust-sdk  │
│    ▼  / rmcp rather than hand-rolling MCP framing)                          │
│  tools/context-test-mcp  (thin Rust MCP adapter; consolidated intent tools) │
└───────────────────────────────┬─────────────────────────────────────────────┘
                                │
                                ▼
┌─────────────────────────────────────────────────────────────────────────────┐
│  Shared Rust Test API  (used identically by cargo test & context-test-mcp)  │
│    • Scenarios & Fixtures   • 3-Level Interaction Drivers                   │
│    • Introspection & Assertions   • Local Compound Runner & Trace Engine    │
├─────────────────────────┬─────────────────────────┬─────────────────────────┤
│ 1. Native BRP Adapter   │ 2. In-Process Driver    │ 3. Browser Adapter      │
│ • Live Bevy app with    │ • Headless deterministic│ • Playwright + ?e2e=1   │
│   opt-in e2e-brp +      │   Bevy app in Rust      │   read-only WASM JS     │
│   allowlisted ctx_e2e/* │ • Triggers/replays      │   bridge                │
│ • (Or Candidate C narrow│   cargo test regressions│ • Real DOM/CSS/DPR +    │
│   loopback/stdio fallback│                        │   WebGPU parity         │
│   if BRP fails IT-0)    │                         │                         │
└─────────────────────────┴──────────┬──────────────┴─────────────────────────┘
                                     │
                 ┌───────────────────┴───────────────────┐
                 ▼ (dev-dep / test-only)                 ▼ (read-only)
┌─────────────────────────────────────────┐ ┌─────────────────────────────────┐
│  App-Specific Test Adapters (apps/*)    │ │  Existing Shared Kernel         │
│  • Domain fixtures & semantic aliases   │ │  (Strictly Transport-Free!)     │
│  • Production plugin bundles            │ │  • world-geo / sim-core         │
│  • Domain probes & independent oracles  │ │  • kernel-input / introspect    │
│  • Pure-Rust cargo test regressions     │ │  • camera-rig / ui-shell        │
└─────────────────────────────────────────┘ │  • voxel-svo / voxel-render     │
                                            │  • diagram-render / editor-tools│
┌─────────────────────────────────────────┐ └─────────────────────────────────┘
│  tools/xtask  (workspace xtask binary)  │
│  • DAG suite orchestration              │
│  • Input-content build fingerprinting   │
│  • Isolation proofs & Playwright leaves │
└─────────────────────────────────────────┘
```

### 1.2 Component & Workspace Boundaries

| Component | Responsibility | Dependency & Security Boundary |
|---|---|---|
| `crates/kernel-test-support` | Shared transport-free scenario schema, 3-level interaction contract, semantic snapshot/probe types, diagnostic channels, and replayable trace contracts | Dev-dependency / test-only; zero MCP, HTTP, BRP listener, or Playwright dependencies |
| `crates/kernel-test-driver` *(optional split)* | Headless in-process Bevy schedule/execution driver (`ManualDuration`, mock `PrimaryWindow`/DPR, raw message injection, condition waiters) if separating Bevy plugin/schedule dependencies from lightweight `kernel-test-support` contracts proves cleaner during `IT-1a`/`IT-3` (otherwise a module/feature in `kernel-test-support`) | Transport-free; mounts production app plugins; kernel crates never depend on it |
| `tools/context-test-mcp` | Rust MCP server binary (evaluating official Rust MCP SDK [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk)) exposing consolidated agent-facing tools over the Shared Rust Test API across Native BRP, In-Process, and Browser adapters | Strictly outside kernel crates; orchestrates experiments locally (`interaction_run`, `wait_until`) rather than polling per frame |
| `tools/xtask` | Workspace `xtask` binary for automated DAG suite orchestration, input-content build fingerprinting/caching, finite-sample isolation verification, and Playwright leaf execution | Build/test orchestrator only; invokes existing standalone scripts cleanly as leaf nodes |
| App-specific test adapters (`apps/*`) | Domain-specific fixture construction, semantic alias binding, domain probes (`SimWorld` tables/ledgers, SVO instances), independent CPU oracle inputs, and pure-Rust `cargo test` regressions | App-owned; production kernel crates (`crates/*`) never depend on MCP, HTTP, BRP listeners, or Playwright |

### Hard Architectural Invariants

1. **Zero transport in kernel crates:** `world-geo`, `sim-core`, `kernel-input`, `kernel-introspect`, `camera-rig`, `ui-shell`, `voxel-svo`, `voxel-render`, `diagram-render`, and `editor-tools` **never** depend on HTTP, JSON-RPC, MCP, BRP listeners, WebSockets, or Playwright.
2. **Minimal additions to `kernel-introspect`:** Reuse existing transport-free primitives (`InspectableRegistry`, `SelectedEntities`, `FrameMetrics`, `LogRingBuffer`). Any new diagnostic hook must remain pure ECS/data with zero UI/render/network dependencies.
3. **No duplicate game logic & no heavy framework up front:** Drivers mount **production** app plugin/schedule groups (refactored into a headless-compatible `build_app_plugins(...)` entry point per app) rather than re-registering hand-picked systems in test code.
4. **Determinism & `state_hash()` preservation:** Test hooks, probes, and visual ROI captures are strictly **read-only** with respect to `SimWorld`, `SimRng`, `CommandLog`, and `state_hash()`.
5. **Native BRP security gate:** Any native BRP integration is strictly gated behind `cfg(all(not(target_arch = "wasm32"), feature = "e2e-brp"))` **plus** an explicit runtime opt-in flag/env var, binds loopback (`127.0.0.1`) on an ephemeral port, and enforces a **server-side method allowlist** that refuses all stock BRP ECS mutation methods (`5 / 5` verified over HTTP).

---

## 2. Production-Schedule In-Process Rust E2E Driver

Replaces the current `InteractionTestHarness` bypasses (`MinimalPlugins` + manual `Camera.computed` + direct `ButtonInput` mutation + manual `sim.step`) with a deterministic driver running real Bevy schedules:

### 2.1 Execution Pipeline per Frame

1. **Deterministic Clock:** Configure `TimeUpdateStrategy::ManualDuration(dt)` (e.g., `16.666 ms` per render frame or exact `50 ms` for `20 Hz` sim ticks) so `Time<Real>`, `Time<Virtual>`, and `SimControl` accumulators advance deterministically with zero wall-clock jitter.
2. **Mock `PrimaryWindow` & Computed Projection:**
   - Spawn a `PrimaryWindow` with explicit logical resolution (e.g., `1280×720`) and configurable `scale_factor` (`1.0`, `1.25`, `2.0`) to test CSS/logical vs. physical px and DPR math.
   - Run real `bevy::camera::CameraUpdateSystems` and `bevy::transform::TransformSystems::Propagate` (plus explicit `RenderTargetInfo` seeding where no GPU swapchain exists) so `Camera::world_to_viewport`, `viewport_to_world`, and `GlobalTransform` are computed by Bevy—not hand-stuffed matrices.
3. **Raw Input Injection Before `InputSystems`:**
   - Update `Window::set_cursor_position(Some(logical_px))` and emit real Bevy messages (`CursorMoved`, `MouseButtonInput`, `MouseWheel`, `KeyboardInput`, `WindowFocused`) **before `bevy::input::InputSystems`** executes in `PreUpdate`.
   - Let Bevy's real `InputPlugin` update `ButtonInput<MouseButton>`, `ButtonInput<KeyCode>`, and `AccumulatedMouseMotion`, flowing unchanged into:
     - `PreUpdate`: `InputSet::{Flush, ProposeCapture, ResolveCapture, Evaluate}` (`KernelInputPlugin` + app capture proposers like `propose_rts_marquee_capture`).
     - `Update`: `CameraRigPlugin` (`camera_rig_orbit_and_ortho_system`) → `enforce_rts_camera_clearance` → `SimSet::{InputCapture, CommandEnqueue, StepWorld, SyncTerrainEdits, SyncVisualsAndLighting, Telemetry}`.
     - `PostUpdate`: `TransformSystems::Propagate` → `CameraUpdateSystems` → `project_rts_overlays` / `sync_graph_hud_state`.
4. **Explicit Phase Distinctions & Barriers:**
   - **Frame (`frame_index`):** One `app.update()` cycle.
   - **Sim Tick (`SimWorld::clock.tick`):** Authoritative `20 Hz` fixed step (`SimSet::StepWorld`).
   - **UI Paint (`NativeUiSet::Paint`):** Separate capability; only present when `native-ui` Blitz/Vello paint harness is attached.
   - **GPU Present / Readback:** Explicitly absent in headless CPU driver; delegated to WebGPU Playwright or narrow GPU ROI tests.
   - **Action Acknowledgement & Condition Waiters:** Every injected action returns a frame/tick ack (`ActionAck { frame, tick, capture_owner }`); waiters step `app.update()` up to a bounded `(max_frames, max_ticks)` budget until a semantic predicate holds (zero `sleep`).

### 2.2 Explicit 3-Level Interaction Fidelity Contract

To ensure semantic helpers **never silently bypass the behavior under test**, every step in the Shared Rust Test API, scenario contract, and `tools/context-test-mcp` explicitly declares one of three interaction fidelity levels:

| Level | Example Action | Execution Mechanism | Subsystem Pipeline Validated |
|---|---|---|---|
| **1. Physical input** | `click(viewport: (640, 350), button: LMB)` | Updates cursor position and injects raw Bevy pointer/keyboard messages (`CursorMoved`, `MouseButtonInput`, `MouseWheel`, `KeyboardInput`) or real Playwright DOM events at explicit viewport coordinates | Input routing, UI/capture arbitration (`UiInputGate`, `PointerCaptureState`), camera projection, picking, command enqueue, and simulation |
| **2. Semantic input** | `click(target: "worker_1", button: LMB)` | Resolves `"worker_1"`'s projected viewport coordinate via real `Camera::world_to_viewport` (respecting DPR/viewport) and injects the **exact same real pointer move + mouse button messages** through normal Bevy `InputSystems` → `KernelInputPlugin` → app picking systems (**never** mutating `SelectedEntities` or selection resources directly) | Full interaction pipeline (identical to Level 1) with automated entity targeting resilient to minor layout/camera changes |
| **3. Domain command** | `command(Harvest { worker: "worker_1", target: "deposit_1" })` | Enqueues an authoritative `SimCommand` / editor command directly, explicitly bypassing pointer/UI/picking routing | Authoritative simulation/command execution in isolation — permitted **only when explicitly requested** by the scenario or diagnostic step |

- **Anti-Self-Validation Rule:** Level 2 semantic input must still be paired with **independent authored expectations and visibility fixtures** (e.g., independent CPU oracle §5.1, known occluders, HUD-covered regions, and out-of-frustum checks) so camera projection or picking bugs cannot self-validate by targeting their own faulty raycast output.

### 2.3 Driver Capability Matrix

| Capability | In-Process Headless Rust | Native Blitz/Vello (`native-ui`) | Browser Playwright (`wasm32`) | `tools/context-test-mcp` Native Adapter (`IT-0` / `IT-6`: Candidate B BRP or Candidate C Fallback) |
|---|---|---|---|---|
| Real `InputSystems` → `KernelInputPlugin` → `SimSet` | **Yes** (Levels 1–3) | **Yes** (Levels 1–3) | **Yes** (Levels 1–2 real DOM; Level 3 via fixture only) | **Yes** (Levels 1–3 via allowlisted `ctx_e2e/*` or narrow loopback/stdio) |
| Deterministic `ManualDuration` single-frame/tick stepping | **Yes** | **Yes** | No (real rAF + `SimControl` step) | No on live window (`RemoteLast` ack only; explicit `SimControl` pause/step); **Yes** via In-Process Driver |
| Real UI hit-test, focus, DPR, `contextmenu`, DOM drags | Gate injection only (`UiInputGate`) | **Yes** (Blitz/Vello) | **Yes** (real DOM + CSS) | No on BRP (Bevy messages only, not OS/DOM); **Yes** when routing to Browser Adapter |
| WebGPU / SVO shader / TLAS / LOD visual output | No | No (CPU/Vello UI only) | **Yes** (WebGPU Chromium) | Native GPU (targeted ROI) or WebGPU via Browser Adapter |
| Expected relative runtime *(unmeasured hypothesis; benchmarked in `IT-1a`/`IT-2`)* | Fastest (in-process CPU; no browser or GPU boot) | Moderate (CPU + Blitz/Vello paint) | Slowest (Trunk WASM + Chromium/WebGPU boot) | Local loopback/stdio RPC + live native frame loop (no per-frame polling) |

---

## 3. Global State & Test Isolation Strategy

Audit of existing process-global statics that break naive parallel or repeated in-process tests:

| Existing Global | Location | Risk | Proposed Isolation Contract |
|---|---|---|---|
| Per-app `OnceLock` bridges (`BRIDGE`, `EDITOR_BRIDGE`) | `apps/{econ-rts,level-editor,graph-editor,turnbased-rpg,svo-demo}/src/*` | Second test in same process cannot re-bind `OnceLock`, causing cross-test channel bleed | Headless app builders accept per-`App` `UiState` / `UiCommands` resources directly without calling `BRIDGE.set(...)`; keep `OnceLock` only in thin `main()` Dioxus entry points |
| `UI_POINTER_OVER`, `UI_POINTER_DRAGGING`, `UI_KEYBOARD_CAPTURED` | `crates/ui-shell/src/bridge.rs` | Concurrent tests mutating global atomics race on `UiInputGate` sync | Provide test-scoped RAII guard or resource-override mode in headless tests; serialize any test exercising the real global bridge atomics |
| `PAINT_TEST_LOCK: Mutex<()>` | `crates/ui-shell/src/native_ui.rs` | Blitz/Vello native paint tests share static counters and GPU/text context | Keep `native-ui` Blitz/Vello tests serialized under an explicit runner resource lock (or process-per-test fallback) |
| `E2E_SNAPSHOT_JSON`, `E2E_TERRAIN_ORACLE`, `ENABLED: OnceLock<bool>` | `apps/econ-rts/src/interaction.rs` (`wasm32`) | Browser page-level state only; safe per fresh page, but stale across soft-resets unless invalidated | Explicitly clear/version snapshot & oracle keys on scenario reset; require fresh page for any non-idempotent UI transition |

**Fallback Rule:** Whenever an app subsystem still relies on process-global state or a non-reentrant paint context, the runner falls back to **resource-locked serialization** or **fresh process/page restart**—never silent shared-state execution.

---

## 4. Dioxus Native (Blitz/Vello) vs. Web DOM Gating

Tests must **explicitly label** both their UI boundary tier and their [3-level interaction fidelity](#22-explicit-3-level-interaction-fidelity-contract) so gate-injection tests or Level 3 domain commands are never mistaken for real UI layout or pointer-routing tests:

1. **Gate-Injection Tier (In-Process Headless):** Drives `UiInputGate` (`pointer_over_ui`, `pointer_dragging_ui`, `keyboard_captured`) and `UiCommands` directly to verify 3D input capture priority (`UI_WIDGET > RTS_MARQUEE > CAMERA_RIG`), click-through prevention, and command ingestion without browser or GPU startup.
2. **Real Native UI Tier (`ui-shell --features native-ui`):** Verifies Blitz/Vello layout hit-testing, `HudOverlayLayout` click-through regions, tooltip hover, and keyboard focus capture on native desktop.
3. **Real Web DOM Tier (Playwright):** Authoritative gate for browser-only failure modes—CSS/DPR coordinate alignment, DOM focus stealing on RMB drag release, `contextmenu` suppression (`T5`), `data-canvas-dragging`, and Dioxus web reactive overlay projection (`#rts-projected-overlays`).

---

## 5. Independent CPU Oracle & Targeted Visual ROI Policy

### 5.1 Non-Self-Fulfilling CPU Oracle

- **Rule:** Expected pick winners, occlusion winners, and placement validity must be computed from **raw scene parameters** (archetype geometry spec, terrain geology/water elevation, camera transform/projection, DPR/viewport)—**never** by reading `hover_pick`, `placement_suitability`, or calling `validate_blueprint_placement` inside the oracle itself.
- **Canonical Visual-vs-Pick Alignment:** Expand `crates/sim-core/src/picking.rs::canonical_archetype_pick_bounds_match_procedural_volumes` to cover **all** `(ArchetypeId, stage)` entries in `build_all_stage_volumes()` (including construction stages `200..=202`, `HANDCART` stage `1`, `CAMPFIRE` stage `1`, `BERRY_BUSH` stage `0`, multi-stage `GROUND_PILE`/`STOCKPILE`/`FARM_PLOT`), plus local-origin offset checks, and gate CI on `cargo test -p sim-core --features bevy`.
- **Marquee Policy Preservation:** `econ-rts` marquee selection projects friendly mobile unit positions to viewport space without ray occlusion; the marquee oracle tests that exact documented policy and does not alter it.

### 5.2 Targeted Visual ROI & GPU Checks

- Reserve pixel/screenshot checks strictly for failure modes invisible to CPU geometry: SVO ray-march shading, TLAS instancing/LOD switches, volumetric/debug heatmaps, and Dioxus overlay compositing (`level-editor` 7 baselines + targeted `econ-rts` ROI captures).
- **Forbid** per-frame GPU readbacks or live VLM screen scraping in automated gates.
- **Proposed fail-closed baseline policy (`IT-2`):** Missing visual baselines should fail loudly (exit non-zero) unless the existing Node script flag `--update` (`apps/level-editor/e2e/verify-visual-baseline.mjs --update`, or an explicit runner pass-through to `--update`) is passed. *(Current behavior still creates missing baselines silently until `IT-2` is approved and implemented.)*

---

## 6. Agent / Live-Debugger Workflow (`tools/context-test-mcp` & Actionable Slice `IT-6`)

> **Governing Principle: The agent orchestrates experiments, not the simulation/frame loop.** Compound interaction sequences (`interaction_run`) and bounded predicates (`wait_until` with `max_ticks` / `max_frames` / `timeout_ms`) execute **locally inside the driver/app** rather than round-tripping per-frame RPCs, returning structured step-indexed boundary diagnostics (`pointer_capture`, `raycast_target`, `selected`, `command_enqueued`, `worker_task`) so failures isolate the exact broken subsystem boundary without screenshot scraping.

Live agent debugging is a first-class deliverable in `IT-6` built around **`tools/context-test-mcp`** (evaluating the official Rust MCP SDK [`modelcontextprotocol/rust-sdk`](https://github.com/modelcontextprotocol/rust-sdk) / `rmcp`) as a **thin adapter over the Shared Rust Test API**. It routes identically to the Native BRP Adapter (Candidate B, preferred), narrow loopback/stdio fallback (Candidate C), headless In-Process Driver, and existing Web Playwright (`?e2e=1`) Browser Adapter—**never** polling per frame and **never** exposing arbitrary stock BRP writes.

### 6.1 Consolidated Agent-Facing MCP Capability Surface

Capabilities are organized around agent intent. To avoid tool-definition bloat in agent context windows, **related operations should be consolidated into a compact set of ergonomic MCP tools** (e.g., parameter-dispatched or grouped tools covering each intent group below) rather than registering dozens of redundant low-level endpoints:

| Intent Group | Semantic Capabilities Covered | Notes & Underlying Contract |
|---|---|---|
| **Application & scenario management** | `app_launch`, `app_attach`, `app_status`, `scenario_list`, `scenario_load`, `scenario_reset`, `app_stop` | Session handshake, lease/TTL, `build_fingerprint` check, deterministic fixture load, clean teardown |
| **World inspection** | `world_query`, `entity_inspect`, `world_project`, `world_raycast`, `world_snapshot`, `world_diff`, `voxel_inspect` | Read-only ECS + non-`Reflect` `SimWorld` / SVO probes; real `Camera::world_to_viewport` & app-specific raycasts |
| **Interaction** | `input_click`, `input_drag`, `input_key`, `camera_set`, `camera_focus`, `ui_inspect`, `interaction_run` | Enforces the [3-level interaction fidelity contract](#22-explicit-3-level-interaction-fidelity-contract); `interaction_run` executes compound multi-step sequences locally in one RPC |
| **Simulation & diagnostics** | `simulation_pause`, `simulation_step`, `wait_until`, `assert_state`, `diagnostics_read`, `trace_record`, `trace_replay`, `test_run` | Explicit `SimControl` / `ManualDuration` stepping, local bounded `wait_until`, structured boundary diagnostics, deterministic trace export/replay, and `cargo test` execution |

When targeting a live native Bevy process, these consolidated MCP tools map onto the narrow server-allowlisted `ctx_e2e/*` transport endpoints (`ctx_e2e/discover`, `ctx_e2e/load_fixture`, `ctx_e2e/snapshot`, `ctx_e2e/project`, `ctx_e2e/act_batch`, `ctx_e2e/wait_condition`, `ctx_e2e/export_trace`, `ctx_e2e/reset`)—never stock BRP mutation methods.

### 6.2 Bounded Agent Debugging Loop & Transport Backends

1. **Session Start & Lifecycle Handshake:** Launch or attach (`app_launch` / `app_attach`) with explicit session ID, lease/TTL, hard per-op and session timeout watchdogs, `build_fingerprint`, viewport/DPR, and allowlisted semantic capabilities.
2. **Load Known Fixture:** Reset/load a deterministic fixture preset (`scenario_load` / `scenario_reset`) and wait for the ready barrier (`state_hash`, entity alias map, camera revision).
3. **Local Compound Execution (No Per-Frame RPC):** Submit multi-step sequences (`interaction_run`) and bounded predicates (`wait_until` with `max_ticks`, `max_frames`, `timeout_ms`) with requested diagnostic channels (`input_capture`, `raycast`, `commands`, `worker_task`, `inventory`) to execute locally inside the driver/app—zero `sleep`.
4. **Structured Boundary Diagnostics, Trace & Pure-Rust Regression:** On failure, inspect the step-indexed boundary report (`pointer_capture`, `raycast_target`, `selected`, `command_enqueued`, `worker_task`) + `LogRingBuffer` tail + `FrameMetrics`; export and minimize the replayable trace (`trace_record` / `trace_replay`), verify deterministic replay in the `IT-1a` Rust driver, and emit **one focused pure-Rust `cargo test` regression** (see worked walkthrough in [02-scenario-contract-and-runner-design.md §3](./02-scenario-contract-and-runner-design.md#3-worked-agent-repro-to-one-focused-rust-regression-loop)).
5. **Clean Teardown:** Release input captures, expire session lease, and shut down ephemeral native/browser processes deterministically on detach or timeout (`app_stop`).

| Comparison Axis | Path A (`IT-0` BRP GO — Candidate B, Preferred): `tools/context-test-mcp` over Allowlisted BRP + In-Process + Browser | Path B (`IT-0` BRP NO-GO — Candidate C, Fallback): `tools/context-test-mcp` over Narrow Loopback/Stdio (or Zero-Listener In-Process/CLI) + Browser |
|---|---|---|
| **Unified Agent Interface** | Same `tools/context-test-mcp` consolidated MCP tools & Shared Rust Test API | Identical `tools/context-test-mcp` consolidated MCP tools & Shared Rust Test API (zero change to agent workflows or scenarios) |
| **Live Interaction Capability** | Live attach/inspect/local compound execution against an opt-in running native window (`e2e-brp` loopback ephemeral port + server-allowlisted `ctx_e2e/*`, **no arbitrary stock BRP**) + In-Process Rust + Web Playwright | Candidate C narrow loopback/stdio transport for opt-in native sessions **or**, when live native attach is disabled (zero-listener mode), **cannot attach live to an already-running interactive desktop GUI window** — live visual/DOM debugging runs via Web Playwright and native debugging runs via spawned In-Process/CLI sessions |
| **Security & Determinism** | `cfg(all(not(target_arch = "wasm32"), feature = "e2e-brp"))` + explicit runtime opt-in; `5 / 5` stock BRP ECS write methods refused server-side; explicit `SimControl` stepping (`RemoteLast` is frame ack only) | Zero `bevy_remote` surface (and zero native network listener when running in In-Process/CLI + Web mode); exact `ManualDuration` determinism in headless Rust |
| **Role** | Live native window debugging + headless Rust driver + Web Playwright DOM/WebGPU + pure-Rust `cargo test` regression export | Primary CI backbone + headless/narrow native repros + Web Playwright live browser debugging + pure-Rust `cargo test` regression export |
