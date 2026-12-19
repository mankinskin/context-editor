# Interaction Testing Track

> **Status: Gate A Scope Approved (`2026-12-18`) — `IT-1a`, `IT-1b`, `IT-2`, `IT-3`, `IT-4` & `IT-4b` `QA_VERIFIED`; `IT-4c` `IN_PROGRESS`; `IT-0`, `IT-5`–`IT-7` `PENDING`**
>
> **Next up — [IT-4c](./03-phased-implementation-and-verification-slices.md#it-4c)** (approved 2026-12-19, implementation underway). Rust will own behavioral scenarios and assertions across applications. Keep Playwright focused on browser integration. Retire the `econ-rts` behavioral script after verifying its replacements. IT-5 browser onboarding follows this migration. The bounds audit and headless tests can proceed in parallel.
>
> Gate A scope decisions **`G-A1`–`G-A5`** are **approved** (all five recommended options locked below, updated to incorporate the agreed custom MCP test driver architecture `tools/context-test-mcp` over our shared Rust testing API). **`IT-1a` is implemented, contract-reviewed, and `QA_VERIFIED`** (`crates/kernel-test-support`, `apps/econ-rts/src/lib.rs` headless-safe wiring, and `apps/econ-rts/tests/worker_harvest_proof.rs`; living specs synced under `.workflow-tools/spec/`). Its `G-A5` baseline is cold `3.60s` wall / `0.12s` in-binary and warm `0 / 10` failures, median `0.439s` wall / `0.12s` in-binary. The cold figure was supplied as the prior measured baseline; this re-verification began with cached build artifacts (first observed run: `0.469s` wall / `0.12s` in-binary), so it did not independently reproduce a cold build.
>
> **`IT-1b` is implemented, contract-reviewed, and `QA_VERIFIED` (`2026-12-18`)** (`apps/econ-rts/tests/valley_pointer_suite.rs`; independent CPU oracle and deterministic Flow A regressions). Its measured focused-suite cold baseline (after package clean) is `8.63s` wall / `3.69s` in-binary; warm sample `0 / 5` failures, median `3.973s` wall / `3.69s` in-binary. The warm wall/in-binary pairs were `3.973/3.68`, `3.963/3.69`, `3.975/3.70`, `3.955/3.67`, and `3.992/3.72` seconds (wall includes RTK wrapper overhead). A–B–A reused-harness equivalence: `0 / 3` discrepancies; ordering independence: `0 / 5` discrepancies (`forward`, `reverse`, `0xA11CE`, `0xB0B0`, `0xCAFE`; `retries = 0`).
>
> **`IT-2` is implemented, contract-reviewed, and `QA_VERIFIED` (`2026-12-18`)** (`tools/xtask`, `.cargo/config.toml` `cargo xtask` alias, input-content fingerprinted cache, DAG runner, watchdog and isolation verifier, and fail-closed visual-baseline preflight). Verification: `cargo test -p xtask` (`10` passed); cold/warm `cargo xtask test --headless-only` `5.30s` / `5.12s` with `p0_lockstep_invocations` `1` / `0` and `trunk_build_invocations=0` on both; isolation `0 / 21` failures (`retries=0`); W1 no-rebuild browser/runtime fingerprint parity passed; workspace WASM check passed; spec health `16` checked, `issues_count=0`. Full record is in [Slice IT-2](./03-phased-implementation-and-verification-slices.md#slice-it-2--input-content-fingerprinted-build-cache-dag-runner--isolation-verifier-qa_verified-2026-12-18). `G-A5` thresholds remain unhardened.
>
> **`IT-3` is implemented, contract-reviewed, and `QA_VERIFIED` (`2026-12-18`)** (`apps/level-editor/src/lib.rs` headless-safe wiring, `sync_editor_hud_state` `OnceLock` decoupling, and `apps/level-editor/tests/level_editor_gizmo_undo.rs`; living specs synced under `.workflow-tools/spec/`), proving `crates/kernel-test-support` reuse across two distinct apps with zero app-specific additions and confirming no `crates/kernel-test-driver` crate split is needed. The prior measured focused-suite baseline (wall / in-binary) is cold `4.49s / 0.28s`; five warm runs had `0 / 5` failures, median `0.57s / 0.28s` (not remeasured in this gate). Re-verification passed browser `T1–T10` `10/10` in `67.3s`, with no captured console/page errors or WASM panic messages, and passed `cargo test -p level-editor` (`10`), `cargo test -p econ-rts` (`15`), workspace WASM check, and specification health (`15` checked, `0` issues).
>
> **`IT-4` is implemented, contract-reviewed, and `QA_VERIFIED` (date-free evidence):** Rust and Playwright E2E migration is verified across `tools/xtask`, `apps/econ-rts`, and `apps/level-editor` with local compiled Tailwind CSS (`30.0 KB` via Trunk in `B2` & `B3`), a fail-closed loopback-only guard (`EXTERNAL_NETWORK_REQUEST_BLOCKED` in `harness.mjs`; `0` external network requests and `0` JS/WASM/WebGPU/console errors across all runs), `?e2e=1` `econ-rts` behavioral render downscaling (`render_scale=0.25, shadow_rays=false, reflection_rays=false`), per-test `withWarmContext` isolation, structured readiness/`build_fingerprint` checks, and `0` `setTimeout`/`waitForTimeout` gameplay sleeps. QA returned `VERDICT: PASS` across all gates: L1 & isolation (`cargo test -p xtask` `14/14`, `cargo test -p econ-rts --lib` `11/11`, workspace WASM check `PASS`, `cargo xtask test --headless-only` `8/8 PASS` in `8.15s`, `cargo xtask test --check-isolation` `0/21` failures in `34.34s`); `econ-rts` `W1–W7` `PASS` in `300.38s` (`-68.8%` vs. `963.1s` pre-downscaling; default `W1–W6` `206.9s` with `p0_lockstep_invocations=0` in `W2`; opt-in `W7` `93.50s` with `100/100` exact picks & `3/3` overlaps); `level-editor` behavioral `L1–L3` (`T1–T10`) `PASS` in `138.04s` (`+70.62s` / `+104.93%` vs. historical shared-page `67.30s` baseline due to 10× isolated cold WASM/WebGPU boots) and visual `L4` (`7` refreshed full-quality baselines for `Simulation (P0) · P1`) `7/7 PASS` fail-closed without `--update` in `263.05s`; exact-scope cold→warm `results.json` comparator (`W1, L1`) `33.86s -> 20.18s` (`-13.68s`, `-40.40%`, `comparable: true`, `trunk_build_invocations=0`). Full date-free record, operational tier discipline (`--headless-only` per edit, targeted `--filter` for browser/UI/shader changes, `--include-opt-in` for `W7`/`L4` milestone gates), and optional follow-up runner speedups are in [Slice `IT-4`](./03-phased-implementation-and-verification-slices.md#slice-it-4--regression-free-browser-suite-migration-econ-rts--level-editor-qa_verified).
>
> **`IT-4b` is implemented, contract-reviewed, and `QA_VERIFIED`:** WSL2 Windows-native Playwright browser backend is verified across `tools/xtask` (`--browser-backend auto|local|windows`, WSL2 auto-detection, Windows capability checks without Linux Playwright/`xvfb-run`, V3 receipt identity over `browser_backend` + verified `win32` non-xvfb probe `playwright.{version, inputsSha256}`, `3s` Windows wrapper SIGTERM grace vs. `80ms` default, and `SIGINT`/`SIGTERM` propagation), `apps/level-editor/e2e/{setup-win-playwright.mjs,wsl-win-runner.mjs,lib/win-tooling.mjs,lib/harness.mjs,probe-hardware.mjs}`, and `apps/econ-rts/e2e/{verify-boot.mjs,verify-behavioral.mjs}` (`W1` standalone leaf + `W2` strict Windows lockstep with zero `cargo` fallback). Measured QA evidence (`git diff --check` clean after EOF whitespace repair): `25` Rust `xtask` tests + `cargo check -p xtask --tests` passed, `18` JS tests passed (`0` skipped), `16` specs healthy; Windows `10.0.26300` x64 Node/npm isolated Playwright `1.62.1` + Chromium `151.0.7922.34` on NVIDIA Blackwell passed `deviceVerified` non-fallback headed and headless preflight; integrated `E2E_HEADLESS=1` auto WSL2→Windows runs passed bare `8/8` in `6.62s` (no Trunk), `W1` live `11.714s` + cold `B2` `19.385s` (only Trunk build), repeat `W1` `PASS(REUSE)` `1.757s`, forced live `W1` `9.670s`, and `W3` live `8.901s` (matched worker, stationary tree, and scatter-adjacent water; `0` JS/WASM/WebGPU errors); `SIGTERM` exited `143` in `101ms` with child absent, port closed, and profile cleaned. No full browser suites (`--browser`/`--all`), `W7`, `L4`, or visual baseline refreshes were run; `IT-4` is not reopened. WSL2 browser validation is now unblocked — **next action: `IT-4c`**. See [Slice `IT-4b`](./03-phased-implementation-and-verification-slices.md#slice-it-4b--wsl2-windows-native-browser-testing-backend-qa_verified) and [02 §5.3](./02-scenario-contract-and-runner-design.md#53-wsl2-windows-native-browser-backend-it-4b). Remaining slices (`IT-5`, `IT-0`, `IT-6`, deferred `IT-7`, `tools/context-test-mcp`, and runtime listeners) remain **`PENDING`**.
>
> **Explicit Non-Signoffs:** `G-A5` performance/CI thresholds remain **unhardened** despite the recorded `IT-1a` and `IT-1b` baselines; no benchmark/contract signoff is implied. `Gate B-BRP` (`IT-0` Go/No-Go) and `Gate B` (`IT-7`) remain open.
>
> **Precedence & Non-Supersession:** This track runs **parallel** to [Kernel](../kernel/README.md). It does **not** supersede [VERIFICATION-STRATEGY.md](../kernel/02-platform-evolution-and-apps/VERIFICATION-STRATEGY.md), live specs under `.workflow-tools/spec/`, or open [Plan 03 (`P1.7`)](../kernel/03-planetary-economic-rts/02-phase-1-unified-entities-and-physical-economy.md) obligations. All existing gates—including `econ-rts` independent interaction groups, opt-in `--group picking-stress`, final `P1.7` browser revalidation, and repeat L4 human playtest—remain active and unclosed (no `P1.7` signoff).

[All tracks](../README.md)

---

## Core Architectural Principle & End-to-End Topology

> **MCP is a thin adapter, not the test infrastructure itself.** Automated Rust tests (`cargo test`) and AI agents share the exact same underlying Rust scenario, 3-level interaction, introspection, and trace contracts.

```
AI Agent
  │
  ▼ (MCP — evaluating official Rust MCP SDK: https://github.com/modelcontextprotocol/rust-sdk / rmcp)
tools/context-test-mcp  (thin Rust MCP adapter; consolidated intent-based tools)
  │
  ▼
Shared Rust Test API    (scenarios, 3-level interaction, local compound runner, probes, traces)
  ├──► 1. Native BRP Adapter  (live Bevy app: opt-in e2e-brp + server-allowlisted ctx_e2e/*;
  │                            or Candidate C narrow loopback/stdio fallback if BRP fails IT-0)
  ├──► 2. In-Process Driver   (headless deterministic Bevy app in Rust + cargo test regressions)
  └──► 3. Browser Adapter     (Playwright + ?e2e=1 read-only WASM JS bridge)
  │
  ▼
Shared Testing Contracts (transport-free)
  • Scenarios & Fixtures   • Interaction Drivers (3 fidelity levels)   • Introspection & Assertions
```

### Component & Workspace Boundaries

| Component | Responsibility | Purity / Security Boundary |
|---|---|---|
| `crates/kernel-test-support` | Shared transport-free scenario schema, 3-level interaction contract, semantic snapshot/probe types, diagnostic channels, and replayable trace contracts | Dev-dependency / test-only; **zero** MCP, HTTP, BRP listener, or Playwright dependencies |
| `crates/kernel-test-driver` *(optional split — **Not Needed**, decided in `IT-3`)* | Originally considered if separating Bevy plugin/schedule deps from lightweight `kernel-test-support` contracts proved necessary across two apps; **`IT-3` confirmed split is unnecessary** because `default = ["bevy-driver"]` vs. `--no-default-features` in `crates/kernel-test-support` cleanly isolates pure contracts from Bevy schedule helpers with zero app-specific additions | Kept inside `crates/kernel-test-support` (`bevy-driver` feature); transport-free; kernel crates never depend on it |
| `tools/context-test-mcp` | Rust MCP server binary (evaluating official Rust MCP SDK `rmcp`) exposing consolidated agent-facing tools over the Shared Rust Test API across Native BRP, In-Process, and Browser adapters | Strictly outside kernel crates; orchestrates local compound runs (`interaction_run`, `wait_until`) rather than per-frame RPC polling |
| `tools/xtask` | Workspace `xtask` binary for automated DAG suite orchestration, input-content build fingerprinting/caching, finite-sample isolation verification, and Playwright leaf execution | Build/test orchestrator only; invokes existing standalone scripts as leaf nodes |
| App-specific test adapters (`apps/*`) | Domain-specific fixture construction, semantic alias binding, domain probes (`SimWorld` / SVO), independent CPU oracle inputs, and pure-Rust regression tests | App-owned; production kernel crates (`crates/*`) stay strictly free of MCP, HTTP, BRP listeners, and Playwright |

---

## Plan Documents (Locally Numbered)

| Plan | Status | Focus |
|---|---|---|
| [00 — Current-State Testing Map & Research Verdict](./00-current-state-map-and-research-verdict.md) | Baseline Analysis (Gate A Approved) | Verified L1–L4 inventory across 12 kernel crates & 5 apps, coverage gaps vs. docs, why `P1.7` E2E is slow/brittle, capability comparison (`Standard BRP` vs. `BRP Extras` vs. `context-test-mcp` + Shared API), and verdict on [`research/INTERACTION_TESTING.md`](../../research/INTERACTION_TESTING.md) + Bevy `0.18.1` BRP / `bevy_brp` `v0.19.0` |
| [01 — Driver Architecture & Boundaries](./01-driver-architecture-and-boundaries.md) | Scope Approved — Unimplemented | End-to-end topology (`tools/context-test-mcp` over Shared Rust Test API), 5 component boundaries, production-schedule in-process Rust driver, 3-level interaction fidelity contract, global-state isolation, Dioxus Native vs. Web DOM gating, independent CPU oracle, consolidated agent MCP capability surface, and live-agent security/fallback boundaries |
| [02 — Cross-Driver Scenario Contract & DAG Runner](./02-scenario-contract-and-runner-design.md) | Scope Approved — Partially Landed (`IT-2`/`IT-4`/`IT-4b` live & `QA_VERIFIED`; Budgets Pending) | Deterministic fixture, 3-level interaction & semantic alias contract, worked `econ-rts` & `level-editor` flows, local `econ-rts/worker-harvest` compound run + structured boundary failure diagnostics, agent discovery → trace minimization → ergonomic pure-Rust regression test (`cargo test`), 3 uncovered apps, input-content fingerprinted build cache, isolation proofs, DAG runner, WSL2 Windows-native browser backend contract ([§5.3](./02-scenario-contract-and-runner-design.md#53-wsl2-windows-native-browser-backend-it-4b)), and baseline-first criteria |
| [03 — Phased Implementation & Verification Slices](./03-phased-implementation-and-verification-slices.md) | `IT-1a`, `IT-1b`, `IT-2`, `IT-3`, `IT-4` & `IT-4b` `QA_VERIFIED`; `IT-4c` `IN_PROGRESS`; `IT-0`, `IT-5`–`IT-7` `PENDING` | Thin-first slices (`IT-0` 3-candidate comparative spike, `IT-1a`/`IT-1b`, `IT-2`–`IT-4`, `IT-4b` WSL2 Windows-native browser backend `QA_VERIFIED`, next `IT-4c` Rust consolidation, then `IT-5`–`IT-6` unified `tools/context-test-mcp`, deferred `IT-7`) with owners, dependencies, candidate `WRITE_SCOPE`, verification checks, measurable exit criteria, decision gates, and explicit parallel/serialization rules |

---

## Exists Today vs. Remaining Approved Scope vs. Blockers

| Area | Exists Today | Remaining Approved Scope | Current Blockers / Risks |
|---|---|---|---|
| **L1 Rust & Sim Gates** | `557` baseline `#[test]` across 12 crates (`535`) & 5 apps (`22`) **plus** `IT-1a` (`kernel-test-support`: `6` original unit tests; `worker_harvest_proof.rs`: `1` production-schedule proof, `QA_VERIFIED`), `IT-1b` (`kernel-test-support`: `7` tests; `valley_pointer_suite`: `4` tests, full Flow A + CPU oracle + DPR/isolation checks, `QA_VERIFIED`), `IT-2` (`tools/xtask`: `10` tests covering SHA-256 build fingerprinting, DAG closure/propagation, exit codes `0`–`5`, PID/PGID watchdog, isolation orderings, and fail-closed visual baseline verification; `QA_VERIFIED`), and `IT-3` (`level-editor` reuse and gizmo/undo proof, `QA_VERIFIED`); `sim-core` Criterion bench + `p0_lockstep_hash` example; `4` `InteractionTestHarness` tests | Expand canonical bounds audit across all stages (`IT-5`) & ensure CI runs `sim-core --features bevy` | `IT-1a`/`IT-1b`/`IT-2`/`IT-3` finite-sample and cold/warm baselines recorded but G-A5 thresholds remain unhardened; remaining apps still have per-app `OnceLock` bridges & `ui-shell` atomics/`PAINT_TEST_LOCK` constraining parallel tests |
| **L2 Browser E2E & Visuals** | `tools/xtask` (`cargo xtask`) input-content build fingerprinting (`dist/.build-fingerprint.json` + `CTX_BUILD_FINGERPRINT`, `(target, target_triple)` cache keying, excluding `apps/*/e2e/**` from WASM builds), lockstep cache (`target/xtask-cache/lockstep/<fp>.json` + `CTX_LOCKSTEP_CACHE_FILE`), headless-by-default DAG runner (bare `cargo xtask test` = `B1,T1..T7` with zero GPU probe; `--browser` = non-opt-in browser nodes; `--all` / `--include-opt-in` = full including always-live `W7`/`L4`; `--browser-backend auto|local|windows`, `--filter`, `--force-rerun`, `--scenario`, `--check-isolation`, `--no-rebuild`, `--update`, exit codes `0`–`5`, JSON + JUnit reports, `--compare-results` excluding receipt-reused nodes), fresh hardware-only WebGPU preflight (`probe-hardware.mjs` before builds/receipts, exit `3` on `WIN_TOOLING_REQUIRED`/`LOOPBACK_UNREACHABLE`/`HARDWARE_GPU_REQUIRED`), V3 per-PASS receipts (`CTX_BROWSER_PASS_RECEIPT_V3`) for routine browser nodes `W1..W6` & `L1..L3`; `IT-4b` WSL2 Windows-native backend *(`QA_VERIFIED`)*: `setup-win-playwright.mjs [--check]`, `wsl-win-runner.mjs --mode probe|test`, `apps/econ-rts/e2e/verify-boot.mjs`, strict Windows lockstep in `W2`, `3s` Windows wrapper SIGTERM grace + signal propagation; `IT-4` browser suites (`apps/econ-rts/e2e/verify-behavioral.mjs`, `apps/level-editor/e2e/verify-behavioral.mjs`, local `30.0 KB` Tailwind CSS via Trunk, `EXTERNAL_NETWORK_REQUEST_BLOCKED` loopback guard, explicit hardware-only `?e2e=1` lower behavioral render quality, `withWarmContext`, `verifyBuildFingerprint`, zero `setTimeout` gameplay sleeps); fail-closed `verify-visual-baseline.mjs` (`--update` required to write baselines; no new visual baseline updates) | **IT-4c** moves deep RTS checks to Rust and retires the JS behavioral suite. **IT-5** will add minimal E2E onboarding for `graph-editor`, `turnbased-rpg`, `svo-demo` (+ full `sim-core` bounds audit); evaluate in-page reset vs. 10× cold WebGPU boots for `level-editor` `T1–T10` | **WSL2 browser blocker removed (`IT-4b` `QA_VERIFIED`, unblocking `IT-5` WSL2 browser validation).** Remaining constraints/open items: Linux Chromium SwiftShader remains unsupported (`HARDWARE_GPU_REQUIRED`, exit `3`); native Linux hardware browser verification remains pending (ordinary non-WSL2 hosts & bare Rust-only `cargo xtask test` unaffected; no old CPU baseline equivalence claimed); `P1.7` browser revalidation & L4 repeat still open; `3` apps have zero scripted E2E until `IT-5` |
| **Native Live Debugger / Agent Bridge** | None (`bevy_remote` is not enabled; `Cargo.lock` pins `bevy = 0.18.1`); Web Playwright exists today for browser sessions | Optional parallel `IT-0` 3-candidate comparative spike (**Candidate A:** stock `bevy_brp_mcp` `v0.19.0`; **Candidate B [Preferred]:** `tools/context-test-mcp` over `bevy_remote` `0.18.1` + server-allowlisted `ctx_e2e/*`; **Candidate C [Fallback]:** `tools/context-test-mcp` over narrow loopback/stdio + in-process/CLI), feeding unified `tools/context-test-mcp` delivery in `IT-6` | `RemotePlugin::default()` exposes arbitrary writes and `RemotePlugin::empty()` is private in `0.18.1`; `SimWorld` tables are non-`Reflect` and `Camera::computed` is `#[reflect(ignore)]`; `bevy_brp` `v0.19.0` does not inject OS/DOM events or control sim clock |
| **L3 Agent & L4 Human Checks** | Active per `VERIFICATION-STRATEGY.md` | Preserved intact; agent debugging runs through `tools/context-test-mcp` using local compound runs (`interaction_run`, `wait_until`) + structured boundary diagnostics + trace minimization → pure-Rust `cargo test` regression (`IT-6`) | Do not automate away L4 feel/ergonomics or targeted visual parity checks |

---

## Gate A Scope Decisions (Approved `2026-12-18`)

User explicitly approved all five Gate A recommendations on `2026-12-18` (updated to incorporate the custom `tools/context-test-mcp` thin-adapter architecture over the shared Rust test API). Each disposition below locks **implementation scope only**; `IT-1a`, `IT-1b`, `IT-2`, `IT-3`, `IT-4`, and `IT-4b` are implemented and `QA_VERIFIED`, work is underway on `IT-4c`.  `IT-5`, `IT-0`, `IT-6`, and `IT-7` remain `PENDING`, no performance thresholds are signed off (`G-A5`), `Gate B-BRP` (`IT-0`) remains open, and `Plan 03 P1.7` remains open.

| ID | Decision | Disposition (`2026-12-18`) | Options Considered | Approved Recommendation |
|---|---|---|---|---|
| **G-A1** | **In-process E2E harness home** | **Approved: `(a)`** *(`IT-1a`/`IT-1b`/`IT-3` `QA_VERIFIED`; no crate split needed)* | **(a)** Minimal shared `crates/kernel-test-support` (dev-dependency only, zero transport; optional `crates/kernel-test-driver` split for Bevy schedule/plugin execution if cleaner during `IT-1a`/`IT-3`) + app-owned adapters; **(b)** App-local test-only helpers first (`IT-1a`), extracting shared helpers only after `IT-3` proves cross-app reuse | **(a)** Small transport-free shared test-support crate for scenarios, 3-level interaction contracts, `ManualDuration`, raw input message helpers, mock `Window`/DPR, condition waiters, probes, and traces (with optional `crates/kernel-test-driver` split), while keeping all domain fixtures/oracles app-owned; forms the Shared Rust Test API wrapped by `tools/context-test-mcp` |
| **G-A2** | **Native live-agent transport (`IT-0`, optional & parallel)** | **Approved: `(a)`** *(`PENDING`; `Gate B-BRP` open)* | **(a)** Optional, parallel 3-candidate comparative spike (`IT-0`) testing Candidate A (`bevy_brp_mcp` `v0.19.0`), Candidate B (**Preferred:** `tools/context-test-mcp` over `bevy_remote` `0.18.1` + server-allowlisted `ctx_e2e/*`), and Candidate C (**Fallback:** `tools/context-test-mcp` over narrow loopback/stdio + in-process/CLI) against one shared `econ-rts` end-to-end demo; **(b)** Skip BRP entirely and go straight to Candidate C / zero-listener CLI + Web Playwright in `IT-6` | **(a) Optional time-boxed 3-candidate `IT-0` spike in parallel** (zero dependency to start `IT-1a`/`IT-1b`), selecting the live native backend for `tools/context-test-mcp` in `IT-6` (Candidate B on BRP Go, automatic fallback to Candidate C if `bevy_remote` `0.18.1` fails server-side write refusal or isolation) |
| **G-A3** | **DAG runner implementation language** | **Approved: `(b)`** *(`IT-2` `QA_VERIFIED`, `2026-12-18`)* | **(a)** Thin Node ESM orchestrator reusing `apps/level-editor/e2e/lib/harness.mjs` for both `cargo` & Playwright nodes; **(b)** Rust `tools/xtask` workspace binary invoking `cargo` & Playwright | **(b) Rust `tools/xtask`** (workspace `xtask` binary) for input-content fingerprinting, typed DAG validation, and isolation proofs, invoking existing Playwright scripts as leaf nodes — avoids splitting Rust build-graph logic into JS |
| **G-A4** | **Sequencing & parallelism relative to `Plan 03 P1.7`** | **Approved: `(a)`** *(`IT-1a`/`IT-1b`/`IT-2`/`IT-3`/`IT-4`/`IT-4b` `QA_VERIFIED`; `P1.7` remains open)* | **(a)** Start thin Rust proof `IT-1a` immediately after Gate A scope approval (allowing test-only `econ-rts` work and non-overlapping crates/apps in parallel; coordinating/serializing only actual competing file writes and concurrent Cargo/Trunk builds); **(b)** Hold all `econ-rts` test work until `P1.7` browser revalidation & L4 repeat close | **(a)** Unblocks the first useful Rust proof (`IT-1a`) immediately after Gate A without waiting for `P1.7` browser revalidation, L4 repeat, slow browser suites, or `IT-0`/BRP. Keep all `P1.7` obligations unchanged, coordinate only actual competing writes/builds, and do **not** turn test-only instrumentation into an automatic full suite rerun |
| **G-A5** | **Performance & reliability criteria approval** | **Approved: Baseline-First** *(IT-1a/IT-1b baselines recorded; thresholds unhardened; no benchmark signoff)* | Proposed baseline-first cold/warm measurement targets and finite-sample reliability checks (explicit run counts, seeds, and denominator; `retries = 0`) in [02-scenario-contract-and-runner-design.md](./02-scenario-contract-and-runner-design.md) | Treat all budgets as **proposed targets**; `IT-1a` baseline is cold `3.60s` wall / `0.12s` in-binary and warm (10 runs) `0 / 10` failures, median `0.439s` wall / `0.12s` in-binary. `IT-1b` focused suite is cold `8.63s` wall / `3.69s` in-binary and warm (5 runs) `0 / 5` failures, median `3.973s` wall / `3.69s` in-binary. These remain calibration baselines; harden no CI thresholds without approval |

---

## How to Start Today (Existing Commands Only)

> **Note:** `IT-1a`, `IT-1b`, `IT-2`, `IT-3`, `IT-4`, and `IT-4b` (WSL2 Windows-native browser backend) are implemented and `QA_VERIFIED`. `IT-4c` is underway; `tools/context-test-mcp`, BRP feature, and `IT-5`/`IT-0`/`IT-6`/`IT-7` remain `PENDING`. Only the commands below are currently available in the repository.
>
> **Operational Tier Discipline, WSL2 Windows Backend & Hardware GPU Policy:**
> - **Per-edit loop (headless default, no GPU required):** Run bare `cargo xtask test` (`B1, T1..T7`; identical to `--headless-only`, running zero Playwright/WebGPU/Windows/Trunk probes).
> - **WSL2 Windows-native browser setup (one-time per host, explicit — never auto-installed mid-test):** Run `node apps/level-editor/e2e/setup-win-playwright.mjs` (or `--check` to verify readiness) to provision pinned Windows `@playwright/test` into dedicated `%LOCALAPPDATA%\context-editor\playwright-e2e` and Windows Chromium under `%LOCALAPPDATA%\ms-playwright`.
> - **Routine browser runs (hardware WebGPU required):** Run `cargo xtask test --browser` (`B1, T1..T7, B2, W1..W6, B3, L1..L3`) or targeted subsets via `cargo xtask test --filter <nodes>` (exact transitive closure; never broadens). `--browser-backend auto|local|windows` defaults to `auto` (`windows` on WSL2 via `wsl-win-runner.mjs`, `local` elsewhere; no silent fallback to Linux Playwright/Xvfb). A fresh hardware preflight runs before any WASM build or receipt lookup and fails closed with exit `3` (`WIN_TOOLING_REQUIRED`, `LOOPBACK_UNREACHABLE`, or `HARDWARE_GPU_REQUIRED`). Routine browser nodes (`W1..W6`, `L1..L3`) may reuse V3 per-PASS receipts (`CTX_BROWSER_PASS_RECEIPT_V3`); pass `--force-rerun` (independent of `--no-rebuild`) to invalidate prior receipts and force fresh live runs (and for live `--compare-results` timing deltas).
> - **Milestone gates:** Run `cargo xtask test --all` or `cargo xtask test --include-opt-in` to include explicit opt-in always-live `W7` (`picking-stress`) and `L4` (full-quality visual baselines; no new baseline updates without `--update`), alongside `cargo xtask test --check-isolation` (headless Rust only, zero GPU probe).
> - **Host paths:** Linux Chromium SwiftShader remains unsupported (`HARDWARE_GPU_REQUIRED`, exit `3`) and zero CPU/software fallback exists across rendering hosts (`ui-shell` rejects CPU/software adapters; `voxel-render` CPU stepdown removed). Native Linux hardware browser verification remains pending. On WSL2, [Slice `IT-4b`](./03-phased-implementation-and-verification-slices.md#slice-it-4b--wsl2-windows-native-browser-testing-backend-qa_verified) ([02 §5.3](./02-scenario-contract-and-runner-design.md#53-wsl2-windows-native-browser-backend-it-4b)) runs Windows-native Playwright against the host Windows GPU (`QA_VERIFIED`).

```bash
# L1 — Workspace, IT-1a/IT-1b/IT-2/IT-3 headless proofs & feature-gated Rust gates (no GPU required)
cargo test --workspace
cargo test -p kernel-test-support
cargo test -p kernel-test-support --no-default-features
cargo test -p xtask
cargo test -p sim-core --features bevy
cargo test -p ui-shell --features native-ui
cargo test -p econ-rts
cargo test -p econ-rts --test worker_harvest_proof
cargo test -p econ-rts --test valley_pointer_suite
cargo test -p level-editor
cargo test -p level-editor --test level_editor_gizmo_undo
node --test apps/level-editor/e2e/gpu-policy.test.mjs apps/level-editor/e2e/wsl-win-runner.test.mjs
cargo check --workspace --target wasm32-unknown-unknown

# L1 — Canonical native lockstep hash CLI (existing)
cargo run -p sim-core --example p0_lockstep_hash -- --scenario all

# WSL2 Windows-native Playwright setup & preflight (IT-4b, QA_VERIFIED)
node apps/level-editor/e2e/setup-win-playwright.mjs --check  # verify Windows Node, isolated Playwright & Chromium
node apps/level-editor/e2e/setup-win-playwright.mjs          # explicit one-time install into %LOCALAPPDATA%\context-editor\playwright-e2e
node apps/level-editor/e2e/wsl-win-runner.mjs --mode probe --script apps/level-editor/e2e/probe-hardware.mjs

# Workspace xtask DAG runner, fingerprinting, hardware preflight & isolation verifier
cargo xtask fingerprint --target-app econ-rts --target wasm32-unknown-unknown
cargo xtask fingerprint --target-app level-editor --target wasm32-unknown-unknown --verify
cargo xtask test --list                           # inspect DAG nodes, backend resolution, receipt/live tags (no probes)
cargo xtask test                                  # default per-edit loop: headless B1,T1..T7 (no GPU/Windows probe)
cargo xtask test --browser                        # routine browser suite W1..W6, L1..L3 (auto: windows on WSL2, else local)
cargo xtask test --browser --browser-backend windows --force-rerun  # explicit Windows backend + fresh live runs
cargo xtask test --filter W1,L1                   # targeted browser closure when browser/UI/shader code changes
cargo xtask test --all                            # full DAG including explicit live opt-in W7 & L4 (same as --include-opt-in)
cargo xtask test --scenario level_editor_gizmo_undo
cargo xtask test --check-isolation                # headless Rust isolation verifier (no GPU probe)
node apps/level-editor/e2e/probe-hardware.mjs     # local hardware WebGPU preflight probe (exit 3 on software/SwiftShader)

# L2 — Level Editor behavioral & visual E2E (hardware WebGPU required; serves prebuilt dist/, pass --build to rebuild)
node apps/level-editor/e2e/verify-behavioral.mjs --list
node apps/level-editor/e2e/verify-behavioral.mjs --only T1,T8,T10
node apps/level-editor/e2e/verify-visual-baseline.mjs --scenario sandbox-default-scene
# Missing baselines fail closed (exit 2) unless --update is explicitly passed:
node apps/level-editor/e2e/verify-visual-baseline.mjs --scenario sandbox-default-scene --update

# L2 — Econ RTS behavioral & P1.7 interaction gates (hardware WebGPU required; serves prebuilt apps/econ-rts/dist/)
# Rebuild first if stale: (cd apps/econ-rts && trunk build)
node apps/econ-rts/e2e/verify-behavioral.mjs --list
node apps/econ-rts/e2e/verify-behavioral.mjs --dry-run
node apps/econ-rts/e2e/verify-behavioral.mjs --group picking
node apps/econ-rts/e2e/verify-behavioral.mjs --group orders
node apps/econ-rts/e2e/verify-behavioral.mjs --group badges
node apps/econ-rts/e2e/verify-behavioral.mjs --group placement
node apps/econ-rts/e2e/verify-behavioral.mjs --group picking-stress   # explicit opt-in (100 cases, always live)
```
