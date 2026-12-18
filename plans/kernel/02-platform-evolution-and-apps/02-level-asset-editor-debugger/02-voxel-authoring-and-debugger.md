# 2.2 — Voxel Authoring, Asset Blueprints & Graphics Debugger

> Parent: [Phase 2 Index](./README.md) · [Plan 02 Index](../README.md)

---

## 1. Voxel & SDF Authoring Tools

Building on `crates/editor-tools` (`EditorPlugin`, `AdvancedToolsPlugin`, `SdfCuttingPlugin`, `VoxelUndoStack`):
- **Brushes & Shapes:** Paint, Carve, Smooth, Replace Material, Box Fill, Sphere/Rounded-Box/Torus SDF stamp & cut.
- **Material Palette Editor:** Pick and edit `VoxelMaterial` (RGB, roughness, metallic, `sdf_type` 0–3) and bind to `ThemePalette` semantic slots.
- **Group Operations (Ticket `95416cf9`):** Copy, cut, paste, rotate 90°, mirror, and fill selected voxel regions with full undo/redo support.

## 2. Reusable Asset Blueprints

A key bridge between the Level Editor and the **Strategy RPG Game**:
- **Blueprint Format (`.svo` + metadata):** Extract any selected voxel region into a standalone compressed `CompressedSvo` asset blueprint with origin anchor, material tags, and optional attachment/socket points (e.g., turret mount, resource input/output, doorway).
- **Asset Browser Panel:** Preview, stamp, and manage saved blueprints (trees, boulders, buildings, vehicles, units) directly in the scene.

## 3. Physics & Scenario Testbed (Ticket `76f0bfec`)

- **Dynamic Entity Collision:** Test movable rigid bodies, kinematic characters, and ballistic projectiles against mutable 16³ SVO Rapier chunk colliders (verifying collider regeneration after voxel carving/explosions).
- **Scenario Presets:** Expand `presets.rs` into a structured scenario suite (Default Showcase, Rolling Terrain, Caves, Stress-Test Colonnade for Block-DAG compression, Dynamic Physics Drop, Lighting/Shadow Stress) selectable from the toolbar or CLI.

## 4. Graphics Debugger HUD & Verification (Ticket `9d754852`)

- **Split-Screen & Fullscreen Visualizations:** `Lit`, `Normals`, `Depth`, `TraversalSteps`, `LodLevel`, plus SVO wireframe depth-level filter and dirty-page upload highlight.
- **Live Telemetry & Profiling:** FPS, frame time, MRays/sec, DDA step histograms, GPU upload bytes/frame, Block-DAG node count & deduplication ratio.
- **Regression Harness:** Extend `e2e/verify-visual-baseline.mjs` + Criterion `cpu_prepare` benchmarks + future headless `wgpu` readback tests so any renderer change is objectively verified.
