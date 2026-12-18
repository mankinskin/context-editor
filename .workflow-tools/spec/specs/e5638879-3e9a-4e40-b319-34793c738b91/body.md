# tools/xtask — Input-Content Fingerprinted Build Cache, DAG Test Runner & Isolation Verifier

## Purpose
Workspace build/test orchestrator (`cargo xtask` via `.cargo/config.toml` alias `xtask = "run -p xtask --"`) implementing Slice `IT-2` of the Interaction Testing Track: content-addressed SHA-256 build fingerprinting, static-validated DAG execution with transitive prerequisite closure and resource-token scheduling, deduplicated `p0_lockstep_hash` & `trunk build` caching, PID/PGID watchdog termination, automated finite-sample isolation verification (`--check-isolation`), and machine-readable reporting (`results.json` + `junit.xml`).

## Architectural Boundaries & Dependency Purity
- **Orchestrator-only binary:** `tools/xtask` is a workspace member tool crate (`tools/xtask/Cargo.toml`) whose direct dependencies are strictly minimal (`anyhow`, `clap`, `hex`, `libc`, `serde`, `serde_json`, `walkdir`).
- **Zero engine or transport coupling:** `tools/xtask` MUST NOT depend on any kernel crate (`crates/*`), application crate (`apps/*`), Bevy, `wgpu`, Dioxus, or MCP (`rmcp`). Production kernel crates and WASM targets MUST NOT depend on `tools/xtask`.
- **Leaf preservation:** Existing standalone `cargo test` commands and Playwright ESM scripts (`apps/econ-rts/e2e/verify-behavioral.mjs`, `apps/level-editor/e2e/verify-behavioral.mjs`, `apps/level-editor/e2e/verify-visual-baseline.mjs`) remain runnable standalone and are invoked as leaf nodes by `WorkspaceExecutor`.

## Behavioral Contract

### 1. Content-Addressed Build Fingerprinting (`src/sha256.rs`, `src/fingerprint.rs`)
- **Zero-dependency FIPS 180-4 SHA-256 (`Sha256`, `sha256_hex`):** Self-contained hasher verified against NIST test vectors.
- **Input-content hashing (`compute_build_fingerprint`):** Computes `CTX_BUILD_FINGERPRINT_V1` SHA-256 over:
  - Target name, Cargo `--profile`, `--target` triple, `rustc --version`, sorted `--features`, and build-affecting environment variables (`RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`, `CARGO_BUILD_RUSTFLAGS`, `CARGO_TARGET_*`, `TRUNK_*`, `CTX_BUILD_MODE_*`, `ECON_RTS_FEATURE_*`).
  - Normalized relative paths and live working-tree bytes of all tracked (staged, unstaged, deleted — encoded with `DELETED` sentinel) and untracked non-ignored files discovered via `git ls-files -z --cached --others --exclude-standard` (with `walkdir` fallback outside git) across `Cargo.toml`, `Cargo.lock`, `.cargo/config.toml`, `crates/**`, `assets/**`, and `apps/<target>/**` (or all `apps/**` for `workspace`/`all`).
  - **Generated output exclusions only (`is_excluded_output_path`):** Excludes `target/`, `.git/`, `node_modules/`, `apps/*/dist/`, `dist/`, `*.actual.png`, `*.diff.png`, `*.log`, and `QA_SCREENSHOT_DIR` (when inside the workspace). Never excludes source, config, asset, or untracked build inputs.
- **Sidecar & runtime parity (`write_dist_fingerprint_sidecar`, `read_dist_fingerprint_sidecar`, `verify_dist_fingerprint`):**
  - `B2`/`B3` pass `CTX_BUILD_FINGERPRINT=<hex>` into `trunk build` (forwarded into compiled crates via `apps/{econ-rts,level-editor}/build.rs`) and write `apps/<app>/dist/.build-fingerprint.json` (`BuildFingerprintSidecar`, `schema_version: 1`) on success.
  - `cargo xtask fingerprint --target-app <app> --verify`, `cargo xtask test --no-rebuild` (`--require-fresh-fingerprint`), `W1`, and `harness.mjs::verifyBuildFingerprint` fail closed with exit code `4` (`ExitCode::StaleFingerprint`) on missing `dist/index.html`, missing/invalid sidecar, or mismatched SHA-256 / runtime `build_fingerprint`.

