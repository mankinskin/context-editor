# Phase 5 (`P5`) — Data-Driven Theme Packs (Medieval Frontier & Futuristic Colony) & Segmented Voxel Visuals

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Prove zero hardcoded setting assumptions in `crates/sim-core` by moving all game rules—archetypes, flora/fauna ecology, needs, supply-chain recipes, coin/credit market pricing, social assimilation, and combat—into declarative **RON/JSON theme packs**, shipping two complete playable mirror worlds (**Medieval Frontier** and **Futuristic Colony**) with **segmented voxel bone visuals** (`research/DEFORMABLE_SVO_ENTITIES.md`) on the exact same simulation binary.

---

## Deliverables

### 1. `crates/sim-core`, `crates/voxel-render` & `assets/themes/`
- **Declarative `ThemeRegistry` (RON/JSON):**
  - Resources, currency items, finite/replenishable flora & mineral definitions, trophic fauna specs (`EcologySpec`), citizen `NeedsSpec` & `SocialSpec` parameters, unified `EntityArchetype` tables (linking `.svob` blueprints via `AssetStore`), multi-step production recipes, tool/cart multipliers, utility-AI weights, emitter/weather response curves, and ambition/win conditions.
  - Strict load-time schema validation (missing blueprint refs, negative costs, cyclic recipe checks) with deterministic ordering so theme-pack hashing feeds into lockstep verification.
- **Animated Segmented Voxel Bone Rigs & SDF Voxel Primitives (Replacing All Provisional Models):**
  - **Problem Anchor:** All units and structures are currently hardcoded rigid `8³–16³` box `VoxelVolumeAsset`s in `crates/sim-core/src/procedural_meshes.rs` spawned as single TLAS instances; the `.svob` loader is unused in `apps/econ-rts`; the ray-march shader already supports per-voxel `sdf_type` primitives but none are emitted; there is no bone/animation driver; and `VOLUME_FLAG_ENABLE_RAY_BEND` is unread.
  - **Full Authored `.svob` Asset Replacement:** Replace **all** provisional models in `crates/sim-core/src/procedural_meshes.rs` with authored `.svob` assets loaded via `AssetStore` for both theme packs (units, fauna, structures, props, tools, and handcarts).
  - **Bone Hierarchy & Read-Only Animation Driver:** Implement an articulated multi-part bone hierarchy (body/pelvis, torso, head, limbs, held tool/weapon socket, carried backpack/cart mount) with declarative animation clips (`idle`, `walk`, `run`, `work`, `carry`, `attack`, `death`) driven strictly as **read-only presentation from authoritative `SimWorld` state** (interpolated velocity, active job/combat intent, equipped tool/carry load—zero simulation mutation, zero per-frame CPU revoxelization). Wire `VOLUME_FLAG_ENABLE_RAY_BEND` for flora wind sway where applicable.
  - **Voxel Volumes + Per-Voxel SDF Primitives / Rounded Caps:** Use crisp voxel volumes wherever blocky/architectural silhouette fits best, emitting per-voxel **`sdf_type` primitives and rounded SDF caps** where organic curves, joints, limbs, and smooth silhouettes improve close-up readability.
  - **Scope Boundary:** Continuous **skinned SDF ray-warping** remains explicitly deferred to [Plan 04](../04-post-rts-platform-and-apps/03-rts-post-prototype-extensions.md) (`research/DEFORMABLE_SVO_ENTITIES.md`).
- **Two Complete Playable Theme Packs (16 Canonical Roles Each; Livestock Pens / Breeding Deferred Post-`P5`):**
  - **Medieval Frontier Pack:** `Human` (Protagonist/Villager/Merchant/Outlaw), `Timber Tree`, `Berry/Herb Bush`, `Stone/Iron Outcrop`, `Farm Plot`, `Deer`, `Wolf`/`Bear`, `River Fish`, `Stone Well / Spring Tap`, `Campfire/Hearth`, `Stockpile/Chest`, `Handcart / Pack Wagon`, `Lean-To/Cottage`, `Workbench/Smithy`, `Market Stall / Job Board`, `Palisade/Watchpost`.
  - **Futuristic Colony Pack:** `Colonist / Autonomous Frame`, `Silica-Wood Flora`, `Xeno-Pod Shrub`, `Raw Ore Outcrop`, `Hydro-Plot`, `Grazer Strider`, `Pack Stalker`/`Apex Maw`, `Shoal Swimmer`, `Aquifer Extractor / Condenser`, `Thermal Beacon`, `Logistics Pad`, `Utility Rover / Mobile Pod`, `Hab Shelter`, `Fabricator Bay`, `Exchange Terminal`, `Barrier Wall / Sentry Pylon`.

### 2. `apps/econ-rts` & `apps/level-editor`
- **`apps/econ-rts`:** Theme & starting playstyle selector (*Lone Pioneer*, *Homestead Band*, *Foreign Town Newcomer*) at launch running cleanly under either pack.
- **`apps/level-editor` (Live Sim Debugger):** Theme-pack switcher & live hot-reload (`Medieval Frontier` ↔ `Futuristic Colony`), articulated `.svob` attachment preview, and live `DataTable` inspection of loaded archetypes, supply-chain graphs, and trophic ecology curves.
