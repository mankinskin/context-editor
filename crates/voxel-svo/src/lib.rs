//! `voxel-svo` — Pure CPU Sparse Voxel Octree, paging, LOD color propagation,
//! theming, procedural world generation, and optional Rapier chunk colliders.
//!
//! Zero GPU (`wgpu`) or UI (`dioxus` / `blitz`) dependencies.

#[cfg(feature = "rapier")]
pub mod physics;
pub mod svo;
pub mod world;

/// Chunk side length in voxels (16³ chunks) shared across world gen and physics.
pub const CHUNK_SIZE: u32 = 16;

pub use svo::{
    content_hash_bytes,
    AssetBlueprint,
    BlueprintIoError,
    BlueprintSocket,
    CompressedSvo,
    InstanceVoxelHit,
    OctreeNode,
    SceneAssetRef,
    SceneCameraBookmark,
    SceneLight,
    SceneLightKind,
    SceneLoadError,
    SceneManifest,
    SceneManifestIoError,
    ScenePlayerSpawn,
    SceneVolumeInstance,
    SvobAssetLoader,
    SvobAssetLoaderError,
    VoxelMaterial,
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VoxelVolumePlugin,
    VoxelWorld,
    SCENE_MANIFEST_VERSION,
    VOLUME_FLAGS_DEFAULT,
    VOLUME_FLAG_CAST_SHADOWS,
    VOLUME_FLAG_COLLIDABLE,
    VOLUME_FLAG_ENABLE_RAY_BEND,
    VOLUME_FLAG_GHOST,
    VOLUME_FLAG_HIGHLIGHT,
    fork_volume_asset_for_edit,
    raycast_volume_instance,
};
pub use world::{
    region_pager::{
        RegionPager,
        WorldGenConfig,
        WorldMapMode,
    },
    svo_lod,
    theme,
    world_gen,
};
