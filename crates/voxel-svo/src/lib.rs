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
    AssetBlueprint,
    BlueprintIoError,
    BlueprintSocket,
    OctreeNode,
    VoxelMaterial,
    VoxelWorld,
};
pub use world::{
    svo_lod,
    theme,
    world_gen,
};
