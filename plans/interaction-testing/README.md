# Interaction Testing Track

> **Status: Gate A Scope Approved (`2026-12-18`) — Unimplemented (`IT-1a` & Optional `IT-0` Ready to Start)**
>
> Gate A scope decisions **`G-A1`–`G-A5`** are **approved** (all five recommended options locked below, updated to incorporate the agreed custom MCP test driver architecture `tools/context-test-mcp` over our shared Rust testing API). **Nothing is implemented yet:** no new workspace crates or tools (`crates/kernel-test-support`, optional `crates/kernel-test-driver`, `tools/context-test-mcp`, `tools/xtask`), Cargo dependencies, runtime listeners, or test suites exist yet in the repository.
>
> **Explicit Non-Signoffs:** Performance/CI thresholds remain **unhardened** pending measured cold/warm baselines (`G-A5`); no benchmark/contract signoff is implied. `Gate B-BRP` (`IT-0` Go/No-Go) and `Gate B` (`IT-7`) remain open.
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
| `crates/kernel-test-driver` *(optional split)* | Headless in-process Bevy schedule/execution driver (`ManualDuration`, mock `PrimaryWindow`/DPR, raw message injection, condition waiters) if separating Bevy plugin/schedule deps from lightweight `kernel-test-support` contracts proves cleaner during `IT-1a`/`IT-3` (otherwise a module/feature in `kernel-test-support`) | Transport-free; mounts production app plugins; kernel crates never depend on it |
| `tools/context-test-mcp` | Rust MCP server binary (evaluating official Rust MCP SDK `rmcp`) exposing consolidated agent-facing tools over the Shared Rust Test API across Native BRP, In-Process, and Browser adapters | Strictly outside kernel crates; orchestrates local compound runs (`interaction_run`, `wait_until`) rather than per-frame RPC polling |
| `tools/xtask` | Workspace `xtask` binary for automated DAG suite orchestration, input-content build fingerprinting/caching, finite-sample isolation verification, and Playwright leaf execution | Build/test orchestrator only; invokes existing standalone scripts as leaf nodes |
| App-specific test adapters (`apps/*`) | Domain-specific fixture construction, semantic alias binding, domain probes (`SimWorld` / SVO), independent CPU oracle inputs, and pure-Rust regression tests | App-owned; production kernel crates (`crates/*`) stay strictly free of MCP, HTTP, BRP listeners, and Playwright |

---

## Plan Documents (Locally Numbered)

| Plan | Status | Focus |
|---|---|---|
| [00 — Current-State Testing Map & Research Verdict](./00-current-state-map-and-research-verdict.md) | Baseline Analysis (Gate A Approved) | Verified L1–L4 inventory across 12 kernel crates & 5 apps, coverage gaps vs. docs, why `P1.7` E2E is slow/brittle, capability comparison (`Standard BRP` vs. `BRP Extras` vs. `context-test-mcp` + Shared API), and verdict on [`research/INTERACTION_TESTING.md`](../../research/INTERACTION_TESTING.md) + Bevy `0.18.1` BRP / `bevy_brp` `v0.19.0` |
| [01 — Driver Architecture & Boundaries](./01-driver-architecture-and-boundaries.md) | Scope Approved — Unimplemented | End-to-end topology (`tools/context-test-mcp` over Shared Rust Test API), 5 component boundaries, production-schedule in-process Rust driver, 3-level interaction fidelity contract, global-state isolation, Dioxus Native vs. Web DOM gating, independent CPU oracle, consolidated agent MCP capability surface, and live-agent security/fallback boundaries |
| [02 — Cross-Driver Scenario Contract & DAG Runner](./02-scenario-contract-and-runner-design.md) | Scope Approved — Unimplemented *(Budgets Baseline-First)* | Deterministic fixture, 3-level interaction & semantic alias contract, worked `econ-rts` & `level-editor` flows, local `econ-rts/worker-harvest` compound run + structured boundary failure diagnostics, agent discovery → trace minimization → ergonomic pure-Rust regression test (`cargo test`), 3 uncovered apps, input-content fingerprinted build cache, isolation proofs, DAG runner, and baseline-first criteria |
| [03 — Phased Implementation & Verification Slices](./03-phased-implementation-and-verification-slices.md) | Gate A Approved — Unimplemented (`IT-1a` & Optional `IT-0` Ready) | Thin-first slices (`IT-0` 3-candidate comparative spike, `IT-1a`/`IT-1b`, `IT-2`–`IT-6` unified `tools/context-test-mcp`, deferred `IT-7`) with owners, dependencies, candidate `WRITE_SCOPE`, verification checks, measurable exit criteria, decision gates, and explicit parallel/serialization rules |

---

## Exists Today vs. Approved Scope (Unimplemented) vs. Blockers

