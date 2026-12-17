# crates/voxel-svo — World Presets, Theme Palette & Materials

## Behavioral Contract
- **Materials & Themes (`crates/voxel-svo/src/world/theme.rs`, `world_gen.rs`, `region_pager.rs`):**
  - `VoxelMaterial` packs RGB, roughness, metallic, and `sdf_type` (`0..=3`).
  - `ThemePalette` + `MaterialRefMap` map semantic material slots to live palette colors.
  - `WorldGenConfig` (`world_origin`, `sample_surface_world`) and `RegionPager::sync_surface_wear` bind `world_geo::ProceduralGeology` strata, water channels, fertility/moisture fields, and trample-wear tiers (`SurfaceWearMap`) to semantic material IDs.
- **World Presets (`apps/level-editor/src/presets.rs`):**
  - Includes Default Showcase, Rolling Terrain, Caves, Colonnade, Table / Dynamic Physics Drop, Calibration Grid, and Preset 9 `"P0 Upland River Valley Sandbox"` (`paint_r0_rts_sandbox`, populated with `P1` valley flora, mineral outcrops, and scatter nodes).
  - Switching presets resets `VoxelWorld`, marks `DirtyChunks` for Rapier physics, and triggers paged GPU upload without panics.

## Verification
- `cargo test -p voxel-svo --features rapier`
- `cd apps/level-editor/e2e && npm run test:behavioral` (cycles presets including Preset 9 and verifies zero WASM panics / console errors).
