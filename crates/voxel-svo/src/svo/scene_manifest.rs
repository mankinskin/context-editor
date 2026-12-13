//! Versioned Scene / Project Persistence container (`SceneManifest`, `.ctxscene` v2).
//!
//! Shared scene interchange contract between `apps/level-editor` and
//! `apps/strategy-rpg`: bundles the terrain/world [`VoxelWorld`] SVO,
//! external `.svob` [`SceneAssetRef`] URI table (zero embedded asset duplication),
//! dynamic [`SceneVolumeInstance`] transforms + socket links, lights, camera
//! bookmarks, optional player spawn, and app-specific metadata into one
//! zero-dependency little-endian binary blob.
//!
//! # Wire format (little-endian, v2)
//! - `0..4`: magic `b"CTXS"`
//! - `4..8`: `format_version: u32` (`2`)
//! - `name: String` (`u32` len + UTF-8)
//! - `world_svo_bytes: Vec<u8>` (`u32` len + raw `VoxelWorld::to_bytes()` payload)
//! - `asset_refs: Vec<SceneAssetRef>` (`u32` count + `(asset_id, uri, [u8; 32] content_hash)`)
//! - `instances: Vec<SceneVolumeInstance>`
//! - `lights: Vec<SceneLight>`
//! - `camera_bookmarks: Vec<SceneCameraBookmark>`
//! - `player_spawn: Option<ScenePlayerSpawn>` (`u8` tag `0|1` + payload)
//! - `metadata: Vec<(String, String)>` (`u32` count + key/val strings)

use std::collections::HashSet;

use super::{
    SvoIoError,
    VoxelWorld,
};

pub const SCENE_MANIFEST_VERSION: u32 = 2;
const SCENE_MAGIC: &[u8; 4] = b"CTXS";

/// Deterministic 256-bit zero-dependency content fingerprint for `.svob` asset
/// integrity & cache invalidation (four independent FNV-1a 64-bit lanes).
pub fn content_hash_bytes(bytes: &[u8]) -> [u8; 32] {
    const SEEDS: [u64; 4] = [
        0xcbf2_9ce4_8422_2325,
        0xaf63_dc4c_8601_ec8c,
        0x8422_2325_cbf2_9ce4,
        0x1000_0000_01b3_9e37,
    ];
    const PRIMES: [u64; 4] = [
        0x0000_0100_0000_01b3,
        0x0000_0100_0000_01c5,
        0x0000_0100_0000_01d3,
        0x0000_0100_0000_01f7,
    ];
    let mut out = [0u8; 32];
    for lane in 0..4 {
        let mut h = SEEDS[lane];
        for (i, &b) in bytes.iter().enumerate() {
            h ^= u64::from(b).wrapping_add((i as u64).wrapping_mul(lane as u64 + 1));
            h = h.wrapping_mul(PRIMES[lane]);
        }
        out[lane * 8..(lane + 1) * 8].copy_from_slice(&h.to_le_bytes());
    }
    out
}

/// External `.svob` asset reference stored in a `.ctxscene` v2 manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneAssetRef {
    /// Local identifier referenced by [`SceneVolumeInstance::asset_id`].
    pub asset_id: String,
    /// Canonical relative asset URI (e.g. `"blueprints/gothic_watchtower.svob"`).
    pub uri: String,
    /// Content hash of the `.svob` bytes (`[0; 32]` if unset).
    pub content_hash: [u8; 32],
}

impl SceneAssetRef {
    /// Validate that `uri` is a safe relative `.svob` path (no leading `/`,
    /// no backslashes, no `..` traversal segments).
    pub fn is_valid_uri(uri: &str) -> bool {
        if uri.is_empty()
            || uri.starts_with('/')
            || uri.contains('\\')
            || uri.contains(':')
        {
            return false;
        }
        uri.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != "..")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SceneLightKind {
    Directional = 0,
    Point = 1,
}

impl SceneLightKind {
    fn from_u8(v: u8) -> Result<Self, SceneManifestIoError> {
        match v {
            0 => Ok(Self::Directional),
            1 => Ok(Self::Point),
            other => Err(SceneManifestIoError::InvalidLightKind(other)),
        }
    }
}

/// Serializable light descriptor (directional or point).
#[derive(Clone, Debug, PartialEq)]
pub struct SceneLight {
    pub name: String,
    pub kind: SceneLightKind,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub color: [f32; 3],
    pub intensity: f32,
    pub shadows_enabled: bool,
}

/// Serializable dynamic `VoxelVolumeInstance` entry referencing a deduplicated
/// [`AssetBlueprint`] by `asset_id` and optional parent socket attachment.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneVolumeInstance {
    pub id: u32,
    pub name: String,
    pub asset_id: String,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub voxel_scale: f32,
    pub tint: [f32; 4],
    pub flags: u32,
    pub parent_id: Option<u32>,
    pub socket_name: Option<String>,
}

