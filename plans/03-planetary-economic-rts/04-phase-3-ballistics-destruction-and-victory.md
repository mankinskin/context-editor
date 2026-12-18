# Phase 3 (`P3`) — Physical Ballistics, Destructible Terrain, Looting & Ambition/Victory Goals

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Introduce physically plausible real-time melee/ranged combat, **live surface terrain destruction via `TerrainEditOp`**, **player Dig & inventory-backed Place Block editing on a sparse 3D fine delta layer**, morale-break surrender & settlement conquest/assimilation, physical raid looting (items & coins), and configurable ambition/victory conditions—completing the tactical raid, defense, terraforming, and conquest loop on top of `P2`'s living economy.

---

## Deliverables

### 1. `crates/sim-core`
- **Custom Lightweight Deterministic Ballistic & Impulse Integrator:**
  - Projectiles (arrows, bolts, cannonballs, artillery shells, missiles) simulate true fixed-point velocity, gravity along local `-normal_up`, wind drift, and drag per tick.
  - Continuous ray/sphere-sweep against layered `Base + TerrainEditOp` terrain occupancy and `SpatialHashGrid` entities.
  - Fast-moving targets can evade unled/slow projectiles; point-defense units/turrets (`CombatSpec`) can intercept incoming projectiles mid-flight.
- **Explosions & Surface Terrain Destruction:**
  - Explosions apply radial knockback impulse (scaled by distance and unit mass), entity/structural damage, and emit `TerrainEditOp::CraterImpact` / `SphereCarve` into `TerrainEditLog`—invalidating overlapping terrain regions and updating walkability immediately.
- **Military Behaviors, Morale Surrender, Raid Looting & Settlement Conquest:**
  - Direct protagonist combat actions (`Possessed`), squad formations (`DirectSquad`), attack-move, patrol, target priority, and structural breach/demolition.
  - Morale shock & `Surrendered` state (connecting directly into `P2`'s prisoner persuasion/assimilation pipeline) + settlement vassalage/conquest keeping civilian populations intact (with post-conquest resentment vs. garrison/prosperity pacification).
  - Destroying or breaching a carrier, chest, or storage structure spills/exposes its physical `ItemStack`s (including coins) on the ground so raiding haulers can carry loot back to their own stockpiles.
- **Configurable Ambition & Win Conditions:**
  - Target Goal / Prosperity (population, wealth, structure, or assimilated-settlement threshold), Regicide / Leader Defeat (protagonist defeat defaults to **knockout / capture / ransom / debt-labor** loops rather than instant permadeath, with optional permadeath/succession toggle), and Dominion / Annihilation (respecting settlement `Legitimacy / Consent`).
- **Canonical Scenarios:** `04_ballistics_and_knockback`, `05_raid_and_loot`, and `06_win_conditions`.

### 2. Player Terrain Interaction: Dig & Place Block (`crates/world-geo`, `crates/sim-core`, `crates/voxel-svo`, `apps/econ-rts`, `apps/level-editor`)
- **Problem Anchor:** Today `ProceduralGeology::apply_edits` is heightmap-only (ignores material, extrudes vertical pillars, cannot represent tunnels or overhangs), `SimCommand::ApplyTerrainEdit` bypasses the mass ledger, every terrain edit re-streams entire `32×32` regions, `svo_origin.y = 4` leaves only `~2 m` of vertical dig headroom, and no Dig/PlaceBlock gameplay commands exist.
- **Sparse 3D Fine Voxel Delta Layer (`crates/world-geo`):**
  - Add a deterministic, chunked **sparse 3D fine voxel delta layer** (`Empty | Solid(material)`, hashed in `SimWorld::state_hash()`) evaluated over base geology and parametric `TerrainEditOp`s so player edits support true **tunnels and overhangs**.
  - Increase vertical dig headroom well beyond `svo_origin.y = 4` (`~2 m`) so basements, quarries, canals, and mine shafts work naturally.
- **`DigVoxel` / `PlaceVoxel` `SimCommand`s & Mass Conservation (`crates/sim-core`):**
  - Add deterministic `DigVoxel` and `PlaceVoxel`-style `SimCommand`s (recorded and hashed in `CommandLog`) supporting both `Possessed` direct tool use and `Strategic` worker contract orders queued through `ContractLedger`.
  - **Substrate Yields & Inventory Consumption:** Digging yields physical `ItemStack`s mapped by `SubstrateKind` (e.g., `Soil`, `Clay`, `Sand`, `RawStone`, `RawOre`) directly into the actor's inventory or a `#200 GroundPile`; placing a block consumes matching material from inventory/stockpile and enforces strict `SimWorld::verify_mass_conservation()` ledger accounting (closing the gameplay mass-ledger bypass on `ApplyTerrainEdit`).
  - Immediately invalidate overlapping walkability/support cells and 3D picking bounds whenever voxels are dug or placed.
- **Incremental Chunk Invalidation (`crates/voxel-svo`):**
  - Replace full `32×32` region re-streaming on terrain edits with **incremental chunk invalidation** so interactive digging, placement, and craters update locally without frame hitches.
- **UX & Live Debugger (`apps/econ-rts`, `apps/level-editor`):**
  - Expose Dig and Place Block actions in `Possessed` tool ergonomics and `Strategic` command/build drawers, plus a live dig/place fine-delta inspector in `apps/level-editor` and the `P2` embeddable editor overlay.
- **Acceptance Criteria:** Automated deterministic gate verifying `dig → place → cancel` preserves exact `verify_mass_conservation()` mass conservation, produces true 3D tunnel/overhang occupancy, and maintains bit-exact Native == Browser WASM `state_hash()` parity over a `1,000`-tick replay.

### 3. `apps/econ-rts` & `apps/level-editor`
- **`apps/econ-rts`:** Combat & raid commands in the **Selection-Dependent Command & Stance Drawer** (attack, attack-move, patrol, *Lethal vs. Subdue/Capture* engagement stance, *Raid/Loot* stance), Dig & Place Block tool/order controls, projectile/explosion visuals, morale/surrender badges, and match ambition/victory HUD state.
- **`apps/level-editor` (Live Sim Debugger):** `diagram-render` ballistic trajectory & mid-flight intercept arcs, explosion radial impulse vectors, live `TerrainEditOp` crater & sparse 3D dig/place delta inspector, faction/ownership switcher, and victory-condition tracker/trigger controls.
