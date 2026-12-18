# 4.3 — Optional Post-Prototype RTS Extensions & Polish

> Parent: [Plan 04 Index](./README.md) · [Kernel Track](../README.md)
> **Status: Deferred (Post-Plan 03)**

---

## Items Intentionally Held Out of Plan 03

> **Note:** Seamless 3rd-person (+ optional 1st-person) **Direct Protagonist / Unit Possession** (`ControlMode::Possessed`) and **Segmented Voxel Bone Visuals** were promoted **into [Plan 03](../03-planetary-economic-rts/README.md)** (`P0`/`P1`/`P5`) as core pillars of the lone-protagonist-to-empire loop.

These capabilities fit cleanly on top of Plan 03's architecture (`crates/sim-core`, `apps/econ-rts`, `apps/level-editor`) once the full living-world & planetary loop (`P0`–`P7`) is proven:

1. **Embedded Rule Scripting & Rust Trait Hooks (Theme Phase 2):**
   - Optional embedded scripting (e.g., Rhai) or compile-time Rust extension hooks for exotic mechanics beyond declarative RON/JSON theme packs.
2. **2D View-Shadow / Raycast Fog-of-War Shader Mode:**
   - Optional Teleglitch-style sharp 2D/3D line-of-sight shadow-casting fog-of-war pass for hardcore stealth/dungeon variants beyond Plan 03's volumetric fog & perception range system.
3. **Multi-Planet Solar System & Space Travel:**
   - Extending Plan 03's single Earth-scale `CubeSpherePlanet` to multiple procedurally generated planets, orbital stations, and interplanetary logistics convoys.
4. **Advanced Deformation & Destruction Polish:**
   - Rest-space Dual Quaternion skinned SDF ray-warping for seamless organic boss creatures (beyond `P5`'s segmented voxel bone volumes).
   - Analytical atmospheric lensing in `crates/voxel-render`.
   - `bevy_rapier3d` macro-cell debris fracture for collapsing large buildings and severed voxel chunks.
   - Spatialized audio & extended VFX kernel facade.
5. **Networked Lockstep Multiplayer Transport:**
   - Wiring `crates/sim-core`'s already-deterministic `CommandLog` and `state_hash()` desync checks over WebRTC / QUIC for multiplayer matches.
