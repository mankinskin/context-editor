# Phase 7 (`P7`) — Camera-Independent 3-Tier Deterministic LOD & GPU SIMD Million-Unit Scale

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Scale the living planetary simulation—citizens, markets, caravans, and wildlife ecosystems—from thousands of active surface agents to **millions of autonomous units** across an entire Earth-sized planet while maintaining **strictly camera-independent lockstep determinism**, full-detail surface visuals whenever you zoom in or walk in as your protagonist, and smooth WebGPU frame rates.

---

## Deliverables

### 1. Camera-Independent 3-Tier Deterministic Simulation LOD (`crates/sim-core`)
- **Tier 0 — Micro (`20 Hz`, `~1k–50k` active agents):** Full `EntityTable` SoA, direct protagonist possession (`Possessed`), spatial-hash steering, physical ballistics, shallow-water & fine terrain queries, and individual `ItemStack` / coin hauling. Driven strictly by world state (protagonist presence, combat, active projectiles, explicit player local commands).
- **Tier 1 — Meso (`2–5 Hz`, `~50k–500k` equivalent units):** Squads, platoons, migrating wildlife herds, and discrete interceptable merchant/logistics convoys routing across the coarse Cube-Sphere sector graph using reachability travel costs.
- **Tier 2 — Macro (`0.2–1 Hz`, `1M–100M+` equivalent units):** Steady-state planetary sectors executing deterministic stock-and-flow equations for **supply chains, wage/market clearing, citizen needs, and trophic flora/fauna carrying capacity** derived directly from `EntityArchetype` definitions, `SectorSummary` counts, local `SimClock::multipliers_at(normal)`, and inter-sector trade edges (`< 15 MB` total global macro memory on `wasm32`).
- **Lossless Promotion / Demotion Contract:** World-state events (protagonist arrival, enemy raid, player local command, orbital impact) deterministically promote a sector to Tier 0 using its seeded sub-RNG; sustained steady-state peace demotes back to Tier 1/2 conserving exact item/coin counts, population vitals/loyalty totals, wildlife biomass, and recipe progress.
- **Read-Only Deterministic Visual Rehydration (`crates/sim-core/src/bevy_bridge.rs`):** Zooming into a peaceful Tier 1/2 sector synthesizes full-detail surface visuals (walking citizens, grazing deer, swimming fish, stockpiles, active buildings) as a pure *read-only projection* without mutating `SimWorld` or altering `state_hash()`.

### 2. Fixed-Point GPU Compute SIMD & Multi-Scale Rendering (`crates/voxel-render`)
- **Deterministic Fixed-Point (`i32`/`u32`) GPU Compute Passes:** Double-buffered gather passes for flow-field relaxation and spatial field diffusion using `16×16`+halo sub-tiling (staying strictly within WebGPU's `16 KB` `maxComputeWorkgroupStorageSize` and `8` storage-buffer/stage minimums; bit-exact across GPU vendors, async coarse sync, zero blocking `20 Hz` CPU↔GPU readbacks).
- **Frustum-Culled Multi-Scale Rendering Budgets:** Near-camera GPU TLAS instance pool capped at `16k–65k` visible entities (`< 8 MB`); mid-altitude armies rendered as instanced billboards/splats; orbital zoom rendered as strategic icons, city heatmaps, and convoy/trajectory arcs.
- **Headless `wgpu` Compute Readback Tests:** Automated GPU compute & pixel/depth assertions in CI without a browser.

### 3. Verification & `apps/level-editor`
- **Canonical Scenario `08_scale_open_world`:** Multi-settlement planetary stress test (`1k → 100k → 1M+` equivalent entities) proving identical `state_hash()` with two different camera paths, lossless promotion/demotion, and target tick/frame budgets.
- **`apps/level-editor`:** Micro/Meso/Macro tier heatmap, promotion/demotion event log, GPU compute & tick-budget profiler in the Graphics Debugger HUD, and `100k–1M+` stress-test preset.
