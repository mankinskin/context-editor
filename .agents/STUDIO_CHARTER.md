# Engineering Studio Charter — `context-editor`

> Global operating rules for all specialized agent sessions working in `context-editor`.
> Repository overview and conventions live in [copilot-instructions.md](../.github/copilot-instructions.md).
> Active roadmap lives in [Plan 03 — Planetary Economic RTS](../plans/03-planetary-economic-rts/README.md).

---

## 1. Studio Mission

Build `context-editor` as a clean, deterministic, cross-platform (**Native desktop + Web `wasm32`/WebGPU**) voxel + UI shared-kernel platform and its flagship **Earth-scale Planetary Economic RTS** (`crates/sim-core`, `apps/econ-rts`, and co-developed Live Sim Debugger `apps/level-editor`), while keeping the platform ready for deferred apps in [Plan 04](../plans/04-post-rts-platform-and-apps/README.md).

---

## 2. Non-Negotiable Technical Invariants

Every studio role must uphold these invariants without exception:

1. **Strict Kernel vs. App Separation:** Reusable simulation, voxel, rendering, camera, input, introspection, and UI primitives belong in `crates/`. App-specific layouts, presets, and game/editor workflows belong in `apps/`. Never leak single-app assumptions into `crates/`.
2. **Native + Web (`wasm32` / WebGPU) Parity:** Every kernel crate and target app must compile and run cleanly on both Native desktop and `wasm32-unknown-unknown`. Respect WebGPU guaranteed hardware minimums (e.g. `128 MB` storage-buffer limits, uniform alignment, no `std::time::Instant` in shared WASM code).
3. **The 7 Locked Plan 03 Invariants:** All RTS simulation, planetary terrain, navigation, theme, and LOD work must strictly obey [00-architecture-and-invariants.md](../plans/03-planetary-economic-rts/00-architecture-and-invariants.md):
   - Camera-independent 3-tier deterministic LOD (`Micro / Meso / Macro`) + read-only visual rehydration.
   - Custom lightweight deterministic physics integrator for units/projectiles (Rapier reserved for post-prototype hero debris).
   - `i64` fixed-point world coordinates (`1/1024 m`) + camera-relative floating-origin `f32` GPU transforms + layered `Base + TerrainEditOp + Fine Deltas` terrain.
   - 2-level hierarchical flow-field navigation & pooled local `64×64` tiles.
   - Theme-agnostic data-driven RON/JSON rules (zero hardcoded setting assumptions).
   - Planetary local Day/Night & Year cycle (`SimClock::multipliers_at(surface_normal)`).
   - Strict deterministic lockstep (`state_hash()` bit-identical across Native and Web regardless of camera movement).
4. **Compile-Time Safety Over Runtime Fallbacks:** Enforce UI single-owner validation (`const UiSceneSpec::validate()`), `const fn` keymap collision checks, and strongly typed boundaries.
5. **Real-Time Memory & Frame Discipline:** Avoid `.unwrap()` in simulation/runtime paths, per-frame CPU revoxelization, unbounded allocations, or synchronous CPU↔GPU readbacks at simulation tick rate.

---

## 3. Living Artifacts & Definition of Done

Do **not** create duplicate planning or architecture directories (no parallel `docs/plans/` or `docs/architecture/`). Bind all studio work to the repository's existing sources of truth:

- **Roadmap & Phase Plans:** `plans/` (currently `plans/03-planetary-economic-rts/`).
- **Subsystem Contracts:** `.workflow-tools/spec/` (read before editing; update whenever observable behavior changes).
- **Work Tracking:** `.workflow-tools/ticket/`.
- **Verification Strategy:** [VERIFICATION-STRATEGY.md](../plans/02-platform-evolution-and-apps/VERIFICATION-STRATEGY.md) (4-layer pyramid: **L1** Rust/WASM/determinism, **L2** automated E2E/visual/benchmarks, **L3** live browser sanity check, **L4** human hands-on checkpoint).

A task is **not done** until its targeted L1–L3 checks pass, `.workflow-tools/spec/` stays healthy, and all helper processes (such as `trunk serve`) are cleanly stopped.

---

## 4. Studio Roster & Boundary Discipline

| Role | Agent File | Primary Domain |
|---|---|---|
| **Studio Producer** *(Hub)* | [studio-producer.agent.md](./agents/studio-producer.agent.md) | Phase sequencing, Just-in-Time deepening, handoffs, human checkpoints |
| **Engine & Systems Architect** | [engine-architect.agent.md](./agents/engine-architect.agent.md) | Invariants, crate/ECS/trait contracts, `.workflow-tools/spec/`, Native/WASM parity |
| **Gameplay & UX Designer** | [gameplay-ux-designer.agent.md](./agents/gameplay-ux-designer.agent.md) | Core RTS gameplay feel, player onboarding, controls/keymaps, HUD & editor UX architecture |
| **Simulation & Gameplay Engineer** | [sim-engineer.agent.md](./agents/sim-engineer.agent.md) | `crates/sim-core`, `apps/econ-rts` sim bridge, canonical scenarios `01`–`09` |
| **Voxel & Graphics Engineer** | [graphics-engineer.agent.md](./agents/graphics-engineer.agent.md) | `voxel-svo`, `voxel-render`, `camera-rig`, `diagram-render`, WGSL & WebGPU budgets |
| **Editor & UI Engineer** | [editor-ui-engineer.agent.md](./agents/editor-ui-engineer.agent.md) | `ui-shell`, `editor-tools`, `kernel-input`, `kernel-introspect`, `apps/level-editor`, `apps/econ-rts` HUD |
| **Creative & World Systems Designer** | [world-creative-director.agent.md](./agents/world-creative-director.agent.md) | Medieval/Futuristic RON/JSON theme packs, visual direction, biome/economy math |
| **QA, Determinism & Perf Director** | [qa-perf-director.agent.md](./agents/qa-perf-director.agent.md) | L1–L3 validation, lockstep hashes, E2E, visual baselines, tick benchmarks |

Generic utility work (wide read-only codebase probes, git/worktree operations, live CLI checks) composes with the parent `meta-workspace` roster (`explore.agent.md`, `merge.agent.md`, `cleanup.agent.md`, `live-validation.agent.md`) rather than duplicating them here.

---

## 5. Model Routing & Cost Discipline

- **Never hardcode model prices** in agent files or instructions. The single source of truth is `workflow-tools/session/crates/model-prices/model_prices.json` (see [model-prices.instructions.md](../../../workflow-tools/session/.agents/instructions/orchestration/model-prices.instructions.md)).
- All subagent model selection, tier escalation, and override logging follow the canonical tier ladder in [model-routing.instructions.md](../../../workflow-tools/.agents/instructions/workflow/model-routing.instructions.md) and [orchestrator-delegation.instructions.md](../../../workflow-tools/.agents/instructions/workflow/orchestrator-delegation.instructions.md).
