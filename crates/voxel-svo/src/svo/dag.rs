//! Popcount-packed Block-DAG compressor for [`VoxelWorld`].
//!
//! Compresses an uncompressed 8-slot-per-parent SVO into a compact,
//! bottom-up hash-consed Directed Acyclic Graph (DAG) using the **exact same
//! 8-byte [`OctreeNode`] (`vec2u`) layout**:
//!
//! 1. **Popcount compaction:** Each internal node stores only its
//!    `child_mask.count_ones()` occupied children contiguously starting at
//!    `first_child`. Child `ci` is located at:
//!    ```text
//!    first_child + (child_mask & ((1u << ci) - 1u)).count_ones()
//!    ```
//! 2. **Block-DAG deduplication:** Identical contiguous child blocks
//!    `[child_0, child_1, ..., child_{k-1}]` are hash-consed and stored once;
//!    all parents with identical child blocks share the same `first_child`
//!    offset.
//! 3. **Empty-subtree pruning:** Subtrees containing zero occupied voxels are
//!    dropped from `child_mask` before packing.

use std::collections::HashMap;

use bevy::math::IVec3;

use super::{
    OctreeNode,
    VoxelMaterial,
    VoxelWorld,
};

/// Compression statistics reported by [`CompressedSvo::from_voxel_world`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CompressionStats {
    /// Node count in the original uncompressed 8-slot `VoxelWorld`.
    pub raw_nodes: usize,
    /// Node count after popcount compaction alone (before DAG deduplication).
    pub compact_nodes: usize,
    /// Final node count after popcount compaction + Block-DAG deduplication.
    pub dag_nodes: usize,
}

impl CompressionStats {
    pub fn raw_bytes(&self) -> usize {
        self.raw_nodes * std::mem::size_of::<OctreeNode>()
    }

    pub fn dag_bytes(&self) -> usize {
        self.dag_nodes * std::mem::size_of::<OctreeNode>()
    }

    /// Compression ratio `raw_nodes / dag_nodes` (≥ 1.0 when non-empty).
    pub fn ratio(&self) -> f32 {
        if self.dag_nodes == 0 {
            1.0
        } else {
            self.raw_nodes as f32 / self.dag_nodes as f32
        }
    }
}

/// Popcount-packed, Block-DAG-deduplicated SVO ready for GPU upload or CPU queries.
#[derive(Clone, Debug)]
pub struct CompressedSvo {
    pub nodes: Vec<OctreeNode>,
    pub max_depth: u32,
    pub stats: CompressionStats,
}

#[derive(Hash, PartialEq, Eq)]
struct NodeKey {
    child_pointer: u32,
    color_data: u32,
}

impl From<OctreeNode> for NodeKey {
    fn from(n: OctreeNode) -> Self {
        Self {
            child_pointer: n.child_pointer,
            color_data: n.color_data,
        }
    }
}

impl CompressedSvo {
    /// Compress a mutable 8-slot [`VoxelWorld`] into a popcount-packed Block-DAG.
    pub fn from_voxel_world(world: &VoxelWorld) -> Self {
        let mut dag_nodes = vec![OctreeNode::default()]; // index 0 = root placeholder
        let mut block_cache: HashMap<Vec<NodeKey>, u32> = HashMap::new();
        let mut compact_count = 1usize; // root

        let root_node = build_recursive(
            world,
            world.root_index as usize,
            0,
            &mut dag_nodes,
            &mut block_cache,
            &mut compact_count,
        )
        .unwrap_or_default();

        dag_nodes[0] = root_node;

        let stats = CompressionStats {
            raw_nodes: world.nodes.len(),
            compact_nodes: compact_count,
            dag_nodes: dag_nodes.len(),
        };

        Self {
            nodes: dag_nodes,
            max_depth: world.max_depth,
            stats,
        }
    }

    /// Convert into a [`VoxelWorld`] resource marked dirty for GPU upload.
    ///
    /// Pair with `VoxelRenderSettings { compact_dag: true, .. }` so the GPU
    /// ray-marcher resolves children with popcount-rank indexing.
    pub fn into_voxel_world(self) -> VoxelWorld {
        let byte_len = self.nodes.len() * std::mem::size_of::<OctreeNode>();
        VoxelWorld {
            nodes: self.nodes,
            root_index: 0,
            max_depth: self.max_depth,
            dirty_ranges: vec![(0, byte_len)],
            needs_color_propagation: false,
            dirty_physics_chunks: std::collections::HashSet::new(),
            is_compact: true,
        }
    }

