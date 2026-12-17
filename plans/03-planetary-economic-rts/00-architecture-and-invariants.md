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
   - **Target Scale:** Earth-sized planets (`R ≈ 6,371 km`, diameter `~12,742 km`, configurable down to bounded river-valley skirmish maps) with configurable surface voxel scale (`0.5m` default in `P0`, supporting `0.25m–0.5m` surface detail).
   - **Topology, Acyclic Crate DAG & Precision (`Option A2`):** Zero-Bevy leaf crate `crates/world-geo` owns `fixed_math`, `WorldPos` (`i64`, `1 unit = 1/1024 m ≈ 0.98 mm`), `WorldVel`, `Bam16`, `SurfaceTopology` (`FlatPlane` & 6-face pole-free `CubeSpherePlanet`), `SurfaceFrame`, `SurfaceSample` (including `water_table_depth_q8` & `soil_depth_q8`), `SubstrateKind`, `SectorId`, `SectorWeather`, `ProceduralGeology`, and `TerrainEditOp` / `TerrainEditLog`. Both `crates/voxel-svo` and `crates/sim-core` depend directly on `crates/world-geo` (re-exported by `sim-core`), keeping the workspace Cargo DAG strictly acyclic from `P0` through `P6` `BrickPool`. GPU shaders always operate in camera-relative floating-origin `f32` space near `(0, 0, 0)`.
   - **Layered Multi-Scale Geology, Watershed Hydrology & Destruction (`Base + Water + TerrainEditOp + Fine Deltas`):** Never materialize the whole planet at leaf voxel resolution. Authoritative terrain is evaluated lazily in pure fixed-point math inside `crates/world-geo` (`ProceduralGeology` + `TerrainEditLog`, consumed identically by headless `sim-core` L1 tests and `crates/voxel-svo`'s `RegionPager` so `f32` terrain noise never causes Native vs. WASM drift) via altitude-aware `SurfaceSample` queries as:
     1. **Base Procedural Planet & Watersheds** (deterministic integer lattice noise from seed: tectonic elevation, temperature, wind/rain-shadow moisture, **sloped upland river channels + basin/sea-level `water_surface_y` & `water_flow_dir_bam`**, soil fertility, crustal mineral strata/veins, and emergent biomes), plus
     2. **Compact Spatial `TerrainEditOp` Log** (parametric SDF/CSG primitives such as `CraterImpact`, `SphereCarve`, `TunnelSegment`, `FlattenPad` indexed in a spatial BVH—so an orbital asteroid or dug canal appends one compact op and immediately updates coarse orbital bricks, zoomed-in `0.25m` surface bricks, and water basins without touching `10¹²` leaf voxels), plus
     3. **Fine Sparse Delta Bricks & Surface Wear** (`8³` bricks for fine voxel edits deduplicated via HashDAG inside a fixed-VRAM `64–96 MB` LRU `BrickPool` in `P6`, plus per-cell `trample_wear_q8` tracking emergent compacted footpaths/roads).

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

## 2. Protagonist-to-Empire Loop, Living Ecology, Real Economy & Unified Entity Model

### Seamless Scale of Play (`ControlMode` Spectrum, Marquee vs. Influence Cap & Zoom-Out Stance)
Players begin centered on a **single character (`ControlMode::Possessed`)** in a living natural & social world—surviving, hunting downwind, bartering or working under contract inside a foreign settlement, or gathering a loyal band—and smoothly zoom out (`seamless_third_person_and_rts_zoom`: cursor-aimed 3rd-person WASD follow + `V` 1st-person toggle ↔ strategic `OrbitFocus` / `PlanetaryZoom`) to command squads (`ControlMode::DirectSquad`, bounded by **Influence / Command Bandwidth** expandable via renown, lieutenants, and signal structures) and automate full settlements & empires (`ControlMode::Autonomous`). Box-selecting autonomous citizens selects all of them for grouped Role Roster inspection and autonomous stance assignment; `DirectSquad` Influence Bandwidth slots (e.g., `Retinue: 3/5`) are consumed **only** when issuing a direct tactical unit order (with 1-click *Release to Autonomous*).

When zooming out from `Possessed` to strategic view, the protagonist seamlessly transitions to a configurable **Avatar Autonomous Stance** (`AvatarStance::SelfCareAndLocalLead` by default—eating, warming by the hearth, fulfilling active local tasks, and defending nearby allies; or *Hold & Guard* / *Follow Active Order*) rather than freezing idle or starving.

### Grounded Frontier Survival Pacing & Non-Permadeath Consequences
- **Emergent Survival, Not 5-Minute Starvation Micro:** Citizens carry ~2-day food/water buffers where diet variety (`NutritionVariety`), dry roofed shelter, and warm hearths grant strong `+work / +morale / +loyalty` bonuses rather than punishing micro-death loops.
- **Knockout / Capture / Ransom / Debt-Labor Loops:** Protagonist defeat or `CreditTab` default triggers **knockout / capture / ransom / debt-labor** loops (configurable per scenario) rather than instant permadeath.

### Natural Biosphere & Volumetric Environment Model
- **Watersheds, Substrate & Flora Succession:** Sloped upland streams flow into lowland rivers and lakes (`water_surface_y` + `water_flow_dir_bam`). `soil_fertility_q8 × moisture_q8` drives procedural grass cover (grazed by herbivores, regrown in spring rains, and compacted via `trample_wear_q8` into emergent dirt desire-paths where unit/cart traffic concentrates). Trees progress `Sapling → Mature → Fruiting/Mast → Felled Stump` and buffer canopy moisture; clear-cutting dries local soil and displaces forest wildlife.
- **Trophic Fauna Guilds:**
  - *Ambient Sector Swarms (field density, zero SoA bloat):* **Pollinator Insects** (boost nearby berry/crop yield in spring/summer), **Dusk Fireflies/Midges** over warm water, and **Carrion Flies** over spoiling ground meat.
  - *Aquatic:* **River/Coastal Fish** shoals inhabiting connected `water_surface_y > ground_y` cells.
  - *Herbivores & Predators:* **Deer** herds grazing meadows and fleeing downwind scent/noise; **Wolf** packs hunting cohesively and probing unlit camps during winter scarcity (deterred by `Campfire` heat/light); solitary territorial **Bears** foraging berries and river fish around dens.
- **Physical Wind, Water & Volumetrics (`P0` Hooks → `P4` `VolumetricAndWaterPass`):** Sector `wind_vec` advects smoke and body scent (analytic wind-cone queries in `P2`, upgraded seamlessly to pooled `64×64` spatial field tiles in `P4`), drives wind power, drifts light projectiles/rain, and bends TLAS trees/shrubs analytically via height ray-bending (`VOLUME_FLAG_ENABLE_RAY_BEND`). Grass/groundcover is shaded analytically inside `SvoRayMarch` (`soil_fertility_q8` / `moisture_q8` / `trample_wear_q8`), reserving TLAS slots (`16k–65k`) for trees, shrubs, fauna, units, and structures (`INST_FLAG_GHOST` / `INST_FLAG_HIGHLIGHT`). Water surface/absorption, underwater caustics, valley fog, sun-shaft god-rays, rain, and GPU-billboarded insect swarms run in a dedicated **`VolumetricAndWaterPass`** in `P4` (staying strictly within WebGPU's 8 storage-buffer/stage & `16 KB` workgroup limits via `16×16`+halo sub-tiling).

### Real-World Supply Chains & Unified Day-1 Contract Economy
Every resource, tool, ration, and coin exists strictly as a conserved physical `ItemStack` inside deposits, `GroundPile` drops, unit carry/equipment slots, or owned structure buffers:
1. **Bare-Hand Bootstrap & Four Production Chains:**
   - *No-Soft-Lock Bootstrap:* Any empty-handed `SentientUnit` can forage `Berries`, `Branches/Fiber`, `Loose Stone`, and river water, and **Hand-Craft (`0`-tech)** a `Crude Flint Tool`, `Torch`, or `Campfire`.
   - *Subsistence & Spoilage:* Raw meat/fish/berries spoil quickly (attracting predators/flies) unless cooked/smoked/salted with `Fuel` at a `Hearth` into long-lasting **Preserved Rations / Bread** for winter, caravans, and armies.
   - *Forestry, Masonry & Construction:* `Standing Timber → Logs → Planks / Firewood` + `Quarried Stone / Clay` → roofed `Shelters`, `Workshops`, `Stockpiles`, `Palisades`, `Bridges`.
   - *Hides, Fiber & Exposure Gear:* `Pelts / Plant Fiber → Leather / Cloth → Warm Clothing & Backpacks` (mitigating cold/wet `Warmth` drain and expanding carry capacity).
   - *Metallurgy & Capital Multipliers:* `Ore + Charcoal → Ingots → Workbench/Smithy → Tools (2.5×–4× gather/build rate with durability wear and 25%-cost repair), Handcarts / Mobile Depots (4× haul load, +35% speed on compacted paths/roads, mobile Retainer provisioning anchor), & Arms/Armor`.
2. **Property Ownership (`OwnerId`), `LockSpec`, `PropertyDeed` & Witnessed Crime:** Wild flora/game is unowned (`Owner::Wild`) outside claimed charters; structures, chests, and stockpiles carry an explicit `Owner` (`FactionId`, settlement, or `SimEntityId`), optional `LockSpec` (breach sound + missing-stock suspicion), and purchasable foreign `PropertyDeed`s with town tax. Taking foreign-owned goods without a contract is **Theft/Poaching**, raising hostility/bounty only when **witnessed** via sight/sound or missing-stock discovery.
3. **Unified Day-1 `ContractLedger` (Explicit & Implicit/Derived Contracts):**
   - From tick 0, all economic coordination—from a 2-person forest camp to a million-citizen empire—uses **one physical contract primitive** rather than separate ad-hoc modes:
     - *Implicit Retainer / Provisioning Contract:* Recruiting a follower establishes an ongoing bilateral pact (*Labor/Defense ↔ access to Leader's Food, Water, Fire & Shelter + optional Stipend*, anchored to a camp or `#12 Handcart / Mobile Depot`, with a `24h` retainer arrears grace window before `EconomicSatisfaction` and `Loyalty` decay).
     - *Direct Barter Swap & `CreditTab` Fallback:* Physical `ItemStack ↔ ItemStack` trade (`Pelts ↔ Iron Axe`, `Firewood ↔ Smoked Fish`) and `CreditTab` / Barter wage fallback whenever coins are scarce (defaulting triggers ransom / debt-labor rather than instant game-over).
     - *Explicit Coin / Commodity Contracts:* `BuyOrder`, `SellOrder` (with local bid/ask prices floating from `SectorSummary` stock scarcity), `WageShift`, `Bounty`, foreign `PropertyDeed` purchase + town tax, and **Hospitality / Lease** (`1 Coin` overnight `Shelter` bed & meal in a foreign town, or workshop bench lease).
     - *Derived Sub-Contracts:* Placing a `Blueprint` or setting a `Workshop` quota automatically derives haul/build/supply sub-tasks fulfilled either by retained followers or by independent local workers for posted piecework pay—preserving a closed monetary loop (coins enter only via precious-ore minting or external trade). Settlement governance tracks **Legitimacy / Consent**.

### Social Sentiment, Foreign-Faction Life & Assimilation
- **Decoupled Diplomacy vs. Personal Sentiment:** Faction stance (`Allied | TradePartner | Neutral | Wary | Hostile`) is separate from per-unit `Loyalty` (to current faction), `Trust` & `Respect/Renown` (toward player), `Fear`, and `EconomicSatisfaction`.
- **Four Playable Assimilation Paths:** (1) *Voluntary Contract Recruitment* (hungry drifters or underpaid foreign workers), (2) *Wild Rescue / Aid Gratitude*, (3) *Morale-Break `Surrendered` Capture → Supervised Care/Labor → Persuasion*, and (4) *Settlement Patronage / Vassalage / Conquest* keeping civilian populations intact.
- **Configurable Ambition & Win Conditions:**
  1. **Target Goal / Prosperity:** Reach preset population, wealth, structure, or assimilated-settlement thresholds.
  2. **Regicide / Protagonist Survival:** Defeat rival leaders (with configurable protagonist succession vs. permadeath).
  3. **Dominion / Annihilation:** Pacify, vassalize, or eliminate opposing factions.

### Unified `EntityArchetype` (1 `SentientUnit` + Loadouts, Structures, Flora, Fauna & `GroundPile`)
Instead of rigid character classes, sentient actors share **one `SentientUnit` archetype** (`Human` / `Colonist-Frame`) differentiated by equipped tools/weapons/carts, skills, faction, `ControlMode`, and active contracts, alongside stationary structures, flora, trophic fauna, and transient physical **`GroundPile` / Dropped Loot** containers composed from optional capability blocks:

| Capability Block | Stationary Structure / Flora Example | Mobile Sentient / Fauna Example |
|---|---|---|
| **`BuildSpec`** | Ingredients, build power, footprint, slope/`FlattenPad` & grid-snap rules | Spawning/recruitment source or animal maturation |
| **`MobilitySpec`** | `None` (stationary; analytical wind-sway in presentation for trees/crops) | Land/water speed, path-wear bonus, turn rate, collision radius, mass |
| **`StorageSpec`** | Owned stockpile / chest / market stall / `GroundPile`, lootable flag | Personal carry slots (`ItemStack`s incl. coins), equipped tool/weapon/cart slots |
| **`ProductionSpec`** | Recipes, `ContractLedger` offers (barter/coin buy-sell, wages, bed lease), diurnal/wind/water curves | Bare-hand craft, gather/hunt/fish rate (multiplied by tools), build/repair/farm power |
| **`NeedsSpec`** | Structural decay/maintenance, food spoilage & fuel consumption | `Hunger`, `Hydration`, `Warmth/Exposure`, `Rest/Stamina`, `Wounds` |
| **`EcologySpec`** | Canopy moisture retention, seasonal fruit/wood regrowth, soil fertility | Trophic diet (grazer/predator/omnivore/aquatic), herd/pack cohesion, downwind scent & sound sensitivity |
| **`SocialSpec`** | Property `OwnerId`, access/lease/tax permissions | `Loyalty`, `Trust`, `Respect`, `Fear`, `EconomicSatisfaction`, active `ContractId`, `Surrendered` state |
| **`CombatSpec`** | Turret/garrison slots, structural integrity (HP), armor | Melee/ranged ballistic weapon, HP, armor, lethal vs. subdue stance, interception |
| **`EmitterSpec`** | Campfire heat+light, bell/radar, carrion/scent aura | Torchlight, footsteps/combat noise, body scent carried along sector `wind_vec` |
| **`BehaviorSpec`** | Auto-derive haul/build sub-contracts, recipe/market priority, auto-fire | Utility-AI weights across needs, contracts/wages, trade, stealth/flee, patrol, raid |

---

## 3. Minimal 16-Archetype Vertical Slice & Paper-Playthrough Validation

Every core mechanic (ecological survival, 4 supply chains, aquifer wells, mobile provisioning handcarts, tool/cart multipliers, needs, Day-1 implicit/explicit contracts, foreign-town life, assimilation, and combat) is exercised by **16 canonical roles** (+ system-level `GroundPile` drops, carcass dragging, and terrain `trample_wear_q8` desire-paths) with zero hardcoded setting assumptions. Full **Livestock Pens / Breeding** is explicitly deferred to post-`P5`:

| Canonical Role | Medieval Frontier Pack | Futuristic Colony Pack | Core Mechanics Exercised |
|---|---|---|---|
| **1. Sentient Actor** | `Human` (Protagonist, Villager, Merchant, Outlaw, Guard) | `Colonist / Autonomous Frame` (Modular Tool/Weapon Mounts) | Possession + RTS AI, bare-hand craft, needs (`NutritionVariety`), tools/carts, coin pouch, contracts, loyalty, surrender, knockout/ransom |
| **2–5. Flora & Deposits (4)** | `Timber Tree`, `Berry/Herb Bush`, `Stone/Iron Outcrop`, `Farm Plot` | `Silica-Wood Flora`, `Xeno-Pod Shrub`, `Raw Ore Outcrop`, `Hydro-Plot` | Wind sway (`VOLUME_FLAG_ENABLE_RAY_BEND`), canopy ecology, finite veins vs. seasonal/moisture/pollinator regrowth |
| **6–8. Trophic Fauna (3)** | `Deer` (herd prey), `Wolf` (pack predator; `Bear` variant), `River Fish` | `Grazer Strider`, `Pack Stalker` (`Apex Maw` variant), `Shoal Swimmer` | Scent/wind hunting, carcass dragging, grass grazing, winter pack raids, fire deterrence, river habitat |
| **9. Well / Aquifer Tap** | `Stone Well / Spring Tap` | `Aquifer Extractor / Condenser` | Taps `SurfaceSample::water_table_depth_q8` for inland hydration & irrigation away from rivers |
| **10. Hearth / Emitter** | `Campfire / Hearth` | `Thermal Beacon / Ration Synth` | Heat + light `EmitterSpec`, meat/fish smoking & ration cooking (`NutritionVariety`), predator deterrence |
| **11. Storage** | `Stockpile Yard / Chest` | `Logistics Pad / Lockbox` | Owned physical `ItemStack` storage, `LockSpec` + breach sound + missing-stock suspicion, implicit retainer provisioning, raid loot |
| **12. Handcart / Mobile Depot** | `Handcart / Pack Wagon` | `Utility Rover / Mobile Pod` | 4× haul load, `+35%` speed on compacted desire-paths/roads, mobile `Retainer` provisioning anchor |
| **13. Shelter & Lodging** | `Lean-To / Cottage` (*optional Inn Bed Lease / `PropertyDeed`*) | `Hab Shelter / Pod` (*optional Berth Lease / `PropertyDeed`*) | Dry roofed rest (`+work/+morale`), cold/rain protection, personal chest, foreign-town paid overnight lodging & deeds |
| **14. Workshop** | `Workbench / Smithy` | `Fabricator Bay` | Multi-step crafting & `25%`-cost repair of tools (gather mult), bows/rifles, warm clothes, handcarts/rovers |
| **15. Market & Contracts** | `Market Stall / Job Board` | `Exchange Terminal / Contract Hub` | Barter, `CreditTab` fallback, coin bid-ask orders, wage/bounty contracts, town tax & settlement `Legitimacy / Consent` |
| **16. Fortification** | `Palisade / Watchpost` | `Barrier Wall / Sentry Pylon` | Chokepoints, flow-field blocking, elevated ballistic sight/range |

### End-to-End Paper-Playthrough Stress Test (Design Invariant Check)
1. **Act I — Lone Castaway/Pioneer (`Possessed`, 0 Coins, 0 Tools):** Spawns beside an upland stream; drinks river water, bare-hand gathers branches + flint stone, hand-crafts a `Crude Hatchet` and `Campfire`, stalks a `Deer` **from downwind** (`wind_vec`), roasts/smokes meat into `Rations` before carrion flies/wolves scavenge the `GroundPile`, and crafts a pelt cloak for Night 1 warmth. *(Verifies: upland river water, bare-hand bootstrap, scent/wind hunting, spoilage & hearth deterrence.)*
2. **Act II — Foreign Hamlet Life (Barter, Wage Contract & Lodging):** Walks downriver to neutral hamlet *Oakhaven*. Foreign chests are `Owner::Oakhaven` (stealing witnessed = hostility), so the protagonist barters `Pelts` at the `Market Stall` for `Coins` + an `Iron Axe`, takes a posted woodcutting `WageShift` contract, and spends `1 Coin` on an overnight `Cottage` bed lease. *(Verifies: `OwnerId`, Day-1 barter + coin contracts, foreign-town residency.)*
3. **Act III — Gathering a Retinue & Founding a Homestead:** Recruits a hungry drifter via an **implicit Retainer Provisioning Contract** and hires an underpaid town worker via a coin stipend; intervenes in a road ambush, switches engagement stance in the **Selection-Dependent Command Drawer** to *Subdue/Capture*, binds a morale-broken `Surrendered` outlaw, and persuades them through food/shelter care. Claims a valley bend and places `Stockpile`, `Cottage`, and `Workbench` blueprints—automatically deriving haul/build sub-contracts as repeated foot/handcart trips wear a faster dirt path (`trample_wear_q8`). *(Verifies: 4 assimilation paths, Selection-Dependent Drawer, implicit/derived contracts, desire-paths.)*
4. **Act IV — Strategic Scaling (`DirectSquad` + `Autonomous`):** Scrolls out smoothly to `OrbitFocus`; protagonist shifts to *Self-Care & Local Lead* stance while the player selects 4 militia (`DirectSquad` within Influence cap) with `LMB`, orbits with `MMB`, and issues `RMB` patrol/defense orders against a winter wolf pack while autonomous townsfolk clear market contracts. *(Verifies: camera/control handoff, Influence cap, autonomous steady-state.)*

---

## 4. Representation, Selection, Camera & Drawer UX Principles

- **Multi-Scale Visuals:** Close-up surface views render segmented voxel bone volumes (`research/DEFORMABLE_SVO_ENTITIES.md`) showing held tools, carried backpacks/carts, faction trim, and diegetic building cues (staked blueprint → framing → chimney smoke, lit windows, stacked yard goods), plus volumetric fog, rain, wind-bent grass/trees, water physics, and sun/water caustics (`P4`–`P5`), transitioning cleanly to `ProjectedOverlayLayer` tactical banners at strategic altitudes.
- **Unified Camera & Mouse Ergonomics Across Modes (`LMB` / `RMB` / `MMB` Invariant):**
  - **Possessed View (`ControlMode::Possessed`):** Camera smoothly follows the aimed cursor (`WASD` moves protagonist via `SimCommand::DirectInput`, `V` toggles 1st-person view); **`LMB` = Primary Action** (use equipped tool / primary attack / harvest); **`RMB` = Secondary Action** (aim / block / secondary tool or alt-interact); **Hold `MMB` = Free-Look Unlock** (decouples camera orbit from cursor aim to look around freely without turning the character).
  - **Strategic View (`OrbitFocus` / `PlanetaryZoom`):** **`LMB` = Selection / Deselection** (click entity, click empty terrain to clear, drag for `RTS_MARQUEE` box-select, `Double-Click` same role, `Tab` subgroup cycle, `Ctrl+A` = Select All); **`RMB` = Instant Contextual Order** (move, gather, hunt, build, trade/attack according to active command stance—never hijacked by camera drag and **zero hold-RMB radial menu**); **Hold `MMB` = Orbit Camera** (`WASD` or `Shift+MMB` pans focus target; scroll wheel zooms continuously back into `Possessed` follow when focused on protagonist). **`1–9`** remain reserved for RTS Control Groups; blueprints live in the **`B` Build Drawer** (`R` rotate, `G` snap).
- **True 3D Selection, Context Inspector & Selection-Dependent Drawers:**
  - Cursor picking raycasts 3D entity bounds and layered terrain/water surfaces (`PickTarget`, never a flat dummy plane), paired with a persistent **Protagonist + Retinue Bar** (showing Influence Bandwidth and 1-click return to `Possessed` view).
  - **Context Inspector:** Progressive disclosure of vitals/needs, loyalty & active `Contract` terms, current intent, inventory/equipment, structure recipe/market buffers, and local solar/wind/moisture multipliers.
  - **Selection-Dependent Command & Stance Drawer (HUD):** Dynamically reflects the current selection—exposing explicit command modes, engagement stances (*Lethal vs. Subdue/Capture*, *Trade/Hire vs. Raid/Steal*, *Selective Forage vs. Clear-Cut*, *Avatar Zoom-Out Stance*), contract/workplace assignment, and—when workers/protagonist are selected or `B` is toggled—the **Categorized Build Drawer** with yaw rotation (`R`), Free vs. Grid-Snap (`G`), terrain suitability tinting (slope/`FlattenPad` cost, soil fertility, river access, wind), and `Shift+Click` wall/road chaining.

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
