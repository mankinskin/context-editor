//! Versioned `.svo` Asset Blueprint container (`AssetBlueprint`, `BlueprintSocket`).
//!
//! Shared asset contract between `apps/level-editor` and `apps/strategy-rpg`:
//! stores a self-contained popcount-packed Block-DAG [`CompressedSvo`] alongside
//! dimensions, ground-contact `origin_anchor`, semantic tags, material palette,
//! and attachment [`BlueprintSocket`]s.
//!
//! # Wire format (little-endian, zero external dependencies)
//! - `0..4`: magic `b"SVOB"`
//! - `4..8`: `format_version: u32` (currently `1`)
//! - `id: String` (`u32` byte len + UTF-8 bytes)
//! - `name: String`
//! - `dimensions: [u32; 3]`
//! - `origin_anchor: [f32; 3]`
//! - `tags: Vec<String>` (`u32` count + strings)
//! - `material_palette: Vec<VoxelMaterial>` (`u32` count + packed `u32`s)
//! - `sockets: Vec<BlueprintSocket>` (`u32` count + `name`, `kind`, `local_pos`, `local_forward`)
//! - `svo`: `max_depth: u32`, `node_count: u32`, `node_count × (child_pointer: u32, color_data: u32)`

use bevy::math::IVec3;

use super::{
    CompressedSvo,
    CompressionStats,
    OctreeNode,
    VoxelMaterial,
    VoxelWorld,
};

pub const BLUEPRINT_FORMAT_VERSION: u32 = 1;
const BLUEPRINT_MAGIC: &[u8; 4] = b"SVOB";

/// Attachment point on an [`AssetBlueprint`] (e.g. turret mount, conveyor port,
/// door anchor, or segmented bone joint).
#[derive(Clone, Debug, PartialEq)]
pub struct BlueprintSocket {
    pub name: String,
    pub kind: String,
    pub local_pos: [f32; 3],
    pub local_forward: [f32; 3],
}

/// Self-contained, reusable voxel asset blueprint.
#[derive(Clone, Debug)]
pub struct AssetBlueprint {
    pub format_version: u32,
    pub id: String,
    pub name: String,
    pub dimensions: [u32; 3],
    pub origin_anchor: [f32; 3],
    pub tags: Vec<String>,
    pub material_palette: Vec<VoxelMaterial>,
    pub sockets: Vec<BlueprintSocket>,
    pub svo: CompressedSvo,
}

/// Errors returned when decoding an [`AssetBlueprint`] binary buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlueprintIoError {
    UnexpectedEof,
    InvalidMagic([u8; 4]),
    UnsupportedVersion(u32),
    InvalidUtf8,
    EmptySvo,
}

impl std::fmt::Display for BlueprintIoError {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        match self {
            Self::UnexpectedEof => write!(f, "unexpected end of blueprint buffer"),
            Self::InvalidMagic(m) => write!(f, "invalid blueprint magic: {m:?}"),
            Self::UnsupportedVersion(v) => {
                write!(f, "unsupported blueprint format version: {v}")
            },
            Self::InvalidUtf8 => write!(f, "invalid UTF-8 string in blueprint"),
            Self::EmptySvo => write!(f, "blueprint SVO payload has zero nodes"),
        }
    }
}

impl std::error::Error for BlueprintIoError {}

