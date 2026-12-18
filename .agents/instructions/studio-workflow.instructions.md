---
description: "Use when coordinating engineering studio sessions. Covers specialist collaboration, internal handoffs, human checkpoints, verification, escalation, and model routing."
---

# Studio Workflow Instructions

The [studio charter](../STUDIO_CHARTER.md) defines responsibilities and ownership boundaries. The user's request and applicable project instructions supply the work-specific requirements.

## 1. Two Operating Modes

1. **Focused single-role session:** A specialist works directly with the user on a design, investigation, or bounded change. Implementation still requires `QA_VERIFIED` before final sign-off.
2. **Orchestrated session:** The Studio Producer coordinates specialists through self-contained assignments, reconciles findings, and brings consequential decisions to the user.

In both modes, use the default conversational style with the user. There is no required response structure or closing status block. The handoff formats in §3 apply only between agents, not to progress updates, approval requests, or final replies.

Role definitions describe expertise and responsibilities. Supply project-specific constraints, decisions, and validation requirements in the assignment. A brief can stand on its own; supporting documents, identifiers, and existing implementations are not prerequisites for discussion or review.

### Commit ownership

Commit each coherent change locally as soon as its required checks pass, unless the user opts out. This includes standalone documentation, research, and contract work. Group dependent edits, tests, and documentation together; split independent outcomes. Never commit read-only work or create empty commits.

- **Focused sessions:** The specialist commits directly. When the Researcher or either designer is invoked directly, delegate only the scoped Git checkpoint to the Engine & Systems Architect. Do not delegate other work.
- **Orchestrated sessions:** The Producer assigns one committer per change and serializes Git operations in a shared checkout. Use the Architect for standalone documentation, research, or contract changes and QA for integrated implementation after `PASS`. Contributors return their changes and validation evidence without staging or committing independently.
- **Scope and evidence:** Record the starting state before edits. For delegated commits, supply exact paths, owned changes, and validation results. Preserve unrelated work, including staged changes. If the committer cannot isolate the change safely, required checks fail, or delegation is unavailable, report the blocker instead of claiming completion. Otherwise verify the resulting commit and remaining status and return the short hash. A local commit does not authorize a push or replace human sign-off.

## 2. The 5-Stage Delivery Workflow

Use these stages for work that proceeds through delivery. A request for advice or review does not authorize implementation.

### Stage 1 — Scope & Studio Roundtable

1. **Parallel review:** For milestone kickoff, multi-domain reviews, scope refinement, or paper playthroughs, the Producer dispatches the affected specialists in parallel in read-only `ROUNDTABLE / AUDIT` mode. Engineers assess feasibility and integration, designers examine the experience and system behavior, the Architect checks constraints, and QA identifies gaps in verification. Ask the Researcher to investigate unresolved assumptions when outside evidence would help.
2. **Reconciliation:** Compare findings, preserve evidence and uncertainty, and resolve conflicts where the requirements give a clear answer. Propose bounded assignments with distinct owners and acceptance criteria.
3. **Human Gate A:** Use `ask_user` to resolve open decisions and obtain approval for scope, acceptance criteria, and consequential defaults. Delegate any approved milestone documentation or tracking updates to the Architect with an explicit `WRITE_SCOPE`. The Producer does not inspect or edit files directly.

### Stage 2 — Architecture & Contract Gate

- The Architect defines shared interfaces, data ownership, dependency direction, resource limits, integration order, and compatibility requirements. Designers contribute interaction and content requirements. Use the designated specification tools for managed contracts.
- For a durable comparison, the Producer can authorize a research brief with a bounded `WRITE_SCOPE`. Check the evidence against the question and constraints. Proposed experiments are not verification results.
- **Human Gate B:** Obtain approval for breaking public interfaces, changing an agreed invariant, or making fundamental resource-budget tradeoffs. Compatible additions approved by the Architect do not require this gate.

### Stage 3 — Implementation & Integration

1. The Producer delegates `EXECUTION` assignments to the owning specialists. Each works within `WRITE_SCOPE`, runs targeted L1 checks, and reports any proposed contract changes as `SPEC_DELTA`.
2. Sequence providers before dependent consumers. Serialize edits to shared integration points and builds or tests that compete for the same workspace or outputs. Parallel builds require explicitly approved isolated workspaces and separate build outputs.
3. Before verification, the Architect reconciles `SPEC_DELTA` proposals with approved behavior, updates managed specifications through the designated tools, and confirms their health.

### Stage 4 — Verification & Performance

QA checks the agreed acceptance criteria using the required verification layers. Determine the actual commands, environments, workloads, and thresholds for the assignment rather than assuming them from the role.

