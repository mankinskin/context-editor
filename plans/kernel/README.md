# Kernel Track

This track contains the existing roadmap for the shared kernel and its target applications. Plan numbers indicate sequence within this track only.

[All tracks](../README.md)

| Plan | Status | Summary |
|---|---|---|
| [01-modular-platform-refactoring](./01-modular-platform-refactoring/README.md) | Completed & Closed | Split monolith into `ui-shell`, `voxel-svo`, `voxel-render`, `editor-tools`, `experimental`; overhauled SVO ray tracer (DDA, Block-DAG, SDF meshlets, split-screen debug); built 4 vertical-slice apps on Native + Web |
| [02-platform-evolution-and-apps](./02-platform-evolution-and-apps/README.md) | Completed & Closed | Consolidated repository & `.workflow-tools` backlog (Phase 0); built shared kernel `1A`/`1A.5`/`1B.8` (`ui-shell`, `camera-rig`, `diagram-render`, `kernel-introspect`, `kernel-input`, `.svob`/`AssetStore`); shipped Level & Asset Editor (`2.1`–`2.8`); rebranded `apps/turnbased-rpg` and bootstrapped `crates/sim-core` + `apps/econ-rts` R0 (`379c0bf`) |
| [03-planetary-economic-rts](./03-planetary-economic-rts/README.md) | **Active** | `P0`–`P7` roadmap for the Earth-scale Living-World & Planetary Economic RTS (`crates/sim-core`, `apps/econ-rts`, coupled `apps/level-editor` Live Sim Debugger): seamless 3rd-person protagonist possession ↔ strategic RTS zoom, trophic biosphere, citizen needs, physical supply chains & coin/wage markets, social assimilation, volumetric fog/rain/wind/water caustics, `i64` fixed-point `CubeSpherePlanet`, `TerrainEditOp` craters/canals, dual theme packs, and camera-independent 3-tier LOD (`1M+` units) |
| [04-post-rts-platform-and-apps](./04-post-rts-platform-and-apps/README.md) | Deferred / Queued | All non-RTS open tracks deferred until after Plan 03: Context Graph Viewer & Editor (`apps/graph-editor`), `crates/kernel-replay`, `ui-shell::TimelineScrubber`/`VirtualTree`, `apps/turnbased-rpg` secondary track, and optional post-prototype extensions (embedded scripting, view-shadow fog-of-war, multi-planet travel, Rapier fracture, multiplayer transport) |
