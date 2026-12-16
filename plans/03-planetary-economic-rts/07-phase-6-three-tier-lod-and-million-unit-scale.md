# Phase 6 (`P6`) — Camera-Independent 3-Tier Deterministic LOD & GPU SIMD Million-Unit Scale

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Scale the planetary simulation from thousands of active surface agents to **millions of autonomous units** across an entire Earth-sized planet while maintaining **strictly camera-independent lockstep determinism**, full-detail surface visuals whenever you zoom in, and smooth WebGPU frame rates.

---

## Deliverables

### 1. Camera-Independent 3-Tier Deterministic Simulation LOD (`crates/sim-core`)
- **Tier 0 — Micro (`20 Hz`, `~1k–50k` active agents):** Full `EntityTable` SoA, spatial-hash steering, physical ballistics, individual `ItemStack` hauling, and fine terrain queries. Driven strictly by world state (combat, active projectiles, explicit player micro-commands).
- **Tier 1 — Meso (`2–5 Hz`, `~50k–500k` equivalent units):** Squads, platoons, and discrete interceptable logistics convoys routing across the coarse Cube-Sphere sector graph using reachability travel costs.
- **Tier 2 — Macro (`0.2–1 Hz`, `1M–100M+` equivalent units):** Steady-state planetary sectors executing deterministic stock-and-flow equations derived directly from `EntityArchetype` recipes, worker counts, local `SimClock::multipliers_at(normal)`, and inter-sector trade edges (`< 15 MB` total global macro memory on `wasm32`).
- **Lossless Promotion / Demotion Contract:** World-state events (enemy arrival, player local command, orbital impact) deterministically promote a sector to Tier 0 using its seeded sub-RNG; sustained steady-state peace demotes back to Tier 1/2 conserving exact item counts, HP totals, and recipe progress.
- **Read-Only Deterministic Visual Rehydration (`crates/sim-core/src/bevy_bridge.rs`):** Zooming into a peaceful Tier 1/2 sector synthesizes full-detail surface visuals (walking workers, stockpiles, active buildings) as a pure *read-only projection* without mutating `SimWorld` or altering `state_hash()`.

### 2. Fixed-Point GPU Compute SIMD & Multi-Scale Rendering (`crates/voxel-render`)
- **Deterministic Fixed-Point (`i32`/`u32`) GPU Compute Passes:** Double-buffered gather passes for flow-field relaxation and spatial field diffusion (bit-exact across GPU vendors, async coarse sync, zero blocking `20 Hz` CPU↔GPU readbacks).
- **Frustum-Culled Multi-Scale Rendering Budgets:** Near-camera GPU TLAS instance pool capped at `16k–65k` visible entities (`< 8 MB`); mid-altitude armies rendered as instanced billboards/splats; orbital zoom rendered as strategic icons, city heatmaps, and convoy/trajectory arcs.
- **Headless `wgpu` Compute Readback Tests:** Automated GPU compute & pixel/depth assertions in CI without a browser.

### 3. Verification & `apps/level-editor`
- **Canonical Scenario `08_scale_open_world`:** Multi-settlement planetary stress test (`1k → 100k → 1M+` equivalent entities) proving identical `state_hash()` with two different camera paths, lossless promotion/demotion, and target tick/frame budgets.
- **`apps/level-editor`:** Micro/Meso/Macro tier heatmap, promotion/demotion event log, GPU compute & tick-budget profiler in the Graphics Debugger HUD, and `100k–1M+` stress-test preset.
