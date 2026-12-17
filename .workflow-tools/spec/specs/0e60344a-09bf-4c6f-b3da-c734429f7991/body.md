# crates/voxel-svo — SVO, Block-DAG, Blueprints & Rapier Physics

## Behavioral Contract
- **Storage (`crates/voxel-svo/src/svo/`):** Popcount-packed Block-DAG (`CompressedSvo`, 8-byte `OctreeNode`), 4 SDF meshlet primitive types (Cube, Sphere, RoundedBox, Torus), and paged dirty-range tracking (`paging.rs`).
- **Deterministic Geology, Terrain-Edit & Surface Wear Integration (`crates/voxel-svo/src/world/region_pager.rs` + `crates/world-geo`):**
  - Depends directly on zero-Bevy leaf crate `crates/world-geo` (preserving Cargo DAG acyclicity; `voxel-svo` never imports `sim-core`).
  - `WorldGenConfig::world_origin` anchors SVO voxel space to `WorldPos` (`0.5m` default surface voxel scale); `WorldGenConfig::sample_surface_world` samples `world_geo::ProceduralGeology` + `TerrainEditLog` (+ `SurfaceWearMap`) directly, filling `MATERIAL_WATER` up to `water_surface_y` in upland rivers and flooded craters and coloring strata/biomes from `SubstrateKind` / `soil_fertility_q8` / `moisture_q8` / `trample_wear_q8`.
  - `RegionPager::sync_terrain_edits`, `RegionPager::stream_around_focus_with_edits`, and `RegionPager::stream_around_focus_with_edits_and_wear` incrementally dirty and regenerate only overlapping loaded regions when a `TerrainEditOp` arrives.
  - `RegionPager::sync_surface_wear` incrementally repaints surface voxels from `world_geo::SurfaceWearMap` with a strict per-frame budget of `<= 64` dirty wear cells/frame.
- **Blueprints (`crates/voxel-svo/src/svo/blueprint.rs`):** Versioned binary `.svo` (`SVOB` v1) `AssetBlueprint` container with `dimensions`, `origin_anchor`, `tags`, `material_palette`, `sockets: Vec<BlueprintSocket>`, and `CompressedSvo` payload.
- **Physics (`crates/voxel-svo/src/physics.rs`, feature `rapier`):** Mutable `16³` chunk colliders managed by `ChunkColliderMap` + `DirtyChunks`; greedy box merging always preserves local `center` offsets via `Collider::compound`; empty chunks despawn cleanly. Dynamic `VoxelVolumeInstance` entities receive coarse macro-cell greedy-merged compound colliders via `build_instance_collider` + `sync_instance_colliders_system`.
- **Dynamic Volumes (`crates/voxel-svo/src/svo/volume_instance.rs`):** `VoxelVolumeAsset` (rest-pose popcount-packed `CompressedSvo` with lazy `mutable_world` CoW fork via `fork_volume_asset_for_edit`, `origin_anchor`, `sockets`, tight `local_aabb`, monotonic `revision`), `VoxelVolumeInstance` (`voxel_scale`, `tint`, `flags` including `VOLUME_FLAG_GHOST` & `VOLUME_FLAG_HIGHLIGHT`, `bend_params`), authoritative `world_to_local_svo_matrix` + `world_aabb`, and exact CPU local-space raycast (`raycast_volume_instance`).

## Verification
- `cargo test -p voxel-svo --features rapier`
- E2E (`apps/level-editor/e2e/verify-behavioral.mjs`): Physics Drop preset loads without panic; Blueprint extraction/stamping works; `RegionPager` matches `world_geo::ProceduralGeology::sample_surface`.