impl AssetBlueprint {
    /// Extract all occupied voxels from the inclusive `[min, max]` region of
    /// `world` into a compressed [`AssetBlueprint`].
    ///
    /// Returns `None` if the region contains no occupied voxels or exceeds the
    /// local octree cap (`256³`).
    pub fn from_world_region(
        world: &VoxelWorld,
        min: IVec3,
        max: IVec3,
        id: impl Into<String>,
        name: impl Into<String>,
        tags: Vec<String>,
        sockets: Vec<BlueprintSocket>,
    ) -> Option<Self> {
        let lo = min.min(max);
        let hi = min.max(max);
        let dims = (hi - lo) + IVec3::ONE;
        if dims.x <= 0 || dims.y <= 0 || dims.z <= 0 {
            return None;
        }
        let max_dim = dims.x.max(dims.y).max(dims.z) as u32;
        if max_dim > 256 {
            return None;
        }

        let mut max_depth = 1u32;
        while (1u32 << max_depth) < max_dim {
            max_depth += 1;
        }

        let mut local = VoxelWorld::new(max_depth);
        let mut palette: Vec<VoxelMaterial> = Vec::new();
        let mut occupied = 0usize;

        for x in 0..dims.x {
            for y in 0..dims.y {
                for z in 0..dims.z {
                    let offset = IVec3::new(x, y, z);
                    if let Some(mat) = world.get_voxel(lo + offset) {
                        local.set_voxel(offset, mat);
                        if !palette.contains(&mat) {
                            palette.push(mat);
                        }
                        occupied += 1;
                    }
                }
            }
        }

        if occupied == 0 {
            return None;
        }

        // Propagate average leaf colors up internal octree nodes so hierarchical
        // LOD cutoffs on TLAS instances have valid mip colors at every depth.
        crate::world::svo_lod::propagate_lod_colors(&mut local);

        let svo = CompressedSvo::from_voxel_world(&local);
        Some(Self {
            format_version: BLUEPRINT_FORMAT_VERSION,
            id: id.into(),
            name: name.into(),
            dimensions: [dims.x as u32, dims.y as u32, dims.z as u32],
            origin_anchor: [dims.x as f32 * 0.5, 0.0, dims.z as f32 * 0.5],
            tags,
            material_palette: palette,
            sockets,
            svo,
        })
    }

    /// Collect all occupied `(local_pos, VoxelMaterial)` voxels stored in this
    /// blueprint's [`CompressedSvo`] DAG.
    pub fn collect_voxels(&self) -> Vec<(IVec3, VoxelMaterial)> {
        let mut out = Vec::new();
        if self.svo.nodes.is_empty() {
            return out;
        }
        let mut stack = vec![(0usize, 0u32, IVec3::ZERO)];
        while let Some((idx, depth, origin)) = stack.pop() {
            let Some(&node) = self.svo.nodes.get(idx) else {
                continue;
            };
            if depth >= self.svo.max_depth {
                if node.color_data != 0 {
                    out.push((origin, VoxelMaterial::unpack(node.color_data)));
                }
                continue;
            }
            let mask = node.child_mask();
            if mask == 0 {
                continue;
            }
            let fc = node.first_child_index();
            let half = 1i32 << (self.svo.max_depth - depth - 1);
            for ci in 0..8u8 {
                if (mask & (1 << ci)) != 0 {
                    let rank = (mask & ((1u8 << ci) - 1)).count_ones() as usize;
                    let child_origin = origin
                        + IVec3::new(
                            if (ci & 1) != 0 { half } else { 0 },
                            if (ci & 2) != 0 { half } else { 0 },
                            if (ci & 4) != 0 { half } else { 0 },
                        );
                    stack.push((fc + rank, depth + 1, child_origin));
                }
            }
        }
        out
    }

