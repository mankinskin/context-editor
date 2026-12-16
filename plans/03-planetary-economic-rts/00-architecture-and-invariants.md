# 0.0 — Architecture, Locked Invariants & Canonical Scenarios

> Parent: [Plan 03 Index](./README.md) · [All Plans](../README.md)

---

## 1. The 7 Locked Architectural Invariants

These 7 invariants govern `crates/sim-core`, `apps/econ-rts`, `apps/level-editor` (Live Sim Debugger), and all RTS-related kernel upgrades in `crates/voxel-svo`, `crates/voxel-render`, `crates/camera-rig`, and `crates/ui-shell`:

1. **Camera-Independent 3-Tier Deterministic Simulation LOD + Read-Only Visual Rehydration:**
   - Authoritative simulation fidelity is **100% world-state-driven**, never camera-driven. Zooming in, panning, or orbiting never alters simulation results or lockstep state hashes.
   - **Tier 0 — Micro (`20 Hz`, `~1k–50k` active agents):** Full individual agent SoA simulation, direct avatar possession (`ControlMode::Possessed`), deterministic spatial-hash steering, physical ballistics, individual `ItemStack` hauling, shallow-water & fine terrain interaction in sectors with active combat, explicit player micro/avatar control, or active projectiles.
   - **Tier 1 — Meso (`2–5 Hz`, `~50k–500k` equivalent units):** Squads, platoons, migrating wildlife herds, and discrete interceptable merchant/logistics convoys routing across the coarse planetary sector graph.
   - **Tier 2 — Macro (`0.2–1 Hz`, `1M–100M+` equivalent units):** Steady-state planetary sectors running deterministic stock-and-flow equations for **both physical supply-chain/market recipes and trophic ecology carrying capacity** derived from `EntityArchetype` definitions, inventories, and local cycle/weather multipliers (keeping WASM32 global macro memory `< 15 MB`).
   - **Read-Only Deterministic Visual Rehydration:** When a player zooms into a peaceful Tier 1/2 sector, the presentation layer deterministically synthesizes full-detail surface visuals (citizens walking between actual building footprints, grazing deer/fish, swaying flora, and stockpiles matching live flow rates) as a *read-only projection* without mutating `SimWorld`. If a world-state event (such as the protagonist walking in, combat, or a local player command) triggers Tier 0 promotion, it uses the exact same deterministic sector sub-RNG & layout for zero pop-in.
   - **GPU Compute SIMD & WebGPU Safety Split:** Authoritative deterministic GPU compute passes (`P7`) are restricted to **integer / fixed-point (`i32`/`u32`) double-buffered gather passes** (bit-exact across GPU vendors; no blocking `20 Hz` CPU↔GPU readbacks). Camera-centric visual passes (`f32` ray-marching, volumetric fog/god-rays/caustics, wind-sway flora, frustum-culled TLAS instance budgets capped at `16k–65k` near-camera entities, mid/orbital impostors, VFX) run freely on GPU within WebGPU's guaranteed `128 MB` storage-buffer limit.

2. **Physics Split (Custom Lightweight Deterministic Integrator + Shallow-Water Tiles vs. Rapier):**
   - Mobile units, wildlife, and projectiles use a **custom lightweight deterministic fixed-point physics integrator** (continuous ray/sphere-sweep against layered terrain occupancy, spatial-hash entity/projectile interception, buoyancy/wading drag in water, and radial explosion knockback impulses), paired in `P4` with pooled `64×64` fixed-point **shallow-water height/flow tiles** for canals, rivers, and crater flooding.
   - `bevy_rapier3d` (`crates/voxel-svo/src/physics.rs`) is reserved for optional post-prototype hero rigid bodies and fractured macro-debris.

3. **Earth-Scale Planetary Topology, `i64` Fixed-Point Precision & Layered Geological/Hydrological Terrain:**
   - **Target Scale:** Earth-sized planets (`R ≈ 6,371 km`, diameter `~12,742 km`, configurable down to bounded river-valley skirmish maps) with configurable surface voxel scale (`0.25m–0.5m` default for `apps/econ-rts`).
   - **Topology & Precision:** `SurfaceTopology` supports both **`FlatPlane`** (bounded/open-world skirmishes & editor presets) and **`CubeSpherePlanet`** (6 pole-free quadtree faces). Authoritative positions use **`i64` fixed-point world coordinates** (`1 unit = 1/1024 m ≈ 0.98 mm`, range `±9×10¹² km`, bit-exact across CPUs) paired with **camera-relative floating-origin `f32` transforms** on the GPU so shaders always operate near `(0, 0, 0)` from `1m` surface detail to orbital space.
   - **Layered Multi-Scale Geology, Hydrology & Destruction (`Base + Water + TerrainEditOp + Fine Deltas`):** Never materialize the whole planet at leaf voxel resolution. Terrain is evaluated lazily at any streaming LOD (via altitude-aware `SurfaceSample` queries) as:
     1. **Base Procedural Planet** (deterministic seed: tectonic elevation, temperature, wind/rain-shadow moisture, drainage/sea-level `water_surface_y`, crustal mineral strata, and emergent biomes), plus
     2. **Compact Spatial `TerrainEditOp` Log** (parametric SDF/CSG primitives such as `CraterImpact`, `SphereCarve`, `TunnelSegment`, `FlattenPad` indexed in a spatial BVH—so an orbital asteroid or dug canal appends one compact op and immediately updates coarse orbital bricks, zoomed-in `0.25m` surface bricks, and water basins without touching `10¹²` leaf voxels), plus
     3. **Fine Sparse Delta Bricks** (`8³` bricks for fine voxel edits, deduplicated via HashDAG inside a fixed-VRAM `64–96 MB` LRU `BrickPool` in `P6`).