### 2. Static-Validated Workspace DAG, Closure & Resource Scheduler (`src/dag.rs`, `src/workspace_dag.rs`)
- **Workspace DAG (`build_workspace_dag_nodes`):**
  - Rust/L1 branch: `B1` (`build_sim_core_bevy`) → `T1` (`sim_core_bounds_audit`), `T2` (`lockstep_hashes_all`), `T3` (`econ_rts_inproc_pointer_suite`), `T4` (`econ_rts_worker_harvest`), `T5` (`level_editor_inproc_gizmo_undo`), `T6` (`econ_rts_unit_tests`), `T7` (`level_editor_unit_tests`).
  - `econ-rts` L2 branch: `B2` (`build_econ_rts_wasm`) → `W1` (`econ_rts_boot_check`) → `W2` (`econ_rts_legacy_parity`, also depends on `T2`), `W3` (`econ_rts_picking_smoke`), `W4` (`econ_rts_orders_cap5`), `W5` (`econ_rts_badges_same_frame`), `W6` (`econ_rts_placement`), `W7` (`econ_rts_picking_stress`, opt-in).
  - `level-editor` L2 branch: `B3` (`build_level_editor_wasm`) → `L1` (`level_editor_boot`) → `L2` (`level_editor_web_gizmo_undo`), `L3` (`level_editor_ui_capture_t5`), `L4` (`level_editor_visual_7`, opt-in, declares all `7` `.png` + `7` `.json` committed baseline files).