| Area | Exists Today | Approved Scope (Unimplemented) | Current Blockers / Risks |
|---|---|---|---|
| **L1 Rust & Sim Gates** | `557` `#[test]` across 12 crates (`535`) & 5 apps (`22`); `sim-core` Criterion bench + `p0_lockstep_hash` example; `4` `InteractionTestHarness` tests in `apps/econ-rts/src/interaction.rs` | Production-schedule in-process E2E driver starting with thin `IT-1a` (`econ-rts` single deterministic pointer→selection→RMB→sim-progress loop) before broader `IT-1b` Flow A regressions; expand canonical bounds audit across all stages & ensure CI runs `sim-core --features bevy` | Current `InteractionTestHarness` bypasses `InputSystems`, `CameraRigPlugin`, `SimSet`, and `TransformSystems::Propagate`; per-app `OnceLock` bridges & `ui-shell` atomics/`PAINT_TEST_LOCK` constrain parallel tests |
| **L2 Browser E2E & Visuals** | `apps/econ-rts/e2e/verify-behavioral.mjs` (legacy + 5 `--group` gates via `?e2e=1`); `apps/level-editor/e2e/verify-behavioral.mjs` (`T1–T10`) & `verify-visual-baseline.mjs` (`7` cases, `--update` flag) + reusable `e2e/lib/harness.mjs` | Shared cross-driver scenario contract, input-content fingerprinted build cache, DAG runner with prerequisite closure, proposed fail-closed missing visual baselines (`--update` to refresh), structured readiness probes, and minimal E2E onboarding for `graph-editor`, `turnbased-rpg`, `svo-demo` | `P1.7` browser revalidation & L4 repeat still open; `E2E_BUILD_ID` (`-p1.7` suffix) misses stale `dist/`; `level-editor` visual script currently silently creates missing baselines; `3` apps have zero scripted E2E |
| **Native Live Debugger / Agent Bridge** | None (`bevy_remote` is not enabled; `Cargo.lock` pins `bevy = 0.18.1`); Web Playwright exists today for browser sessions | Optional parallel `IT-0` 3-candidate comparative spike (**Candidate A:** stock `bevy_brp_mcp` `v0.19.0`; **Candidate B [Preferred]:** `tools/context-test-mcp` over `bevy_remote` `0.18.1` + server-allowlisted `ctx_e2e/*`; **Candidate C [Fallback]:** `tools/context-test-mcp` over narrow loopback/stdio + in-process/CLI), feeding unified `tools/context-test-mcp` delivery in `IT-6` | `RemotePlugin::default()` exposes arbitrary writes and `RemotePlugin::empty()` is private in `0.18.1`; `SimWorld` tables are non-`Reflect` and `Camera::computed` is `#[reflect(ignore)]`; `bevy_brp` `v0.19.0` does not inject OS/DOM events or control sim clock |
| **L3 Agent & L4 Human Checks** | Active per `VERIFICATION-STRATEGY.md` | Preserved intact; agent debugging runs through `tools/context-test-mcp` using local compound runs (`interaction_run`, `wait_until`) + structured boundary diagnostics + trace minimization → pure-Rust `cargo test` regression (`IT-6`) | Do not automate away L4 feel/ergonomics or targeted visual parity checks |

---

## Gate A Scope Decisions (Approved `2026-12-18` — Unimplemented)

User explicitly approved all five Gate A recommendations on `2026-12-18` (updated to incorporate the custom `tools/context-test-mcp` thin-adapter architecture over the shared Rust test API). Each disposition below locks **implementation scope only**; no slice is implemented yet, no performance thresholds are signed off (`G-A5`), `Gate B-BRP` (`IT-0`) remains open, and `Plan 03 P1.7` remains open.

