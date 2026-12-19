# 03 — Phased Implementation & Verification Slices

> **Status: Gate A Scope Approved (`2026-12-18`) — `IT-1a`, `IT-1b`, `IT-2`, `IT-3`, `IT-4` & `IT-4b` `QA_VERIFIED`; `IT-4c` `IN_PROGRESS`; `IT-0`, `IT-5`–`IT-7` `PENDING`**
> Part of the [Interaction Testing Track](./README.md). Prioritizes a thin first proof on `econ-rts`, a second-app proof on `level-editor`, regression-free migration of existing suites, Windows-native WSL2 browser execution (`IT-4b`), minimal onboarding of the 3 uncovered apps, and explicit deferral of optional extensions.
>
> **Gate A (`G-A1`–`G-A5`) is approved for implementation scope (`2026-12-18`).** `IT-1a`, `IT-1b`, `IT-2`, `IT-3`, `IT-4`, and `IT-4b` are implemented, contract-reviewed, and `QA_VERIFIED` (see [Slice `IT-4`](#slice-it-4--regression-free-browser-suite-migration-econ-rts--level-editor-qa_verified) and [Slice `IT-4b`](#slice-it-4b--wsl2-windows-native-browser-testing-backend-qa_verified); `IT-4` is not reopened, and `IT-4b` unblocks WSL2 browser validation). **Next action: `IT-4c`** (Rust behavioral consolidation); optional parallel `IT-0` and follow-on slices `IT-4c`, `IT-5`–`IT-7` remain **`PENDING`** (see locked dispositions in [README.md](./README.md#gate-a-scope-decisions-approved-2026-12-18)). `G-A5` thresholds remain unhardened; `Gate B-BRP` (`IT-0` Go/No-Go), `Gate B` (`IT-7`), and `Plan 03 P1.7` remain open.

---

## Slice Overview & Dependency Chain

```
 [Gate A Approved (2026-12-18): G-A1(a), G-A2(a), G-A3(b), G-A4(a), G-A5]
        │
        ├──► IT-0 (Optional, Parallel 3-Candidate MCP/Transport Spike — Go/No-Go) ─┐
        │          A: stock bevy_brp_mcp | B [Pref]: context-test-mcp + BRP        │
        │          C [Fallback]: context-test-mcp + narrow loopback/stdio          │
        │          (Zero dependency to start IT-1a / IT-1b / IT-2 / IT-3 / IT-4b)  │
        │                                                                          ▼
        └──► IT-1a (Thin First Proof: Shared Rust Test API + econ-rts Loop) ──┬──► IT-6 (Unified tools/context-test-mcp
                   │  [Starts immediately after Gate A — no P1.7/L4/BRP]      │          Agent Driver & Repro→Rust)
                   │                                                          │
                   ├──► IT-1b (Broader Flow A Regressions + CPU Oracle) ──────┼──► IT-4 (Browser Suite Migration, QA_VERIFIED)
                   │                                                          │       ▲    │
                   ├──► IT-2  (tools/xtask Fingerprint Cache + DAG Runner) ───┼───────┴────┼──► IT-4b (QA_VERIFIED:
                   │                                    │                     │            │          WSL2 Windows-Native
                   │                                    │                     │            │          Browser Backend)
                   │                                    │                     │            │                 │
                   │                                    │                     │            │ (unblocks WSL2  │
                   │                                    │                     │            │   browser E2E)  ▼
                   └──► IT-3  (Second App Proof: level-editor Reuse) ─────────┴────────────┴──► IT-4c (Rust consolidation)
                                                                                                             ▼
                                                                                                        IT-5 (3 Uncovered Apps
                                                                                                      + Full Bounds Audit)
                                                                                 [IT-5 headless/bounds work & IT-0 unaffected]

 Deferred / Out of Initial Commitment: IT-7 (GPU ROI smoke, trace delta-minimizer CLI, full native-ui app harness)
```

*Sequencing & Parallelism Policy (`G-A4` & `G-A2`):*
- **Immediate First Proof (`IT-1a`):** Starts immediately after Gate A implementation scope approval **without waiting for `Plan 03 P1.7` browser revalidation, L4 human playtest repeat, slow browser suites, or `IT-0`/BRP**, building the Shared Rust Test API (scenarios, 3-level interaction, probes, traces) that `tools/context-test-mcp` wraps.
- **Completed Browser Slice (`IT-4b` Before `IT-5`, `QA_VERIFIED`):** `IT-4b` depended on `IT-2` and `IT-4` (without reopening `IT-4`) and preceded `IT-5`. With `IT-4b` `QA_VERIFIED`, WSL2 browser validation is unblocked and **`IT-4c`** is the next slice (independent headless/bounds work and parallel `IT-0` remain unaffected).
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

## Slice `IT-1a` — Narrow Thin First Proof: `econ-rts` Single Deterministic Loop *(`QA_VERIFIED`)*

- **Status (`2026-12-18`):** **`QA_VERIFIED`** — 10 isolated `rtk cargo test -p econ-rts --test worker_harvest_proof` processes passed (`0 / 10` failures; no retries; configured scenario seed `0x17C0_FFEE`); `rtk /home/linus/.cargo/bin/spec health --all --json` checked 15 specs with `issues_count: 0`. Regression evidence: `rtk cargo test -p econ-rts` (11 passed), `rtk cargo test -p sim-core --features bevy` (30 passed), `rtk cargo run -p sim-core --example p0_lockstep_hash -- --scenario all` (canonical hash `0x94119e1ba1ce9a8d`, matching the existing expected native hash), and `rtk cargo check --workspace --target wasm32-unknown-unknown` passed.
- **G-A5 baseline (`2026-12-18`):** Cold `3.60s` wall / `0.12s` in-binary (prior measured baseline supplied for this gate); warm 10-process sample `0 / 10` failures, median `0.439s` wall / `0.12s` in-binary. This re-verification started with cached build artifacts; its first observed invocation was `0.469s` wall / `0.12s` in-binary and did not independently reproduce the cold measurement. These are calibration baselines only; G-A5 performance thresholds remain unhardened.
- **Implemented Contract & Living Specs:**
  - `crates/kernel-test-support` (`context-editor/kernel/test-support`, UUID `f0134321-8a91-4d98-848c-beb8560fcb05`): dev-dependency-only crate (`bevy-driver` default feature + `--no-default-features` pure transport-free core) with zero production kernel reverse-deps and zero MCP/HTTP/`bevy_remote`/WebSocket/`wgpu`/`bevy_render`/`bevy_winit`/`dioxus`/`ui-shell`/Playwright deps. `HeadlessCorePlugins` calls `app.init_asset::<bevy::mesh::Mesh>()` so Bevy `0.18.1` `CameraPlugin` (`calculate_bounds`) executes cleanly without `bevy_render` or `wgpu`.
  - `apps/econ-rts` (`context-editor/apps/econ-rts`, UUID `1daba916-0e4f-4677-89b7-062c4f37c565`): shared `apps/econ-rts/src/lib.rs` (`configure_econ_rts_core`, `EconRtsChannels`, `EconRtsChannelHandles`) and `push_rts_snapshot` reading `ui_state.handle().snapshot()` remove `BRIDGE` `OnceLock` coupling from headless runs.
  - `apps/econ-rts/tests/worker_harvest_proof.rs`: end-to-end deterministic proof running real `InputSystems` → `KernelInputPlugin` → `CameraRigPlugin` → `SimSet`, independent CPU oracle projection & ray-bounds winner checks (free of `hover_pick`), Level 2 `SemanticInput` LMB selection + contextual RMB order on a recycled-generation deposit (`generation >= 2`), bounded `wait_until` with `WaitPolicy::new(40, 40, None)` (`max_ticks: 40`, `max_frames: 40`) for full `Timber` harvest + `TREE_STUMP` depletion, `TraceRecord` JSON round-trip, and bit-identical `state_hash()` parity across two independent runs.
- **Owner:** Simulation & Gameplay Engineer + Engine & Systems Architect (contract review)
- **Dependencies:** Gate A approved (`G-A1 = (a)`, `G-A4 = (a)`). **No dependency on `P1.7` browser revalidation, L4 repeat, slow browser suites, or `IT-0`/BRP.** Runs in parallel with `IT-0` and establishes the Shared Rust Test API wrapped by `tools/context-test-mcp`.
- **Candidate `WRITE_SCOPE` (supports `G-A1` with optional driver split):**
  - If `G-A1 = (a)` (approved): new dev-only `crates/kernel-test-support/**` (plus optional `crates/kernel-test-driver/**` if separating Bevy plugin/schedule dependencies from lightweight scenario/probe/trace contracts proves cleaner) + `apps/econ-rts/tests/**` (plus minimal headless plugin wiring in `apps/econ-rts/src/{main.rs,interaction.rs}` only if needed, coordinated against any competing `P1.7` edit).
  - If `G-A1 = (b)` (archived fallback): test-only helper module & proof test inside `apps/econ-rts/tests/**` (zero new workspace crates; extract shared helpers only if proven across apps in `IT-3`).
- **Deliverables:**
  1. Minimal transport-free Shared Rust Test API & headless driver primitives: scenario & 3-level interaction fidelity contract (`physical_input`, `semantic_input`, `domain_command`), structured boundary diagnostic channels (`input_capture`, `raycast`, `commands`, `worker_task`, `inventory`), replayable trace schema, `ManualDuration` clock, mock `PrimaryWindow` (logical viewport + DPR), raw Bevy input message emitters (`CursorMoved`, `MouseButtonInput`) injected before `InputSystems`, `ActionAck`, and bounded condition waiter (`wait_until`).
  2. Production-schedule boot for `econ-rts` running real `InputSystems`, `KernelInputPlugin`, `CameraRigPlugin`, `SimBevyPlugin` (`SimSet::*`), `TransformSystems::Propagate`, and `CameraUpdateSystems` without `OnceLock` cross-test bleed.
  3. **One thin deterministic end-to-end proof test (`econ-rts/worker-harvest`):** resolve one deterministic visible entity point via Level 2 semantic input → project via real Bevy camera → emit real raw Bevy messages → exact unit selection → real `RMB` order on target deposit → bounded `wait_until` using `WaitPolicy::new(40, 40, None)` (`max_ticks: 40`) for observable sim progress, verifying `state_hash()` preservation and boundary diagnostics.
- **Verification Checks & Measurable Exit Criteria:**
  - `cargo test -p econ-rts` passes all existing `10` tests **plus** the new thin proof test (`0` wall-clock sleeps, `0` bypassed schedules, zero MCP/browser/LLM dependencies).
  - `cargo test -p sim-core --features bevy` and `p0_lockstep_hash --scenario all` remain **bit-identical** (`state_hash()` untouched).
  - `cargo check --workspace --target wasm32-unknown-unknown` passes cleanly.
  - Finite-sample reliability baseline recorded: `0 / 10` observed failures across `10` consecutive isolated processes (`retries = 0`, scenario seed `0x17C0_FFEE`) plus the cold/warm `G-A5` baseline above (do **not** trigger an automatic full browser/slow suite rerun).
- **Finished Definition:** First useful production-schedule Rust interaction proof and Shared Rust Test API core land cleanly with recorded cold/warm timings and zero regression to existing `L1` gates.

---

## Slice `IT-1b` — Broader Flow A Regressions & Independent CPU Oracle (`econ-rts`)

- **Owner:** Simulation & Gameplay Engineer + QA, Determinism & Perf Director
- **Dependencies:** `IT-1a` (coordinate/serialize only actual competing writes/builds on `apps/econ-rts/src/**` with `P1.7`).
- **Candidate `WRITE_SCOPE`:** `apps/econ-rts/tests/**`, `apps/econ-rts/src/interaction.rs` (only if fixture/resource wiring needed), `crates/kernel-test-support/**` (and optional `crates/kernel-test-driver/**` if split)
- **Implementation & Contract Notes (Contract-Reviewed; `QA_VERIFIED`, `2026-12-18`):**
  - `crates/kernel-test-support` (`context-editor/kernel/test-support`, UUID `f0134321-8a91-4d98-848c-beb8560fcb05`): added pure-math surface ray-march/occlusion & marquee oracle helpers (`OracleSurfaceSample`, `OraclePick`, `ray_march_surface`, `pick_nearest_with_surface`, `project_marquee_selection`), finite-sample isolation helpers (`DeterministicRng`, `deterministic_shuffle`, `build_suite_orderings`, `AbaOutcome`, `verify_aba_equivalence`, `verify_ordering_independence`), and in-place harness reuse helpers (`HeadlessAppHarness::{reset_harness_recording, set_viewport}`). Remains 100% free of `sim-core`, `econ-rts`, transport, GPU, and UI dependencies (`cargo test -p kernel-test-support`: 7 passed; `--no-default-features`: 5 passed).
  - `apps/econ-rts` (`context-editor/apps/econ-rts`, UUID `1daba916-0e4f-4677-89b7-062c4f37c565`): exported `DEFAULT_RETINUE_CAP`, `MARQUEE_DRAG_THRESHOLD_PX`, and `find_walkable_spawn`; added `ProjectedOverlayState.camera_revision: u64` updated by `project_rts_overlays` so Step 1 Ready Barrier verifies `camera_revision >= 1`.
  - `apps/econ-rts/tests/valley_pointer_suite.rs`: implements all 6 Worked Flow A steps (`step1_ready_barrier` through `step6_blueprint_placement_and_possessed`), independent `cpu_oracle` (strictly free of `hover_pick`, `placement_suitability`, and `validate_blueprint_placement`), DPR `1.0` & `2.0` bit-identical hash parity, `0 / 3` A–B–A reset isolation (`verify_aba_equivalence`), and `0 / 5` ordering independence across `[forward, reverse, 0xA11CE, 0xB0B0, 0xCAFE]` (`verify_ordering_independence`, `retries = 0`, `0` wall-clock sleeps).
  - **Step 1 Ready Barrier `build_fingerprint` Scoping (`IT-1b` vs. `IT-2`):** `build_fingerprint` runtime exposure (`apps/econ-rts/src/interaction.rs`) and `dist/.build-fingerprint.json` sidecar generation belong to **`IT-2`** (`tools/xtask`). In `IT-1b`, `valley_pointer_suite` runs directly via `cargo test -p econ-rts --test valley_pointer_suite` (Cargo compiles current source before execution), so Step 1 verifies `camera_revision >= 1`, `PrimaryWindow` & `Camera` DPR/physical size, deterministic `state_hash`, empty `DirectSquad`, and `retinue_cap == 5`.
- **Deliverables:**
  1. Independent CPU oracle (geometry/terrain math free of `hover_pick` and `validate_blueprint_placement`).
  2. Full worked **Flow A** ([02-scenario-contract-and-runner-design.md §2.1](./02-scenario-contract-and-runner-design.md#21-worked-flow-a--econ-rts-real-pointer-orders-occlusion-cap-saturation--placement)): 6-unit `DirectSquad` cap=5 saturation, recycled-generation `ContextualOrder` with observable economic progress, overlap + terrain occlusion, UI gate click-through negative check, valid/invalid/paused/possessed placement, marquee projection parity, and DPR `1.0` / `2.0` checks.
- **Verification Checks & Measurable Exit Criteria:**
  - `cargo test -p econ-rts` passes all `15` tests; focused `valley_pointer_suite` passes all `4` tests (`0` sleep calls in `crates/kernel-test-support/**` and `apps/econ-rts/tests/**`).
  - Finite-sample isolation check passes: `0 / 3` A–B–A discrepancies on a reused `App`/`HeadlessAppHarness`, plus `0 / 5` ordering discrepancies across `[forward, reverse, 0xA11CE, 0xB0B0, 0xCAFE]`; `retries = 0`.
  - **QA Verification Record (`2026-12-18`; `PASS`):**
    - Static source audit found no `sleep(...)` calls in either scoped test tree. `mod cpu_oracle` does not read `hover_pick` or `placement_suitability` and does not call `validate_blueprint_placement`. The passing suite executes all six Flow A steps, DPR `1.0` and `2.0` parity, the three A–B–A runs, and all five orderings.
    - Cold sequence: `rtk cargo clean -p kernel-test-support -p econ-rts` (success; 3,680 files / 2.0 GiB removed), then `rtk cargo test -p econ-rts --test valley_pointer_suite`: `4 passed`, `8.63s` wall / `3.69s` in-binary.
    - Five isolated warm `rtk cargo test -p econ-rts --test valley_pointer_suite` processes: `0 / 5` failures. Wall/in-binary seconds per process: `3.973/3.68`, `3.963/3.69`, `3.975/3.70`, `3.955/3.67`, `3.992/3.72`; median `3.973s` wall / `3.69s` in-binary. Wall time includes RTK wrapper overhead.
    - `rtk cargo test -p kernel-test-support`: `7 passed`; `rtk cargo test -p kernel-test-support --no-default-features`: `5 passed`; `rtk cargo test -p econ-rts`: `15 passed`.
    - `rtk cargo run -p sim-core --example p0_lockstep_hash -- --scenario all`: exactly three canonical hashes: `p0_canonical_lockstep` `0x94119e1ba1ce9a8d`, `01_bootstrap_loop` `0x9be7d65729dff0f7`, and `02_depletion_and_farming` `0x78d869bd211ae7bd`.
    - `rtk cargo check --workspace --target wasm32-unknown-unknown`: passed. `rtk run -- /home/linus/.cargo/bin/spec health --all --json`: `status=ok`, `issues_count=0`.
- **Finished Definition:** Full `econ-rts` Flow A regressions execute deterministically through production schedules with an independent CPU oracle and recorded finite-sample baselines.

---

## Slice `IT-2` — Input-Content Fingerprinted Build Cache, DAG Runner & Isolation Verifier *(`QA_VERIFIED`, 2026-12-18)*

- **Owner:** QA, Determinism & Perf Director + Tooling Engineer
- **Dependencies:** `IT-1a`, Gate A approved (`G-A3 = (b)` — Rust `xtask` + Playwright leaves). Runs in parallel with `IT-1b` and `IT-3`.
- **Candidate `WRITE_SCOPE`:** New workspace runner (`tools/xtask/**`, `.cargo/config.toml`, workspace `Cargo.toml`), `apps/{econ-rts,level-editor}/build.rs`, `apps/level-editor/src/world/{state.rs,commands.rs}`, `apps/level-editor/e2e/lib/harness.mjs` (shared fingerprint/warm-browser helpers), `apps/level-editor/e2e/verify-visual-baseline.mjs` (fail-closed missing-baseline fix preserving `--update`), `apps/econ-rts/src/interaction.rs` (`build_fingerprint` exposure, coordinated if competing with `P1.7`)
- **Implementation & Contract Notes (Contract-Reviewed; QA_VERIFIED):**
  - **`tools/xtask` Living Spec & Purity (`context-editor/tools/xtask`, UUID `e5638879-3e9a-4e40-b319-34793c738b91`):** Registered in workspace `Cargo.toml` (`tools/xtask`) and `.cargo/config.toml` (`xtask = "run --package xtask --"`). Minimal dependency surface (`anyhow`, `clap`, `hex`, `libc`, `serde`, `serde_json`, `walkdir`) with **zero** kernel, app, Bevy, `wgpu`, UI, or MCP dependencies. `cargo test -p xtask` (`10` passed) and `cargo check --workspace --target wasm32-unknown-unknown` pass cleanly; living specs updated (`e5638879-...`, `1daba916-...`, `c20f86e1-...`; `16` specs checked, `issues_count == 0`).
  - **Input-Content Fingerprinting (`tools/xtask/src/{sha256.rs,fingerprint.rs}`):** Zero-dependency FIPS 180-4 SHA-256 (`CTX_BUILD_FINGERPRINT_V1`) hashing `target`, `profile`, `target_triple`, `rustc --version`, sorted `features`, build-affecting env vars (`RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS`, `CARGO_TARGET_*`, `TRUNK_*`, `CTX_BUILD_MODE_*`, `ECON_RTS_FEATURE_*`), and every tracked (staged/unstaged/deleted-with-sentinel) + untracked non-ignored file (`git ls-files -z --cached --others --exclude-standard`, `walkdir` fallback) across `Cargo.toml`, `Cargo.lock`, `.cargo/config.toml`, `crates/**`, `assets/**`, `apps/<target>/**`, excluding generated outputs only (`target/`, `.git/`, `node_modules/`, `apps/*/dist/`, `dist/`, `*.actual.png`, `*.diff.png`, `*.log`, `QA_SCREENSHOT_DIR`).
  - **Exit Codes `0`–`5`, Pre-Flight Validation & Failure Propagation (`tools/xtask/src/{dag.rs,cli.rs,process.rs,report.rs}`):**
    - `0` (`AllPassed`), `1` (`TestFailed` with transitive `BLOCKED` + `root_cause_node_id` propagation while independent branches continue executing; `retries = 0`), `2` (`InvalidCliOrDag` for CLI parse errors, unknown `--filter`/`--scenario`, empty/duplicate/self-dep/unknown-dep/cyclic DAG via Kahn's algorithm, or missing committed visual baselines without `--update` checked pre-flight before any build or browser launch), `3` (`CapabilityUnavailable` for missing `cargo`/`trunk`/`wasm32-unknown-unknown`/`node`/Playwright/WebGPU/`xvfb-run` — never treated as `PASS`, JUnit emits `<error>`), `4` (`StaleFingerprint` for missing/corrupt/mismatched `dist/.build-fingerprint.json` or runtime `build_fingerprint`), `5` (`WatchdogTimeout` via Unix `setsid()`/`setpgid(0,0)` + `SIGTERM` → `80ms` → `SIGKILL` targeting `-pgid`/`pgid` only, zero process-name killing).
    - Emits `results.json` (with `summary`, `cache_counters`, per-node statuses/durations/root causes/artifacts) and `junit.xml`.
  - **Deduplication, Runtime Exposure & Fail-Closed Baselines (`tools/xtask/src/workspace_dag.rs`, `isolation.rs`, `apps/{econ-rts,level-editor}`):**
    - `T2` (`run_t2_lockstep`) deduplicates `p0_lockstep_hash --scenario all` via in-memory `lockstep_cache` + immutable disk cache `target/xtask-cache/lockstep/<fp>.json` (`0` duplicate invocations).
    - `B2`/`B3` (`run_wasm_build`) verify `dist/.build-fingerprint.json` first (`CacheFlag::Warm`, `0` builds), enforce `--no-rebuild` (exit `4`), guard in-run uniqueness via `built_apps`, pass `CTX_BUILD_FINGERPRINT`, and write `dist/.build-fingerprint.json`.
    - `apps/{econ-rts,level-editor}/build.rs` forward `CTX_BUILD_FINGERPRINT` (`cargo:rerun-if-env-changed=CTX_BUILD_FINGERPRINT`). `apps/econ-rts/src/interaction.rs` exposes `E2E_BUILD_FINGERPRINT` (fallback `E2E_BUILD_ID`) on `RtsSnapshot.build_fingerprint` and WASM `window.__econRtsE2E.readSnapshot().build_fingerprint`; `apps/level-editor/src/world/{state.rs,commands.rs}` expose `LevelEditorSnapshot.build_fingerprint` (fallback `"level-editor-unfingerprinted"`).
    - `apps/level-editor/e2e/lib/harness.mjs` adds `readBuildFingerprint` / `verifyBuildFingerprint` (exit `4` on mismatch) and wires `ensureBuiltDist` + `startServer` (`/.build-fingerprint.json`).
    - `apps/level-editor/e2e/verify-visual-baseline.mjs` validates all selected baseline `.png` + `.json` files in `main()` before `ensureXvfb()`/`startServer()`/`launchBrowser()`, exiting `2` when missing without `--update` while preserving `--update`.
    - `--check-isolation` (`tools/xtask/src/isolation.rs`) executes A–B–A (`3` runs), `5` deterministic orderings (`forward`, `reverse`, `0xA11CE`, `0xB0B0`, `0xCAFE`), and focused single-scenario runs (`retries = 0`).
  - **Documented `IT-4` `SPEC_DELTA` Follow-Ups (non-blocking for `IT-2`, explicitly scoped to `IT-4`):**
    1. **`apps/level-editor` runtime `window.__levelEditorE2E` hook:** Expose a read-only `?e2e=1` JS hook in WASM (parallel to `window.__econRtsE2E`) so `L1`–`L4` verify runtime `LevelEditorSnapshot.build_fingerprint` parity in addition to the `dist/.build-fingerprint.json` sidecar.
    2. **`apps/econ-rts/e2e/verify-behavioral.mjs` migration:** Switch the primary build-freshness check from `e2eSnapshot.build_id` (`-p1.7` regex) to `build_fingerprint` (via `harness.mjs::verifyBuildFingerprint`), and read `target/xtask-cache/lockstep/<fp>.json` (populated by `T2`) instead of re-invoking `cargo run -p sim-core --example p0_lockstep_hash` inside `W2`.
    3. **`tools/xtask/src/workspace_dag.rs` refinements:** Key `WorkspaceExecutor::fingerprints` by `(target, target_triple)` instead of `target` alone so host L1 nodes (`T3`–`T7`) and `wasm32-unknown-unknown` L2 nodes (`B2`/`B3`/`W*`/`L*`) never alias in the cache map; and invoke `ensureXvfb()` inside `W1`'s (`run_econ_rts_boot_check`) inline Node script for headless Linux WebGPU parity.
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
- **QA Verification Record (`2026-12-18`; `PASS`):**
  - Static audit found no `pkill`/`killall` commands under `tools/xtask/**`; watchdog termination uses the isolated child PID/PGID (`SIGTERM`, 80 ms grace, then `SIGKILL`) and the exact child PID fallback. Existing tests cover exit codes `0`–`5`, failure propagation (`BLOCKED` dependents with root cause while an independent branch passes), capability-unavailable reporting, stale fingerprints, and timeout termination.
  - `rtk cargo test -p xtask`: `10 passed`. Its integration checks cover staged, unstaged, untracked, and deleted build-input fingerprint changes, CLI exit `2`/stale sidecar exit `4`, and the visual-baseline script's missing-file exit `2`. Source ordering confirms missing baselines are rejected before `ensureXvfb()`/server/browser launch; `--update` bypasses that preflight and remains wired through.
  - `rtk cargo xtask test --scenario worker_harvest` and `rtk cargo xtask test --scenario level_editor_gizmo_undo`: both `PASS`.
  - After clearing `target/xtask-cache`, `rtk cargo xtask test --headless-only` cold run: `5.30s`, `p0_lockstep_invocations=1`, `trunk_build_invocations=0`; warm run: `5.12s`, `p0_lockstep_invocations=0`, `trunk_build_invocations=0`. Both generated valid `results.json` and JUnit XML (`junit.xml`) with exit code `0`. These are calibration measurements, not hardened performance thresholds.
  - `rtk cargo xtask test --check-isolation`: `0 / 21` failures across A–B–A, five orderings, and focused runs; `retries = 0`.
  - `rtk cargo xtask test --filter W1` and `rtk cargo xtask test --filter W1 --no-rebuild`: both `PASS`; the no-rebuild report recorded `trunk_build_invocations=0` and runtime fingerprint `54ce76635d681cce452937f4336299235488534a96eadbfea8df3a7fa067ada5`, equal to the expected fingerprint.
  - `rtk cargo check --workspace --target wasm32-unknown-unknown`: passed. `rtk /home/linus/.cargo/bin/spec health --all --json`: `status=ok`, `16` specs checked, `issues_count=0`.
- **Finished Definition:** Runner orchestrates existing L1 + L2 nodes cleanly with verified input-content fingerprinting, finite-sample isolation checks, and machine-readable reports—without breaking existing standalone script invocations.

---

## Slice `IT-3` — Second App Proof: `apps/level-editor` In-Process & Gizmo/Undo Contract

- **Owner:** Editor & UI Engineer + QA, Determinism & Perf Director
- **Dependencies:** `IT-1a` (not blocked on `IT-1b` or `IT-2`).
- **Candidate `WRITE_SCOPE`:** `apps/level-editor/src/{lib.rs,bootstrap.rs,main.rs,world/{mod.rs,state.rs,commands.rs,scene_io.rs}}` (per-`App` resource wiring + `OnceLock` decoupling + structured readiness probe), `apps/level-editor/tests/**`, plus minimal shared helper updates/split across `crates/kernel-test-support/**` (and optional `crates/kernel-test-driver/**` if separating Bevy schedule/plugin dependencies proves cleaner across two apps).
- **Implementation & Contract Notes (Contract-Reviewed & `QA_VERIFIED`, `2026-12-18`):**
  - **`crates/kernel-test-support` 100% Pure & Explicit No-Split Decision (`context-editor/kernel/test-support`, UUID `f0134321-8a91-4d98-848c-beb8560fcb05`):** Reused verbatim across `apps/econ-rts` and `apps/level-editor` with **zero** app-specific additions (`cargo tree -i kernel-test-support` lists `[dev-dependencies]` of `econ-rts` and `level-editor` only). Architectural decision recorded: splitting out a separate `crates/kernel-test-driver` crate is **unnecessary** because `default = ["bevy-driver"]` vs. `--no-default-features` already separates engine-free/transport-free contracts from Bevy `0.18.1` headless schedule helpers cleanly without crate-graph overhead.
  - **`apps/level-editor` Headless Wiring & `OnceLock` Decoupling (`context-editor/sandbox/ui-bridge`, UUID `c20f86e1-259e-4851-8ec2-414b6a9ee3ca`):**
    - `apps/level-editor/src/lib.rs` exposes `LevelEditorChannels`, `LevelEditorChannelHandles`, `LevelEditorChannels::new_headless()`, `configure_level_editor_core(&mut App, LevelEditorChannels, run_default_setup: bool)` (backed by `BootstrapCorePlugin { run_default_setup }`), `register_level_editor_presets()` (`std::sync::Once`), and `editor_bridge_is_uninitialized()`.
    - `sync_editor_hud_state` (`apps/level-editor/src/world/commands.rs`) reads previous snapshots from ECS `UiState<TelemetrySnapshot>` / `UiState<LevelEditorSnapshot>` via `.handle().snapshot()` instead of global `EDITOR_BRIDGE`, keeping `editor_bridge_is_uninitialized() == true` throughout every headless test run (`EDITOR_BRIDGE`, `VoxelRenderPlugin`, and `launch_app` remain exclusively in `world::run()` and `world/ui.rs`).
    - `world::scene_io::{build_level_editor_asset_store, load_volume_asset_from_store, capture_scene_manifest, restore_scene_manifest, restore_scene_bytes}` are exposed `pub` for deterministic `.ctxscene` round-trip verification.
  - **Headless Interaction Suite (`apps/level-editor/tests/level_editor_gizmo_undo.rs`):**
    - Independent `mod cpu_oracle` computes viewport projections, rotated OBB vs. static SVO floor probes, and `+X` gizmo drag vectors strictly from camera matrices, `VoxelVolumeAsset`, and `GlobalTransform` (never calling `resolve_pick_with_instances` or reading `VoxelHit`/`GizmoDragState` to pick coordinates).
    - Executes Worked Flow B Steps 1–4 on `level_editor.dynamic_entities_gizmo` (`960×540`, `Dynamic Entities` preset, `0` wall-clock sleeps): (1) rotated `world_aabb` corner miss falling through to static SVO DDA floor vs. local-SVO `VoxelVolumeInstance` pick on `Shared Crate A (1.0x)`, (2) real `+60 px` gizmo X-axis drag with `TransformUndoStack` depth increment, (3) bit-exact `Ctrl+Z`/`Ctrl+Y` `Undo`/`Redo` + `SceneManifest` v2 (`.ctxscene`) capture/`Empty`/restore round-trip, and (4) negative `UiInputGate` (`pointer_over_ui`/`pointer_dragging_ui`) blocking clicks, gizmo drag, and RMB orbit with clean post-release recovery; plus `0 / 3` A–B–A reset equivalence (`verify_aba_equivalence`) and `0 / 5` ordering independence across `[forward, reverse, 0xA11CE, 0xB0B0, 0xCAFE]` (`verify_ordering_independence`, `retries = 0`).
  - **Standalone CLI Scoping (`IT-3` vs. `IT-2`):** The `--scenario level_editor_gizmo_undo` CLI flag belongs to **`IT-2`** (`tools/xtask` DAG runner), whereas **`cargo test -p level-editor --test level_editor_gizmo_undo`** is the **`IT-3`** standalone Rust entrypoint.
  - **Documented Non-Blocking `crates/editor-tools` Follow-Ups (`SPEC_DELTA`, intentionally untouched in `IT-3`):**
    1. `selection_pick_system` (`crates/editor-tools/src/selection.rs:691`) lacks explicit `.after(editor_raycast)` ordering in `Update`; `level_editor_gizmo_undo.rs` advances 1 hover frame before clicking (`hover_click_viewport`).
    2. `selection_pick_system` non-shift entity click (`crates/editor-tools/src/selection.rs:826`) calls `selected.select_single(entity)` without clearing `selected.voxel_region`; the test clears voxel selection (`Escape`) before clicking `Shared Crate A`.
    3. `DebugOverlayPlugin` writes process-global `DEFAULT_DEBUG_BRIDGE` (`crates/editor-tools/src/debug_overlay.rs:134`); integration tests serialize cleanly via `kernel_test_support::lock_global_state()`.
- **Deliverables:**
  1. Reuse the `IT-1a` headless driver contract on `level-editor` under either `G-A1` choice (`(a)` direct reuse of `crates/kernel-test-support`; `(b)` prove the same contract locally and promote only the minimal proven shared helpers).
  2. Headless production-schedule E2E proof for `level-editor` exercising distinct **static SVO DDA + `VoxelVolumeInstance` local-SVO picking** (`resolve_pick_with_instances`).
  3. Worked **Flow B** ([02-scenario-contract-and-runner-design.md §2.2](./02-scenario-contract-and-runner-design.md#22-worked-flow-b--level-editor-dynamic-instance-pick-gizmo-drag--undo)): `Dynamic Entities` preset → raycast pick `Shared Crate A` → gizmo handle drag via raw pointer messages → transform delta assertion → `Undo`/`Redo` bit-exact restoration + `SceneManifest` round-trip.
  4. Structured readiness state (replacing fragile HUD text scraping in browser tests) and explicit global-state isolation for `EDITOR_BRIDGE`.
- **Verification Checks & Measurable Exit Criteria:**
  - `cargo test -p level-editor` passes all existing `7` tests plus the `3` new in-process gizmo/picking/undo/isolation E2E tests (`10` passed total).
  - Standalone `IT-3` Rust entrypoint (`cargo test -p level-editor --test level_editor_gizmo_undo`) passes with zero prior-test state (`--scenario level_editor_gizmo_undo` is deferred to the `IT-2` `tools/xtask` DAG CLI); finite-sample isolation check passes `0 / 3` A–B–A failures + `0 / 5` ordering discrepancies (`[0xA11CE, 0xB0B0, 0xCAFE]`, `retries = 0`).
  - Existing `node apps/level-editor/e2e/verify-behavioral.mjs` (`T1–T10`) continues to pass with zero regressions.
- **QA Verification Record (`2026-12-18`; `PASS`):**
  - Before browser execution, compared all files under `apps/level-editor/src/**` with `apps/level-editor/dist/**`: every dist artifact was newer than the newest source file, so no `trunk build` was needed. Behavioral test used the prebuilt dist.
  - `rtk run -c 'timeout --signal=INT --kill-after=10s 300s node apps/level-editor/e2e/verify-behavioral.mjs'`: `T1–T10` `10/10` passed in `67.3s`. The harness collects page errors, browser `console.error`, and WASM panic messages; none were captured. `T1` also passed its zero-error WASM/WebGPU/console bootstrap health check.
  - `rtk cargo test -p level-editor`: `10` passed (4 suites; 0.58s). `rtk cargo test -p econ-rts`: `15` passed (5 suites; 3.93s).
  - `rtk cargo check --workspace --target wasm32-unknown-unknown`: passed. `rtk /home/linus/.cargo/bin/spec health --all --json`: `status=ok`, 15 specs checked, `issues_count=0`.
  - Prior measured focused-suite baseline (wall / in-binary; not remeasured in this gate): cold `4.49s / 0.28s`; five warm runs had `0 / 5` failures, median `0.57s / 0.28s`. These are calibration measurements, not approved performance thresholds.
- **Finished Definition:** Shared driver contract proven across **two distinct apps** (`econ-rts` analytical picking + `level-editor` SVO DDA/instance picking) under either `G-A1` alternative with zero kernel coupling.

---

## Slice `IT-4` — Regression-Free Browser Suite Migration (`econ-rts` & `level-editor`) *(`QA_VERIFIED`)*

- **Status:** **`QA_VERIFIED`** (date-free evidence; no machine/session paths). All `IT-4` L1, isolation, offline hermeticity, `econ-rts` (`W1–W7`), `level-editor` (`L1–L4`), and exact-scope cold→warm comparator gates returned `VERDICT: PASS`.
- **QA Verification Record (`VERDICT: PASS`; date-free evidence, no machine/session paths):**
  - **L1 & Isolation:** `cargo test -p xtask` (`14/14`), `cargo test -p econ-rts --lib` (`11/11`), `cargo check --workspace --target wasm32-unknown-unknown` (`PASS`), `cargo xtask test --headless-only` (`8/8 PASS` in `8.15s`), `cargo xtask test --check-isolation` (`0/21` failures in `34.34s`), `0` `setTimeout`/`waitForTimeout` gameplay sleeps.
  - **Offline Hermeticity & Runtime Health:** Local compiled Tailwind CSS (`30.0 KB` compiled via Trunk in `B2` & `B3`) + fail-closed loopback-only guard (`EXTERNAL_NETWORK_REQUEST_BLOCKED` in `harness.mjs`): `0` external network requests and `0` JS/WASM/WebGPU/console errors across all runs.
  - **`econ-rts` (`B2` fingerprint `7fcd0ef602df17011ad00610b6935c410ed779db2832c5be323ef720a248fefc`, with `?e2e=1` `render_scale=0.25, shadow_rays=false, reflection_rays=false`):** `W1–W7` all `PASS` in `300.38s` (`-68.8%` vs. `963.1s` pre-downscaling); default `W1–W6` `206.9s` (`W1` `9.63s`, `W2` `76.47s` with `p0_lockstep_invocations=0`, `W3` `23.20s`, `W4` `29.26s`, `W5` `36.56s`, `W6` `31.57s`); opt-in `W7` `93.50s` (`100/100` exact picks & `3/3` overlaps).
  - **`level-editor` (`B3` fingerprint `251a77a1571d73811149c5717622d007b8a4957059e10e39e38cdebea60106e4`):**
    - **Behavioral `L1–L3` (`T1–T10` with per-test `withWarmContext` isolation):** all `PASS` in `138.04s` (`B3` `0.10s` warm, `L1` `10.45s`, `L2` `74.01s`, `L3` `53.47s`; comparable `T1–T10` delta vs. historical shared-page `67.30s` baseline = `137.92s`, `+70.62s` / `+104.93%` due to 10× isolated cold WASM/WebGPU context boots).
    - **Visual `L4` (`7` refreshed baselines at `render_scale=1, shadows=1, reflections=1` for intentional `Simulation (P0) · P1` UI):** `7/7 PASS` fail-closed without `--update` in `263.05s` (`6/7` exact SHA-256 matches + `sandbox-default-scene` `0.014% <= 1.0%`, MAE `0.01`).
  - **Exact-Scope Cold→Warm `results.json` Comparator (`W1, L1`):** `33.86s -> 20.18s` (`-13.68s`, `-40.40%`, `comparable: true`, `trunk_build_invocations=0`).
- **Current Operational Tier Discipline & Hardware-Only GPU Policy (Post-`IT-4` Landed Runner Ergonomics):**
  - **Per-edit loop (headless default, no GPU required):** Run bare `cargo xtask test` (`B1, T1..T7`; equivalent to `--headless-only`, running zero Playwright/WebGPU/Trunk probes).
  - **Browser / UI / shader changes (hardware WebGPU required):** Run `cargo xtask test --browser` (routine `W1..W6`, `L1..L3`) or targeted subsets via `cargo xtask test --filter <nodes>`. A fresh `probe-hardware.mjs` preflight runs before any WASM build or V3 pass-receipt lookup and fails closed with `HARDWARE_GPU_REQUIRED` (exit `3`) when no hardware WebGPU adapter+device is available. Routine browser nodes (`W1..W6`, `L1..L3`) reuse V3 per-PASS receipts (`CTX_BROWSER_PASS_RECEIPT_V3`) on unchanged inputs; pass `--force-rerun` (independent of `--no-rebuild`) to force fresh live runs (and for live `--compare-results` timing deltas, which exclude receipt-reused nodes).
  - **Milestone gates:** Run `cargo xtask test --all` or `cargo xtask test --include-opt-in` to run explicit opt-in always-live `W7` (`picking-stress`) and `L4` (full-quality visual baselines; no new baseline updates without `--update`), plus `cargo xtask test --check-isolation` (headless Rust only, zero GPU probe).
  - **Known Host Constraint & Verification Status:** Linux Chromium SwiftShader is now unsupported (`HARDWARE_GPU_REQUIRED`, exit `3`), zero CPU/software fallback exists across rendering hosts (`ui-shell` native + browser adapter/device guard; `voxel-render` CPU stepdown removed), and hardware browser verification on Linux remains **pending**. Windows-browser hardware WebGPU acceptance and native WSL2 D3D12 Dozen (`dzn`) acceptance are distinct host paths, with no old CPU baseline equivalence claims and no new visual baseline updates. On WSL2, Windows-native Playwright tooling is `QA_VERIFIED` in [Slice `IT-4b`](#slice-it-4b--wsl2-windows-native-browser-testing-backend-qa_verified) (without reopening `IT-4`). Remaining optional speedup not yet implemented: evaluating in-page reset vs. 10× cold WebGPU boots for `level-editor` `T1–T10`.
- **Implemented Code & E2E Migration Surface (`QA_VERIFIED`):**
  - `tools/xtask/src/workspace_dag.rs`: keyed `WorkspaceExecutor::fingerprints` by `(target, target_triple)` (`fingerprint_for_triple`, `fingerprint_map` emitting `<target>@<triple>`), exported `CTX_LOCKSTEP_CACHE_FILE` (`target/xtask-cache/lockstep/<sim_core_fp>.json`) to `W2`, and invoked `ensureXvfb()` inside `W1` (`run_econ_rts_boot_check`) for headless Linux WebGPU parity.
  - Offline hermeticity & visual fidelity split: local compiled Tailwind CSS (`30.0 KB` compiled via Trunk in `B2` & `B3`), fail-closed loopback-only network guard (`EXTERNAL_NETWORK_REQUEST_BLOCKED` in `harness.mjs`), `?e2e=1` `econ-rts` behavioral render downscaling (`render_scale=0.25, shadow_rays=false, reflection_rays=false`), and `7` refreshed full-quality `L4` baselines (`render_scale=1, shadows=1, reflections=1`) verified fail-closed without `--update`.
  - `apps/econ-rts/src/interaction.rs` & `apps/econ-rts/e2e/verify-behavioral.mjs`: added read-only `?e2e=1&e2e_extra_pioneers=<N>` deterministic pioneer fixture hook and `E2eSnapshot.retinue_cap`; migrated `verify-behavioral.mjs` onto `harness.mjs` (`verifyBuildFingerprint` primary check + `withWarmContext` fresh isolated `BrowserContext`), `CTX_LOCKSTEP_CACHE_FILE` lockstep reuse (`0` duplicate `p0_lockstep_hash` spawns under `W2`), exact selection equality (`actual.length === 1 && actual[0] === entityKey(target)`) in `--group picking-stress`, scatter-adjacent boundary precision in `--group picking`, real LMB marquee + 6-unit `DirectSquad` cap=5 saturation in `--group orders`, `Possessed` (`ThirdPersonFollow`) picking + placement in `--group placement`, and zero `setTimeout`/`waitForTimeout` gameplay waits.
  - `apps/level-editor/src/world/{commands.rs,mod.rs}` & `apps/level-editor/e2e/verify-behavioral.mjs`: exposed read-only WASM `?e2e=1` `window.__levelEditorE2E.readSnapshot()` hook (`build_fingerprint`, `frame`, `svo_nodes`, camera/undo/selection/sim telemetry, `scene_entities`); migrated `T1–T10` onto `withWarmContext` (fresh `BrowserContext` per test) and structured `readSnapshot()` readiness + `verifyBuildFingerprint` runtime checks with zero `setTimeout`/`waitForTimeout` gameplay waits.
- **Owner:** QA, Determinism & Perf Director + Editor & UI Engineer
- **Dependencies:** `IT-1b`, `IT-2`, `IT-3` (coordinate/serialize competing writes/builds on `apps/econ-rts/e2e/**` with `Plan 03 P1.7`; `P1.7` obligations remain unchanged).
- **Candidate `WRITE_SCOPE`:** `apps/econ-rts/e2e/**`, `apps/level-editor/e2e/**`, `apps/econ-rts/src/interaction.rs` (fixture hook only, read-only), `apps/level-editor/src/world/**` (read-only `?e2e=1` `window.__levelEditorE2E` hook), `tools/xtask/src/workspace_dag.rs` (`IT-2` `SPEC_DELTA` refinements)
- **Carryover `SPEC_DELTA` Items from `IT-2`:**
  - Expose read-only WASM `window.__levelEditorE2E` hook in `apps/level-editor` so `L1`–`L4` verify runtime `LevelEditorSnapshot.build_fingerprint` parity alongside `dist/.build-fingerprint.json`.
  - Migrate `apps/econ-rts/e2e/verify-behavioral.mjs` to use `build_fingerprint` (via `harness.mjs::verifyBuildFingerprint`) as its primary freshness check instead of the static `-p1.7` `build_id` regex, and consume `T2`'s cached `target/xtask-cache/lockstep/<fp>.json` instead of re-invoking `p0_lockstep_hash` inside `W2`.
  - Key `WorkspaceExecutor::fingerprints` in `tools/xtask/src/workspace_dag.rs` by `(target, target_triple)` so host L1 nodes (`T3`–`T7`) and `wasm32-unknown-unknown` L2 nodes (`B2`/`B3`/`W*`/`L*`) never alias in the cache map, and invoke `ensureXvfb()` inside `W1` (`run_econ_rts_boot_check`) for headless Linux WebGPU parity.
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

## Slice `IT-4b` — WSL2 Windows-Native Browser Testing Backend *(`QA_VERIFIED`)*

- **Status:** **`QA_VERIFIED`** — all verification criteria met including `git diff --check` after EOF whitespace repair (approved at `6e3c522`, living specs reconciled; does **not** reopen `IT-4`). WSL2 browser blocker is removed — **next action: `IT-4c`**.
- **QA Verification Record (`VERDICT: PASS`; concise measured evidence):**
  - **Rust, JS, Spec Health & Diff Checks:** `25` Rust `xtask` tests (`cargo test -p xtask`) and `cargo check -p xtask --tests` passed; `18` JS tests passed (`0` skipped); `16` specs healthy (`issues_count=0`); `git diff --check` clean after EOF whitespace repair.
  - **Windows Host Preflight:** Windows `10.0.26300` x64 Node/npm with isolated Playwright `1.62.1` and Chromium `151.0.7922.34` passed NVIDIA Blackwell `deviceVerified` non-fallback hardware WebGPU preflight in both headed and `E2E_HEADLESS=1` modes.
  - **Integrated `E2E_HEADLESS=1` Auto WSL2→Windows Runs:** bare `cargo xtask test` `8/8` in `6.62s` (no Trunk build); `W1` live node `11.714s` + cold `B2` `19.385s` (only Trunk build); repeat `W1` `PASS(REUSE)` `1.757s`; forced live `W1` (`--force-rerun`) `9.670s`; `W3` (`--group picking`) live `8.901s` (matched worker, stationary tree, and scatter-adjacent water; `0` JS/WASM/WebGPU errors).
  - **Bounded `SIGTERM` Teardown:** exited `143` in `101ms` with Windows child absent, Linux loopback port closed, and runner-owned temp profile cleaned.
  - **Explicit Scope Boundaries & Non-Claims:** No full browser suite rerun (`--browser` / `--all`), no `W7`, no `L4`, and no visual baseline refresh were executed; `G-A5` performance thresholds remain unhardened; native Linux hardware browser verification remains pending; `Plan 03 P1.7` browser revalidation and L4 playtest repeat remain open.
- **Implemented Surface & Living Specs:**
  - `tools/xtask` (`context-editor/tools/xtask`): `--browser-backend auto|local|windows` (`auto` → `windows` on WSL2, else `local`), backend-aware capability probing (`CapabilitySet::probe_for_backend` drops Linux Playwright/`xvfb-run` on `windows`), Windows wrapper routing (`wsl-win-runner.mjs --mode probe|test`) across DAG browser nodes (`W1..W7`, `L1..L4`) and browser `--scenario` runs, Windows probe validation (`backend == "windows"`, `platform.os == "win32"`, `platform.xvfb == false`, `playwright.{version, inputsSha256}`), V3 receipt keying over `browser_backend` + probe digest + backend-scoped runner inputs (excluding ephemeral loopback ports), `3s` Windows wrapper SIGTERM grace (`WINDOWS_WRAPPER_SIGTERM_GRACE` vs. `80ms` default), and `SIGINT`/`SIGTERM` signal propagation (`128 + sig`).
  - `apps/level-editor/e2e/` (`context-editor/sandbox/ui-bridge`): `setup-win-playwright.mjs [--check]` (isolated `%LOCALAPPDATA%\context-editor\playwright-e2e` + `%LOCALAPPDATA%\ms-playwright`), `wsl-win-runner.mjs` (read-only tooling gate, Linux `127.0.0.1` loopback server, allowlisted Windows env/`WSLENV` path translation, runner-owned `%LOCALAPPDATA%\context-editor\profiles\run-*` temp profile dir, stdin-EOF + exact `taskkill.exe /PID <pid> /T /F` cleanup), `lib/win-tooling.mjs`, `lib/harness.mjs` (native Windows Playwright `importWindowsPlaywrightTest`, strict `verifyLoopbackReachable`, `{ checkSidecar }` runtime fingerprint parity), `probe-hardware.mjs` (`--probe-url`, Windows metadata), and `wsl-win-runner.test.mjs`.
  - `apps/econ-rts/e2e/` (`context-editor/apps/econ-rts`): standalone `apps/econ-rts/e2e/verify-boot.mjs` (replacing inline `W1_BOOT_CHECK_SCRIPT`) and strict Windows lockstep in `verify-behavioral.mjs::loadNativeLockstepHashes` (zero `cargo` fallback when `win32` / `CTX_NO_CARGO_LOCKSTEP_FALLBACK=1`).
- **Owner:** Tooling Engineer + QA, Determinism & Perf Director + Engine & Systems Architect (cross-OS contract, receipt identity & cleanup review)
- **Dependencies:** `IT-2`, `IT-4`. **Precedes `IT-5`**; now `QA_VERIFIED`, unblocking WSL2 browser validation for `IT-5`. Independent headless/bounds work (`IT-5` `sim-core` bounds audit and headless Rust tests, bare Rust-only `cargo xtask test`) and optional parallel `IT-0` remain unaffected.
- **Deliverables (Contract Details in [02-scenario-contract-and-runner-design.md §5.3](./02-scenario-contract-and-runner-design.md#53-wsl2-windows-native-browser-backend-it-4b)):**
  1. **Repeatable isolated Windows-local tooling setup (no silent mid-test installs):** Explicit `node apps/level-editor/e2e/setup-win-playwright.mjs [--check]` provisions pinned Windows `@playwright/test` into `%LOCALAPPDATA%\context-editor\playwright-e2e` and cached Windows Chromium under `%LOCALAPPDATA%\ms-playwright` (never sharing Linux `node_modules`).
  2. **WSL2→Windows execution split & backend selection:** Linux `tools/xtask` + `wsl-win-runner.mjs` own builds, loopback-only serving (`127.0.0.1`), DAG/fingerprints/receipts/reporting; Windows processes execute `probe-hardware.mjs` and all browser tests via native Playwright `chromium.launch(...)` (never `connectOverCDP`). `--browser-backend auto` selects `windows` on WSL2 and `local` elsewhere with no silent fallback; bare Rust-only `cargo xtask test` is untouched.
  3. **Closed cross-OS handoff gaps ([02 §5.3](./02-scenario-contract-and-runner-design.md#53-wsl2-windows-native-browser-backend-it-4b)):** Standalone `W1` (`apps/econ-rts/e2e/verify-boot.mjs`), `--url` + verified `dist/` + runtime `build_fingerprint` parity (exit `4`), `W2` strict translated native lockstep with zero Windows `cargo` fallback, allowlisted cross-OS env/path/artifact translation, explicit Windows→WSL2 loopback reachability verification (`LOOPBACK_UNREACHABLE`, exit `3`), and Windows capability checks with no Linux `xvfb-run` dependency.
  4. **Preserved hardware policy, receipt identity & bounded cross-OS cleanup:** Fresh `probe-hardware.mjs` runs via the Windows backend before builds/receipts (exit `3` on `WIN_TOOLING_REQUIRED`/`LOOPBACK_UNREACHABLE`/`HARDWARE_GPU_REQUIRED`), V3 receipts bind `browser_backend` + verified probe `playwright.{version, inputsSha256}` + GPU digest excluding ephemeral ports, and `3s` SIGTERM grace + signal propagation ensure exact owned PID-tree, loopback server, and temp profile cleanup.
- **Verification Criteria Met (No Full Suite, Stress, or Visual Rerun; Zero Baseline Changes):**
  - **Focused unit/integration fixtures (handoff + negative paths):**
    - Handoff paths: backend auto-selection vs. explicit selection, Windows capability detection without `xvfb-run`, cross-OS path/env translation, `W1` script/URL handoff, `W2` translated lockstep with zero Windows `cargo` fallback, and receipt key stability across ephemeral loopback ports plus invalidation on host/GPU/Windows dependency changes.
    - Negative paths: missing or version-mismatched Windows tooling exits `3` (`WIN_TOOLING_REQUIRED`) with actionable diagnostics (no silent fallback or mid-test install); unavailable/software GPU exits `3` (`HARDWARE_GPU_REQUIRED`) before any build or receipt lookup; unreachable loopback (`LOOPBACK_UNREACHABLE`, exit `3`) or stale fingerprint (`STALE_FINGERPRINT`, exit `4`) fails closed; external network requests abort with `EXTERNAL_NETWORK_REQUEST_BLOCKED`.
  - **Live Windows hardware verification (tight, bounded):**
    - Hardware probe (`probe-hardware.mjs`) passed on Windows (standalone via `wsl-win-runner.mjs` and via `xtask`), verifying a real NVIDIA Blackwell WebGPU adapter + `GPUDevice` (`deviceVerified: true`, non-fallback, headed and `E2E_HEADLESS=1`).
    - Live `W1` (`--filter W1`) passed (`11.714s` + cold `B2` `19.385s`, only Trunk build), immediate repeat `W1` recorded `PASS(REUSE)` (`1.757s`) across fresh ephemeral ports, and `W1 --force-rerun` executed live and passed (`9.670s`).
    - Focused `W3` (`--filter W3`, `econ-rts --group picking`) executed live on Windows hardware (`8.901s`, matched worker / stationary tree / scatter-adjacent water, `0` JS/WASM/WebGPU errors).
    - Cleanup/interruption evidence: `SIGTERM` interruption exited `143` in `101ms` leaving the Linux loopback port closed, Windows child absent, and runner-owned temp profile cleaned.
    - **Explicit exclusions:** No full browser suite rerun (`--browser` / `--all`), no `W7` picking-stress rerun, no `L4` visual baseline rerun, and zero visual baseline changes.
- **Finished Definition:** `QA_VERIFIED` on WSL2 Windows hardware with bare Rust-only (`8/8` in `6.62s`, no Trunk) and non-WSL2 paths unaffected; WSL2 browser validation is unblocked for **`IT-5`**.

---

<a id="it-4c"></a>
## Slice `IT-4c` — Rust behavioral consolidation and retirement of the RTS JavaScript suite

**Approved 2026-12-19 · IN_PROGRESS · Depends on IT-1b, IT-2, IT-3 and IT-4b.** The verified IT-4 migration provides the comparison baseline. This slice changes the ongoing coverage contract for `econ-rts`. Review the level editor separately.

See the [assertion inventory and baseline](./04-rts-behavioral-inventory.md) for migration status.

Keep reusable input, frame synchronization, targeting and independent geometry in `crates/kernel-test-support`. Keep RTS fixtures, probes and gameplay assertions in `apps/econ-rts/tests`. New gameplay scenarios should run headlessly without JavaScript changes. IT-6 can reuse the same Rust interfaces.

| Step | Work and evidence |
|---|---|
| IT-4c.1 | Map each assertion in `apps/econ-rts/e2e/verify-behavioral.mjs` to an existing or proposed named test. Record W1–W7 timings, including opt-in W7, host, build and cache state. |
| IT-4c.2 | Compare the JS oracle with the Rust oracle and extend only missing reusable capabilities. Drive the real input systems through `HeadlessAppHarness`. Derive expectations independently of production picking and hover results. |
| IT-4c.3 | Move camera projection, badge anchoring, terrain occlusion, boundary and overlap checks into Rust. Preserve 100 seeded picks, all target classes, at least 99 exact selections and 100% nearest-occluder accuracy with nonzero overlap cases. Exercise both existing DPR settings. |
| IT-4c.4 | Extend the valley and harvest tests for uncovered workflows, marquee and five-unit cap, contextual orders, progression, HUD and ledger state, strategic and possessed placement, pause/resume and invalid placement invariants. Check state through probes after input. |
| IT-4c.5 | Retain a small Playwright suite for boot, fingerprint and hardware WebGPU health, JS/WASM/GPU errors, real pointer selection and orders, canvas scaling, DOM controls and same-frame badge alignment within 2 CSS pixels during camera movement. Keep native/WASM parity for P0 with and without camera input and both P1 scenarios. Rust owns fixtures and expected hashes. |
| IT-4c.6 | Update `tools/xtask` nodes, aliases, dependencies, fingerprints, timeouts, integration tests, Windows bridge invocation, specs and run instructions. Document each former W-node's replacement and the reduction in real-browser stress coverage. |
| IT-4c.7 | Verify the replacements side by side, then delete `apps/econ-rts/e2e/verify-behavioral.mjs` and its JS oracle. Recheck the runner after deletion and remove stale active references. |

**Exit criteria**

- Every prior assertion has a recorded disposition and passing replacement. Distinguish Rust coverage from actual browser evidence. The seeded Rust suite replaces exhaustive browser sampling and cannot certify DOM event delivery.
- Run the focused Rust suites, `cargo test -p xtask`, `cargo xtask test --headless-only`, isolation checks and the full hardware browser path. Require passing integration checks on the supported WSL2 backend with zero runtime errors. Blocked or unavailable checks leave the slice pending.
- Record comparable cold and warm timings before and after migration, separating headless, browser and total time. Report coverage changes alongside timings. No new performance threshold is assumed.

---

## Slice `IT-5` — Minimal Onboarding of 3 Uncovered Apps & Full Canonical Bounds Audit

- **Owner:** Editor & UI Engineer (`graph-editor`, `svo-demo`) + Simulation & Gameplay Engineer (`turnbased-rpg`, `sim-core`)
- **Dependencies:** `IT-2`, `IT-3`, and `IT-4c` for browser onboarding (using `IT-4b` on WSL2) *(independent `sim-core` bounds audit and headless Rust tests in `IT-5` do not wait on `IT-4b` or `IT-4c`)*
- **Candidate `WRITE_SCOPE`:** `crates/sim-core/src/picking.rs`, `apps/{graph-editor,turnbased-rpg,svo-demo}/{tests,e2e}/**`
- **Deliverables:**
  1. Expand `crates/sim-core/src/picking.rs::canonical_archetype_pick_bounds_match_procedural_volumes` to assert bounds & origin alignment for **all** `(ArchetypeId, stage)` entries in `build_all_stage_volumes()` and wire `cargo test -p sim-core --features bevy` as a mandatory DAG L1 node.
  2. Add thin onboarding scenarios ([02-scenario-contract-and-runner-design.md §2.3](./02-scenario-contract-and-runner-design.md#23-minimal-per-app-onboarding-scenarios-uncovered-apps)) for `apps/graph-editor`, `apps/turnbased-rpg`, and `apps/svo-demo` (in-process smoke + minimal Playwright WebGPU boot/interaction smoke reusing `harness.mjs`).
- **Required Capable Environment (Browser Exits):**
  - Browser smoke verification **must** run in a capable environment providing: `trunk` + `wasm32-unknown-unknown` target (for fresh fingerprinted `dist/`), and Node + Playwright + Chromium with an operational **hardware** WebGPU adapter+device (software/SwiftShader adapters fail closed with `HARDWARE_GPU_REQUIRED` exit `3`): on WSL2 via the `IT-4b` Windows-native browser backend (no Linux `xvfb-run` dependency), or on native Linux/desktop hosts with hardware WebGPU (plus `xvfb-run` on headless native Linux).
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