/// Serializable camera bookmark.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneCameraBookmark {
    pub name: String,
    pub position: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub fov_degrees: f32,
}

/// Serializable player spawn pose (`PlayerPawn`).
#[derive(Clone, Debug, PartialEq)]
pub struct ScenePlayerSpawn {
    pub translation: [f32; 3],
    pub yaw: f32,
    pub eye_height: f32,
}

/// Complete versioned scene container shared across `context-editor` apps.
#[derive(Clone, Debug)]
pub struct SceneManifest {
    pub format_version: u32,
    pub name: String,
    pub world_svo_bytes: Vec<u8>,
    pub asset_refs: Vec<SceneAssetRef>,
    pub instances: Vec<SceneVolumeInstance>,
    pub lights: Vec<SceneLight>,
    pub camera_bookmarks: Vec<SceneCameraBookmark>,
    pub player_spawn: Option<ScenePlayerSpawn>,
    pub metadata: Vec<(String, String)>,
}

/// Errors returned when decoding or validating a [`SceneManifest`] binary buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SceneManifestIoError {
    UnexpectedEof,
    InvalidMagic([u8; 4]),
    UnsupportedVersion(u32),
    InvalidUtf8,
    InvalidLightKind(u8),
    InvalidAssetUri(String),
    UnresolvedInstanceAsset {
        instance_name: String,
        asset_id: String,
    },
    WorldSvo(SvoIoError),
}

impl std::fmt::Display for SceneManifestIoError {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        match self {
            Self::UnexpectedEof => write!(f, "unexpected end of scene buffer"),
            Self::InvalidMagic(m) => write!(f, "invalid scene magic: {m:?}"),
            Self::UnsupportedVersion(v) => {
                write!(f, "unsupported scene format version: {v}")
            },
            Self::InvalidUtf8 => write!(f, "invalid UTF-8 string in scene"),
            Self::InvalidLightKind(k) => write!(f, "invalid light kind: {k}"),
            Self::InvalidAssetUri(uri) => {
                write!(f, "invalid external asset URI in scene: '{uri}'")
            },
            Self::UnresolvedInstanceAsset {
                instance_name,
                asset_id,
            } => write!(
                f,
                "instance '{instance_name}' references undeclared asset_id '{asset_id}'"
            ),
            Self::WorldSvo(e) => write!(f, "embedded world SVO error: {e:?}"),
        }
    }
}

impl std::error::Error for SceneManifestIoError {}

/// High-level scene load error returned when restoring a `.ctxscene` into a
/// live app world.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SceneLoadError {
    Manifest(SceneManifestIoError),
    MissingAssets(Vec<String>),
}

impl std::fmt::Display for SceneLoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Manifest(e) => write!(f, "{e}"),
            Self::MissingAssets(uris) => write!(
                f,
                "missing required .svob asset(s): {}",
                uris.join(", ")
            ),
        }
    }
}

impl std::error::Error for SceneLoadError {}

impl SceneManifest {
    /// Construct a new v2 manifest wrapping a [`VoxelWorld`].
    pub fn new(
        name: impl Into<String>,
        world: &VoxelWorld,
    ) -> Self {
        Self {
            format_version: SCENE_MANIFEST_VERSION,
            name: name.into(),
            world_svo_bytes: world.to_bytes(),
            asset_refs: Vec::new(),
            instances: Vec::new(),
            lights: Vec::new(),
            camera_bookmarks: Vec::new(),
            player_spawn: None,
            metadata: Vec::new(),
        }
    }

    /// Validate that every [`SceneAssetRef`] has a well-formed relative URI and
    /// every [`SceneVolumeInstance`] references a declared `asset_id`.
    pub fn validate_refs(&self) -> Result<(), SceneManifestIoError> {
        let mut declared: HashSet<&str> = HashSet::with_capacity(self.asset_refs.len());
        for aref in &self.asset_refs {
            if !SceneAssetRef::is_valid_uri(&aref.uri) {
                return Err(SceneManifestIoError::InvalidAssetUri(
                    aref.uri.clone(),
                ));
            }
            declared.insert(aref.asset_id.as_str());
        }
        for inst in &self.instances {
            if !declared.contains(inst.asset_id.as_str()) {
                return Err(SceneManifestIoError::UnresolvedInstanceAsset {
                    instance_name: inst.name.clone(),
                    asset_id: inst.asset_id.clone(),
                });
            }
        }
        Ok(())
    }

