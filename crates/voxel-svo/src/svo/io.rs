//! Binary `.svo` serialization for [`VoxelWorld`].
//!
//! Wire format (little-endian):
//! - Bytes `0..4`: magic `b"SVO1"`
//! - Bytes `4..8`: `max_depth: u32`
//! - Bytes `8..12`: `root_index: u32`
//! - Bytes `12..16`: `node_count: u32`
//! - Bytes `16..`: `node_count` × `(child_pointer: u32, color_data: u32)`

use super::{
    OctreeNode,
    VoxelWorld,
};

const MAGIC: &[u8; 4] = b"SVO1";
const HEADER_LEN: usize = 16;

/// Errors returned when decoding a `.svo` binary buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SvoIoError {
    TruncatedHeader,
    InvalidMagic([u8; 4]),
    InvalidNodeCount { expected_bytes: usize, actual_bytes: usize },
    EmptyNodes,
    InvalidRootIndex { root_index: u32, node_count: usize },
}

impl std::fmt::Display for SvoIoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TruncatedHeader => write!(f, "SVO buffer shorter than 16-byte header"),
            Self::InvalidMagic(m) => write!(f, "invalid SVO magic: {:?}", m),
            Self::InvalidNodeCount {
                expected_bytes,
                actual_bytes,
            } => write!(
                f,
                "SVO payload size mismatch: expected {} bytes, got {}",
                expected_bytes, actual_bytes
            ),
            Self::EmptyNodes => write!(f, "SVO contains zero nodes"),
            Self::InvalidRootIndex {
                root_index,
                node_count,
            } => write!(
                f,
                "SVO root_index {} out of bounds for {} nodes",
                root_index, node_count
            ),
        }
    }
}

impl std::error::Error for SvoIoError {}

impl VoxelWorld {
    /// Serialize the octree to a compact little-endian `.svo` byte buffer.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LEN + self.nodes.len() * 8);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.max_depth.to_le_bytes());
        out.extend_from_slice(&self.root_index.to_le_bytes());
        out.extend_from_slice(&(self.nodes.len() as u32).to_le_bytes());
        for node in &self.nodes {
            out.extend_from_slice(&node.child_pointer.to_le_bytes());
            out.extend_from_slice(&node.color_data.to_le_bytes());
        }
        out
    }

    /// Deserialize a [`VoxelWorld`] from a `.svo` byte buffer.
    ///
    /// Marks the full node range dirty so the GPU upload system automatically
    /// syncs the loaded world on the next frame.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SvoIoError> {
        if bytes.len() < HEADER_LEN {
            return Err(SvoIoError::TruncatedHeader);
        }
        let magic: [u8; 4] = bytes[0..4].try_into().unwrap();
        if &magic != MAGIC {
            return Err(SvoIoError::InvalidMagic(magic));
        }
        let max_depth = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        let root_index = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        let node_count =
            u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        if node_count == 0 {
            return Err(SvoIoError::EmptyNodes);
        }
        if (root_index as usize) >= node_count {
            return Err(SvoIoError::InvalidRootIndex {
                root_index,
                node_count,
            });
        }
        let expected_bytes = HEADER_LEN + node_count * 8;
        if bytes.len() != expected_bytes {
            return Err(SvoIoError::InvalidNodeCount {
                expected_bytes,
                actual_bytes: bytes.len(),
            });
        }

        let mut nodes = Vec::with_capacity(node_count);
        for chunk in bytes[HEADER_LEN..].chunks_exact(8) {
            let child_pointer = u32::from_le_bytes(chunk[0..4].try_into().unwrap());
            let color_data = u32::from_le_bytes(chunk[4..8].try_into().unwrap());
            nodes.push(OctreeNode {
                child_pointer,
                color_data,
            });
        }

        let byte_len = nodes.len() * std::mem::size_of::<OctreeNode>();
        let mut world = Self {
            nodes,
            root_index,
            max_depth,
            dirty_ranges: vec![(0, byte_len)],
            needs_color_propagation: false,
            dirty_physics_chunks: std::collections::HashSet::new(),
            is_compact: false,
        };
        world.mark_occupied_physics_chunks_dirty();
        Ok(world)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svo::VoxelMaterial;
    use bevy::math::IVec3;

    #[test]
    fn svo_binary_roundtrip_preserves_all_voxels() {
        let mut world = VoxelWorld::new(4);
        let a = VoxelMaterial::new(200, 100, 50, 12);
        let b = VoxelMaterial::new(10, 220, 180, 4);
        world.set_voxel(IVec3::new(0, 0, 0), a);
        world.set_voxel(IVec3::new(7, 5, 11), b);
        world.set_voxel(IVec3::new(15, 15, 15), a);
        crate::world::svo_lod::propagate_lod_colors(&mut world);

        let bytes = world.to_bytes();
        let restored = VoxelWorld::from_bytes(&bytes).expect("valid SVO bytes");

        assert_eq!(restored.max_depth, world.max_depth);
        assert_eq!(restored.root_index, world.root_index);
        assert_eq!(restored.nodes.len(), world.nodes.len());
        assert_eq!(restored.get_voxel(IVec3::new(0, 0, 0)), Some(a));
        assert_eq!(restored.get_voxel(IVec3::new(7, 5, 11)), Some(b));
        assert_eq!(restored.get_voxel(IVec3::new(15, 15, 15)), Some(a));
        assert_eq!(restored.get_voxel(IVec3::new(3, 3, 3)), None);
        assert!(!restored.dirty_ranges.is_empty());
    }

    #[test]
    fn svo_from_bytes_rejects_corrupt_buffers() {
        assert_eq!(
            VoxelWorld::from_bytes(b"short").unwrap_err(),
            SvoIoError::TruncatedHeader
        );
        assert_eq!(
            VoxelWorld::from_bytes(&[0u8; 16]).unwrap_err(),
            SvoIoError::InvalidMagic([0; 4])
        );
    }
}
