# crates/voxel-svo — World Presets, Theme Palette & Materials

## Behavioral Contract
- **Materials & Themes (`crates/voxel-svo/src/world/theme.rs`, `world_gen.rs`):**
  - `VoxelMaterial` packs RGB, roughness, metallic, and `sdf_type` (`0..=3`).
  - `ThemePalette` + `MaterialRefMap` map semantic material slots to live palette colors.
- **World Presets (`apps/level-editor/src/presets.rs`):**
  - Includes Default Showcase, Rolling Terrain, Caves, Colonnade, Table / Dynamic Physics Drop, and Calibration Grid (markers for projection/jitter debugging).
  - Switching presets resets `VoxelWorld`, marks `DirtyChunks` for Rapier physics, and triggers paged GPU upload without panics.

## Verification
- `cargo test -p voxel-svo --features rapier`
- `cd apps/level-editor/e2e && npm run test:behavioral` (cycles presets and verifies zero WASM panics / console errors).