4. **2-Level Hierarchical Flow-Field Navigation & Pooled Spatial/Hydrology Tiles:**
   - **Global Coarse Sector Graph:** Cube-Sphere hierarchical sectors (`6 × 64×64 = 24,576` base sectors or quadtree subdivisions) store land/water traversability edges dirtied only when craters, canals, or walls overlap them, powering Tier 1/2 planetary routing and macro reachability.
   - **Local Pooled Fine Tiles (`64×64`):** Active Tier 0 Micro sectors lease `64×64` fine flow-field, area-effect (light, heat, sound, scent), and shallow-water tiles from a fixed-size **Tile Pool**, unifying massive-scale local steering, stealth/wildlife perception, hydrology, reachability overlays, and fixed-point GPU SIMD relaxation.

5. **Theme-Agnostic Data-Driven Rules (RON/JSON First, Scripting Later):**
   - Pure declarative **RON/JSON** theme packs define resources, unified `EntityArchetype`s, flora/fauna ecology parameters, needs, market/wage behaviors, recipes, utility-AI weights, stat formulas, field defs, and ambition/win conditions—serializable, WASM-native, and live-inspectable in `apps/level-editor`. Optional embedded scripting / Rust hooks are deferred to [Plan 04](../04-post-rts-platform-and-apps/03-rts-post-prototype-extensions.md).

6. **Planetary Local Day/Night, Year & Weather Cycle with Immediate Gameplay Multipliers:**
   - `SimClock` evaluates `multipliers_at(surface_normal)` using deterministic fixed-point math so diurnal sunlight varies by longitude (noon on one hemisphere = midnight on the opposite side), seasons & ambient temperature vary by latitude + axial tilt on `CubeSpherePlanet` (degenerating cleanly to `(0, 1, 0)` on `FlatPlane`), and sector weather (`wind_vec`, `precipitation`, `fog`) drives wind power, crop moisture, exposure warmth, scent drift, and volumetric rendering.

7. **Strict Deterministic Lockstep Simulation (Zero Authoritative Floats):**
   - Fixed-tick deterministic execution from `P0`: `i64` fixed-point coordinates, fixed-point velocities & `Bam16` angles, deterministic `isqrt` & LUT trig (zero host `std` float transcendentals in authoritative `SimWorld`), seeded RNG with deterministic per-sector sub-RNGs, sorted iteration order, deterministic `TerrainEditOp` log, and `CommandLog` replayability (covering both direct avatar WASD/action inputs and strategic RTS orders) so identical seeds + commands produce bit-identical `state_hash()` values on Native and Web regardless of camera movement.

---

## 2. Protagonist-to-Empire Loop, Living World & Unified Entity Model

### Seamless Scale of Play (`ControlMode` Spectrum)
Players begin centered on a **single character (`ControlMode::Possessed`)** in a living natural & social world—surviving, hunting downwind, trading or working for wages inside a foreign settlement, or gathering a loyal band—and smoothly zoom out (`seamless_third_person_and_rts_zoom`: 3rd-person WASD follow + optional 1st-person toggle ↔ strategic `OrbitFocus` / `PlanetaryZoom`) to command squads (`ControlMode::DirectSquad`, bounded by **Influence / Command Bandwidth** expandable via renown, lieutenants, and signal structures) and automate full settlements & empires (`ControlMode::Autonomous`). When zooming out to strategic view, the protagonist seamlessly transitions to a smart self-preserving leader stance rather than freezing idle.

### Core Loop
`Lone Protagonist (Direct Control) → Survive Nature (Flora/Fauna, Water, Weather, Needs) & Interact with Foreign/Free Units (Trade, Work, Rescue, Recruit) → Claim Homestead & Place Blueprints → Haul Physical ItemStacks, Craft Tools/Carts & Preserve Food → Grow Coin/Wage Market Economy, Fortify & Assimilate Neighbors → Scale Across Biomes & Hemispheres to Empire`

