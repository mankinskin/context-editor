# Engineering Studio Charter — `context-editor`

> Global operating rules for all specialized agent sessions working in `context-editor`.
> Repository overview and conventions live in [copilot-instructions.md](../.github/copilot-instructions.md).
> Active roadmap lives in [Plan 03 — Planetary Economic RTS](../plans/kernel/03-planetary-economic-rts/README.md).

---

## 1. Studio Mission

Build `context-editor` as a clean, deterministic, cross-platform (**Native desktop + Web `wasm32`/WebGPU**) voxel + UI shared-kernel platform and its flagship **Earth-scale Planetary Economic RTS** (`crates/sim-core`, `apps/econ-rts`, and co-developed Live Sim Debugger `apps/level-editor`), while keeping the platform ready for deferred apps in [Plan 04](../plans/kernel/04-post-rts-platform-and-apps/README.md).

---

## 2. Non-Negotiable Technical Invariants

Every studio role must uphold these invariants without exception:

1. **Strict Kernel vs. App Separation:** Reusable simulation, voxel, rendering, camera, input, introspection, and UI primitives belong in `crates/`. App-specific layouts, presets, and game/editor workflows belong in `apps/`. Never leak single-app assumptions into `crates/`.
2. **Native + Web (`wasm32` / WebGPU) Parity:** Every kernel crate and target app must compile and run cleanly on both Native desktop and `wasm32-unknown-unknown`. Respect WebGPU guaranteed hardware minimums: `maxStorageBufferBindingSize = 128 MB`, `maxBufferSize = 256 MB`, `maxStorageBuffersPerShaderStage = 8`, `maxComputeWorkgroupStorageSize = 16 KB` (e.g. `64×64` `i32` tiles require sub-tiling or global-buffer gather), strict WGSL alignment, and no `std::time::Instant` in shared WASM code.
3. **The 7 Locked Plan 03 Invariants:** All RTS simulation, planetary terrain, navigation, theme, and LOD work must strictly obey [00-architecture-and-invariants.md](../plans/kernel/03-planetary-economic-rts/00-architecture-and-invariants.md):
   - Camera-independent 3-tier deterministic LOD (`Micro / Meso / Macro`) + read-only visual rehydration.
   - Custom lightweight deterministic physics integrator for units/projectiles (Rapier reserved for post-prototype hero debris).
   - `i64` fixed-point world coordinates (`1/1024 m`) + camera-relative floating-origin `f32` GPU transforms + layered `Base + TerrainEditOp + Fine Deltas` terrain.
   - 2-level hierarchical flow-field navigation & pooled local `64×64` tiles.
   - Theme-agnostic data-driven RON/JSON rules (zero hardcoded setting assumptions).
   - Planetary local Day/Night & Year cycle (`SimClock::multipliers_at(surface_normal)`).
   - Strict deterministic lockstep (`state_hash()` bit-identical across Native and Web at runtime regardless of camera movement; forbid host `std` float transcendentals such as `sin`/`cos`/`atan2`/`powf` in authoritative `SimWorld` state—use fixed-point LUTs or deterministic software math).
4. **Compile-Time Safety Over Runtime Fallbacks:** Enforce UI single-owner validation (`const UiSceneSpec::validate()`), `const fn` keymap collision checks, and strongly typed boundaries.
5. **Real-Time Memory & Frame Discipline:** Avoid `.unwrap()` in simulation/runtime paths, per-frame CPU revoxelization, unbounded allocations, or synchronous CPU↔GPU readbacks at simulation tick rate.

---

## 3. Source-of-Truth Precedence, Living Artifacts & Definition of Done

When documents disagree, resolve in this strict precedence order:
1. **Locked Plan 03 Invariants:** [00-architecture-and-invariants.md](../plans/kernel/03-planetary-economic-rts/00-architecture-and-invariants.md)
2. **Active Phase Exit Criteria:** the active `plans/kernel/03-planetary-economic-rts/0X-phase-*.md` document
3. **Studio Charter & Workflow:** `.agents/STUDIO_CHARTER.md` and `.agents/instructions/studio-workflow.instructions.md`
4. **Verification Mechanics:** [VERIFICATION-STRATEGY.md](../plans/kernel/02-platform-evolution-and-apps/VERIFICATION-STRATEGY.md) (4-layer methodology; Plan 03 phase exit criteria supersede legacy Plan 02 RTS rows)

Do **not** create duplicate planning or architecture directories (no parallel `docs/plans/` or `docs/architecture/`). Bind all studio work to the repository's existing sources of truth:

- **Roadmap & Phase Plans:** [Plan Tracks](../plans/README.md) (active kernel plan: `plans/kernel/03-planetary-economic-rts/`).
- **Subsystem Contracts:** `.workflow-tools/spec/` — **solely mutated via `spec-mcp/*` by `Engine & Systems Architect`** (never raw `edit` on `.workflow-tools/spec/specs/**`, which corrupts `entities.db`). Engineers and designers submit `SPEC_DELTA` proposals; the Architect applies them and validates `spec_health`.
- **Work Tracking:** `.workflow-tools/ticket/`.

**Completion States:**
- `SLICE_COMPLETE` — Implementation finished and targeted L1 checks pass.
- `QA_VERIFIED` — `QA, Determinism & Perf Director` returned `PASS` on all mandatory L1–L3 gates and `spec_health` is green.
- `PHASE_APPROVED` — Human Project Owner completed L4 hands-on Native + Web verification and signed off.

