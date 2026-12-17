# context-editor Platform & Level Editor

## Purpose
Root specification for the modular `context-editor` shared-kernel workspace (Bevy 0.18, wgpu, Dioxus 0.7) serving four target applications:
- `apps/level-editor` — Level & Asset Editor and Live Sim Debugger (primary kernel dogfooding workbench, Preset 9 P1 valley ecology, `#sim-conservation-status`, `#sim-archetype-table`, `PropertyGrid` entity bridge, trample/haul overlays).
- `apps/econ-rts` — Planetary Economic RTS App (flagship playable living-world & Earth-scale strategy app with physical stockpiles, RON Build Drawer, Economy Ledger `L`, Possessed/Strategic verbs, and canonical scenario parity).
- `apps/graph-editor` — Context Graph Viewer & Editor.
- `apps/turnbased-rpg` — Turn-Based RPG Game.

## Crate Topology
- `crates/world-geo` — Zero-Bevy leaf crate for fixed-point math (`isqrt_u128`, `sin_cos_q15`, `atan2_bam16`), `WorldPos` (`i64`), `SurfaceTopology`, `ProceduralGeology`, `TerrainEditLog`, and `SurfaceWearMap` (`wear_tier`, `sample_surface_with_wear`).
- `crates/sim-core` — Headless deterministic lockstep simulation kernel (`SimWorld`, RON `ArchetypeRegistry`, conserved `EconomyState`/`MassLedger`, `ContractLedger`, `O(N)` `SpatialHashGrid` worker AI, `GeologyTerrainQuery`, `PickTarget`, deduplicated `(ArchetypeId, u8)` silhouettes, `SimBevyPlugin`, `FloatingOrigin`, `SimSet`, canonical scenarios `01_bootstrap_loop` & `02_depletion_and_farming`).
- `crates/camera-rig` — Shared multi-mode 3D camera rig (`FreeFly`, `FpsCharacter`, `ThirdPersonFollow`, `OrbitFocus`, `Orthographic`).
- `crates/voxel-svo` — Parametric SVO/Block-DAG, SDF primitives, `.svo` (`SVOB` v1) `AssetBlueprint`, `RegionPager` synced with `world-geo` (including budgeted `sync_surface_wear <= 64` cells/frame), mutable `16³` Rapier chunk colliders.
- `crates/voxel-render` — Single-pass `svo_ray_march.wgsl` compute ray-marcher, paged dirty-range GPU upload, `DepthBridge` into Bevy `Depth32Float`.
- `crates/editor-tools` — Selection, Transform & Voxel Move Gizmos, voxel brushes, undo/redo, blueprints.
- `crates/ui-shell` — Cross-platform Dioxus UI kit (`DockLayout`, `HudOverlayLayout`, `PropertyGrid`, `CommandPalette`, `LogConsole`, `DataTable`, `ProjectedOverlayLayer`, tooltips, Hint Bar).
- `crates/kernel-input` — Compile-time collision-checked layered keymaps, normalized mouse wheel, focus-loss input flush.
- `crates/kernel-introspect` — `#[derive(Inspectable)]` / `#[derive(InspectEnum)]`, `InspectValue` (including `i64`/`u64`), mandatory doc-comment tooltips, compile-time `UiSceneSpec::validate()`.
- `crates/diagram-render` — Depth-tested and X-ray 3D line/wireframe/AABB overlay rendering after `DepthBridge`.

## Verification
- L1: `cargo test --workspace --no-run && cargo check --workspace --target wasm32-unknown-unknown`
- L2 Behavioral E2E: `cd apps/level-editor/e2e && npm run test:behavioral` and `cd apps/econ-rts/e2e && npm run test:behavioral`
- L2 Visual Baseline: `cd apps/level-editor/e2e && npm run verify-visual-baseline`