| ID | Decision | Disposition (`2026-12-18`) | Options Considered | Approved Recommendation |
|---|---|---|---|---|
| **G-A1** | **In-process E2E harness home** | **Approved: `(a)`** *(Unimplemented)* | **(a)** Minimal shared `crates/kernel-test-support` (dev-dependency only, zero transport; optional `crates/kernel-test-driver` split for Bevy schedule/plugin execution if cleaner during `IT-1a`/`IT-3`) + app-owned adapters; **(b)** App-local test-only helpers first (`IT-1a`), extracting shared helpers only after `IT-3` proves cross-app reuse | **(a)** Small transport-free shared test-support crate for scenarios, 3-level interaction contracts, `ManualDuration`, raw input message helpers, mock `Window`/DPR, condition waiters, probes, and traces (with optional `crates/kernel-test-driver` split), while keeping all domain fixtures/oracles app-owned; forms the Shared Rust Test API wrapped by `tools/context-test-mcp` |
| **G-A2** | **Native live-agent transport (`IT-0`, optional & parallel)** | **Approved: `(a)`** *(Unimplemented; `Gate B-BRP` open)* | **(a)** Optional, parallel 3-candidate comparative spike (`IT-0`) testing Candidate A (`bevy_brp_mcp` `v0.19.0`), Candidate B (**Preferred:** `tools/context-test-mcp` over `bevy_remote` `0.18.1` + server-allowlisted `ctx_e2e/*`), and Candidate C (**Fallback:** `tools/context-test-mcp` over narrow loopback/stdio + in-process/CLI) against one shared `econ-rts` end-to-end demo; **(b)** Skip BRP entirely and go straight to Candidate C / zero-listener CLI + Web Playwright in `IT-6` | **(a) Optional time-boxed 3-candidate `IT-0` spike in parallel** (zero dependency to start `IT-1a`/`IT-1b`), selecting the live native backend for `tools/context-test-mcp` in `IT-6` (Candidate B on BRP Go, automatic fallback to Candidate C if `bevy_remote` `0.18.1` fails server-side write refusal or isolation) |
| **G-A3** | **DAG runner implementation language** | **Approved: `(b)`** *(Unimplemented)* | **(a)** Thin Node ESM orchestrator reusing `apps/level-editor/e2e/lib/harness.mjs` for both `cargo` & Playwright nodes; **(b)** Rust `tools/xtask` workspace binary invoking `cargo` & Playwright | **(b) Rust `tools/xtask`** (workspace `xtask` binary) for input-content fingerprinting, typed DAG validation, and isolation proofs, invoking existing Playwright scripts as leaf nodes — avoids splitting Rust build-graph logic into JS |
| **G-A4** | **Sequencing & parallelism relative to `Plan 03 P1.7`** | **Approved: `(a)`** *(Unimplemented; `P1.7` remains open)* | **(a)** Start thin Rust proof `IT-1a` immediately after Gate A scope approval (allowing test-only `econ-rts` work and non-overlapping crates/apps in parallel; coordinating/serializing only actual competing file writes and concurrent Cargo/Trunk builds); **(b)** Hold all `econ-rts` test work until `P1.7` browser revalidation & L4 repeat close | **(a)** Unblocks the first useful Rust proof (`IT-1a`) immediately after Gate A without waiting for `P1.7` browser revalidation, L4 repeat, slow browser suites, or `IT-0`/BRP. Keep all `P1.7` obligations unchanged, coordinate only actual competing writes/builds, and do **not** turn test-only instrumentation into an automatic full suite rerun |
| **G-A5** | **Performance & reliability criteria approval** | **Approved: Baseline-First** *(Thresholds unhardened; no benchmark signoff)* | Proposed baseline-first cold/warm measurement targets and finite-sample reliability checks (explicit run counts, seeds, and denominator; `retries = 0`) in [02-scenario-contract-and-runner-design.md](./02-scenario-contract-and-runner-design.md) | Treat all budgets as **proposed targets** calibrated against measured cold/warm baselines from `IT-1a`/`IT-1b`/`IT-2` before hardening into enforced CI thresholds |

---

## How to Start Today (Existing Commands Only)

> **Warning:** Gate A scope (`G-A1`–`G-A5`) is approved, but no `crates/kernel-test-support`, `crates/kernel-test-driver`, `tools/context-test-mcp`, `tools/xtask`, DAG runner, BRP feature, or new scenario CLI commands are implemented yet. Only the verified commands below are currently available in the repository.

```bash
# L1 — Workspace & feature-gated Rust gates (existing)
cargo test --workspace
cargo test -p sim-core --features bevy
cargo test -p ui-shell --features native-ui
cargo test -p econ-rts
cargo check --workspace --target wasm32-unknown-unknown

# L1 — Canonical native lockstep hash CLI (existing)
cargo run -p sim-core --example p0_lockstep_hash -- --scenario all

# L2 — Level Editor behavioral & visual E2E (existing; serves prebuilt dist/, pass --build to rebuild)
node apps/level-editor/e2e/verify-behavioral.mjs --list
node apps/level-editor/e2e/verify-behavioral.mjs --only T1,T8,T10
node apps/level-editor/e2e/verify-visual-baseline.mjs --scenario sandbox-default-scene

# L2 — Econ RTS behavioral & P1.7 interaction gates (existing; requires prebuilt apps/econ-rts/dist/)
# Rebuild first if stale: (cd apps/econ-rts && trunk build)
node apps/econ-rts/e2e/verify-behavioral.mjs --list
node apps/econ-rts/e2e/verify-behavioral.mjs --dry-run
node apps/econ-rts/e2e/verify-behavioral.mjs --group picking
node apps/econ-rts/e2e/verify-behavioral.mjs --group orders
node apps/econ-rts/e2e/verify-behavioral.mjs --group badges
node apps/econ-rts/e2e/verify-behavioral.mjs --group placement
node apps/econ-rts/e2e/verify-behavioral.mjs --group picking-stress   # explicit opt-in (100 cases)
```