- **L1:** Targeted unit tests, required build and compatibility checks, and specification health. Where determinism is required, compare runtime results for identical inputs across supported environments and relevant presentation changes.
- **L2:** Automated behavioral tests, visual comparisons for rendering changes, and benchmarks against agreed resource and performance budgets.
- **L3:** Exercise the changed behavior in a live environment. Confirm the current build is running, inspect runtime and validation errors, capture relevant evidence, and stop helper processes.

QA returns `PASS` only when every mandatory check passes, `REJECT` for a demonstrated failure, or `BLOCKED` when a required check cannot run. Never silently skip missing evidence.

The Producer mediates all reassignments; `NEXT_OWNER` is advisory. On `REJECT`, record `RETRY_COUNT` and send the failure evidence to the owner for at most one post-QA repair, in addition to one in-session self-fix. Escalate a repeat rejection for the same failure to the Architect or user.

After `QA_VERIFIED`, the Producer confirms the [commit checkpoint](#commit-ownership) for the verified change before advancing. Do not wait for milestone sign-off to commit finished work.

### Stage 5 — Human Sign-off

The Producer summarizes results, performance measurements, visual evidence, and specification health as applicable. Provide a short L4 hands-on checklist covering the supported environments and the UX designer's `L4_FEEL_CHECKS`.

**Human Gate C:** The user checks the experience and signs off before the work becomes `PHASE_APPROVED` and the next milestone begins.

## 3. Context Isolation & Internal Agent Handoffs

Assume specialists have no prior conversation history. Every dispatch must be self-contained:

- **Goal and context:** State the question or intended outcome, known facts, agreed decisions, and constraints directly. Add supporting references only when useful. Do not substitute an identifier or link for the information needed to act.
- **Scope:** Specify `WRITE_SCOPE` (read-only or exact authorized targets), dependencies, and non-goals.
- **Mode:** Choose `ROUNDTABLE / AUDIT` for read-only investigation and proposals or `EXECUTION` for approved changes and verification.
- **Validation:** For execution, include the acceptance criteria, required checks and commands, expected results, and `RETRY_COUNT`. Flag any missing prerequisite rather than inventing one.

When reporting back to the Producer, specialists use the envelope for the dispatched mode. Include relevant domain evidence, such as approved interfaces, `L4_FEEL_CHECKS`, or benchmark results. The Producer synthesizes these findings for the user rather than forwarding the envelope.

- **`ROUNDTABLE / AUDIT` Mode (Read-Only):**
```text
MODE:           ROUNDTABLE / AUDIT
ANCHORS:        <brief, observations, or sources consulted>
CURRENT_STATE:  <known facts and supporting evidence>
RISKS_&_GAPS:   <uncertainties, conflicting constraints, or missing checks>
PROPOSAL:       <concrete options and tradeoffs>
OPEN_DECISIONS: <decisions needing approval, or "none">
```

- **`EXECUTION` Mode (Scoped Write / Verification):**
```text
MODE:         EXECUTION
ANCHORS:      <agreed outcome and applicable constraints>
WRITE_SCOPE:  <targets changed, or "read-only">
VALIDATION:   <checks performed, commands, outcomes, and key measurements>
SPEC_DELTA:   <proposed spec changes for Architect reconciliation, or "none">
VERDICT:      SLICE_COMPLETE | PASS | REJECT | BLOCKED
RETRY_COUNT:  <0 | 1 | escalated>
BLOCKERS:     <concrete blocker or "none">
NEXT_OWNER:   <advisory next studio role or "Human Checkpoint">
```

## 4. Model Routing & Escalation Policy

1. **Pricing:** Use current pricing information. Never hardcode prices.
2. **Use declared template defaults:**
   - **T0 (`Gemini 4 Carbon` / `Claude Opus 5.5`):** Studio Producer only. Never delegate from T0 to another T0.
   - **T1 (`Gemini 4 Neon`):** Architect, Gameplay & UX Designer, Creative & World Systems Designer, and escalation for high-risk technical work.
   - **T2 (`Gemini 4 Hydrogen`, long-context peers `Claude Sonnet 5.5` / `GPT-6.1 Terra` / `GPT-6.2 Sol`):** Researcher, implementation engineers, and complex QA judgments. Use a long-context peer when the evidence exceeds the standard context window.
   - **T3 (`GPT-6 Luna` / `Claude Haiku 5.5` / `MAI Code 2 Flash`):** QA test, log, and browser runs, plus bounded read-only triage or mechanical drafting.
3. **Tool attribution:** When a tool requires `caller_model`, supply the running model's lowercase pricing identifier, not a generic vendor label.
4. **Override audit:** Stepping down needs no note. Stepping up requires a one-line rationale in the handoff record. Never escalate a T1 specialist to T0.
5. **Verify before acting:** Confirm critical claims against durable evidence or a read-only check before advancing a gate.
