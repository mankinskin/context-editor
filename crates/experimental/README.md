# `crates/experimental` — Quarantined Prototype & Seed Catalog

> **Status:** Opt-in archive. None of the core crates (`ui-shell`, `voxel-svo`, `voxel-render`, `editor-tools`) or applications depend on this crate by default.

This crate preserves earlier ECS experiments so they remain compilable and tested without polluting the core platform crates.

## Triage Classification

### Reusable Domain Seeds (Mine in Future Phases)
- `src/multiplayer/{net,backend,latency_comp,chars,combat}` — Seed for **Strategy RPG** combat & multiplayer (Phase 4, M7).
- `src/ui/{inventory,skill}` — Seed for **Strategy RPG** character inventory & skill systems (Phase 4, M1–M2).
- `src/simulation/context_graph` — Historical voxel-cluster graph visualization prototype; reference for **Context Graph Viewer** volumetric SVDAG preview (Phase 3).
- `src/ui/{code_viewer,doc_editor,ticket_editor}` — Reference domain UI concepts; supersede with `ui-shell` Dioxus components if needed later.

### Legacy / Superseded Rendering Archaeology (Do Not Extend)
- `src/splat/particle_splat.rs` — Built for the removed tiled-splat rasteriser (still referenced by `multiplayer/combat.rs` unit tests).
- `src/render/glass.rs` & `src/ui/world_panel.rs` — Built for the removed `tiled_raster.wgsl` glass SDF pre-loop; superseded by `crates/ui-shell` (Dioxus + Blitz/Vello / Web DOM).
- `src/simulation/llm_integration` — Standalone experimental prototype; outside current Plan 02 scope.
