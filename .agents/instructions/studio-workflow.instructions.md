---
description: "Use when coordinating multi-agent engineering studio sessions in context-editor. Covers the 5-stage phase pipeline, handoff format, human checkpoints, failure escalation, and model routing integration."
---

# Studio Workflow Instructions — `context-editor`

> Governed by [STUDIO_CHARTER.md](../STUDIO_CHARTER.md) and aligned with [Plan 03](../../plans/03-planetary-economic-rts/README.md) and [VERIFICATION-STRATEGY.md](../../plans/02-platform-evolution-and-apps/VERIFICATION-STRATEGY.md).

---

## 1. Two Operating Modes

1. **Focused Single-Role Session (Human ↔ 1 Specialist):** Invoke a single specialist directly when you want deep interactive design or problem-solving (e.g., reviewing `CubeSpherePlanet` layouts with `Engine & Systems Architect`, or tuning dual-theme packs with `Creative & World Systems Designer`).
2. **Orchestrated Phase Session (Human ↔ `Studio Producer` → Spokes):** Invoke `Studio Producer` to drive a phase (`P0`–`P6`) or multi-crate milestone end-to-end through bounded, self-contained subagent dispatches.

---

## 2. The 5-Stage Phase Pipeline

Every Plan 03 phase (`P0`–`P6`) progresses through five explicit stages:

### Stage 1 — Phase Kickoff & Just-in-Time Deepening
- **Owners:** Human Project Owner ↔ `Studio Producer` (with `Engine & Systems Architect`, `Gameplay & UX Designer`, and `Creative & World Systems Designer` as needed).
- **Action:** Deepen the upcoming phase document from milestone altitude into concrete tasks, acceptance criteria, and tickets (obeying the Just-in-Time Deepening Rule in [Plan 03](../../plans/03-planetary-economic-rts/README.md)).
- **Human Gate A (Scope & Vision):** Human approves the deepened phase scope before implementation begins.

### Stage 2 — Architecture & Contract Gate
- **Owners:** `Engine & Systems Architect` (+ `Gameplay & UX Designer` for HUD/interaction specs and `Creative & World Systems Designer` for schema/theme contracts).
- **Action:** Lock exact Rust traits, ECS component/system-set layouts, `TerrainEditOp` / RON schemas, Native/WASM boundaries, and `.workflow-tools/spec/` contracts.
- **Human Gate B (Contract Sign-off):** Required whenever a change crosses crate boundaries, alters a locked invariant, or trades off simulation accuracy vs. memory/frame budget.

### Stage 3 — Parallel Slice Implementation
- **Owners:** `Studio Producer` dispatches non-overlapping crate/app slices to `Simulation & Gameplay Engineer`, `Voxel & Graphics Engineer`, and `Editor & UI Engineer`.
- **Action:** Each engineer implements strictly within its declared write scope, runs targeted **L1** unit tests + `wasm32` check, updates directly affected `.workflow-tools/spec/` entries, and returns a compact handoff.
- **Parallelism Rule:** Only parallelize writes across **disjoint crate/app ownership**. Never assign overlapping files to concurrent subagents.

### Stage 4 — Verification & Perf Gate
- **Owner:** `QA, Determinism & Perf Director`.
- **Action:** Executes the applicable layers from [VERIFICATION-STRATEGY.md](../../plans/02-platform-evolution-and-apps/VERIFICATION-STRATEGY.md):
  - **L1:** `cargo test`, `sim-core` deterministic lockstep `state_hash()` parity, `cargo check --workspace --target wasm32-unknown-unknown`.
  - **L2:** Targeted Playwright behavioral E2E (`verify-behavioral.mjs`), visual baselines (when rendering changes), and Criterion/tick-budget benchmarks.
  - **L3:** Live browser sanity check (`trunk serve` → Playwright interaction, zero console/WASM/WebGPU errors, visual confirmation, clean server shutdown).