    /// Decode the embedded terrain/world [`VoxelWorld`].
    pub fn decode_world(&self) -> Result<VoxelWorld, SceneManifestIoError> {
        VoxelWorld::from_bytes(&self.world_svo_bytes)
            .map_err(SceneManifestIoError::WorldSvo)
    }

    /// Serialize this manifest into a self-contained `.ctxscene` byte buffer.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.world_svo_bytes.len() + 512);
        out.extend_from_slice(SCENE_MAGIC);
        write_u32(&mut out, self.format_version);
        write_str(&mut out, &self.name);
        write_bytes(&mut out, &self.world_svo_bytes);

        write_u32(&mut out, self.asset_refs.len() as u32);
        for aref in &self.asset_refs {
            write_str(&mut out, &aref.asset_id);
            write_str(&mut out, &aref.uri);
            out.extend_from_slice(&aref.content_hash);
        }

        write_u32(&mut out, self.instances.len() as u32);
        for inst in &self.instances {
            write_u32(&mut out, inst.id);
            write_str(&mut out, &inst.name);
            write_str(&mut out, &inst.asset_id);
            write_f32x3(&mut out, inst.translation);
            write_f32x4(&mut out, inst.rotation);
            write_f32x3(&mut out, inst.scale);
            write_f32(&mut out, inst.voxel_scale);
            write_f32x4(&mut out, inst.tint);
            write_u32(&mut out, inst.flags);
            match inst.parent_id {
                Some(pid) => {
                    out.push(1);
                    write_u32(&mut out, pid);
                },
                None => out.push(0),
            }
            match &inst.socket_name {
                Some(s) => {
                    out.push(1);
                    write_str(&mut out, s);
                },
                None => out.push(0),
            }
        }

        write_u32(&mut out, self.lights.len() as u32);
        for light in &self.lights {
            write_str(&mut out, &light.name);
            out.push(light.kind as u8);
            write_f32x3(&mut out, light.translation);
            write_f32x4(&mut out, light.rotation);
            write_f32x3(&mut out, light.color);
            write_f32(&mut out, light.intensity);
            out.push(u8::from(light.shadows_enabled));
        }

        write_u32(&mut out, self.camera_bookmarks.len() as u32);
        for bm in &self.camera_bookmarks {
            write_str(&mut out, &bm.name);
            write_f32x3(&mut out, bm.position);
            write_f32(&mut out, bm.yaw);
            write_f32(&mut out, bm.pitch);
            write_f32(&mut out, bm.fov_degrees);
        }

        match &self.player_spawn {
            Some(ps) => {
                out.push(1);
                write_f32x3(&mut out, ps.translation);
                write_f32(&mut out, ps.yaw);
                write_f32(&mut out, ps.eye_height);
            },
            None => out.push(0),
        }

        write_u32(&mut out, self.metadata.len() as u32);
        for (k, v) in &self.metadata {
            write_str(&mut out, k);
            write_str(&mut out, v);
        }

