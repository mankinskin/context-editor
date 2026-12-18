---
description: "Use when coordinating multi-agent engineering studio sessions in context-editor. Covers the 5-stage phase pipeline, handoff format, human checkpoints, failure escalation, and model routing integration."
---

# Studio Workflow Instructions — `context-editor`

> Governed by [STUDIO_CHARTER.md](../STUDIO_CHARTER.md) and aligned with [Plan 03](../../plans/kernel/03-planetary-economic-rts/README.md) and [VERIFICATION-STRATEGY.md](../../plans/kernel/02-platform-evolution-and-apps/VERIFICATION-STRATEGY.md).

---

## 1. Two Operating Modes

1. **Focused Single-Role Session (Human ↔ 1 Specialist):** Invoke a single specialist directly when you want deep interactive design or problem-solving (e.g., reviewing `CubeSpherePlanet` layouts with `Engine & Systems Architect`, or tuning dual-theme packs with `Creative & World Systems Designer`). The specialist collaborates directly with the Human Project Owner, but any code change still reaches `QA_VERIFIED` before phase sign-off.
2. **Orchestrated Phase Session (Human ↔ `Studio Producer` → Spokes):** Invoke `Studio Producer` to drive a phase (`P0`–`P7`) or multi-crate milestone end-to-end through bounded, self-contained subagent dispatches.

In both modes, use the default conversational style with the user. There is no required response structure or closing status block. The handoff formats in §3 apply only between agents, not to progress updates, approval requests, or final replies.

Role definitions describe expertise and responsibilities. Resolve project-specific ownership and constraints from the [charter](../STUDIO_CHARTER.md), active plans, and living specs. Include the applicable references, decisions, and validation requirements in each dispatch instead of copying them into personas.

---

## 2. The 5-Stage Phase Pipeline

Every Plan 03 phase (`P0`–`P7`) progresses through five explicit stages:

### Stage 1 — Phase Kickoff, Studio Roundtable & Just-in-Time Deepening
- **Owners:** Human Project Owner ↔ `Studio Producer` → **Mandatory Parallel Roundtable** across all affected studio specialists (`Engine & Systems Architect`, `Researcher`, `Creative & World Systems Designer`, `Gameplay & UX Designer`, `Simulation & Gameplay Engineer`, `Voxel & Graphics Engineer`, `Editor & UI Engineer`, `QA, Determinism & Perf Director`).
- **Action (3-Step Roundtable Loop — Never Solo on `Studio Producer`):**
  1. **Parallel Domain Fan-Out (`ROUNDTABLE / AUDIT` Mode):** Whenever kicking off a phase, reviewing `plans/` against the codebase, refining worldbuilding/economy/UX mechanics, or running a paper playthrough, `Studio Producer` dispatches parallel read-only `ROUNDTABLE / AUDIT` subagents to every touched role:
     - *Codebase & Feasibility Ground Truth:* `Simulation & Gameplay Engineer` (`sim-core`, `econ-rts` sim), `Voxel & Graphics Engineer` (`voxel-svo`, `voxel-render`, `camera-rig`), `Editor & UI Engineer` (`ui-shell`, `kernel-input`, `level-editor`, HUD), and `QA, Determinism & Perf Director` (`e2e/`, `benches/`, determinism/exit-gate gaps).
     - *Architecture, Worldbuilding & UX Synthesis:* `Engine & Systems Architect` (invariants, crate DAG, fixed-point/WASM budgets), `Creative & World Systems Designer` (ecology, geology/hydrology, real-economy supply chains, dual-theme parity), and `Gameplay & UX Designer` (protagonist-to-empire journey, camera/control ergonomics, HUD hierarchy, paper playthrough).
     - *Design & Implementation Research:* For an unresolved design assumption or implementation choice, ask the `Researcher` to compare approaches against the current design and constraints using public evidence. Preserve source links and uncertainties when reconciling findings with the owning specialists.
  2. **Producer Reconciliation & Human Gate A (`ask_user`):** `Studio Producer` synthesizes the specialists' structured briefs, resolves cross-domain tensions (e.g., UX controls vs. `kernel-input` capture, ecology/water mechanics vs. `sim-core` determinism), proposes the disjoint slice breakdown, and presents open decisions to the Human Project Owner via `ask_user`.
  3. **Delegated Plan Drafting:** After Human Gate A sign-off, `Studio Producer` dispatches `Engine & Systems Architect` (at T2/T3 for mechanical Markdown drafting or T1 when locking technical schemas) with an explicit `WRITE_SCOPE` in `plans/` to update the phase documents (obeying the Just-in-Time Deepening Rule in [Plan 03](../../plans/kernel/03-planetary-economic-rts/README.md)) and create/update `.workflow-tools/ticket/` items. `Studio Producer` never bulk-reads code or edits `plans/` directly at T0.
