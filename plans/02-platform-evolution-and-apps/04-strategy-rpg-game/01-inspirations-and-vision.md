# 4.1 — Inspiration Classification & Refined Game Vision

> Parent: [Phase 4 Index](./README.md) · [Plan 02 Index](../README.md)

---

## 1. Classification of the 8 Inspiration Games

Each inspiration contributes specific mechanical pillars while leaving out elements we do *not* need:

| Game | Primary Pillar(s) We Adopt | Core Mechanics / Feel | What We Adapt or Defer |
|---|---|---|---|
| **Supreme Commander: Forged Alliance** | Strategic Zoom, Physical Ballistics, Flow Economy, Command UX | Seamless zoom from single unit to full theater; true 3D projectile arcs affected by voxel terrain; continuous rate-based resource flow & opportunity-cost balancing; command queuing, formations, and spreading; 3 clean tech tiers; commander-death stakes. | Replace global instant resource pool with Anno/Syx local physical stocks for material goods (keep flow-rate telemetry for energy/logistics). |
| **Anno 1503** | Local-Stock Settlement Economy, Production Chains, Peaceful Trade | Each settlement & facility holds its own physical inventory and requires transport/reach to restock; multi-step refinement chains; citizen desires & happiness driving productivity; multi-island (→ multi-biome/planet) specialization and faction trade. | Integrate seamlessly with combat/exploration rather than isolating military as a minor side system. |
| **Teleglitch** | View-Shadow Fog of War, Top-Down Tactical Tension, Roguelike Stakes, Lo-Fi Functional Aesthetic | Real-time line-of-sight shadow casting from character's eyes behind obstacles even in birds-eye view; tense exploration of derelict/hostile interiors; inventory/crafting survival; crisp lo-fi/pixel-art visual clarity; high-stakes roguelike runs & procedural replayability. | Allow seamless switching between top-down view-shadow, first-person, and strategic RTS camera. |
| **Songs of Syx** | Individual Agent Fidelity at Massive Scale, Indirect Logistics, Multi-Species Sociology | Every citizen/soldier is an individual agent with needs, skills, health, and morale; smooth micro-to-macro transition from 10 people to tens of thousands; indirect priority/workplace assignment; facility wear & maintenance; markets & regional diplomacy. | Use hierarchical LOD simulation (full physics/AI near camera, statistical/GPU-batched simulation at macro distance) to scale toward millions. |
| **Spore** | Continuous Scale Progression & Character/Asset Customization | Start as a single personal actor and continuously scale influence into a tribe/squad → settlement → planetary faction → space-faring empire; carry and customize your character, gear, buildings, and vehicles across all stages. | Avoid hard genre walls/disconnected mini-games — all scales coexist in the **same continuous world** and can be zoomed between at any time. |
| **Minecraft** | Destructible Procedural Voxel World, Gathering & Creative Building | Fully destructible/constructible 3D voxel terrain; manual harvesting → tool/gear crafting → base construction; complete player agency blending survival, exploration, combat, and creative blueprints. | Combine freehand voxel editing with Factorio/Level-Editor reusable **asset blueprints** so large bases are manageable. |
| **Factorio** | Spatial Logistics Automation, Tech Research, Ecosystem Backlash | Personal RPG character physically present in the world; automated extraction, belts/drones/convoys, refining, and research packs; industrial activity/pollution triggering native wildlife/hostile backlash; tower-defense & spatial bottleneck solving. | Blend automated machines with living citizen workers (Songs of Syx / Anno) so factions can mix biological labor and automation. |
| **No Man's Sky** | Deterministic Procedural Universe, Seamless Space-to-Surface Planets | 64-bit seed-generated planets with unique biomes, ecosystems, and resource compositions; volumetric voxel terrain with caves, overhangs, and real-time deformation; dynamic LOD from orbit to surface; spacecraft travel between worlds. | Start with a single rich procedural planet (M1–M6) before expanding to multi-planet orbital travel (M8). |

