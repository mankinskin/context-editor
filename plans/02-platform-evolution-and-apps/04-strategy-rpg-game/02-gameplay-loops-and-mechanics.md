# 4.2 — Core Gameplay Loops & Mechanics Specification

> Parent: [Phase 4 Index](./README.md) · [Plan 02 Index](../README.md)

---

## 1. Nested Gameplay Loops (Micro → Galactic)

### Loop 1: Personal Survival & Tactical Combat (Minutes)
`Explore (View-Shadow Fog of War) → Scavenge / Mine / Hunt → Fight with Physical Projectiles & Destructible Cover → Loot / Craft Gear & Meds → Level Skills / Upgrade Character`
- Playable in **First-Person 3D** or **Top-Down Birds-Eye 3D** with Teleglitch-style view-shadow line-of-sight occlusion.
- Terrain destruction matters tactically: blow holes in walls to flank, dig trenches for cover, collapse bridges.

### Loop 2: Squad & Outpost Establishment (10s of Minutes)
`Claim Resource Site → Place Building Blueprints → Recruit / Reproduce / Build First Workers & Guards → Establish Local Stockpiles & Basic Supply Chains (Food, Fuel, Wood/Ore) → Defend Against Wildlife / Outlaws`
- Smoothly zoom out to **Tactical RTS Mode** to issue queued/spread commands, assign construction jobs, and set workplace priorities.
- Jump back into **Personal Mode** (as your commander or *any* possessed faction unit) at any instant.

### Loop 3: Industrialization, Colony Economy & Faction Diplomacy (Hours)
`Automate Extraction & Multi-Tier Production Chains → Balance Local Stocks, Transport Routes & Citizen Satisfaction → Research Tech Tiers (T1 → T2 → T3) → Trade or Wage Combined-Arms War with Rival Factions → Manage Ecosystem & Pollution Backlash`
- Every facility has real physical input/output buffers; logistics workers, carts, belts, or drones move goods across voxel terrain.
- Citizens have individual health, hunger, shelter, morale, skills, and biological reproduction/lifecycles.

### Loop 4: Interplanetary Expansion (Late Game)
`Build Orbital Shipyard & Spacecraft Blueprint → Launch to New Seed-Generated Planet → Scout Unique Ecosystem & Rare Resources → Establish Off-World Colony → Link Interplanetary Trade & Fleet Logistics`

---

## 2. Core Mechanics Specifications

### A. Seamless Camera & Control Modes
| Mode | Perspective | Input | Active Visuals |
|---|---|---|---|
| **Personal FPS** | First-person 3D | WASD + mouse aim + hotbar/inventory | Full 3D voxel world, physical weapon aim, diegetic HUD |
| **Personal Top-Down** | Angled birds-eye 3D | WASD + cursor aim | **View-shadow raycast fog of war** obscuring areas behind walls/cliffs |
| **Tactical / Strategic RTS** | Free-fly → high-altitude strategic zoom | Pan/rotate/zoom, box-select, right-click move/attack/queue/spread | Tactical unit icons at high zoom, ballistic arcs, supply-chain flow arrows, territory overlays |

### B. Physical Combat & Projectile Simulation
- True 3D ballistic trajectories (gravity, velocity, drag, penetration, splash radius) intersecting the mutable `VoxelWorld` SVO and entity colliders.
- High ground, cliffs, bunkers, and cratered terrain directly affect line-of-sight and firing arcs (SupCom FA).
- Damage model supports character health, status effects (bleeding, fatigue, radiation, morale), armor, and voxel terrain deformation on impact.

### C. Local-Stock & Flow Economy
- **No magic global inventory for physical goods:** Every unit, storage yard, factory, and settlement holds a typed local stock buffer.
- **Flow Telemetry (SupCom style):** The UI aggregates local production/consumption rates into clear net flow graphs (`+12.4/s ore`, `-8.0/s power`, bottleneck alerts) via `ui-shell`.
- **Degradation & Maintenance:** Tools, weapons, furniture, and facilities wear down over time and require repair/replacement (Songs of Syx / Anno).

### D. Individual Agents, Ecology & Multi-Species Simulation
- **Unified Actor Model:** Player character, citizens, soldiers, rival faction NPCs, outlaws, and wildlife share a common component model (species, stats, skills, inventory, needs, AI state, faction).
- **Biological Reproduction & Growth:** Both populations and ecosystems (plants, herbivores, predators) reproduce when resources/habitat allow and decline under over-harvesting or pollution.
- **Deterministic AI:** Command-queue execution + utility/priority job scheduler so large armies and colonies behave predictably and support replay/multiplayer.

### E. Blueprints & Destructible Voxel Worlds
- Buildings, walls, turrets, vehicles, and spaceships are authored as `.svo` **Asset Blueprints** (shared with `apps/level-editor`) that workers construct voxel-by-voxel or block-by-block in-world.
- Worlds are procedurally generated from deterministic 64-bit seeds into chunked/paged SVO/SVDAG structures with biomes, caves, ore veins, and native ecosystems.