- **Configurable Ambition & Win Conditions:**
  1. **Target Goal / Prosperity:** Reach preset population, wealth, structure, or assimilated-settlement thresholds.
  2. **Regicide / Protagonist Survival:** Defeat rival leaders (with configurable protagonist succession vs. permadeath).
  3. **Dominion / Annihilation:** Pacify, vassalize, or eliminate opposing factions.

### Unified `EntityArchetype` (1 `SentientUnit` + Loadouts, Structures, Flora & Fauna)
Instead of rigid character classes, sentient actors share **one `SentientUnit` archetype** (`Human` / `Colonist-Frame`) differentiated by equipped tools/weapons/carts, skills, faction, `ControlMode`, and social state, alongside stationary structures, flora, and trophic fauna composed from optional capability blocks:

| Capability Block | Stationary Structure / Flora Example | Mobile Sentient / Fauna Example |
|---|---|---|
| **`BuildSpec`** | Ingredients, build power, footprint, slope/`FlattenPad` & grid-snap rules | Spawning/recruitment source or animal maturation |
| **`MobilitySpec`** | `None` (stationary; analytical wind-sway in presentation for trees/crops) | Land/water speed, acceleration, turn rate, collision radius, mass |
| **`StorageSpec`** | Owned stockpile / chest / market stall / input-output buffers, lootable flag | Personal carry slots (`ItemStack`s incl. coins), equipped tool/weapon/cart slots |
| **`ProductionSpec`** | Recipes (smelting, baking, preserving, toolmaking), wage/market offers, diurnal/wind/water curves | Gather/hunt/fish rate (multiplied by equipped tools), build/repair/farm power |
| **`NeedsSpec`** | Structural decay/maintenance & fuel consumption | `Hunger`, `Hydration`, `Warmth/Exposure`, `Rest/Stamina` |
| **`EcologySpec`** | Canopy moisture retention, seasonal fruit/wood regrowth, soil fertility | Trophic diet (grazer/predator/omnivore/aquatic), herd/pack cohesion, downwind scent & sound sensitivity |
| **`SocialSpec`** | Property `Owner` (`EntityId`/`FactionId`), access/tax permissions | `Loyalty`, `Trust`, `Fear`, `EconomicSatisfaction`, wage expectation, morale-break `Surrendered` state |
| **`CombatSpec`** | Turret/garrison slots, structural integrity (HP), armor | Melee/ranged ballistic weapon, HP/wounds, armor, interception |
| **`EmitterSpec`** | Campfire heat+light, bell/radar, pollution/scent aura | Torchlight, footsteps/combat noise, body scent carried along sector `wind_vec` |
| **`BehaviorSpec`** | Auto-request haulers, recipe/market priority, auto-fire | Utility-AI weights across needs, waged jobs, trade, stealth/flee, patrol, raid |

---

## 3. Minimal 14-Archetype Vertical Slice & Dual-Theme Mapping

Every core mechanic (ecological survival, supply chains, tool/cart multipliers, needs, coin markets, foreign-town life, assimilation, and combat) is exercised by **14 canonical roles** with zero hardcoded setting assumptions:

| Canonical Role | Medieval Frontier Pack | Futuristic Colony Pack | Core Mechanics Exercised |
|---|---|---|---|
| **1. Sentient Actor** | `Human` (Protagonist, Villager, Merchant, Outlaw, Guard) | `Colonist / Autonomous Frame` (Modular Tool/Weapon Mounts) | Possession + RTS AI, needs, tools/carts, coin pouch, wages, loyalty, surrender, recruitment |
| **2–5. Flora & Deposits (4)** | `Timber Tree`, `Berry/Herb Bush`, `Stone/Iron Outcrop`, `Farm Plot` | `Silica-Wood Flora`, `Xeno-Pod Shrub`, `Raw Ore Outcrop`, `Hydro-Plot` | Wind sway, canopy ecology, finite vs. seasonal/moisture regrowth |
| **6–8. Trophic Fauna (3)** | `Deer` (herd prey), `Wolf` (pack predator; `Bear` variant), `River Fish` | `Grazer Strider`, `Pack Stalker` (`Apex Maw` variant), `Shoal Swimmer` | Scent/wind hunting, grazing, night/winter pack raids, fire/repulsor deterrence, water habitat |
| **9. Hearth / Emitter** | `Campfire / Hearth` | `Thermal Beacon / Ration Synth` | Heat + light `EmitterSpec`, ration cooking/preservation, predator deterrence |
| **10. Storage** | `Stockpile Yard / Chest` | `Logistics Pad / Lockbox` | Owned physical `ItemStack` storage, haul reservations, raid loot |
| **11. Shelter** | `Lean-To / Cottage` | `Hab Shelter / Pod` | Roofed rest, cold/rain protection, personal chest |
| **12. Workshop** | `Workbench / Smithy` | `Fabricator Bay` | Multi-step crafting of tools (gather mult), bows/rifles, handcarts/rovers |
| **13. Market & Labor** | `Market Stall / Job Board` | `Exchange Terminal / Contract Hub` | Supply/demand coin bid-ask prices, wage contracts, foreign-faction trade & employment |
| **14. Fortification** | `Palisade / Watchpost` | `Barrier Wall / Sentry Pylon` | Chokepoints, flow-field blocking, elevated ballistic sight/range |