---

## 2. Cross-Cutting Themes & Design Tensions Resolved

### Shared Themes
1. **Continuous Scale (1 Actor → Millions):** Spore + Songs of Syx + Supreme Commander + Factorio.
2. **Physicality & Locality:** Real voxel terrain (Minecraft/NMS), real 3D projectile arcs (SupCom), real line-of-sight shadows (Teleglitch), real local resource stocks & transport (Anno/Factorio/Syx).
3. **Emergent Replayability:** Procedural worlds, ecosystems, factions, and roguelike stakes (Teleglitch + Minecraft + NMS).
4. **Functional Visuals:** Information-rich, lo-fi / pixel-art / crisp voxel clarity (Teleglitch + SupCom tactical icons + `voxel-render` SDF meshlets) rather than expensive photorealistic art pipelines.

### Key Design Tensions & How We Resolve Them
- **Roguelike Permadeath (Teleglitch/SupCom Commander) vs. Long-Term Empire Building (Anno/Factorio/Syx):**
  - *Resolution:* The player's personal character has real mortality/injury stakes. In **Survival/Roguelike mode**, losing your commander without a successor/clone facility ends the run (SupCom ACU / Teleglitch tension). In **Empire/Sandbox mode** (or once cloning/succession is unlocked), you can inhabit another unit in your faction and continue while paying a real strategic cost.
- **Individual Agent Fidelity (Syx/Anno) vs. Millions of Agents + Planetary Scale:**
  - *Resolution:* **Camera-Independent 3-Tier Deterministic Simulation LOD + Visual Rehydration**:
    - *Tier 0 — Micro (`20 Hz`):* Full individual agent SoA simulation, spatial-hash steering, physical ballistics, individual `ItemStack` hauling, and fine terrain interaction in sectors with active combat, player micro-commands, or active projectiles.
    - *Tier 1 — Meso (`2–5 Hz`):* Squads/platoons and discrete interceptable logistics convoys moving across the coarse Cube-Sphere sector graph.
    - *Tier 2 — Macro (`0.2–1 Hz`):* Steady-state planetary sectors running deterministic stock-and-flow equations derived from the exact same `EntityArchetype` recipes and local solar/seasonal curves.
    - *Read-Only Visual Rehydration:* Zooming into a peaceful Tier 1/2 sector renders full surface detail by deterministically projecting entities from authoritative sector state without mutating `SimWorld` or breaking lockstep determinism.
- **Manual RPG Micro vs. Macro RTS Management:**
  - *Resolution:* **Seamless Control-Mode Switching** + **Deterministic Delegation AI**. When you zoom into FPS/top-down personal mode, your standing RTS orders, workplace priorities, and automated logistics keep running deterministically. When you zoom out to RTS mode, your personal character becomes a selectable command unit.

---

## 3. Refined Game Vision Statement (Economic RTS Pivot)

> **A generic, deterministic, real-time planetary Economic RTS (`apps/econ-rts`) where you start with a single unit and modest starting supplies on a procedurally generated, fully destructible voxel world (scaling from bounded skirmishes to Earth-sized planets) — gathering finite and replenishable physical resources, placing blueprints raised by autonomous workers, managing local-stock supply chains across planetary day/night and seasonal cycles, and outpacing or conquering rival factions with physically simulated projectiles, orbital-scale terrain destruction, and area effects. Built on a theme-agnostic data-driven simulation core (`crates/sim-core`) with camera-independent 3-tier deterministic LOD and fixed-point/GPU-accelerated spatial fields, the same engine supports radically different settings (e.g., medieval human settlements or futuristic robotic empires) while scaling from a single outpost to millions of autonomous units across an entire planet.**

*(Note: The earlier tile-grid prototype in `apps/strategy-rpg` is rebranded to `apps/turnbased-rpg` and paused as a secondary track. Personal FPS/roguelike mode and multi-planet expansion remain optional future extensions once the core economic RTS loop is proven.)*