    /// Serialize this blueprint into a self-contained little-endian `.svo`
    /// blueprint byte buffer.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(128 + self.svo.nodes.len() * 8);
        out.extend_from_slice(BLUEPRINT_MAGIC);
        write_u32(&mut out, self.format_version);
        write_string(&mut out, &self.id);
        write_string(&mut out, &self.name);
        for d in self.dimensions {
            write_u32(&mut out, d);
        }
        for a in self.origin_anchor {
            write_f32(&mut out, a);
        }
        write_u32(&mut out, self.tags.len() as u32);
        for tag in &self.tags {
            write_string(&mut out, tag);
        }
        write_u32(&mut out, self.material_palette.len() as u32);
        for mat in &self.material_palette {
            write_u32(&mut out, mat.pack());
        }
        write_u32(&mut out, self.sockets.len() as u32);
        for sock in &self.sockets {
            write_string(&mut out, &sock.name);
            write_string(&mut out, &sock.kind);
            for p in sock.local_pos {
                write_f32(&mut out, p);
            }
            for f in sock.local_forward {
                write_f32(&mut out, f);
            }
        }
        write_u32(&mut out, self.svo.max_depth);
        write_u32(&mut out, self.svo.nodes.len() as u32);
        for node in &self.svo.nodes {
            write_u32(&mut out, node.child_pointer);
            write_u32(&mut out, node.color_data);
        }
        out
    }

    /// Deserialize an [`AssetBlueprint`] from a `.svo` blueprint byte buffer.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, BlueprintIoError> {
        let mut cur = Cursor::new(bytes);
        let magic: [u8; 4] = cur.read_bytes(4)?.try_into().unwrap();
        if &magic != BLUEPRINT_MAGIC {
            return Err(BlueprintIoError::InvalidMagic(magic));
        }
        let format_version = cur.read_u32()?;
        if format_version != BLUEPRINT_FORMAT_VERSION {
            return Err(BlueprintIoError::UnsupportedVersion(format_version));
        }
        let id = cur.read_string()?;
        let name = cur.read_string()?;
        let dimensions = [cur.read_u32()?, cur.read_u32()?, cur.read_u32()?];
        let origin_anchor = [cur.read_f32()?, cur.read_f32()?, cur.read_f32()?];

        let tag_count = cur.read_u32()? as usize;
        let mut tags = Vec::with_capacity(tag_count.min(1024));
        for _ in 0..tag_count {
            tags.push(cur.read_string()?);
        }

        let pal_count = cur.read_u32()? as usize;
        let mut material_palette = Vec::with_capacity(pal_count.min(1024));
        for _ in 0..pal_count {
            material_palette.push(VoxelMaterial::unpack(cur.read_u32()?));
        }

        let sock_count = cur.read_u32()? as usize;
        let mut sockets = Vec::with_capacity(sock_count.min(256));
        for _ in 0..sock_count {
            let sname = cur.read_string()?;
            let skind = cur.read_string()?;
            let local_pos = [cur.read_f32()?, cur.read_f32()?, cur.read_f32()?];
            let local_forward =
                [cur.read_f32()?, cur.read_f32()?, cur.read_f32()?];
            sockets.push(BlueprintSocket {
                name: sname,
                kind: skind,
                local_pos,
                local_forward,
            });
        }

        let max_depth = cur.read_u32()?;
        let node_count = cur.read_u32()? as usize;
        if node_count == 0 {
            return Err(BlueprintIoError::EmptySvo);
        }
        let mut nodes = Vec::with_capacity(node_count.min(1_000_000));
        for _ in 0..node_count {
            let child_pointer = cur.read_u32()?;
            let color_data = cur.read_u32()?;
            nodes.push(OctreeNode {
                child_pointer,
                color_data,
            });
        }

        let svo = CompressedSvo {
            stats: CompressionStats {
                raw_nodes: nodes.len(),
                compact_nodes: nodes.len(),
                dag_nodes: nodes.len(),
            },
            nodes,
            max_depth,
        };

        Ok(Self {
            format_version,
            id,
            name,
            dimensions,
            origin_anchor,
            tags,
            material_palette,
            sockets,
            svo,
        })
    }
}

// ---------------------------------------------------------------------------
// Binary helpers
// ---------------------------------------------------------------------------