---

## 4. Representation, Selection & Command UX Principles

- **Multi-Scale Visuals:** Close-up surface views render segmented voxel bone volumes (`research/DEFORMABLE_SVO_ENTITIES.md`) showing held tools, carried backpacks/carts, and diegetic building cues (chimney smoke, lit windows, stacked yard goods), plus volumetric fog, rain, wind-bent grass/trees, water physics, and sun/water caustics (`P4`–`P5`), transitioning cleanly to `ProjectedOverlayLayer` tactical banners at strategic altitudes.
- **True 3D Selection & Context Inspector:** Cursor picking raycasts entity bounds and layered terrain/water surfaces (never a flat dummy plane), supporting single-click (units, structures, flora, fauna, deposits), marquee box-select, `Double-Click` same-role, `Tab` subgroup cycling, a persistent **Protagonist + Retinue Bar**, and a rich **Context Inspector** (vitals/needs, loyalty/wage, active task, inventory/equipment, recipe buffers, local solar/wind/moisture multipliers).
- **Contextual Orders & Blueprints:** Smart RMB cursor (move, gather, hunt, build, talk/trade/recruit, haul) + hold-RMB radial disambiguation (*Capture vs. Kill*, *Buy vs. Steal*); categorized Build Drawer (`B`) with yaw rotation (`R`), Free vs. Grid-Snap (`G`), slope/fertility/water suitability tinting, auto-`FlattenPad` site prep, and `Shift+Click` wall/road chaining.

---

## 5. The 10 Canonical Test Scenarios

Each scenario runs both as an automated deterministic L1 test in `crates/sim-core` and as a loadable preset in `apps/level-editor`:

1. **`01_bootstrap_loop`** (`P1`): 1 protagonist + modest supplies near trees/berries/stone → direct-control gather & campfire/workbench build → zoom out, craft axe/handcart, place stockpile & shelter blueprints, and verify autonomous hauling & construction.
2. **`02_depletion_and_farming`** (`P1`): Finite iron/stone outcrop alongside replenishable timber trees and moisture-fed farm plots across multiple day/night & year cycles → verify permanent mineral exhaustion vs. seasonal regrowth.
3. **`03_logistics_and_reachability`** (`P4`): Settlement separated from food/water by terrain, river ford, and palisade walls → verify 2-level flow-field reachability & shallow-water canal/crater cost updates and editor contour overlay.
4. **`04_ballistics_and_knockback`** (`P3`): (a) Projectile vs. fast lateral mover (miss/lead), (b) point-defense mid-flight interception, (c) explosion inside a cluster verifying radial knockback impulse, damage, and `TerrainEditOp` crater carving.
5. **`05_raid_and_loot`** (`P3`): Opposing factions; attackers breach storage and carriers → physical items & coins spill/expose → attacker haulers loot items back to their own stockpile.
6. **`06_win_conditions`** (`P3`): Deterministic sub-scenarios for prosperity/goal victory, rival leader defeat/surrender, and full faction pacification/annihilation.
7. **`07_day_night_fields`** (`P4`): Light, heat, sound, and wind-scent fields across a 24h weather cycle → verify distance decay, night/cold penalty mitigation inside hearth radius, downwind wildlife detection, and editor heatmap visualization.
8. **`08_scale_open_world`** (`P7`): Planetary / open-world scenario with growing settlements and wildlife ecosystems (`1k → 100k → 1M+` equivalent entities across Tier 0/1/2) verifying camera-independent deterministic state hashes, lossless promotion/demotion, visual rehydration, and GPU TLAS/BrickPool budgets.
9. **`09_planetary_orbital_impact`** (`P6`): Earth-scale `CubeSpherePlanet` with active settlements on opposite hemispheres (opposite local day/night & seasons) → surface battle with local craters → zoom to orbit and drop a giant asteroid (`CraterImpact`) → zoom to the opposite hemisphere and verify remaining units, unaffected local economy, and bit-identical replay hash.
10. **`10_frontier_valley_ecology_and_assimilation`** (`P2`): 5-act Frontier Valley vertical slice: lone protagonist survives Night 1 by campfire, hunts deer downwind, trades pelts for coins & recruits a hungry drifter at a neutral hamlet's market stall, captures & persuades a surrendered outlaw, and deters a winter wolf pack around the growing homestead.
