# context-editor Platform & Level Editor

## Purpose
Root specification for the modular `context-editor` shared-kernel workspace (Bevy 0.18, wgpu, Dioxus 0.7) serving three target applications:
- `apps/level-editor` — Level & Asset Editor and Debugger (primary kernel dogfooding workbench, Phase 2 Tasks 2.1–2.7 implemented).
- `apps/graph-editor` — Context Graph Viewer & Editor (Phase 3).
- `apps/strategy-rpg` — Strategy RPG Game (Phase 4).

## Crate Topology
- `crates/voxel-svo` — Parametric SVO/Block-DAG, SDF primitives, `.svo` (`SVOB` v1) `AssetBlueprint`, mutable `16³` Rapier chunk colliders.
- `crates/voxel-render` — Single-pass `svo_ray_march.wgsl` compute ray-marcher, paged dirty-range GPU upload, `DepthBridge` into Bevy `Depth32Float`.
- `crates/editor-tools` — Camera rig (`FreeFly`, `FpsCharacter`, `OrbitFocus`, `Orthographic`), unified picking, Transform & Voxel Move Gizmos, voxel brushes, undo/redo, blueprints.
- `crates/ui-shell` — Cross-platform Dioxus UI kit (`DockLayout`, `HudOverlayLayout`, `PropertyGrid`, `CommandPalette`, `LogConsole`, tooltips, Hint Bar).
- `crates/kernel-input` — Compile-time collision-checked layered keymaps, normalized mouse wheel, focus-loss input flush.
- `crates/kernel-introspect` — `#[derive(Inspectable)]` / `#[derive(InspectEnum)]`, mandatory doc-comment tooltips, compile-time `UiSceneSpec::validate()` single-owner placement.
- `crates/diagram-render` — Depth-tested and X-ray 3D line/wireframe/AABB overlay rendering after `DepthBridge`.

## Verification
- L1: `cargo test -p voxel-svo --features rapier && cargo test -p voxel-render --features voxel-svo/rapier && cargo test -p editor-tools --features voxel-svo/rapier && cargo test -p kernel-input -p kernel-introspect && cargo test -p ui-shell --features native-ui && cargo check --workspace --target wasm32-unknown-unknown`
- L2 Behavioral E2E: `cd apps/level-editor/e2e && npm run test:behavioral`
- L2 Visual Baseline: `cd apps/level-editor/e2e && npm run verify-visual-baseline`