    /// Look up the voxel material at integer coordinates `pos` using
    /// popcount-rank indexing (`first_child + rank(child_mask, ci)`).
    pub fn get_voxel(&self, pos: IVec3) -> Option<VoxelMaterial> {
        let max_c = 1i32 << self.max_depth;
        if pos.x < 0
            || pos.y < 0
            || pos.z < 0
            || pos.x >= max_c
            || pos.y >= max_c
            || pos.z >= max_c
        {
            return None;
        }
        let upos = pos.as_uvec3();
        let mut idx = 0usize;
        for depth in 0..self.max_depth {
            let node = self.nodes.get(idx)?;
            let mask = node.child_mask();
            if mask == 0 {
                return if node.color_data != 0 {
                    Some(VoxelMaterial::unpack(node.color_data))
                } else {
                    None
                };
            }
            let shift = self.max_depth - 1 - depth;
            let ci = (((upos.x >> shift) & 1)
                | (((upos.y >> shift) & 1) << 1)
                | (((upos.z >> shift) & 1) << 2)) as u8;
            if (mask & (1u8 << ci)) == 0 {
                return None;
            }
            let rank = (mask & ((1u8 << ci) - 1)).count_ones() as usize;
            idx = node.first_child_index() + rank;
        }
        let leaf = self.nodes.get(idx)?;
        if leaf.color_data != 0 {
            Some(VoxelMaterial::unpack(leaf.color_data))
        } else {
            None
        }
    }
}

fn build_recursive(
    world: &VoxelWorld,
    src_idx: usize,
    depth: u32,
    dag_nodes: &mut Vec<OctreeNode>,
    block_cache: &mut HashMap<Vec<NodeKey>, u32>,
    compact_count: &mut usize,
) -> Option<OctreeNode> {
    let src = *world.nodes.get(src_idx)?;
    let src_mask = src.child_mask();

    // Leaf node
    if src_mask == 0 || depth >= world.max_depth {
        if src.color_data == 0 {
            return None;
        }
        let mut leaf = OctreeNode {
            child_pointer: src.child_pointer & OctreeNode::INTERIOR_FLAG,
            color_data: src.color_data,
        };
        leaf.child_pointer &= !0x7FFF_FFFF; // leaf has mask=0, first_child=0; preserve INTERIOR_FLAG
        return Some(leaf);
    }

    // Internal node: compress each occupied child bottom-up.
    let fc = src.first_child_index();
    let mut new_mask = 0u8;
    let mut children = Vec::with_capacity(src_mask.count_ones() as usize);

    for ci in 0..8u8 {
        if (src_mask & (1u8 << ci)) == 0 {
            continue;
        }
        if let Some(child_node) = build_recursive(
            world,
            fc + ci as usize,
            depth + 1,
            dag_nodes,
            block_cache,
            compact_count,
        ) {
            new_mask |= 1u8 << ci;
            children.push(child_node);
        }
    }

    if new_mask == 0 {
        return None;
    }

    *compact_count += children.len();

    let key: Vec<NodeKey> = children.iter().copied().map(NodeKey::from).collect();
    let block_offset = if let Some(&existing) = block_cache.get(&key) {
        existing
    } else {
        let offset = dag_nodes.len() as u32;
        dag_nodes.extend_from_slice(&children);
        block_cache.insert(key, offset);
        offset
    };

    let interior_bit = src.child_pointer & OctreeNode::INTERIOR_FLAG;
    Some(OctreeNode {
        child_pointer: interior_bit | (block_offset << 8) | (new_mask as u32),
        color_data: src.color_data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_dag_matches_voxel_world_and_reduces_nodes() {
        let mut world = VoxelWorld::new(4);
        let stone = VoxelMaterial::new(120, 120, 130, 20);
        let grass = VoxelMaterial::new(50, 180, 60, 24);

        // Build a symmetric 16×4×16 slab (many identical subtrees → high DAG dedup).
        for x in 0..16 {
            for z in 0..16 {
                for y in 0..3 {
                    world.set_voxel(IVec3::new(x, y, z), stone);
                }
                world.set_voxel(IVec3::new(x, 3, z), grass);
            }
        }
        crate::world::svo_lod::propagate_lod_colors(&mut world);

        let compressed = CompressedSvo::from_voxel_world(&world);
        assert!(
            compressed.stats.dag_nodes < compressed.stats.compact_nodes,
            "DAG deduplication should shrink repeated terrain subtrees: {:?}",
            compressed.stats
        );
        assert!(
            compressed.stats.ratio() > 2.0,
            "expected >2x compression on flat terrain, got {:.2}x ({:?})",
            compressed.stats.ratio(),
            compressed.stats
        );

        // Verify 100% voxel-for-voxel parity across the entire 16³ volume.
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    let p = IVec3::new(x, y, z);
                    assert_eq!(
                        compressed.get_voxel(p),
                        world.get_voxel(p),
                        "voxel mismatch at {:?}",
                        p
                    );
                }
            }
        }
    }

    #[test]
    fn compressed_dag_prunes_removed_voxels() {
        let mut world = VoxelWorld::new(4);
        let red = VoxelMaterial::new(220, 40, 40, 10);
        world.set_voxel(IVec3::new(1, 2, 3), red);
        world.set_voxel(IVec3::new(12, 10, 8), red);
        world.remove_voxel(IVec3::new(12, 10, 8));

        let compressed = CompressedSvo::from_voxel_world(&world);
        assert_eq!(compressed.get_voxel(IVec3::new(1, 2, 3)), Some(red));
        assert_eq!(compressed.get_voxel(IVec3::new(12, 10, 8)), None);
        // Only 1 leaf + 4 ancestors (root + 3 internal) = 5 nodes!
        assert_eq!(compressed.stats.dag_nodes, 5);
    }
}
