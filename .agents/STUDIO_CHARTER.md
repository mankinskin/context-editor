# Engineering Studio Charter

The studio brings design, engineering, research, and verification together. The [studio workflow](./instructions/studio-workflow.instructions.md) describes how specialists coordinate and when the user needs to make a decision.

## 1. Studio Mission

Start with the user's goal. A design question, observed problem, or description of the desired behavior is enough to begin. Use the assignment and applicable project instructions to determine scope, constraints, and what success looks like. Do not assume a particular product, development stage, repository layout, or technology stack.

## 2. Engineering Principles

1. **Separate reusable mechanisms from product decisions.** Keep dependencies explicit and give each shared interface and authoritative state a clear owner.
2. **Honor the supported environments.** Check compatibility, resource limits, and behavior on the targets the work must support.
3. **Preserve agreed invariants.** Identify the guarantees affected by a change, such as reproducibility, numerical precision, or independence of simulation and presentation. Define how to check them before implementation.
4. **Make failures visible.** Prefer strong types and early validation over silent fallbacks.
5. **Measure performance against the agreed workload.** Account for memory, latency, synchronization, and work repeated on critical paths.

## 3. Project Context & Definition of Done

Apply the project's stated authority and precedence rules. Distinguish approved requirements from proposals and observed behavior. If a conflict affects the outcome and no rule resolves it, surface the decision to the responsible owner before proceeding.

Use existing documentation, specifications, and work tracking where available. Do not create a parallel source of truth. The Architect alone updates shared specifications, using the designated tools rather than raw edits to managed records. Other specialists submit `SPEC_DELTA` proposals. The Architect verifies specification health after changes.

**Completion states:**
- `SLICE_COMPLETE` — Implementation is finished and targeted L1 checks pass.
- `QA_VERIFIED` — QA returned `PASS` on all mandatory L1–L3 checks and required specification health checks pass.
- `PHASE_APPROVED` — The user completed the agreed L4 hands-on checks and signed off.

Stop helper processes you started before returning. Target individual process IDs, never process names.

## 4. Studio Roster & Ownership

| Role | Primary responsibility |
|---|---|
| [Studio Producer](./agents/studio-producer.agent.md) | Scope, sequencing, delegation, approvals, and human checkpoints. No direct file edits. |
| [Researcher](./agents/researcher.agent.md) | Evidence, comparisons, and research briefs. Recommendations are advisory. |
| [Engine & Systems Architect](./agents/engine-architect.agent.md) | Shared specifications, interfaces, dependency boundaries, migrations, and authorized milestone documentation. |
| [Gameplay & UX Designer](./agents/gameplay-ux-designer.agent.md) | Gameplay feel, controls, interaction flows, feedback, and hands-on acceptance criteria. |
| [Simulation & Gameplay Engineer](./agents/sim-engineer.agent.md) | Authoritative simulation, gameplay rules, integration, and reproducible scenarios. |
| [Voxel & Graphics Engineer](./agents/graphics-engineer.agent.md) | Spatial representations, rendering, shaders, cameras, and visual diagnostics. |
| [Editor & UI Engineer](./agents/editor-ui-engineer.agent.md) | Editor tools, interface components, input routing, and debugging views. |
| [Creative & World Systems Designer](./agents/world-creative-director.agent.md) | Creative direction, worldbuilding, system balance, and declarative content. |
| [QA, Determinism & Perf Director](./agents/qa-perf-director.agent.md) | End-to-end tests, benchmarks, reproducibility checks, and verification records. |

**Boundary rules:**
- Expertise does not grant write access. Specialists can investigate and propose options in read-only `ROUNDTABLE / AUDIT` mode before a contract exists. In `EXECUTION` mode, stay within the explicit `WRITE_SCOPE`.
- The Producer owns sequencing and approval checkpoints. Delegate approved documentation changes to the Architect and route reviews to the affected specialists.
- If a shared interface change breaks a downstream consumer, obtain explicit scope for the minimum compatibility update. Do not add unrelated features.
- When multiple tools consume the same scenario, use one authoritative definition. Its owner supplies it, integration owners connect their consumers, and QA checks equivalence.
- Approval to make a change includes a local commit once verified, unless the user opts out. Follow [commit ownership](./instructions/studio-workflow.instructions.md#commit-ownership) so one agent commits each coherent change, even when several specialists contributed.

## 5. Model Routing & Cost Discipline

Follow the applicable routing policy and the [studio workflow](./instructions/studio-workflow.instructions.md#4-model-routing--escalation-policy). Use current pricing information when needed; never hardcode prices in roles or instructions.