- **Failure & Retry Rule:** On failure, QA returns exact command, exit code, and bounded logs to the owning engineer. Allow **at most 1 self-fix retry** at the same tier (per [retry-limit.instructions.md](../../../../workflow-tools/.agents/instructions/workflow/retry-limit.instructions.md)); a second failure escalates to `Engine & Systems Architect` or `Studio Producer` (and may step up one model tier with a recorded rationale).

### Stage 5 — Phase Sign-off & L4 Human Checkpoint
- **Owners:** `Studio Producer` → Human Project Owner.
- **Action:** Producer summarizes completed scenarios, benchmark metrics, L3 visual evidence, spec health, and a concise **L4 hands-on Native + Web test checklist**.
- **Human Gate C (L4 Sign-off):** Human tests feel, ergonomics, visuals, and Native vs. Web parity, then approves advancing to `P(N+1)`.

---

## 3. Context Isolation & Handoff Contract

Subagents inherit **zero** conversation history from the calling session. Every dispatch from `Studio Producer` MUST be self-contained:

- **Anchors:** Phase doc path, ticket ID, relevant `.workflow-tools/spec/` IDs.
- **Exact Scope:** Explicit write paths (workspace-relative), read-only references, and non-goals.
- **Contract Excerpt:** Inline architectural decisions, Rust trait/schema signatures, or prior specialist findings needed for the slice.
- **Validation Command:** Exact L1/L2/L3 command(s) expected before return.

Every specialist returns a compact structured report:

```text
ANCHORS:      <phase / ticket / spec IDs>
CHANGES:      <repo-relative paths modified or created>
VALIDATION:   <exact command(s), exit code, key metrics/hashes>
SPEC_UPDATES: <updated spec IDs or "none">
BLOCKERS:     <concrete blocker or "none">
NEXT_OWNER:   <recommended next studio role or "Human Checkpoint">
```

---

## 4. Model Routing & Escalation Policy

Follow [model-routing.instructions.md](../../../../workflow-tools/.agents/instructions/workflow/model-routing.instructions.md), [orchestrator-delegation.instructions.md](../../../../workflow-tools/.agents/instructions/workflow/orchestrator-delegation.instructions.md), and [model-prices.instructions.md](../../../../workflow-tools/session/.agents/instructions/orchestration/model-prices.instructions.md):

1. **Never hardcode prices.** Check table freshness periodically via `python sync_model_prices.py --check` in `workflow-tools/session/crates/model-prices/`.
2. **Use declared template defaults:**
   - **T0 (`Gemini 4 Carbon` / `Claude Opus 5.5`):** `Studio Producer` only (exact pricing peers; choose either manually for interactive Producer sessions, and never delegate from T0 to another T0).
   - **T1 (`Gemini 4 Neon`):** `Engine & Systems Architect`, `Gameplay & UX Designer`, `Voxel & Graphics Engineer` (default for WGSL/`BrickPool`/HashDAG), `Creative & World Systems Designer`, and escalation target for high-risk `P5`/`P6` simulation slices.
   - **T2 (`Gemini 4 Hydrogen`, peers `Claude Sonnet 5.5` / `GPT-6.1 Sol`):** Default implementation workhorse for `Simulation & Gameplay Engineer`, `Editor & UI Engineer`, routine graphics slices, and complex QA test authoring.
   - **T3 (`GPT-6 Luna` / `Claude Haiku 5.5` / `MAI Code 2 Flash`):** `QA, Determinism & Perf Director` bulk test/log/browser runs and `meta-workspace` `explore.agent.md` read-only fan-out.
3. **Override Audit:** Stepping **down** a tier (e.g. T2 → T3 for mechanical work) needs no note. Stepping **up** a tier (e.g. T2 → T1 for `P5`/`P6` HashDAG or after a T2 failure) requires a one-line rationale in the handoff record.
4. **Verify Before Acting:** Treat every subagent summary as an unverified claim; confirm critical file states, hashes, or test results against ground truth before advancing a phase gate.