        out
    }

    /// Deserialize a [`SceneManifest`] from a `.ctxscene` byte buffer.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SceneManifestIoError> {
        let mut cursor = 0usize;
        let magic = read_exact::<4>(bytes, &mut cursor)?;
        if &magic != SCENE_MAGIC {
            return Err(SceneManifestIoError::InvalidMagic(magic));
        }
        let format_version = read_u32(bytes, &mut cursor)?;
        if format_version != SCENE_MANIFEST_VERSION {
            return Err(SceneManifestIoError::UnsupportedVersion(format_version));
        }
        let name = read_str(bytes, &mut cursor)?;
        let world_svo_bytes = read_bytes(bytes, &mut cursor)?;

        let ref_count = read_u32(bytes, &mut cursor)? as usize;
        let mut asset_refs = Vec::with_capacity(ref_count.min(4096));
        for _ in 0..ref_count {
            let asset_id = read_str(bytes, &mut cursor)?;
            let uri = read_str(bytes, &mut cursor)?;
            let content_hash = read_exact::<32>(bytes, &mut cursor)?;
            asset_refs.push(SceneAssetRef {
                asset_id,
                uri,
                content_hash,
            });
        }

        let inst_count = read_u32(bytes, &mut cursor)? as usize;
        let mut instances = Vec::with_capacity(inst_count.min(8192));
        for _ in 0..inst_count {
            let id = read_u32(bytes, &mut cursor)?;
            let inst_name = read_str(bytes, &mut cursor)?;
            let asset_id = read_str(bytes, &mut cursor)?;
            let translation = read_f32x3(bytes, &mut cursor)?;
            let rotation = read_f32x4(bytes, &mut cursor)?;
            let scale = read_f32x3(bytes, &mut cursor)?;
            let voxel_scale = read_f32(bytes, &mut cursor)?;
            let tint = read_f32x4(bytes, &mut cursor)?;
            let flags = read_u32(bytes, &mut cursor)?;
            let parent_id = if read_u8(bytes, &mut cursor)? != 0 {
                Some(read_u32(bytes, &mut cursor)?)
            } else {
                None
            };
            let socket_name = if read_u8(bytes, &mut cursor)? != 0 {
                Some(read_str(bytes, &mut cursor)?)
            } else {
                None
            };
            instances.push(SceneVolumeInstance {
                id,
                name: inst_name,
                asset_id,
                translation,
                rotation,
                scale,
                voxel_scale,
                tint,
                flags,
                parent_id,
                socket_name,
            });
        }

        let light_count = read_u32(bytes, &mut cursor)? as usize;
        let mut lights = Vec::with_capacity(light_count.min(1024));
        for _ in 0..light_count {
            let light_name = read_str(bytes, &mut cursor)?;
            let kind = SceneLightKind::from_u8(read_u8(bytes, &mut cursor)?)?;
            let translation = read_f32x3(bytes, &mut cursor)?;
            let rotation = read_f32x4(bytes, &mut cursor)?;
            let color = read_f32x3(bytes, &mut cursor)?;
            let intensity = read_f32(bytes, &mut cursor)?;
            let shadows_enabled = read_u8(bytes, &mut cursor)? != 0;
            lights.push(SceneLight {
                name: light_name,
                kind,
                translation,
                rotation,
                color,
                intensity,
                shadows_enabled,
            });
        }

        let bm_count = read_u32(bytes, &mut cursor)? as usize;
        let mut camera_bookmarks = Vec::with_capacity(bm_count.min(256));
        for _ in 0..bm_count {
            let bm_name = read_str(bytes, &mut cursor)?;
            let position = read_f32x3(bytes, &mut cursor)?;
            let yaw = read_f32(bytes, &mut cursor)?;
            let pitch = read_f32(bytes, &mut cursor)?;
            let fov_degrees = read_f32(bytes, &mut cursor)?;
            camera_bookmarks.push(SceneCameraBookmark {
                name: bm_name,
                position,
                yaw,
                pitch,
                fov_degrees,
            });
        }

        let player_spawn = if read_u8(bytes, &mut cursor)? != 0 {
            Some(ScenePlayerSpawn {
                translation: read_f32x3(bytes, &mut cursor)?,
                yaw: read_f32(bytes, &mut cursor)?,
                eye_height: read_f32(bytes, &mut cursor)?,
            })
        } else {
            None
        };

        let meta_count = read_u32(bytes, &mut cursor)? as usize;
        let mut metadata = Vec::with_capacity(meta_count.min(1024));
        for _ in 0..meta_count {
            let k = read_str(bytes, &mut cursor)?;
            let v = read_str(bytes, &mut cursor)?;
            metadata.push((k, v));
        }

        let manifest = Self {
            format_version,
            name,
            world_svo_bytes,
            asset_refs,
            instances,
            lights,
            camera_bookmarks,
            player_spawn,
            metadata,
        };
        manifest.validate_refs()?;
        Ok(manifest)
    }
}

// ---------------------------------------------------------------------------
// Little-endian wire helpers
// ---------------------------------------------------------------------------

fn write_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn write_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn write_f32x3(out: &mut Vec<u8>, v: [f32; 3]) {
    for c in v {
        write_f32(out, c);
    }
}

fn write_f32x4(out: &mut Vec<u8>, v: [f32; 4]) {
    for c in v {
        write_f32(out, c);
    }
}

fn write_bytes(out: &mut Vec<u8>, b: &[u8]) {
    write_u32(out, b.len() as u32);
    out.extend_from_slice(b);
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    write_bytes(out, s.as_bytes());
}