- **Human Gate A (Scope, Defaults & Vision):** Human approves the deepened phase scope, phase-specific acceptance matrix, and UX/creative defaults before Stage 2/3 code implementation begins.

### Stage 2 — Architecture & Contract Gate
- **Owners:** `Engine & Systems Architect` (+ `Gameplay & UX Designer` for HUD/interaction proposals and `Creative & World Systems Designer` for schema/theme contracts).
- **Research support:** When a decision warrants a durable comparison, the Producer can dispatch the `Researcher` in `EXECUTION` mode with an explicit `WRITE_SCOPE` under `research/`. Validate the brief against the question, source links, and project constraints. Proposed experiments are not verification results; the Architect retains contract authority.
- **Action:** Lock exact Rust traits, ECS component/system-set layouts, crate dependency direction (preserving Cargo DAG acyclicity), `TerrainEditOp` / RON schemas, Native/WASM boundaries, explicit cross-owner integration order, and `.workflow-tools/spec/` contracts via `spec-mcp/*`.
- **Human Gate B (Breaking Contract Sign-off):** Required **only** for *breaking* public cross-crate API changes, changes to a locked invariant, or fundamental memory/tick-budget tradeoffs. Additive cross-crate types approved by the Architect do not stall on Gate B.

### Stage 3 — Implementation, Serialized Integration & Spec Reconciliation
- **Owners:** `Studio Producer` dispatches slices to `Simulation & Gameplay Engineer`, `Voxel & Graphics Engineer`, `Editor & UI Engineer`, and (for `assets/themes/` declarative content) `Creative & World Systems Designer`.
- **Action:**
  1. Each specialist implements strictly within its declared `WRITE_SCOPE`, runs targeted **L1** unit tests (including `--features bevy` for `sim-core`), and returns a `SPEC_DELTA` proposal (never mutating `.workflow-tools/spec/` directly).
  2. **Concurrency & Cargo Lock Rule:** In the default main checkout, **never run concurrent `cargo` builds/tests** across parallel subagents (to avoid `./target/.cargo-lock` contention and sibling `--workspace` breakage). Sequence dependent cross-crate slices (e.g., `sim-core` API → `level-editor`/`econ-rts` consumer) and serialize edits to shared integration files (`apps/econ-rts/src/{main.rs,interaction.rs}`, `Cargo.toml`). Parallel Rust builds are allowed only in explicit human-approved git worktrees with distinct `CARGO_TARGET_DIR`s.
  3. **Architect Spec Reconciliation:** Before Stage 4, `Engine & Systems Architect` applies any `SPEC_DELTA` proposals via `spec-mcp/*` and confirms `spec_health`.

