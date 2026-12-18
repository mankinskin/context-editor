# 03 — Phased Implementation & Verification Slices

> **Status: Gate A Scope Approved (`2026-12-18`) — Unimplemented (`IT-1a` & Optional `IT-0` Ready to Start)**
> Part of the [Interaction Testing Track](./README.md). Prioritizes a thin first proof on `econ-rts`, a second-app proof on `level-editor`, regression-free migration of existing suites, minimal onboarding of the 3 uncovered apps, and explicit deferral of optional extensions.
>
> **Gate A (`G-A1`–`G-A5`) is approved for implementation scope (`2026-12-18`); no slices are implemented yet.** `IT-1a` and optional parallel `IT-0` are unblocked to start (see locked dispositions in [README.md](./README.md#gate-a-scope-decisions-approved-2026-12-18--unimplemented)). `Gate B-BRP` (`IT-0` Go/No-Go), `G-A5` baseline threshold hardening, `Gate B` (`IT-7`), and `Plan 03 P1.7` remain open.

---

## Slice Overview & Dependency Chain

```
 [Gate A Approved (2026-12-18): G-A1(a), G-A2(a), G-A3(b), G-A4(a), G-A5]
        │
        ├──► IT-0 (Optional, Parallel 3-Candidate MCP/Transport Spike — Go/No-Go) ─┐
        │          A: stock bevy_brp_mcp | B [Pref]: context-test-mcp + BRP        │
        │          C [Fallback]: context-test-mcp + narrow loopback/stdio          │
        │          (Zero dependency to start IT-1a / IT-1b / IT-2 / IT-3)          │
        │                                                                          ▼
        └──► IT-1a (Thin First Proof: Shared Rust Test API + econ-rts Loop) ──┬──► IT-6 (Unified tools/context-test-mcp
                   │  [Starts immediately after Gate A — no P1.7/L4/BRP]      │          Agent Driver & Repro→Rust)
                   │                                                          │
                   ├──► IT-1b (Broader Flow A Regressions + CPU Oracle) ──────┼──► IT-4 (Browser Suite Migration)
                   │                                                          │       ▲          ▲
                   ├──► IT-2  (tools/xtask Fingerprint Cache + DAG Runner) ───┼───────┘          │
                   │                                    │                     │                  │
                   └──► IT-3  (Second App Proof: level-editor Reuse) ─────────┴──► IT-5 (3 Uncovered Apps
                                                                                         + Full Bounds Audit)

 Deferred / Out of Initial Commitment: IT-7 (GPU ROI smoke, trace delta-minimizer CLI, full native-ui app harness)
```

*Sequencing & Parallelism Policy (`G-A4` & `G-A2`):*
- **Immediate First Proof (`IT-1a`):** Starts immediately after Gate A implementation scope approval **without waiting for `Plan 03 P1.7` browser revalidation, L4 human playtest repeat, slow browser suites, or `IT-0`/BRP**, building the Shared Rust Test API (scenarios, 3-level interaction, probes, traces) that `tools/context-test-mcp` wraps.
- **Parallelism & Narrow Serialization:** Test-only `econ-rts` work (`apps/econ-rts/tests/**`, non-overlapping helpers) and non-overlapping crates/apps (`kernel-test-support`, optional `kernel-test-driver`, `level-editor`, `tools/xtask`) run in parallel with `P1.7`. Coordinate/serialize **only actual competing file writes** (e.g., overlapping edits in `apps/econ-rts/src/**` or `apps/econ-rts/e2e/**`) and **concurrent competing workspace/Trunk builds**.
- **Unchanged `P1.7` Obligations & No Automatic Full Reruns:** All `Plan 03 P1.7` gates remain active and unchanged; adding test-only instrumentation or harnesses runs targeted verification and does **not** trigger an automatic full browser/slow suite rerun.
- **`IT-0` Optional & Parallel:** `G-A2`/`IT-0` has zero dependency to start `IT-1a` or `IT-1b`; its Go/No-Go outcome selects the native backend (Candidate B allowlisted BRP vs. Candidate C narrow loopback/stdio fallback) inside `tools/context-test-mcp` in `IT-6`.

---

## Slice `IT-0` — Optional Parallel 3-Candidate Comparative MCP/Transport Spike (Go/No-Go)

- **Owner:** Engine & Systems Architect (contract & security) + Gameplay/Tooling Engineer (spike)
- **Dependencies:** Gate A approved (`G-A2 = (a)` — unimplemented). **Optional & parallel; never blocks `IT-1a`, `IT-1b`, `IT-2`, or `IT-3`.**
- **Candidate `WRITE_SCOPE`:** Isolated throwaway branch or `crates/experimental` spike harness (no default workspace deps, no `Cargo.toml` changes in kernel crates, no release/WASM changes)
- **Shared Minimal End-to-End Demonstration (Required Across All 3 Candidates):**
  1. Launch `econ-rts` (opt-in native debug/test build).
  2. Load deterministic scenario (`econ-rts/worker-harvest` / valley fixture, fixed seed).
  3. Inspect worker entity & project world-to-screen coordinates via real Bevy camera (`Camera::world_to_viewport`).
  4. Select worker via real pointer-click (Level 2 semantic input injecting real Bevy pointer move + mouse button messages).
  5. Issue contextual `RMB` order on target resource deposit.
  6. Advance simulation with bounded `wait_until` (`max_ticks`) & verify observable harvest/task progress (with structured boundary diagnostics).
  7. Export reproducible trace JSON.
  8. Replay trace deterministically through the headless Rust test driver (`state_hash()` parity).
- **Three Evaluated Candidates:**
  - **Candidate A — Existing `bevy_brp_mcp` (`v0.19.0`):** Baseline functionality, reflection limitations (`SimWorld` non-`Reflect` tables/ledgers, `Camera::computed` `#[reflect(ignore)]`), and integration cost reference.
  - **Candidate B — Custom Rust MCP (`tools/context-test-mcp`, evaluating official Rust MCP SDK [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk)) over BRP (`bevy_remote` `0.18.1` + server-allowlisted `ctx_e2e/*` methods):** **Preferred architecture**. Specifically verifies whether custom `RemoteMethods` configuration or HTTP middleware cleanly enforces `5 / 5` stock write refusal given that `RemotePlugin::default()` exposes arbitrary writes and `RemotePlugin::empty()` is private in Bevy `0.18.1`.
  - **Candidate C — Custom Rust MCP (`tools/context-test-mcp`) over a narrow dedicated loopback/stdio transport (plus in-process/CLI backend):** Fallback architecture if `bevy_remote` `0.18.1` fails the server-side write-refusal or isolation gate.
- **Verification Checks & Measurable Exit Criteria:**
  - For Candidate B (`bevy_remote` `0.18.1`): direct HTTP POST to `world.spawn_entity`, `world.despawn_entity`, `world.insert_components`, `world.mutate_components`, and `world.mutate_resources` returns explicit refusal/method-not-found (`5 / 5` stock write endpoints refused); `rpc.discover` lists allowlisted methods only.
  - Default & `--release` builds and `wasm32-unknown-unknown` check compile with **zero** listener symbols.
  - All evaluated candidates record measured idle/active per-frame overhead, lockfile compatibility with pinned `bevy = 0.18.1`, and complete the 8-step end-to-end demonstration without per-frame RPC polling.
- **Decision Gate (Gate B-BRP):**
  - **GO for BRP (Candidate B wins):** `IT-6` builds `tools/context-test-mcp` with the allowlisted Native BRP Adapter + In-Process Driver + Browser Adapter.
  - **NO-GO for BRP (Candidate C selected):** Discard `bevy_remote` cleanly and `IT-6` builds `tools/context-test-mcp` with Candidate C's narrow dedicated loopback/stdio transport + In-Process/CLI + Browser Adapter (documenting the zero-listener capability boundary whenever live native attach is disabled).
- **Finished Definition:** Written 3-candidate comparative Go/No-Go report recorded in this track; throwaway code removed or isolated behind explicit opt-in with zero default impact.

---

## Slice `IT-1a` — Narrow Thin First Proof: `econ-rts` Single Deterministic Loop *(Recommended First Proof)*

- **Owner:** Simulation & Gameplay Engineer + Engine & Systems Architect (contract review)
- **Dependencies:** Gate A approved (`G-A1 = (a)`, `G-A4 = (a)` — unimplemented). **No dependency on `P1.7` browser revalidation, L4 repeat, slow browser suites, or `IT-0`/BRP.** Runs in parallel with `IT-0` and establishes the Shared Rust Test API wrapped by `tools/context-test-mcp`.
- **Candidate `WRITE_SCOPE` (supports `G-A1` with optional driver split):**
  - If `G-A1 = (a)` (approved): new dev-only `crates/kernel-test-support/**` (plus optional `crates/kernel-test-driver/**` if separating Bevy plugin/schedule dependencies from lightweight scenario/probe/trace contracts proves cleaner) + `apps/econ-rts/tests/**` (plus minimal headless plugin wiring in `apps/econ-rts/src/{main.rs,interaction.rs}` only if needed, coordinated against any competing `P1.7` edit).
  - If `G-A1 = (b)` (archived fallback): test-only helper module & proof test inside `apps/econ-rts/tests/**` (zero new workspace crates; extract shared helpers only if proven across apps in `IT-3`).
- **Deliverables:**
  1. Minimal transport-free Shared Rust Test API & headless driver primitives: scenario & 3-level interaction fidelity contract (`physical_input`, `semantic_input`, `domain_command`), structured boundary diagnostic channels (`input_capture`, `raycast`, `commands`, `worker_task`, `inventory`), replayable trace schema, `ManualDuration` clock, mock `PrimaryWindow` (logical viewport + DPR), raw Bevy input message emitters (`CursorMoved`, `MouseButtonInput`) injected before `InputSystems`, `ActionAck`, and bounded condition waiter (`wait_until`).
  2. Production-schedule boot for `econ-rts` running real `InputSystems`, `KernelInputPlugin`, `CameraRigPlugin`, `SimBevyPlugin` (`SimSet::*`), `TransformSystems::Propagate`, and `CameraUpdateSystems` without `OnceLock` cross-test bleed.
  3. **One thin deterministic end-to-end proof test (`econ-rts/worker-harvest`):** resolve one deterministic visible entity point via Level 2 semantic input → project via real Bevy camera → emit real raw Bevy messages → exact unit selection → real `RMB` order on target deposit → bounded `wait_until` (`max_ticks: 40`) for observable sim progress, verifying `state_hash()` preservation and boundary diagnostics.
- **Verification Checks & Measurable Exit Criteria:**
  - `cargo test -p econ-rts` passes all existing `10` tests **plus** the new thin proof test (`0` wall-clock sleeps, `0` bypassed schedules, zero MCP/browser/LLM dependencies).
  - `cargo test -p sim-core --features bevy` and `p0_lockstep_hash --scenario all` remain **bit-identical** (`state_hash()` untouched).
  - `cargo check --workspace --target wasm32-unknown-unknown` passes cleanly.
  - Finite-sample reliability baseline recorded: `0 / 10` observed failures across `10` consecutive isolated runs (`retries = 0`, explicit seed logged) plus cold/warm wall-clock baseline recorded (do **not** trigger an automatic full browser/slow suite rerun).
- **Finished Definition:** First useful production-schedule Rust interaction proof and Shared Rust Test API core land cleanly with recorded cold/warm timings and zero regression to existing `L1` gates.

---

## Slice `IT-1b` — Broader Flow A Regressions & Independent CPU Oracle (`econ-rts`)

- **Owner:** Simulation & Gameplay Engineer + QA, Determinism & Perf Director
- **Dependencies:** `IT-1a` (coordinate/serialize only actual competing writes/builds on `apps/econ-rts/src/**` with `P1.7`).
- **Candidate `WRITE_SCOPE`:** `apps/econ-rts/tests/**`, `apps/econ-rts/src/interaction.rs` (only if fixture/resource wiring needed), `crates/kernel-test-support/**` (and optional `crates/kernel-test-driver/**` if split)
- **Deliverables:**
  1. Independent CPU oracle (geometry/terrain math free of `hover_pick` and `validate_blueprint_placement`).
  2. Full worked **Flow A** ([02-scenario-contract-and-runner-design.md §2.1](./02-scenario-contract-and-runner-design.md#21-worked-flow-a--econ-rts-real-pointer-orders-occlusion-cap-saturation--placement)): 6-unit `DirectSquad` cap=5 saturation, recycled-generation `ContextualOrder` with observable economic progress, overlap + terrain occlusion, UI gate click-through negative check, valid/invalid/paused/possessed placement, marquee projection parity, and DPR `1.0` / `2.0` checks.
- **Verification Checks & Measurable Exit Criteria:**
  - `cargo test -p econ-rts` passes existing `10` tests + `IT-1a` + full Flow A suite (`0` wall-clock sleeps).
  - Finite-sample isolation check passes: `0 / 3` failures in A–B–A + `0 / 5` ordering discrepancies across forward, reverse, and `3` explicit seeds (`[0xA11CE, 0xB0B0, 0xCAFE]`), `retries = 0`; cold/warm baseline timings recorded for `G-A5` calibration.
- **Finished Definition:** Full `econ-rts` Flow A regressions execute deterministically through production schedules with an independent CPU oracle and recorded finite-sample baselines.

---

## Slice `IT-2` — Input-Content Fingerprinted Build Cache, DAG Runner & Isolation Verifier

- **Owner:** QA, Determinism & Perf Director + Tooling Engineer
- **Dependencies:** `IT-1a`, Gate A approved (`G-A3 = (b)` — Rust `xtask` + Playwright leaves, unimplemented). Runs in parallel with `IT-1b` and `IT-3`.
- **Candidate `WRITE_SCOPE`:** New workspace runner (`tools/xtask/**`), `apps/level-editor/e2e/lib/harness.mjs` (shared fingerprint/warm-browser helpers), `apps/level-editor/e2e/verify-visual-baseline.mjs` (proposed fail-closed missing-baseline fix preserving `--update`), `apps/econ-rts/src/interaction.rs` (`build_fingerprint` exposure, coordinated if competing with `P1.7`)
- **Deliverables:**
  1. Input-content fingerprint hashing actual bytes of all build inputs—tracked (staged & unstaged), untracked non-ignored input files (`crates/`, `apps/<target>/`, `Cargo.toml`, `Cargo.lock`, `Trunk.toml`, `index.html`, web JS/CSS, shipped `assets/`), profile, features, target, rustc version, and build-affecting env vars—excluding generated build outputs (`target/`, `dist/`, reports), replacing the static `-p1.7` build-ID suffix check.
  2. DAG runner supporting static validation (cycles, missing nodes/fixtures/baselines), `--filter` prerequisite closure, resource-constrained parallelism, `PASS`/`FAIL`/`BLOCKED`/`SKIPPED`/`UNAVAILABLE` reporting (JSON + JUnit), watchdog timeout handling, and actionable exit codes (`0`–`5`).
  3. Deduplicate `p0_lockstep_hash` (`--scenario all` cached per fingerprint) and implement the **proposed** fail-closed missing-baseline check in `apps/level-editor/e2e/verify-visual-baseline.mjs` using its existing `--update` flag (if the runner exposes a baseline-refresh option, reuse `--update` directly or explicitly map/forward it to `--update`).
  4. Automated finite-sample isolation verifier (`--check-isolation`: `1` A–B–A (`3` runs), `5` orderings with explicit seeds `[0xA11CE, 0xB0B0, 0xCAFE]`, focused single-scenario runs, `retries = 0`).
- **Verification Checks & Measurable Exit Criteria:**
  - Deliberately stale `dist/` or an unbuilt staged/unstaged/untracked build-input edit triggers exit code `4` (never silent pass).
  - Deliberately cyclic or missing-baseline DAG triggers exit code `2` before launching any browser (unless `--update` is passed).
  - Deliberately failing an upstream node marks downstream dependents `BLOCKED` while unrelated branches still execute and report `PASS`/`FAIL`.
  - Cold vs. warm timing counters recorded on a fixed workload (calibrating `G-A5` budgets before hardening); `0` duplicate `trunk build` or `p0_lockstep_hash` invocations per run.
- **Finished Definition:** Runner orchestrates existing L1 + L2 nodes cleanly with verified input-content fingerprinting, finite-sample isolation checks, and machine-readable reports—without breaking existing standalone script invocations.

---

## Slice `IT-3` — Second App Proof: `apps/level-editor` In-Process & Gizmo/Undo Contract

- **Owner:** Editor & UI Engineer + QA, Determinism & Perf Director
- **Dependencies:** `IT-1a` (not blocked on `IT-1b` or `IT-2`).
- **Candidate `WRITE_SCOPE`:** `apps/level-editor/src/{bootstrap.rs,main.rs,world/state.rs}` (per-`App` resource wiring + structured read-only readiness probe), `apps/level-editor/tests/**`, plus minimal shared helper updates/split across `crates/kernel-test-support/**` (and optional `crates/kernel-test-driver/**` if separating Bevy schedule/plugin dependencies proves cleaner across two apps).
- **Deliverables:**
  1. Reuse the `IT-1a` headless driver contract on `level-editor` under either `G-A1` choice (`(a)` direct reuse of `crates/kernel-test-support`; `(b)` prove the same contract locally and promote only the minimal proven shared helpers).
  2. Headless production-schedule E2E proof for `level-editor` exercising distinct **static SVO DDA + `VoxelVolumeInstance` local-SVO picking** (`resolve_pick_with_instances`).
  3. Worked **Flow B** ([02-scenario-contract-and-runner-design.md §2.2](./02-scenario-contract-and-runner-design.md#22-worked-flow-b--level-editor-dynamic-instance-pick-gizmo-drag--undo)): `Dynamic Entities` preset → raycast pick `Shared Crate A` → gizmo handle drag via raw pointer messages → transform delta assertion → `Undo`/`Redo` bit-exact restoration + `SceneManifest` round-trip.
  4. Structured readiness state (replacing fragile HUD text scraping in browser tests) and explicit global-state isolation for `EDITOR_BRIDGE`.
- **Verification Checks & Measurable Exit Criteria:**
  - `cargo test -p level-editor` passes all existing `7` tests plus new in-process gizmo/picking/undo E2E scenarios.
  - Focused single-scenario execution (`--scenario level_editor_gizmo_undo`) passes standalone with zero prior-test state; finite-sample isolation check passes `0 / 3` A–B–A failures + `0 / 5` ordering discrepancies (`[0xA11CE, 0xB0B0, 0xCAFE]`, `retries = 0`).
  - Existing `node apps/level-editor/e2e/verify-behavioral.mjs` (`T1–T10`) continues to pass with zero regressions.
- **Finished Definition:** Shared driver contract proven across **two distinct apps** (`econ-rts` analytical picking + `level-editor` SVO DDA/instance picking) under either `G-A1` alternative with zero kernel coupling.

---

## Slice `IT-4` — Regression-Free Browser Suite Migration (`econ-rts` & `level-editor`)

- **Owner:** QA, Determinism & Perf Director + Editor & UI Engineer
- **Dependencies:** `IT-1b`, `IT-2`, `IT-3` (coordinate/serialize competing writes/builds on `apps/econ-rts/e2e/**` with `Plan 03 P1.7`; `P1.7` obligations remain unchanged).
- **Candidate `WRITE_SCOPE`:** `apps/econ-rts/e2e/**`, `apps/level-editor/e2e/**`, `apps/econ-rts/src/interaction.rs` (fixture hook only, read-only)
- **Deliverables:**
  1. Register `econ-rts` and `level-editor` Playwright suites as DAG leaf nodes reusing `harness.mjs` warm server/browser + `build_fingerprint` validation.
  2. Close audited `econ-rts` E2E gaps: exact selection equality in `picking-stress` (not mere `.some()`), 6-unit retinue-cap saturation fixture for `orders`, scatter-adjacent boundary checks, marquee projection & `Possessed` picking coverage, and replace remaining fixed `setTimeout` waits with condition barriers.
  3. De-couple `level-editor` `T1–T10` sequential page bleed using fresh `BrowserContext`/structured readiness probes so every `T*` passes standalone.
  4. Keep `--group picking-stress` explicit opt-in and preserve all existing CLI entry points during migration.
- **Verification Checks & Measurable Exit Criteria:**
  - Every `econ-rts` group (`legacy`, `picking`, `orders`, `badges`, `placement`, opt-in `picking-stress`) and every `level-editor` test (`T1–T10` + `7` visual baselines) passes both standalone and via DAG runner in a capable browser environment with `0` JS/WASM/WebGPU errors and `0` `UNAVAILABLE` required nodes.
  - Zero `setTimeout` gameplay waits remain in migrated interaction gates.
  - Measured cold/warm wall-clock delta vs. pre-migration baseline recorded in `results.json`.
- **Finished Definition:** Existing browser suites upgraded onto the shared scenario contract and DAG runner with zero coverage loss and verified isolation.

---

## Slice `IT-5` — Minimal Onboarding of 3 Uncovered Apps & Full Canonical Bounds Audit

- **Owner:** Editor & UI Engineer (`graph-editor`, `svo-demo`) + Simulation & Gameplay Engineer (`turnbased-rpg`, `sim-core`)
- **Dependencies:** `IT-2`, `IT-3`
- **Candidate `WRITE_SCOPE`:** `crates/sim-core/src/picking.rs`, `apps/{graph-editor,turnbased-rpg,svo-demo}/{tests,e2e}/**`
- **Deliverables:**
  1. Expand `crates/sim-core/src/picking.rs::canonical_archetype_pick_bounds_match_procedural_volumes` to assert bounds & origin alignment for **all** `(ArchetypeId, stage)` entries in `build_all_stage_volumes()` and wire `cargo test -p sim-core --features bevy` as a mandatory DAG L1 node.
  2. Add thin onboarding scenarios ([02-scenario-contract-and-runner-design.md §2.3](./02-scenario-contract-and-runner-design.md#23-minimal-per-app-onboarding-scenarios-uncovered-apps)) for `apps/graph-editor`, `apps/turnbased-rpg`, and `apps/svo-demo` (in-process smoke + minimal Playwright WebGPU boot/interaction smoke reusing `harness.mjs`).
- **Required Capable Environment (Browser Exits):**
  - Browser smoke verification **must** run in a capable environment providing: `trunk` + `wasm32-unknown-unknown` target (for fresh fingerprinted `dist/`), Node + Playwright + Chromium with an operational WebGPU adapter, and `xvfb-run` on headless Linux.
  - **`UNAVAILABLE` (exit code `3`) is NOT a successful exit:** If any required browser smoke node ends in `UNAVAILABLE`, `IT-5` remains incomplete until executed to `PASS` in a capable environment.
- **Verification Checks & Measurable Exit Criteria:**
  - `cargo test -p sim-core --features bevy` passes covering 100% of procedural volume stages in `build_all_stage_volumes()`.
  - All 5 workspace apps have at least one verified L1/in-process interaction check (`PASS`) and one L2 browser smoke node executed to `PASS` (`0` `FAIL`, `0` `BLOCKED`, `0` `UNAVAILABLE`) in the required capable environment with `0` console/WebGPU errors.
- **Finished Definition:** Documentation gap vs. `VERIFICATION-STRATEGY.md` closed; all 5 apps onboarded with thin, maintainable smoke coverage verified in a capable environment.

---

## Slice `IT-6` — Unified `tools/context-test-mcp` Live-Agent Driver & Repro-to-Regression Validation

- **Owner:** Engine & Systems Architect (interface & security contract) + Gameplay/Tooling Engineer + QA, Determinism & Perf Director
- **Dependencies:** `IT-1a` (Shared Rust Test API: scenario, 3-level interaction, probe, and trace core) + `G-A2` / `IT-0` 3-candidate verdict (Candidate B allowlisted BRP vs. Candidate C narrow loopback/stdio fallback). Optionally reuses `IT-2` `build_fingerprint` once landed.
- **Candidate `WRITE_SCOPE`:** `tools/context-test-mcp/**` (thin Rust MCP server binary over the Shared Rust Test API, strictly outside transport-free kernel crates), opt-in native adapter wiring (feature-gated & runtime opt-in), trace/replay helpers in `crates/kernel-test-support/**` (and optional `crates/kernel-test-driver/**`), and one worked pure-Rust regression test under `apps/econ-rts/tests/**` (or `apps/level-editor/tests/**`)
- **Deliverables (`tools/context-test-mcp` Unified Across Both `IT-0` Outcomes):**
  1. **Consolidated MCP Tool Surface & Local Execution Engine (`tools/context-test-mcp`):**
     - Built on the official Rust MCP SDK ([`modelcontextprotocol/rust-sdk`](https://github.com/modelcontextprotocol/rust-sdk) / `rmcp`) as a thin adapter over the Shared Rust Test API.
     - Exposes compact, intent-grouped MCP tools covering *Application & scenario management* (`app_launch`, `app_attach`, `app_status`, `scenario_list`, `scenario_load`, `scenario_reset`, `app_stop`), *World inspection* (`world_query`, `entity_inspect`, `world_project`, `world_raycast`, `world_snapshot`, `world_diff`, `voxel_inspect`), *Interaction* (`input_click`, `input_drag`, `input_key`, `camera_set`, `camera_focus`, `ui_inspect`, `interaction_run`), and *Simulation & diagnostics* (`simulation_pause`, `simulation_step`, `wait_until`, `assert_state`, `diagnostics_read`, `trace_record`, `trace_replay`, `test_run`) — consolidated to prevent tool-definition bloat.
     - Enforces local compound execution (`interaction_run`, `wait_until` with `max_ticks`/`max_frames`/`timeout_ms`, zero per-frame RPC polling), the [3-level interaction fidelity contract](./01-driver-architecture-and-boundaries.md#22-explicit-3-level-interaction-fidelity-contract), structured step-indexed boundary diagnostics (`pointer_capture`, `raycast_target`, `selected`, `command_enqueued`, `worker_task`), explicit session lifecycle (handshake, lease/TTL, watchdog timeouts, clean teardown), and deterministic trace export/replay.
  2. **Path A (`IT-0` BRP GO — Candidate B, Preferred):**
     - `tools/context-test-mcp` routes live native sessions through the **Native BRP Adapter** (`cfg(all(not(target_arch = "wasm32"), feature = "e2e-brp"))` + explicit runtime opt-in + loopback `127.0.0.1` ephemeral port + server-enforced `ctx_e2e/*` allowlist refusing `5 / 5` stock BRP mutation methods), alongside the **In-Process Driver** and **Browser Adapter** (Playwright `?e2e=1`).
  3. **Path B (`IT-0` BRP NO-GO — Candidate C, Fallback):**
     - `tools/context-test-mcp` keeps the **exact same consolidated MCP surface and Shared Rust Test API**, routing native sessions through Candidate C's **narrow dedicated loopback/stdio transport** (zero `bevy_remote` surface) alongside the **In-Process Driver** and **Browser Adapter** (Playwright `?e2e=1`).
     - **Explicit zero-listener capability boundary:** When live native attach is disabled (running `tools/context-test-mcp` solely over the In-Process/CLI Driver + Browser Adapter with zero native listener), agents **cannot** attach live to an already-running interactive desktop GUI window; live visual/DOM debugging runs via Web Playwright while native debugging uses spawned deterministic In-Process/CLI sessions.
  4. **Worked Agent Repro → Minimized Pure-Rust Regression ([02-scenario-contract-and-runner-design.md §3](./02-scenario-contract-and-runner-design.md#3-worked-agent-repro-to-one-focused-rust-regression-loop)):** Validate the full loop with a real agent session via `tools/context-test-mcp` producing one committed, minimized pure-Rust `#[test]` running via `cargo test` with zero MCP, browser, or LLM dependency.
- **Verification Checks & Measurable Exit Criteria:**
  - If Path A (Candidate B): direct HTTP refusal tests verify `5 / 5` stock BRP write endpoints (`world.spawn_entity`, `world.despawn_entity`, `world.insert_components`, `world.mutate_components`, `world.mutate_resources`) are refused server-side; default, `--release`, and `wasm32` builds contain zero listener symbols.
  - Both paths: `tools/context-test-mcp` executes the `econ-rts/worker-harvest` `interaction_run` locally with structured boundary diagnostics, enforced timeout watchdog, clean lifecycle teardown (zero orphaned processes/ports), and deterministic trace replay matching `IT-1a` Rust execution (`state_hash()` parity).
  - **Real Agent Session Validation:** A real agent debugging session runs end-to-end through `tools/context-test-mcp` (launch/attach → load fixture → local `interaction_run` + `wait_until` → inspect structured failure diagnostics → export trace → deterministic replay → minimize to **one focused pure-Rust regression `#[test]`**) and proves the focused test reproduces the target behavior and passes under `cargo test` with zero MCP/browser/LLM dependency and without triggering a full slow-suite rerun.
- **Finished Definition:** Unified `tools/context-test-mcp` live-agent driver works end-to-end over the Shared Rust Test API under whichever `IT-0` transport verdict holds, with clear security/capability boundaries and a validated agent repro → pure-Rust regression loop.

---

## Slice `IT-7` — Deferred / Optional Extensions *(Out of Initial Commitment)*

Explicitly deferred until `IT-1a`–`IT-6` are stable and separately authorized at Gate B:
- **Targeted GPU ROI Smoke Tests** (narrow offscreen shader/LOD/compositing verification for future Plan 03 `P4`–`P7` volumetric fluid, bone rigs, and 3-tier LOD visuals—never per-frame readbacks).
- **Automated Trace Delta-Minimization CLI** (automated ddmin reduction of recorded traces into minimal scenario files beyond the manual/agent-assisted minimization proven in `IT-6`).
- **Native `ui-shell` (`--features native-ui`) Full-App Blitz/Vello E2E Harness** beyond current unit-level paint tests.