fn read_exact<const N: usize>(
    bytes: &[u8],
    cursor: &mut usize,
) -> Result<[u8; N], SceneManifestIoError> {
    let end = cursor
        .checked_add(N)
        .ok_or(SceneManifestIoError::UnexpectedEof)?;
    if end > bytes.len() {
        return Err(SceneManifestIoError::UnexpectedEof);
    }
    let mut arr = [0u8; N];
    arr.copy_from_slice(&bytes[*cursor..end]);
    *cursor = end;
    Ok(arr)
}

fn read_u8(
    bytes: &[u8],
    cursor: &mut usize,
) -> Result<u8, SceneManifestIoError> {
    Ok(read_exact::<1>(bytes, cursor)?[0])
}

fn read_u32(
    bytes: &[u8],
    cursor: &mut usize,
) -> Result<u32, SceneManifestIoError> {
    Ok(u32::from_le_bytes(read_exact::<4>(bytes, cursor)?))
}

fn read_f32(
    bytes: &[u8],
    cursor: &mut usize,
) -> Result<f32, SceneManifestIoError> {
    Ok(f32::from_le_bytes(read_exact::<4>(bytes, cursor)?))
}

fn read_f32x3(
    bytes: &[u8],
    cursor: &mut usize,
) -> Result<[f32; 3], SceneManifestIoError> {
    Ok([
        read_f32(bytes, cursor)?,
        read_f32(bytes, cursor)?,
        read_f32(bytes, cursor)?,
    ])
}

fn read_f32x4(
    bytes: &[u8],
    cursor: &mut usize,
) -> Result<[f32; 4], SceneManifestIoError> {
    Ok([
        read_f32(bytes, cursor)?,
        read_f32(bytes, cursor)?,
        read_f32(bytes, cursor)?,
        read_f32(bytes, cursor)?,
    ])
}

fn read_bytes(
    bytes: &[u8],
    cursor: &mut usize,
) -> Result<Vec<u8>, SceneManifestIoError> {
    let len = read_u32(bytes, cursor)? as usize;
    let end = cursor
        .checked_add(len)
        .ok_or(SceneManifestIoError::UnexpectedEof)?;
    if end > bytes.len() {
        return Err(SceneManifestIoError::UnexpectedEof);
    }
    let slice = bytes[*cursor..end].to_vec();
    *cursor = end;
    Ok(slice)
}