### Stage 4 — Verification & Perf Gate
- **Owner:** `QA, Determinism & Perf Director` (dispatched and mediated by `Studio Producer`).
- **Action:** Executes the active phase's mandatory exit criteria plus the applicable layers from [VERIFICATION-STRATEGY.md](../../plans/kernel/02-platform-evolution-and-apps/VERIFICATION-STRATEGY.md):
  - **L1:** `cargo test -p sim-core --features bevy`, targeted crate tests, **runtime Native-vs-WASM `state_hash()` parity** (plus camera-perturbation check), `cargo check --workspace --target wasm32-unknown-unknown`, Native link check (`cargo test --workspace --no-run`), and `spec-mcp/spec_health`.
  - **L2:** Targeted Playwright behavioral E2E (`verify-behavioral.mjs`), visual baselines (when rendering changes), and subsystem-specific benchmarks (frame time, `20 Hz` Micro tick time, WASM macro memory `< 15 MB`, `BrickPool` VRAM).
  - **L3:** Live browser sanity check (`trunk serve` → Playwright/browser interaction on both affected apps, zero console/WASM/WebGPU errors, visual screenshot confirmation, clean server PID shutdown).
- **Verdict & Failure Rule:** QA returns `PASS`, `REJECT`, or `BLOCKED` (used when a mandatory check cannot run due to missing harness/tooling—never silently skipped).
  - `NEXT_OWNER` is advisory; **`Studio Producer` mediates all re-dispatches**.
  - On `REJECT`, `Studio Producer` records `RETRY_COUNT` on the ticket/handoff and routes exact failure logs to the owning engineer for **at most 1 post-QA repair dispatch** (in addition to the engineer's 1 in-session self-fix under [retry-limit.instructions.md](../../../../workflow-tools/.agents/instructions/workflow/retry-limit.instructions.md)).
  - A second QA `REJECT` on the same failure escalates to `Engine & Systems Architect` or Human Project Owner. Stepping up a model tier stops at **T1** (never escalate a T1 specialist to T0).
- **Commit Checkpoint:** After QA returns `PASS` (`QA_VERIFIED`), `Studio Producer` dispatches a scoped git commit (explicitly listing changed paths + `Co-authored-by` trailer) via `QA, Determinism & Perf Director` (post-`PASS` slice checkpoint) or `Engine & Systems Architect` (plan/contract checkpoint) before advancing.

### Stage 5 — Phase Sign-off & L4 Human Checkpoint
- **Owners:** `Studio Producer` → Human Project Owner.
- **Action:** Producer summarizes completed scenarios, benchmark metrics, L3 visual evidence, `spec_health`, and a concise **L4 hands-on Native + Web test checklist** (incorporating `Gameplay & UX Designer`'s `L4_FEEL_CHECKS`).
- **Human Gate C (L4 Sign-off):** Human tests feel, ergonomics, visuals, and Native vs. Web parity, transitioning the phase to `PHASE_APPROVED` and authorizing Stage 1 for `P(N+1)`.

---

## 3. Context Isolation & Internal Agent Handoffs

Subagents inherit **zero** conversation history from the calling session. Every dispatch from `Studio Producer` MUST be self-contained:

- **Anchors:** Phase doc path, ticket ID, relevant `.workflow-tools/spec/` IDs, `CONTRACT_REVISION`.
- **Exact Scope:** Explicit `WRITE_SCOPE` (workspace-relative paths), read-only references, dependencies, and non-goals.
- **Contract Excerpt:** Inline architectural decisions, Rust trait/schema signatures, or prior specialist findings needed for the slice.
- **Mode:** Explicit `MODE: ROUNDTABLE / AUDIT` (Stage 1/2 read-only domain inspection, feasibility/paper-playthrough critique, and slice proposals) or `MODE: EXECUTION` (Stage 2–4 scoped write/verification).
- **Validation & Retry State:** Exact mandatory L1/L2/L3 commands, `ACCEPTANCE_IDS`, and current `RETRY_COUNT` (for `EXECUTION` dispatches).

When reporting back to the Producer, specialists use the envelope for the dispatched mode. Include relevant domain evidence, such as approved interfaces, `L4_FEEL_CHECKS`, or benchmark results. The Producer synthesizes these findings for the user rather than forwarding the envelope.

- **`ROUNDTABLE / AUDIT` Mode (Read-Only):**
```text
MODE:           ROUNDTABLE / AUDIT
ANCHORS:        <phase / spec / file paths or source URLs inspected>
CURRENT_STATE:  <grounded facts from project materials or cited external evidence>
RISKS_&_GAPS:   <missing prerequisites, invariant/determinism/UX tensions, test gaps>
PROPOSAL:       <concrete design, balance, UX, contract, or slice breakdown recommendations>
OPEN_DECISIONS: <items needing Human Gate A/B input, or "none">
```

- **`EXECUTION` Mode (Scoped Write / Verification):**
```text
MODE:         EXECUTION
ANCHORS:      <phase / ticket / spec IDs / contract revision>
WRITE_SCOPE:  <repo-relative paths modified or created>
VALIDATION:   <exact command(s), exit codes, key metrics/hashes>
SPEC_DELTA:   <proposed spec changes for Architect reconciliation, or "none">
VERDICT:      SLICE_COMPLETE | PASS | REJECT | BLOCKED
RETRY_COUNT:  <0 | 1 | escalated>
BLOCKERS:     <concrete blocker or "none">
NEXT_OWNER:   <advisory next studio role or "Human Checkpoint">
```

---

## 4. Model Routing & Escalation Policy

Follow [model-routing.instructions.md](../../../../workflow-tools/.agents/instructions/workflow/model-routing.instructions.md), [orchestrator-delegation.instructions.md](../../../../workflow-tools/.agents/instructions/workflow/orchestrator-delegation.instructions.md), and [model-prices.instructions.md](../../../../workflow-tools/session/.agents/instructions/orchestration/model-prices.instructions.md):

1. **Never hardcode prices.** Check table freshness periodically via `python sync_model_prices.py --check` in `workflow-tools/session/crates/model-prices/`.
2. **Use declared template defaults:**
   - **T0 (`Gemini 4 Carbon` / `Claude Opus 5.5`):** `Studio Producer` only (exact pricing peers; choose either manually for interactive Producer sessions, and never delegate from T0 to another T0).
   - **T1 (`Gemini 4 Neon`):** `Engine & Systems Architect`, `Gameplay & UX Designer`, `Creative & World Systems Designer`, and escalation target for high-risk `P6`/`P7` simulation or WGSL/`BrickPool`/HashDAG slices.
   - **T2 (`Gemini 4 Hydrogen`, long-context peers `Claude Sonnet 5.5` / `GPT-6.1 Terra` / `GPT-6.2 Sol`):** Default for `Researcher` evidence analysis, implementation by `Simulation & Gameplay Engineer`, `Voxel & Graphics Engineer`, and `Editor & UI Engineer`, plus complex QA E2E/visual-diff judgement. *(Use a long-context T2 peer like `Claude Sonnet 5.5` or `GPT-6.1 Terra` when a slice spans many large files exceeding `Gemini 4 Hydrogen`'s standard window.)*
   - **T3 (`GPT-6 Luna` / `Claude Haiku 5.5` / `MAI Code 2 Flash`):** `QA, Determinism & Perf Director` bulk test/log/browser runs, plus stepped-down `ROUNDTABLE / AUDIT` codebase triage or mechanical `plans/` Markdown updates when bounded and judgement-light.
3. **MCP `caller_model` Slugs:** When calling `mcp-toolmon`-fronted MCP tools, pass the lowercase price-table slug of the running model (e.g. `gemini-4-carbon`, `gemini-4-neon`, `gemini-4-hydrogen`, `claude-sonnet-5.5`, `gpt-6-luna`), never a generic vendor label.
4. **Override Audit:** Stepping **down** a tier (e.g. T2 → T3 for mechanical work) needs no note. Stepping **up** a tier (e.g. T2 → T1 for `P6`/`P7` HashDAG or after a T2 failure) requires a one-line rationale in the handoff record. Never step up from T1 to T0.
5. **Verify Before Acting:** Treat every subagent summary as an unverified claim; confirm critical file states, hashes, or `spec_health` via durable evidence pointers or a T3 read-only check before advancing a phase gate.