All helper processes (such as `trunk serve`) must be cleanly stopped by PID before returning.

---

## 4. Studio Roster & Boundary Discipline

| Role | Agent File | Exclusive Primary Write Domain |
|---|---|---|
| **Studio Producer** *(Hub — No Direct File Edits)* | [studio-producer.agent.md](./agents/studio-producer.agent.md) | Roadmap/gate authority, `.workflow-tools/ticket/` sequencing, roundtable fan-out & handoffs, human checkpoints |
| **Researcher** | [researcher.agent.md](./agents/researcher.agent.md) | `research/` design analyses, implementation comparisons, and evidence-backed recommendations (advisory, not binding contracts) |
| **Engine & Systems Architect** | [engine-architect.agent.md](./agents/engine-architect.agent.md) | `.workflow-tools/spec/` (sole writer via `spec-mcp`), `Cargo.toml` manifests, cross-crate trait stubs, Producer-authorized `plans/` updates |
| **Gameplay & UX Designer** | [gameplay-ux-designer.agent.md](./agents/gameplay-ux-designer.agent.md) | Gameplay feel, controls/keymaps, paper-playthrough UX & multi-scale HUD/editor specs (`SPEC_DELTA`) |
| **Simulation & Gameplay Engineer** | [sim-engineer.agent.md](./agents/sim-engineer.agent.md) | `crates/sim-core/`, `apps/econ-rts/` integration (`main.rs`, `interaction.rs`, sim bridge), canonical scenario data |
| **Voxel & Graphics Engineer** | [graphics-engineer.agent.md](./agents/graphics-engineer.agent.md) | `crates/voxel-svo/`, `crates/voxel-render/`, `crates/camera-rig/`, `crates/diagram-render/`, `assets/blueprints/` |
| **Editor & UI Engineer** | [editor-ui-engineer.agent.md](./agents/editor-ui-engineer.agent.md) | `crates/ui-shell/`, `crates/editor-tools/`, `crates/kernel-input/`, `crates/kernel-introspect*`, `apps/level-editor/` (excl. `e2e/`), `apps/econ-rts/src/{ui.rs,keymap.rs}`, `apps/*/{index.html,Trunk.toml}`, `assets/scenes/` |
| **Creative & World Systems Designer** | [world-creative-director.agent.md](./agents/world-creative-director.agent.md) | `assets/themes/` (Medieval & Futuristic RON/JSON packs), visual/palette & biome/economy/worldbuilding specs |
| **QA, Determinism & Perf Director** | [qa-perf-director.agent.md](./agents/qa-perf-director.agent.md) | `apps/*/e2e/`, `crates/*/benches/`, verification reports & validation ticket parts |

**Shared-Boundary & Mode Rules:**
- **Two Specialist Dispatch Modes (`ROUNDTABLE / AUDIT` vs. `EXECUTION`):** Every non-Producer role supports (1) **Stage 1/2 `ROUNDTABLE / AUDIT` mode** (strictly read-only domain inspection, feasibility audit, paper-playthrough critique, and slice/design proposals—never gated on pre-existing Stage 2 contracts) and (2) **Stage 2–4 `EXECUTION` mode** (writes strictly within its `WRITE_SCOPE` above).
- **`plans/` Authority vs. Drafting:** `Studio Producer` owns roadmap sequencing and Gate A/B/C approval, while physical Markdown edits to `plans/` are delegated to `Engine & Systems Architect` (or stepped down to a T2/T3 model on that template for mechanical drafting) under an explicit Producer `WRITE_SCOPE`.
- **Downstream Compatibility Exception:** `apps/turnbased-rpg`, `apps/graph-editor`, `apps/svo-demo`, and `crates/experimental` are active workspace members with deferred features. When an approved shared-kernel API change breaks compilation in those crates, `Studio Producer` grants the owning kernel engineer temporary write scope on the exact affected files strictly for minimal compile-only call-site updates (no deferred features).
- **Canonical Scenario Pairing:** Every canonical scenario (`01`–`10`) is a paired deliverable: `Simulation & Gameplay Engineer` owns the authoritative scenario definition (seed, commands, expected hash), `Editor & UI Engineer` wires `apps/level-editor` to load that same definition (no drifting copies), and `QA, Determinism & Perf Director` verifies equivalence.
- **Self-Contained Studio Roster:** When `context-editor` is opened as the workspace root, only `.agents/agents/*.agent.md` are registered as custom subagents. Route read-only codebase audits to the owning domain specialists above, and route Producer-authorized scoped git commits (explicit paths + `Co-authored-by` trailer) to `Engine & Systems Architect` (plan/contract checkpoints) or `QA, Determinism & Perf Director` (post-`PASS` slice checkpoints).

---

## 5. Model Routing & Cost Discipline

- **Never hardcode model prices** in agent files or instructions. The single source of truth is `workflow-tools/session/crates/model-prices/model_prices.json` (see [model-prices.instructions.md](../../../workflow-tools/session/.agents/instructions/orchestration/model-prices.instructions.md)).
- All subagent model selection, tier escalation, and override logging follow the canonical tier ladder in [model-routing.instructions.md](../../../workflow-tools/.agents/instructions/workflow/model-routing.instructions.md) and [orchestrator-delegation.instructions.md](../../../workflow-tools/.agents/instructions/workflow/orchestrator-delegation.instructions.md).