fn write_u32(
    out: &mut Vec<u8>,
    v: u32,
) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn write_f32(
    out: &mut Vec<u8>,
    v: f32,
) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn write_string(
    out: &mut Vec<u8>,
    s: &str,
) {
    write_u32(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn read_bytes(
        &mut self,
        len: usize,
    ) -> Result<&'a [u8], BlueprintIoError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or(BlueprintIoError::UnexpectedEof)?;
        if end > self.data.len() {
            return Err(BlueprintIoError::UnexpectedEof);
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_u32(&mut self) -> Result<u32, BlueprintIoError> {
        let b: [u8; 4] = self.read_bytes(4)?.try_into().unwrap();
        Ok(u32::from_le_bytes(b))
    }

    fn read_f32(&mut self) -> Result<f32, BlueprintIoError> {
        let b: [u8; 4] = self.read_bytes(4)?.try_into().unwrap();
        Ok(f32::from_le_bytes(b))
    }

    fn read_string(&mut self) -> Result<String, BlueprintIoError> {
        let len = self.read_u32()? as usize;
        let bytes = self.read_bytes(len)?;
        std::str::from_utf8(bytes)
            .map(str::to_string)
            .map_err(|_| BlueprintIoError::InvalidUtf8)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blueprint_extract_serialize_deserialize_round_trip() {
        let mut world = VoxelWorld::new(6);
        let stone = VoxelMaterial::new(140, 140, 145, 24);
        let gold = VoxelMaterial::new_metallic(230, 190, 50, 6, true);

        // Build a 3×4×2 asymmetric structure at (20, 10, 15).
        let origin = IVec3::new(20, 10, 15);
        for y in 0..4 {
            world.set_voxel(origin + IVec3::new(0, y, 0), stone);
            world.set_voxel(origin + IVec3::new(2, y, 1), stone);
        }
        world.set_voxel(origin + IVec3::new(1, 3, 0), gold);

        let sockets = vec![BlueprintSocket {
            name: "turret_mount_0".to_string(),
            kind: "turret".to_string(),
            local_pos: [1.5, 4.0, 1.0],
            local_forward: [0.0, 0.0, -1.0],
        }];

        let bp = AssetBlueprint::from_world_region(
            &world,
            origin,
            origin + IVec3::new(2, 3, 1),
            "test-pillar",
            "Test Pillar",
            vec!["building".to_string(), "t1".to_string()],
            sockets.clone(),
        )
        .expect("non-empty region should produce a blueprint");

        assert_eq!(bp.dimensions, [3, 4, 2]);
        assert_eq!(bp.material_palette.len(), 2);
        assert_eq!(bp.sockets, sockets);

        let bytes = bp.to_bytes();
        let decoded =
            AssetBlueprint::from_bytes(&bytes).expect("round-trip decode");
        assert_eq!(decoded.format_version, BLUEPRINT_FORMAT_VERSION);
        assert_eq!(decoded.id, "test-pillar");
        assert_eq!(decoded.name, "Test Pillar");
        assert_eq!(decoded.dimensions, [3, 4, 2]);
        assert_eq!(decoded.tags, vec!["building", "t1"]);
        assert_eq!(decoded.material_palette, bp.material_palette);
        assert_eq!(decoded.sockets, sockets);
        assert_eq!(decoded.svo.nodes, bp.svo.nodes);

        let voxels = decoded.collect_voxels();
        assert_eq!(voxels.len(), 9);
        assert!(voxels.contains(&(IVec3::new(1, 3, 0), gold)));
        assert!(voxels.contains(&(IVec3::new(2, 0, 1), stone)));
    }

    #[test]
    fn blueprint_rejects_corrupt_header_and_empty_region() {
        let world = VoxelWorld::new(5);
        assert!(AssetBlueprint::from_world_region(
            &world,
            IVec3::ZERO,
            IVec3::splat(3),
            "empty",
            "Empty",
            vec![],
            vec![],
        )
        .is_none());

        assert_eq!(
            AssetBlueprint::from_bytes(b"NOPE1234").unwrap_err(),
            BlueprintIoError::InvalidMagic(*b"NOPE")
        );
    }

    #[test]
    fn blueprint_propagates_lod_colors_to_internal_nodes() {
        let mut world = VoxelWorld::new(5);
        let red = VoxelMaterial::new(220, 40, 40, 16);
        let blue = VoxelMaterial::new(40, 60, 220, 16);
        world.set_voxel(IVec3::new(0, 0, 0), red);
        world.set_voxel(IVec3::new(7, 7, 7), blue);

        let bp = AssetBlueprint::from_world_region(
            &world,
            IVec3::ZERO,
            IVec3::splat(7),
            "lod_check",
            "LOD Check",
            vec![],
            vec![],
        )
        .expect("blueprint");

        assert!(bp.svo.max_depth >= 3);
        assert_ne!(
            bp.svo.nodes[0].color_data, 0,
            "internal root node must have non-zero propagated LOD color"
        );
    }

    #[test]
    fn shipped_workspace_svob_assets_decode_with_lod_colors() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/blueprints");
        let entries: Vec<_> = std::fs::read_dir(&dir)
            .expect("read workspace assets/blueprints")
            .flatten()
            .filter(|e| {
                e.path().extension().and_then(|s| s.to_str()) == Some("svob")
            })
            .collect();
        assert!(
            entries.len() >= 13,
            "expected at least 13 shipped .svob files, found {}",
            entries.len()
        );
        for entry in entries {
            let bytes = std::fs::read(entry.path()).expect("read .svob");
            let bp = AssetBlueprint::from_bytes(&bytes).unwrap_or_else(|e| {
                panic!("failed to decode {}: {e}", entry.path().display())
            });
            assert!(
                !bp.svo.nodes.is_empty(),
                "{} has empty SVO",
                entry.path().display()
            );
            assert_ne!(
                bp.svo.nodes[0].color_data, 0,
                "{} root node missing propagated LOD color",
                entry.path().display()
            );
        }
    }
}
