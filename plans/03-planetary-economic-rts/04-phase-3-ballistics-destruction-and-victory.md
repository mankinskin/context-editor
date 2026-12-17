# Phase 3 (`P3`) — Physical Ballistics, Destructible Terrain, Looting & Ambition/Victory Goals

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Introduce physically plausible real-time melee/ranged combat, **live surface terrain destruction via `TerrainEditOp`**, morale-break surrender & settlement conquest/assimilation, physical raid looting (items & coins), and configurable ambition/victory conditions—completing the tactical raid, defense, and conquest loop on top of `P2`'s living economy.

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

### 2. `apps/econ-rts` & `apps/level-editor`
- **`apps/econ-rts`:** Combat & raid commands in the **Selection-Dependent Command & Stance Drawer** (attack, attack-move, patrol, *Lethal vs. Subdue/Capture* engagement stance, *Raid/Loot* stance), projectile/explosion visuals, morale/surrender badges, and match ambition/victory HUD state.
- **`apps/level-editor` (Live Sim Debugger):** `diagram-render` ballistic trajectory & mid-flight intercept arcs, explosion radial impulse vectors, live `TerrainEditOp` crater list/inspector, faction/ownership switcher, and victory-condition tracker/trigger controls.
