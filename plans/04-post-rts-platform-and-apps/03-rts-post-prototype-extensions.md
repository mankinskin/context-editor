# 4.3 — Optional Post-Prototype RTS Extensions & Polish

> Parent: [Plan 04 Index](./README.md) · [All Plans](../README.md)
> **Status: Deferred (Post-Plan 03)**

---

## Items Intentionally Held Out of Plan 03

These capabilities fit cleanly on top of Plan 03's architecture (`crates/sim-core`, `apps/econ-rts`, `apps/level-editor`) once the core planetary Economic RTS loop (`P0`–`P6`) is proven:

1. **Embedded Rule Scripting & Rust Trait Hooks (Theme Phase 2):**
   - Optional embedded scripting (e.g., Rhai) or compile-time Rust extension hooks for exotic mechanics beyond declarative RON/JSON theme packs.
2. **Personal FPS / Top-Down Roguelike Control Mode & View-Shadow Fog of War:**
   - Seamless switching from RTS command view into a personal actor (FPS or Teleglitch-style top-down view-shadow fog-of-war pass) with Survival/Roguelike commander permadeath vs. Empire succession modes.
3. **Multi-Planet Solar System & Space Travel:**
   - Extending Plan 03's single Earth-scale `CubeSpherePlanet` to multiple procedurally generated planets, orbital stations, and interplanetary logistics convoys.
4. **Visual & Physics Polish:**
   - Segmented voxel bone animation rigs for units and characters.
   - Analytical ray bending / atmospheric lensing in `crates/voxel-render`.
   - `bevy_rapier3d` macro-cell debris fracture for collapsing large buildings and hero rigid bodies.
   - Spatialized audio & VFX kernel facade.
5. **Networked Lockstep Multiplayer Transport:**
   - Wiring `crates/sim-core`'s already-deterministic `CommandLog` and `state_hash()` desync checks over WebRTC / QUIC for multiplayer matches.
