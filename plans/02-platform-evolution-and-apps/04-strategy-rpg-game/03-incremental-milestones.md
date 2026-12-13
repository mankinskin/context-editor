# 4.3 — Incremental Milestone Roadmap (M0–M8)

> Parent: [Phase 4 Index](./README.md) · [Plan 02 Index](../README.md)

To keep this ambitious scope manageable, each milestone builds a **playable, testable vertical slice** on top of the previous one. Complex systems (GPU-batched millions of agents, multiplayer netcode, multi-planet orbital travel) are explicitly deferred until the core personal-to-RTS loop is fun and rock-solid.

---

## Milestone Overview

| Milestone | Name | Core Deliverable | Shared Kernel Dependency |
|---|---|---|---|
| **M0** | **Voxel RT Foundation & Mode Switch** | Replace `apps/strategy-rpg`'s `Mesh3d` turn-based board with `voxel-render` SVO terrain + real-time tick + seamless switch between **Personal Top-Down**, **Personal FPS**, and **RTS Free-Cam**. | Phase 1.2 (Camera Rig, Render-Scale), Phase 2 (`voxel-render` + Rapier) |
| **M1** | **Personal Roguelike Shooter Slice** | Single player character with stats/health/inventory, **Teleglitch view-shadow fog of war**, physical 3D ballistic projectiles, destructible voxel cover (batched coarse-SDF blast edits + debris cap), basic scavenging/crafting, and roaming segmented-bone hostile wildlife/mobs. | `diagram-render` (view-shadow + ballistic arcs), `ui-shell` (character HUD), `VoxelVolumeInstance` TLAS, Phase 1B Task `1B.8` (`.svob` `AssetLoader` + reference-based `.ctxscene` v2), Audio & lightweight VFX/particle contract |
| **M2** | **Squad Control & Tactical RTS Slice** | Box selection, command queuing & spreading, formations, flow-field / A* voxel pathfinding, unit possession (play as any unit), and basic skirmish AI against an opponent squad. | `editor-tools` selection patterns, `diagram-render` (command lines) |
| **M3** | **Local-Stock Economy & Blueprints** | Physical local inventories, harvesting (wood/stone/ore/food), `.svob` building/prop blueprints spawned as CoW `VoxelVolumeInstance`s or stamped by workers, 1st-tier production chains, citizen needs (food/shelter/morale), and SupCom-style flow telemetry HUD. | Phase 2 + Task `1B.8` (`.svob` Asset Blueprints + Task 2.7b CoW TLAS), `ui-shell` (`DataTable`, flow HUD) |
| **M4** | **Automation, Tech Tiers & Ecology** | Automated extractors/logistics (Factorio), 3 technology tiers (T1–T3) with research unlocks, facility maintenance/wear, plant/animal ecological loop, and pollution/wildlife backlash. | `kernel-introspect` (economy/ecology debugger) |
| **M5** | **Factions, Diplomacy & Trade** | Multiple AI settlements/factions + outlaw groups, inter-settlement trade caravans/routes, diplomacy states (trade/ally/war), and regional tactical battles. | `kernel-replay` (deterministic battle/sim replay) |
| **M6** | **Procedural Open-World Planet & LOD** | Large seed-generated voxel planet surface with biomes, caves, resource veins, World HashDAG + fixed-VRAM LRU streaming `BrickPool`, adaptive projected-size frustum LOD cap, and smooth **Strategic Zoom** (3D voxels → tactical icon overlay). | Phase 1.2 (HashDAG + LRU `BrickPool` + Projected-Size LOD + Strategic Zoom) |
| **M7** | **Massive-Scale GPU Sim & Multiplayer** | 3-tier simulation LOD (Active Bubble / GPU-batched regional agents / macro equations) scaling to tens of thousands → millions of agents; deterministic Co-op & PvP multiplayer (mining `crates/experimental/src/multiplayer/` + SpacetimeDB evaluation). | GPU compute sim, `kernel-replay` determinism |
| **M8** | **Multi-Planet Universe & Spaceflight** | Customizable spacecraft blueprints, seamless surface-to-orbit launch, deterministic 64-bit star-system generation, off-world colonies, and interplanetary trade/warfare. | Planetary spherical/chunked SVDAG LOD |

---

## Immediate Focus (M0 → M1)

Do **not** design M7/M8 implementation details yet. The first playable target after Phase 1 & Phase 2 essentials is **M0 + M1**:
- Prove that **one single `VoxelWorld` rendered by `voxel-render`** supports smooth FPS/top-down/RTS camera switching, real-time view-shadow occlusion, physical projectiles blowing craters in terrain, and responsive `ui-shell` HUD on both Native and Web.
- Everything from M2 onward stacks cleanly onto that proven foundation.

---

*Back to [Phase 4 Index](./README.md) · [Plan 02 Master Index](../README.md)*