fn read_str(
    bytes: &[u8],
    cursor: &mut usize,
) -> Result<String, SceneManifestIoError> {
    let raw = read_bytes(bytes, cursor)?;
    String::from_utf8(raw).map_err(|_| SceneManifestIoError::InvalidUtf8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::svo::{
        AssetBlueprint,
        BlueprintSocket,
        VoxelMaterial,
        VOLUME_FLAGS_DEFAULT,
    };
    use bevy::math::IVec3;

    #[test]
    fn scene_manifest_v2_round_trip_preserves_asset_refs_instances_and_spawn() {
        let mut world = VoxelWorld::new(5);
        let stone = VoxelMaterial::new(140, 145, 150, 22);
        let gold = VoxelMaterial::new(230, 190, 60, 4);
        for x in 0..4 {
            for z in 0..4 {
                world.set_voxel(IVec3::new(x, 0, z), stone);
            }
        }
        world.set_voxel(IVec3::new(1, 1, 1), gold);

        let bp = AssetBlueprint::from_world_region(
            &world,
            IVec3::new(0, 0, 0),
            IVec3::new(2, 1, 2),
            "crate-01",
            "Supply Crate",
            vec!["prop".into()],
            vec![BlueprintSocket {
                name: "top_mount".into(),
                kind: "mount".into(),
                local_pos: [1.5, 2.0, 1.5],
                local_forward: [0.0, 1.0, 0.0],
            }],
        )
        .expect("extract blueprint");
        let bp_hash = content_hash_bytes(&bp.to_bytes());

        let mut manifest = SceneManifest::new("Test Outpost", &world);
        manifest.asset_refs.push(SceneAssetRef {
            asset_id: "crate-01".into(),
            uri: "blueprints/supply_crate.svob".into(),
            content_hash: bp_hash,
        });
        manifest.instances.push(SceneVolumeInstance {
            id: 0,
            name: "Crate Base".into(),
            asset_id: "crate-01".into(),
            translation: [10.0, 2.0, 14.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
            voxel_scale: 1.0,
            tint: [1.0, 1.0, 1.0, 1.0],
            flags: VOLUME_FLAGS_DEFAULT,
            parent_id: None,
            socket_name: None,
        });
        manifest.instances.push(SceneVolumeInstance {
            id: 1,
            name: "Mounted Crate".into(),
            asset_id: "crate-01".into(),
            translation: [1.5, 2.0, 1.5],
            rotation: [0.0, 0.7071, 0.0, 0.7071],
            scale: [0.5, 0.5, 0.5],
            voxel_scale: 1.0,
            tint: [1.0, 0.9, 0.8, 1.0],
            flags: VOLUME_FLAGS_DEFAULT,
            parent_id: Some(0),
            socket_name: Some("top_mount".into()),
        });
        manifest.lights.push(SceneLight {
            name: "Sun".into(),
            kind: SceneLightKind::Directional,
            translation: [0.0, 50.0, 0.0],
            rotation: [-0.3, 0.2, 0.0, 0.93],
            color: [1.0, 0.96, 0.9],
            intensity: 12000.0,
            shadows_enabled: true,
        });
        manifest.camera_bookmarks.push(SceneCameraBookmark {
            name: "Overview".into(),
            position: [16.0, 12.0, 24.0],
            yaw: 0.4,
            pitch: -0.35,
            fov_degrees: 65.0,
        });
        manifest.player_spawn = Some(ScenePlayerSpawn {
            translation: [2.0, 3.0, 2.0],
            yaw: 1.57,
            eye_height: 0.65,
        });
        manifest
            .metadata
            .push(("authored_by".into(), "level-editor".into()));

        let bytes = manifest.to_bytes();
        let decoded =
            SceneManifest::from_bytes(&bytes).expect("round-trip decode");
        assert_eq!(decoded.format_version, SCENE_MANIFEST_VERSION);
        assert_eq!(decoded.name, "Test Outpost");
        assert_eq!(decoded.asset_refs.len(), 1);
        assert_eq!(decoded.asset_refs[0].asset_id, "crate-01");
        assert_eq!(decoded.asset_refs[0].uri, "blueprints/supply_crate.svob");
        assert_eq!(decoded.asset_refs[0].content_hash, bp_hash);
        assert_eq!(decoded.instances, manifest.instances);
        assert_eq!(decoded.lights, manifest.lights);
        assert_eq!(decoded.camera_bookmarks, manifest.camera_bookmarks);
        assert_eq!(decoded.player_spawn, manifest.player_spawn);
        assert_eq!(decoded.metadata, manifest.metadata);

        let decoded_world = decoded.decode_world().expect("decode world SVO");
        assert_eq!(decoded_world.get_voxel(IVec3::new(1, 1, 1)), Some(gold));
        assert_eq!(decoded_world.get_voxel(IVec3::new(3, 0, 3)), Some(stone));
    }

    #[test]
    fn scene_manifest_v2_rejects_traversal_uri_and_unresolved_instance_ref() {
        let world = VoxelWorld::new(4);

        let mut bad_uri = SceneManifest::new("Bad URI", &world);
        bad_uri.asset_refs.push(SceneAssetRef {
            asset_id: "a".into(),
            uri: "../secrets.svob".into(),
            content_hash: [0; 32],
        });
        assert!(matches!(
            SceneManifest::from_bytes(&bad_uri.to_bytes()),
            Err(SceneManifestIoError::InvalidAssetUri(_))
        ));

        let mut dangling = SceneManifest::new("Dangling Ref", &world);
        dangling.instances.push(SceneVolumeInstance {
            id: 0,
            name: "Orphan".into(),
            asset_id: "missing-id".into(),
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            voxel_scale: 1.0,
            tint: [1.0; 4],
            flags: VOLUME_FLAGS_DEFAULT,
            parent_id: None,
            socket_name: None,
        });
        assert!(matches!(
            SceneManifest::from_bytes(&dangling.to_bytes()),
            Err(SceneManifestIoError::UnresolvedInstanceAsset { .. })
        ));
    }

    #[test]
    fn scene_manifest_rejects_bad_magic_and_version() {
        assert_eq!(
            SceneManifest::from_bytes(b"NOPE\x01\0\0\0").unwrap_err(),
            SceneManifestIoError::InvalidMagic(*b"NOPE")
        );
        assert_eq!(
            SceneManifest::from_bytes(b"CTXS\x99\0\0\0").unwrap_err(),
            SceneManifestIoError::UnsupportedVersion(0x99)
        );
    }
}
