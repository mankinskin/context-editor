# Phase 4 — Strategy RPG Game (`apps/strategy-rpg`)

> Part of [Plan 02 — Platform Evolution & Target Applications](../README.md).

A real-time Strategy RPG with physical projectile ballistics, local-stock & flow economics, individual-fidelity agents/citizens, destructible voxel worlds, seamless perspective switching (First-Person / Top-Down View-Shadow / RTS Strategic Zoom), and procedural multi-planet scale — built incrementally on the shared `context-editor` kernel.

---

## Documents

| Document | Focus |
|---|---|
| [01-inspirations-and-vision.md](./01-inspirations-and-vision.md) | Systematic classification of all 8 inspiration games, common themes, design tensions & resolutions, and refined game vision |
| [02-gameplay-loops-and-mechanics.md](./02-gameplay-loops-and-mechanics.md) | Core gameplay loops (micro → meso → macro → galactic) and concrete mechanics specifications (control modes, combat, economy, agents, ecology, planets) |
| [03-incremental-milestones.md](./03-incremental-milestones.md) | Phased incremental roadmap (**M0–M8**) delivering playable vertical slices at every step while deferring massive-scale GPU/multi-planet complexity until core loops are proven |

---

## Just-in-Time Deepening Note

Keep **M3–M8** at roadmap altitude until earlier slices are proven. Right before starting Phase 4 implementation, deepen **M0** (Voxel RT Foundation & Mode Switch) and **M1** (Personal Roguelike Shooter Slice) into concrete task files with Bevy systems, view-shadow shader contracts, and L1–L4 verification gates.

See also: [Phase 1A.5 Kernel Input & In-Game HUD](../01-shared-kernel-and-platform/phase-1a5/README.md) (`StrategyRpgAction` + `CaptureChain` `[UI_WIDGET, MINIMAP, BLUEPRINT_PLACE, RTS_BOX_SELECT, WORLD_INTERACT, CAMERA_RIG]` + `HudOverlayLayout`) · [Phase 1B Deferred Scope](../01-shared-kernel-and-platform/05-phase-1b-deferred-scope.md) · [Verification Strategy](../VERIFICATION-STRATEGY.md).
