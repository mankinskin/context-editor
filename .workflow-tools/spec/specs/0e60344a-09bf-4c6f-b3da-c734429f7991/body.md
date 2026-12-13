# crates/voxel-svo — SVO, Block-DAG, Blueprints & Rapier Physics

## Behavioral Contract
- **Storage (`crates/voxel-svo/src/svo/`):** Popcount-packed Block-DAG (`CompressedSvo`, 8-byte `OctreeNode`), 4 SDF meshlet primitive types (Cube, Sphere, RoundedBox, Torus), and paged dirty-range tracking (`paging.rs`).
- **Blueprints (`crates/voxel-svo/src/svo/blueprint.rs`):** Versioned binary `.svo` (`SVOB` v1) `AssetBlueprint` container with `dimensions`, `origin_anchor`, `tags`, `material_palette`, `sockets: Vec<BlueprintSocket>`, and `CompressedSvo` payload.
- **Physics (`crates/voxel-svo/src/physics.rs`, feature `rapier`):** Mutable `16³` chunk colliders managed by `ChunkColliderMap` + `DirtyChunks`; greedy box merging always preserves local `center` offsets via `Collider::compound`; empty chunks despawn cleanly. Dynamic `VoxelVolumeInstance` entities receive coarse macro-cell greedy-merged compound colliders via `build_instance_collider` + `sync_instance_colliders_system` (rebuilt only on `revision` / `voxel_scale` change; returns `None` when carved empty).
- **Dynamic Volumes (`crates/voxel-svo/src/svo/volume_instance.rs`):** `VoxelVolumeAsset` (rest-pose popcount-packed `CompressedSvo` with lazy `mutable_world` CoW fork via `fork_volume_asset_for_edit`, `origin_anchor`, `sockets`, tight `local_aabb`, monotonic `revision`), `VoxelVolumeInstance` (`voxel_scale`, `tint`, `flags`, `bend_params`), authoritative `world_to_local_svo_matrix` + `world_aabb`, and exact CPU local-space raycast (`raycast_volume_instance`).

## Verification
- `cargo test -p voxel-svo --features rapier`
- E2E (`apps/level-editor/e2e/verify-behavioral.mjs`): Physics Drop preset loads without panic; Blueprint extraction/stamping works.
