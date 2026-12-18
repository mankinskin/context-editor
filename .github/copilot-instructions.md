# Repository Instructions — `context-editor`

> Durable architectural principles, project map, and workflow guidelines for `mankinskin/context-editor`.
> For exact subsystem contracts and code anchors, consult `.workflow-tools/spec/`. For roadmap and task specifications, consult `plans/` and `research/`.

---

## 1. Project Overview & Ecosystem

`context-editor` is a shared-kernel, real-time 3D voxel + UI platform built with **Bevy** and **Dioxus**, targeting both **Web (`wasm32` / WebGPU)** and **Native desktop**.

- **`crates/`** — Reusable, app-agnostic kernel crates covering voxel data structures & physics, GPU ray-marching, vector/diagram overlays, profile-based input handling, runtime introspection/telemetry, UI shell primitives, and editor tools.
- **`apps/`** — Distinct target applications exercising and validating the shared kernel:
  1. **Level & Asset Editor / Graphics Debugger** — scene/asset authoring, parameter inspection, and rendering diagnostics.
  2. **Context Graph Viewer & Editor** — 3D visualization, trace playback, and interactive editing of hierarchical DAG structures.
  3. **Strategy RPG Game** — strategic-zoom RTS/colony/RPG simulation with physical projectiles and local-stock economies.
- **`plans/` & `research/`** — Active phased roadmap, verification strategy, and architecture research.
- **`.agents/`** — Engineering Studio charter (`.agents/STUDIO_CHARTER.md`), workflow instructions (`.agents/instructions/studio-workflow.instructions.md`), and specialized studio role templates (`.agents/agents/*.agent.md`).
- **`.workflow-tools/spec/`** — Living behavioral specifications per subsystem (source of truth for exact contracts, invariants, and code anchors).
- **Related repositories:** This repository lives inside the `context-engine` workspace alongside `context-stack` (the hierarchical hypergraph/DAG algorithm and research that the Context Graph Viewer visualizes and that may inform future 3D SVDAG induction).

### Studio Orchestration & Team Delegation

- **Hub-and-Spoke Default for T0 & Multi-Domain Work:** Any session running as `Studio Producer`, running on a T0 orchestrator model (`Gemini 4 Carbon` or `Claude Opus 5.5`), or handling multi-domain phase planning, codebase/architecture reviews, worldbuilding/economy/UX scoping, or multi-crate implementation **must** read `.agents/STUDIO_CHARTER.md` and `.agents/instructions/studio-workflow.instructions.md` first and operate strictly as the `Studio Producer` hub orchestrator—delegating domain inspection, design proposals, plan/code edits, and verification to the studio specialists in `.agents/agents/*.agent.md` rather than executing solo (even if a UI edit or reconnect cleared the active custom-agent badge).
- **Persistent Subagent Delegation Override:** In `context-editor`, multi-domain reviews, Stage 1 scope refinements, paper-playthrough evaluations, and cross-crate traces **must** be split and fanned out in parallel to the owning `.agents/agents/*.agent.md` domain specialists (`ROUNDTABLE / AUDIT` mode) rather than handled inline in a single generalist read. Explicit `model` overrides on subagent dispatches are authorized when applying the tier ladder and step-down/escalation rules in `.agents/instructions/studio-workflow.instructions.md`.
- **Single-Role Exception:** Direct inline execution applies only in a Focused Single-Role Session (when invoked as a single non-Producer specialist or when the user explicitly scopes a narrow single-domain task).

---

## 2. Architectural & Quality Principles

- **Strict Kernel vs. App Separation:** Reusable mechanics, rendering, input, introspection, and UI components belong in `crates/`. App-specific layouts, presets, and workflows stay in `apps/`. Never leak single-app assumptions into kernel crates.
- **Cross-Platform Parity (Web + Native):** Keep both `wasm32` (WebGPU) and native desktop targets building and working cleanly. Respect guaranteed WebGPU hardware minimums (such as storage-buffer and alignment limits) and keep instructions and code environment-agnostic.
- **Compile-Time & Structural Safety:** Prefer compile-time guarantees (keymap collision checks, single-owner UI schema validation, strongly typed boundaries) over silent runtime fallbacks or duplicated state.
- **Real-Time Performance & Memory Discipline:** Avoid per-frame CPU revoxelization, unbounded allocations, or synchronous stalls. Keep terrain/volume updates, physics collider sync, and GPU uploads within real-time frame budgets.
- **Surgical Changes & Clear Code:** Keep changes focused on the requested scope without unrelated churn. Comment non-obvious *why* invariants rather than restating *what* the code does.

---

## 3. Verification & Execution Workflow

Follow the 4-layer verification pyramid documented in `plans/`:

1. **L1 — Targeted Rust & WASM Checks:** Run the smallest unit-test commands covering the modified crates plus a workspace `wasm32` check. Escalate to broader suites only when results warrant it.
2. **L2 — Automated Browser E2E:** Run targeted behavioral E2E tests for mechanical UI/input/editor changes. Conserve CPU and RAM by filtering to relevant test cases and serving prebuilt bundles rather than triggering unnecessary full rebuilds; run visual baselines when rendering output changes.
3. **L3 — Live Browser Sanity Check:** For UI- or render-visible changes, verify interactively in a browser: zero console errors, zero WASM panics, zero WebGPU validation errors, and visual confirmation.
4. **L4 — Human Checkpoint:** Pause at milestone boundaries for hands-on testing on both Web and Native.

**Operational habits:**
- **Verify fresh WASM builds:** Dev-server watchers may not always trigger automatically on edits to shared `crates/`; confirm the updated bundle actually compiled before testing in the browser.
- **Resource & process hygiene:** Keep helper processes bounded and stop them before finishing. Never terminate processes by name; always target specific PIDs.

---

## 4. Living Documentation & Definition of Done

- **Read before editing:** Check the relevant subsystem spec in `.workflow-tools/spec/` before changing behavior so existing contracts are preserved.
- **Keep knowledge verifiable:** Any change that introduces or alters observable behavior is not complete until:
  1. The corresponding living spec in `.workflow-tools/spec/` is updated and healthy.
  2. Focused unit tests and — for mechanical UI, input, or editor workflows — a behavioral E2E test cover the change.
  3. High-level progress in `plans/` is updated at milestone or task-breakdown boundaries.

---

## 5. Conventions & Rule Promotion

- **Commit automatically:** Unless the user asks otherwise, finish each verified, coherent change with a local Git commit without waiting for a separate request. Keep implementation, tests, and related documentation together; split independently reviewable changes. Do not accumulate unrelated work for an end-of-session commit.
- **Protect other work:** Check Git status before editing. Stage and commit only your task's paths or hunks, preserving unrelated staged, unstaged, and untracked work. Never stage everything indiscriminately. If ownership is unclear, required checks fail, or a commit is blocked, report what remains and why.
- **Verify the checkpoint:** Use a descriptive subject and the `Co-authored-by` trailer unless asked otherwise. Confirm the commit contents and remaining status, then report the short hash. No empty commits, automatic pushes, or history rewrites. In studio sessions, follow the [commit ownership rules](../.agents/instructions/studio-workflow.instructions.md#commit-ownership).
- **Human-Reviewed Rule Promotion:** Do not bloat this file with one-off bug recipes or brittle code-level specifics (those belong in tests, comments, or `.workflow-tools/spec/`). When a truly durable, repository-wide principle or workflow improvement emerges, propose a concise update for human review before adding it here.
