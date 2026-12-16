# Phase 2 (`P2`) — Physical Ballistics, Destructible Terrain, Looting & Win Conditions

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Planned**

---

## Objective

Introduce physically plausible real-time combat, **live surface terrain destruction via `TerrainEditOp`**, physical raid looting, and full match win conditions—so the game is a complete, winnable economic + military RTS vertical slice.

---

## Deliverables

### 1. `crates/sim-core`
- **Custom Lightweight Deterministic Ballistic & Impulse Integrator:**
  - Projectiles (arrows, cannonballs, artillery shells, missiles) simulate true velocity, gravity along local `-normal_up`, and drag per tick.
  - Continuous ray/sphere-sweep against layered `Base + TerrainEditOp` terrain occupancy and `SpatialHashGrid` entities.
  - Fast-moving targets can evade unled/slow projectiles; point-defense units/turrets (`CombatSpec`) can intercept incoming projectiles mid-flight.
- **Explosions & Surface Terrain Destruction:**
  - Explosions apply radial knockback impulse (scaled by distance and unit mass), entity/structural damage, and emit `TerrainEditOp::CraterImpact` / `SphereCarve` into `TerrainEditLog`—invalidating overlapping terrain regions and updating walkability immediately.
- **Military Behaviors & Physical Raid Looting:**
  - Attack-move, patrol, target priority, and structural demolition.
  - Destroying a carrier or storage structure spills/exposes its physical `ItemStack`s on the ground so raiding workers can haul looted resources back to their own stockpiles.
- **Configurable Win Conditions:**
  - Target Goal (unit/structure/resource threshold), Regicide (King/Command unit elimination), and Annihilation (all opposing entities destroyed).
- **Canonical Scenarios:** `04_ballistics_and_knockback`, `05_raid_and_loot`, and `06_win_conditions`.

### 2. `apps/econ-rts` & `apps/level-editor`
- **`apps/econ-rts`:** Combat unit commands (attack, attack-move, patrol), projectile/explosion visuals, match victory/defeat HUD state.
- **`apps/level-editor` (Live Sim Debugger):** `diagram-render` ballistic trajectory & mid-flight intercept arcs, explosion radial impulse vectors, live `TerrainEditOp` crater list/inspector, faction/ownership switcher, and victory-condition tracker/trigger controls.