- **Pre-flight validation before any build or browser launch:**
  - `DagGraph::validate_and_build` rejects empty IDs, duplicate IDs/aliases, self-dependencies, unknown prerequisites, and cycles (Kahn's algorithm).
  - `DagGraph::select_closure` computes the exact transitive prerequisite closure for repeated/comma-separated `--filter` node IDs or aliases (e.g. `--filter W4` → `{B2, W1, W4}`; `--filter level_editor_visual_7` → `{B3, L1, L4}`), rejecting unknown tokens.
  - `DagGraph::validate_selected_baselines` fails closed with exit `2` before any build or browser starts whenever a selected node is missing committed baseline files and `--update` was not passed.
- **Resource-token parallelism & failure isolation (`execute_dag`):**
  - `ResourceBudget` / `ResourcePool` enforce `cpu` (`--jobs` / available parallelism), `browser_slot = 1`, `webgpu_slot = 1`, `native_paint_lock = 1`, and `cargo_build = 1`.
  - When a node ends in `FAIL` or `UNAVAILABLE`, downstream dependents are short-circuited as `BLOCKED` with `root_cause_node_id` propagated transitively, while independent branches continue executing to completion. Zero masking retries (`retries = 0`).
- **Capability gating (`CapabilitySet::probe`, `CapabilitySet::missing_for`):**
  - Probes `cargo`, `trunk`, `wasm32-unknown-unknown` stdlib, `node`, Playwright (`apps/level-editor/e2e/node_modules/@playwright/test/package.json`), WebGPU, and `xvfb-run` / `DISPLAY`.
  - Missing required capabilities report `NodeStatus::Unavailable` → exit code `3` (never `PASS`, JUnit `<error>`).

### 3. Actionable Exit Codes (`ExitCode`, `compute_exit_code`)
- `0` (`AllPassed`): All selected nodes passed (or `--help`/`--version`/`--list`).
- `1` (`TestFailed`): One or more nodes ended in `FAIL` (including partial runs with `BLOCKED` dependents).
- `2` (`InvalidCliOrDag`): Pre-flight CLI error, unknown `--filter`/`--scenario`, DAG cycle/duplicate/unknown dep, or missing committed visual baseline without `--update` (before any browser launch).
- `3` (`CapabilityUnavailable`): Required environment capability unavailable (`UNAVAILABLE` never treated as success).
- `4` (`StaleFingerprint`): Missing/stale/mismatched `dist/.build-fingerprint.json` or runtime `build_fingerprint` (including unstaged, staged, untracked, or deleted build inputs).
- `5` (`WatchdogTimeout`): Child process exceeded `--timeout-secs` and was terminated by PID/PGID watchdog.

### 4. Deduplication & Process-Group Watchdog (`src/workspace_dag.rs`, `src/process.rs`)
- **`p0_lockstep_hash` deduplication (`run_t2_lockstep` & `W2`):** Caches `p0_lockstep_hash --scenario all` in memory (`lockstep_cache`) and immutably on disk (`target/xtask-cache/lockstep/<sim_core_fp>.json`, `LockstepCachePayload`), recording `p0_lockstep_invocations` (`0` on warm hit, `1` on cold miss), and exports `CTX_LOCKSTEP_CACHE_FILE` to `W2` (`apps/econ-rts/e2e/verify-behavioral.mjs`) so `W2` reuses `T2` hashes with `0` duplicate spawns.
- **`trunk build` deduplication (`run_wasm_build`):** Verifies `dist/.build-fingerprint.json` first (`CacheFlag::Warm`, `0` builds), enforces `--no-rebuild` (`StaleFingerprint`), and guards in-run uniqueness via `built_apps`, recording `trunk_build_invocations`.
- **PID/PGID watchdog (`run_command_with_watchdog`):** Spawns each child in an isolated Unix session/process group (`setsid` / `setpgid(0, 0)`). On timeout, sends `SIGTERM` to `-pgid` and `pgid`, waits `80ms`, escalates to `SIGKILL`, and reaps the child — never killing by process name (`pkill`/`killall`).

### 5. Isolated Scenarios, Finite-Sample Isolation Verifier & Reporting (`src/cli.rs`, `src/isolation.rs`, `src/report.rs`)
- **`--scenario <id>` (`resolve_isolated_scenario`, `run_single_scenario`):** Runs one isolated scenario (`worker_harvest_proof`, `valley_pointer_suite`, `level_editor_gizmo_undo`, plus aliases) with zero prior state and optional `--no-rebuild` dist verification.
- **`--check-isolation` (`run_isolation_suite`, `build_five_orderings`):** Prebuilds test binaries once, then executes (`retries = 0`):
  1. `1` A–B–A sequence (`3` runs: `worker_harvest_proof` → `level_editor_gizmo_undo` → `worker_harvest_proof`, asserting identical deterministic test-result summary across both `A` runs);
  2. `5` orderings (`forward`, `reverse`, plus SplitMix64 seeds `0xA11CE`, `0xB0B0`, `0xCAFE`);
  3. `3` focused single-scenario runs.
- **Reports (`write_reports`, `render_junit_xml`, `print_terminal_summary`):** Writes `results.json` (`ResultsJson`, `schema_version: 1`, including `build_fingerprints`, `p0_lockstep_invocations`, `trunk_build_invocations`, `summary_counts`, per-node reports + tails, and optional `isolation` summary), `junit.xml`, failure diagnostic logs under `<report-dir>/diagnostics/<node>.log`, and a concise terminal summary.

### 6. `IT-4` Landed Contract Surface (`IN_PROGRESS` — Live Browser QA Gate Pending)
All three `IT-2` carryover refinements have landed in code (live `xtask` browser E2E verification of `W2`–`W7` and `L1`–`L3` remains pending for `IT-4` QA signoff):
1. **`(target, target_triple)` fingerprint cache keying:** `WorkspaceExecutor::fingerprints` (`BTreeMap<(String, String), ComputedFingerprint>`) and `fingerprint_for_triple` key cached fingerprints by `(target, target_triple)`, with `fingerprint_map()` emitting `<target>@<triple>` keys so host L1 nodes (`T3`–`T7`) and `wasm32-unknown-unknown` L2 nodes (`B2`/`B3`/`W*`/`L*`) never alias.
2. **`W1` headless Linux Xvfb wrapper:** `run_econ_rts_boot_check` imports and invokes `ensureXvfb()` from `apps/level-editor/e2e/lib/harness.mjs` before `launchBrowser()` for headless Linux WebGPU parity.
3. **`W2` lockstep cache propagation & browser suite migration:** `W2` exports `CTX_LOCKSTEP_CACHE_FILE` (`target/xtask-cache/lockstep/<sim_core_fp>.json`) alongside `CTX_EXPECTED_BUILD_FINGERPRINT` (`W2`–`W7`, `L1`–`L4`), consumed by the migrated `apps/econ-rts/e2e/verify-behavioral.mjs` and `apps/level-editor/e2e/verify-behavioral.mjs` (`window.__levelEditorE2E`).

## Verification
- `rtk cargo test -p xtask` (`10` passed: NIST SHA-256 vectors, unstaged/staged/untracked/deleted/env fingerprint invalidation & output exclusion, static DAG cycle/duplicate/unknown-dep/missing-baseline validation, `--filter` transitive closure, `FAIL` → `BLOCKED` root-cause propagation with independent branch passing, exit codes `3`/`4`/`5` including real `sleep 5` PID/PGID watchdog termination, `results.json`/`junit.xml`/5-seed isolation contract, `verify-visual-baseline.mjs` fail-closed exit `2`, CLI exit `2` & exit `4`)
- `rtk cargo xtask test --list`
- `rtk cargo xtask test --headless-only`
- `rtk cargo xtask test --check-isolation`
- `rtk cargo check --workspace --target wasm32-unknown-unknown`
