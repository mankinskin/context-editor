//! Transform-invariant dynamic voxel volume assets and instances (Task 2.7b.1).
//!
//! `VoxelVolumeAsset` holds a compact rest-pose popcount-packed [`CompressedSvo`]
//! alongside tight local bounds, `origin_anchor`, material palette, and
//! [`BlueprintSocket`]s. Multiple [`VoxelVolumeInstance`] entities can share one
//! `Handle<VoxelVolumeAsset>` at arbitrary world transforms and `voxel_scale`s;
//! edits trigger Copy-on-Write (CoW) via [`fork_volume_asset_for_edit`], lazily
//! materializing `mutable_world`, re-compressing `svo`, and incrementing
//! `revision` so GPU slabs and Rapier colliders refresh automatically.

use bevy::{
    asset::{
        io::Reader,
        AssetLoader,
        LoadContext,
    },
    prelude::*,
};

use super::{
    AssetBlueprint,
    BlueprintIoError,
    BLUEPRINT_FORMAT_VERSION,
    BlueprintSocket,
    CompressedSvo,
    VoxelMaterial,
    VoxelWorld,
};

// ---------------------------------------------------------------------------
// Instance flag bits (shared with `GpuVoxelInstance::flags` in WGSL)
// ---------------------------------------------------------------------------

/// Entity casts shadows in primary/shadow ray-march passes.
pub const VOLUME_FLAG_CAST_SHADOWS: u32 = 1 << 0;
/// Reserved for Phase 1B/4 analytical ray bending (swaying foliage).
pub const VOLUME_FLAG_ENABLE_RAY_BEND: u32 = 1 << 1;
/// Entity participates in Rapier compound collider generation.
pub const VOLUME_FLAG_COLLIDABLE: u32 = 1 << 2;
/// Blueprint / placement preview ghost tint & grid overlay.
pub const VOLUME_FLAG_GHOST: u32 = 1 << 3;
/// Selection / hover highlight rim & emissive accent.
pub const VOLUME_FLAG_HIGHLIGHT: u32 = 1 << 4;

/// Default instance flags: casts shadows and generates colliders.
pub const VOLUME_FLAGS_DEFAULT: u32 =
    VOLUME_FLAG_CAST_SHADOWS | VOLUME_FLAG_COLLIDABLE;

// ---------------------------------------------------------------------------
// VoxelVolumeAsset
// ---------------------------------------------------------------------------

/// Reusable, rest-pose local voxel volume asset stored as a popcount-packed
/// Block-DAG [`CompressedSvo`].
#[derive(Asset, TypePath, Clone, Debug)]
pub struct VoxelVolumeAsset {
    /// Immutable rest-pose popcount-packed Block-DAG.
    pub svo: CompressedSvo,
    /// Lazily materialized mutable 8-slot octree created on the first CoW edit.
    pub mutable_world: Option<VoxelWorld>,
    /// Occupied voxel extent `(dx, dy, dz)` in local integer coordinates.
    pub dimensions: UVec3,
    /// Local pivot / ground-contact offset in local voxel units (matches
    /// [`AssetBlueprint::origin_anchor`]).
    pub origin_anchor: Vec3,
    /// Palette metadata preserved across blueprint round-trips.
    pub material_palette: Vec<VoxelMaterial>,
    /// Attachment points for multi-part segmented bone rigs, turrets, and props.
    pub sockets: Vec<BlueprintSocket>,
    /// Tight local-space AABB min in local voxel units relative to `origin_anchor`.
    pub local_aabb_min: Vec3,
    /// Tight local-space AABB max in local voxel units relative to `origin_anchor`.
    pub local_aabb_max: Vec3,
    /// Monotonically incremented on every mutation so GPU slab uploads and
    /// Rapier collider syncs know exactly when to refresh.
    pub revision: u64,
    /// Canonical relative `.svob` asset URI (e.g. `"blueprints/gothic_watchtower.svob"`)
    /// when loaded from or saved to the shared asset store. `None` for unsaved
    /// procedural or CoW-forked assets.
    pub source_uri: Option<String>,
    /// `true` when local voxel edits have been applied since the asset was
    /// loaded from or saved to `source_uri`.
    pub source_dirty: bool,
}

impl VoxelVolumeAsset {
    /// Side length of the local SVO cube in local voxel units (`2^max_depth`).
    #[inline]
    pub fn svo_side(&self) -> f32 {
        (1u32 << self.svo.max_depth) as f32
    }

    /// Construct a [`VoxelVolumeAsset`] from an [`AssetBlueprint`].
    pub fn from_blueprint(bp: &AssetBlueprint) -> Self {
        let dims = UVec3::from_array(bp.dimensions);
        let origin_anchor = Vec3::from_array(bp.origin_anchor);
        let mut asset = Self {
            svo: bp.svo.clone(),
            mutable_world: None,
            dimensions: dims,
            origin_anchor,
            material_palette: bp.material_palette.clone(),
            sockets: bp.sockets.clone(),
            local_aabb_min: -origin_anchor,
            local_aabb_max: dims.as_vec3() - origin_anchor,
            revision: 1,
            source_uri: None,
            source_dirty: false,
        };
        asset.recompute_local_aabb();
        asset
    }

    /// Attach a canonical relative `.svob` URI and mark the asset clean.
    pub fn with_source_uri(mut self, uri: impl Into<String>) -> Self {
        self.source_uri = Some(uri.into());
        self.source_dirty = false;
        self
    }

    /// Record that this asset has been persisted to `uri` and clear `source_dirty`.
    pub fn mark_saved(&mut self, uri: impl Into<String>) {
        self.source_uri = Some(uri.into());
        self.source_dirty = false;
    }

    /// Convert this volume asset back into a serializable [`AssetBlueprint`].
    pub fn to_blueprint(
        &self,
        id: impl Into<String>,
        name: impl Into<String>,
        tags: Vec<String>,
    ) -> AssetBlueprint {
        AssetBlueprint {
            format_version: BLUEPRINT_FORMAT_VERSION,
            id: id.into(),
            name: name.into(),
            dimensions: self.dimensions.to_array(),
            origin_anchor: self.origin_anchor.to_array(),
            tags,
            material_palette: self.material_palette.clone(),
            sockets: self.sockets.clone(),
            svo: self.svo.clone(),
        }
    }

    /// Extract all occupied voxels in the inclusive `[min, max]` region of
    /// `world` into a compact local [`VoxelVolumeAsset`] with tight `max_depth`
    /// (`ceil(log2(max_dim)).clamp(1, 8)`).
    ///
    /// Returns `None` if the region has no occupied voxels or exceeds `256³`.
    pub fn from_world_region(
        world: &VoxelWorld,
        min: IVec3,
        max: IVec3,
    ) -> Option<Self> {
        let bp = AssetBlueprint::from_world_region(
            world,
            min,
            max,
            "detached",
            "Detached Voxel Entity",
            Vec::new(),
            Vec::new(),
        )?;
        Some(Self::from_blueprint(&bp))
    }

    /// Collect all occupied `(local_pos, VoxelMaterial)` voxels in this asset.
    pub fn collect_voxels(&self) -> Vec<(IVec3, VoxelMaterial)> {
        collect_compressed_svo_voxels(&self.svo)
    }

    /// Look up the voxel material at integer local coordinates `local_pos`.
    #[inline]
    pub fn get_local_voxel(&self, local_pos: IVec3) -> Option<VoxelMaterial> {
        self.svo.get_voxel(local_pos)
    }

    /// Ensure `mutable_world` is materialized from `self.svo` and return a
    /// mutable reference to it.
    pub fn ensure_mutable_world(&mut self) -> &mut VoxelWorld {
        if self.mutable_world.is_none() {
            let mut w = VoxelWorld::new(self.svo.max_depth);
            for (pos, mat) in collect_compressed_svo_voxels(&self.svo) {
                w.set_voxel(pos, mat);
            }
            self.mutable_world = Some(w);
        }
        self.mutable_world.as_mut().unwrap()
    }

    /// Apply a single local voxel edit (`Some(mat)` to set, `None` to remove),
    /// re-compress `svo`, recompute tight `local_aabb`, and increment `revision`.
    ///
    /// Returns `true` if the voxel actually changed.
    pub fn set_local_voxel(
        &mut self,
        local_pos: IVec3,
        mat: Option<VoxelMaterial>,
    ) -> bool {
        let side = 1i32 << self.svo.max_depth;
        if local_pos.x < 0
            || local_pos.y < 0
            || local_pos.z < 0
            || local_pos.x >= side
            || local_pos.y >= side
            || local_pos.z >= side
        {
            return false;
        }
        if self.svo.get_voxel(local_pos) == mat {
            return false;
        }
        let world = self.ensure_mutable_world();
        match mat {
            Some(m) => {
                world.set_voxel(local_pos, m);
                if !self.material_palette.contains(&m) {
                    self.material_palette.push(m);
                }
            },
            None => {
                world.remove_voxel(local_pos);
            },
        }
        self.rebuild_from_mutable();
        true
    }

    /// Apply a batch of local voxel edits, re-compressing `svo` only once at
    /// the end. Returns the number of voxels that actually changed.
    pub fn apply_local_edits<I>(&mut self, edits: I) -> usize
    where
        I: IntoIterator<Item = (IVec3, Option<VoxelMaterial>)>,
    {
        let side = 1i32 << self.svo.max_depth;
        let mut changed = 0usize;
        let mut new_mats: Vec<VoxelMaterial> = Vec::new();
        {
            let world = self.ensure_mutable_world();
            for (pos, mat) in edits {
                if pos.x < 0
                    || pos.y < 0
                    || pos.z < 0
                    || pos.x >= side
                    || pos.y >= side
                    || pos.z >= side
                {
                    continue;
                }
                if world.get_voxel(pos) == mat {
                    continue;
                }
                match mat {
                    Some(m) => {
                        world.set_voxel(pos, m);
                        new_mats.push(m);
                    },
                    None => {
                        world.remove_voxel(pos);
                    },
                }
                changed += 1;
            }
        }
        if changed > 0 {
            for m in new_mats {
                if !self.material_palette.contains(&m) {
                    self.material_palette.push(m);
                }
            }
            self.rebuild_from_mutable();
        }
        changed
    }

    /// Re-compress `svo` from `mutable_world`, recompute tight bounds, and
    /// bump `revision`.
    pub fn rebuild_from_mutable(&mut self) {
        if let Some(world) = self.mutable_world.as_mut() {
            crate::world::svo_lod::propagate_lod_colors(world);
            self.svo = CompressedSvo::from_voxel_world(world);
        }
        self.recompute_local_aabb();
        self.revision = self.revision.wrapping_add(1);
        self.source_dirty = true;
    }

    /// Recompute `local_aabb_min`, `local_aabb_max`, and `dimensions` from
    /// occupied voxels in `self.svo`.
    pub fn recompute_local_aabb(&mut self) {
        let voxels = collect_compressed_svo_voxels(&self.svo);
        if voxels.is_empty() {
            self.local_aabb_min = Vec3::ZERO;
            self.local_aabb_max = Vec3::ZERO;
            return;
        }
        let mut vmin = IVec3::splat(i32::MAX);
        let mut vmax = IVec3::splat(i32::MIN);
        for (p, _) in voxels {
            vmin = vmin.min(p);
            vmax = vmax.max(p);
        }
        let max_excl = vmax + IVec3::ONE;
        self.local_aabb_min = vmin.as_vec3() - self.origin_anchor;
        self.local_aabb_max = max_excl.as_vec3() - self.origin_anchor;
        self.dimensions = UVec3::new(
            max_excl.x.max(0) as u32,
            max_excl.y.max(0) as u32,
            max_excl.z.max(0) as u32,
        );
    }

    /// Single authoritative transform mapping world space → normalized `[0, 1]³`
    /// local SVO space, respecting `origin_anchor`, `voxel_scale`, and
    /// `2^max_depth` side length.
    ///
    /// Both CPU raycasting ([`raycast_volume_instance`]) and GPU TLAS shader
    /// traversal (`GpuVoxelInstance::world_to_local_svo`) use this matrix so
    /// picking and rendering agree to floating-point precision.
    pub fn world_to_local_svo_matrix(
        &self,
        global_tf: &GlobalTransform,
        voxel_scale: f32,
    ) -> Mat4 {
        let side = self.svo_side().max(1.0);
        let scale = voxel_scale.max(1e-6);
        let inv_span = 1.0 / (scale * side);
        let entity_to_svo = Mat4::from_translation(self.origin_anchor / side)
            * Mat4::from_scale(Vec3::splat(inv_span));
        entity_to_svo * global_tf.to_matrix().inverse()
    }

    /// Upper 3×3 inverse-transpose matrix transforming local SVO normals into
    /// world space (normalize after multiplying).
    #[inline]
    pub fn local_to_world_normal_matrix(world_to_local_svo: Mat4) -> Mat3 {
        Mat3::from_mat4(world_to_local_svo).transpose()
    }

    /// Entity-local AABB `(min, max)` in entity meters (before `GlobalTransform`).
    #[inline]
    pub fn entity_local_aabb(&self, voxel_scale: f32) -> (Vec3, Vec3) {
        let s = voxel_scale.max(1e-6);
        (self.local_aabb_min * s, self.local_aabb_max * s)
    }

    /// World-space AABB `(min, max)` obtained by transforming the 8 corners of
    /// [`Self::entity_local_aabb`] by `global_tf`.
    pub fn world_aabb(
        &self,
        global_tf: &GlobalTransform,
        voxel_scale: f32,
    ) -> (Vec3, Vec3) {
        let (lmin, lmax) = self.entity_local_aabb(voxel_scale);
        let m = global_tf.to_matrix();
        let mut wmin = Vec3::splat(f32::INFINITY);
        let mut wmax = Vec3::splat(f32::NEG_INFINITY);
        for ix in 0..2 {
            let x = if ix == 0 { lmin.x } else { lmax.x };
            for iy in 0..2 {
                let y = if iy == 0 { lmin.y } else { lmax.y };
                for iz in 0..2 {
                    let z = if iz == 0 { lmin.z } else { lmax.z };
                    let wp = m.transform_point3(Vec3::new(x, y, z));
                    wmin = wmin.min(wp);
                    wmax = wmax.max(wp);
                }
            }
        }
        (wmin, wmax)
    }
}

// ---------------------------------------------------------------------------
// VoxelVolumeInstance
// ---------------------------------------------------------------------------

/// Dynamic, transform-invariant voxel entity referencing a shared
/// [`VoxelVolumeAsset`].
#[derive(Component, Clone, Debug)]
pub struct VoxelVolumeInstance {
    /// Shared asset handle (zero-copy across identical instances until edited).
    pub asset: Handle<VoxelVolumeAsset>,
    /// World meters per local voxel (`1.0` matches static world grid; `0.01`
    /// supports 1 cm tabletop props without deepening the global SVO).
    pub voxel_scale: f32,
    /// Per-instance RGB multiplier + blend weight (`[1.0, 1.0, 1.0, 1.0]`).
    pub tint: [f32; 4],
    /// Bitfield: see [`VOLUME_FLAG_CAST_SHADOWS`], [`VOLUME_FLAG_ENABLE_RAY_BEND`],
    /// [`VOLUME_FLAG_COLLIDABLE`].
    pub flags: u32,
    /// Reserved `[amp_x, amp_z, freq, height_inv]` for analytical ray bending.
    pub bend_params: [f32; 4],
}

impl VoxelVolumeInstance {
    /// Create a new instance with default `voxel_scale = 1.0`, neutral tint,
    /// shadows + collisions enabled.
    pub fn new(asset: Handle<VoxelVolumeAsset>) -> Self {
        Self {
            asset,
            voxel_scale: 1.0,
            tint: [1.0, 1.0, 1.0, 1.0],
            flags: VOLUME_FLAGS_DEFAULT,
            bend_params: [0.0; 4],
        }
    }

    #[inline]
    pub fn casts_shadows(&self) -> bool {
        (self.flags & VOLUME_FLAG_CAST_SHADOWS) != 0
    }

    #[inline]
    pub fn is_collidable(&self) -> bool {
        (self.flags & VOLUME_FLAG_COLLIDABLE) != 0
    }

    #[inline]
    pub fn has_ray_bend(&self) -> bool {
        (self.flags & VOLUME_FLAG_ENABLE_RAY_BEND) != 0
    }
}

/// Error returned by [`SvobAssetLoader`] when reading or decoding a `.svob` file.
#[derive(Debug)]
pub enum SvobAssetLoaderError {
    Io(std::io::Error),
    Decode(BlueprintIoError),
}

impl std::fmt::Display for SvobAssetLoaderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "failed to read .svob asset: {e}"),
            Self::Decode(e) => write!(f, "failed to decode .svob asset: {e}"),
        }
    }
}

impl std::error::Error for SvobAssetLoaderError {}

/// Bevy [`AssetLoader`] decoding `.svob` [`AssetBlueprint`] files directly
/// into [`VoxelVolumeAsset`] handles with `source_uri` provenance preserved.
#[derive(Default, TypePath)]
pub struct SvobAssetLoader;

impl AssetLoader for SvobAssetLoader {
    type Asset = VoxelVolumeAsset;
    type Settings = ();
    type Error = SvobAssetLoaderError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &Self::Settings,
        load_context: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader
            .read_to_end(&mut bytes)
            .await
            .map_err(SvobAssetLoaderError::Io)?;
        let bp = AssetBlueprint::from_bytes(&bytes)
            .map_err(SvobAssetLoaderError::Decode)?;
        let uri = load_context
            .path()
            .path()
            .to_string_lossy()
            .replace('\\', "/");
        Ok(VoxelVolumeAsset::from_blueprint(&bp).with_source_uri(uri))
    }

    fn extensions(&self) -> &[&str] {
        &["svob"]
    }
}

/// Registers [`VoxelVolumeAsset`] and its `.svob` [`SvobAssetLoader`].
pub struct VoxelVolumePlugin;

impl Plugin for VoxelVolumePlugin {
    fn build(&self, app: &mut App) {
        app.init_asset::<VoxelVolumeAsset>()
            .init_asset_loader::<SvobAssetLoader>();
    }
}

// ---------------------------------------------------------------------------
// Copy-on-Write (CoW) Fork Helper
// ---------------------------------------------------------------------------

/// Ensure `instance` owns a unique [`VoxelVolumeAsset`] before mutating it.
///
/// - If `ref_count_is_shared` is `true`, clones the underlying
///   [`VoxelVolumeAsset`] into a new `Handle<VoxelVolumeAsset>`, clears its
///   `source_uri` (since the fork is now a distinct unsaved variant), assigns
///   it to `instance.asset`, materializes `mutable_world`, and returns `&mut`.
/// - If `ref_count_is_shared` is `false`, marks `source_dirty`, materializes
///   `mutable_world` in place, and returns `&mut`.
pub fn fork_volume_asset_for_edit<'a>(
    instance: &mut VoxelVolumeInstance,
    assets: &'a mut Assets<VoxelVolumeAsset>,
    ref_count_is_shared: bool,
) -> Option<&'a mut VoxelVolumeAsset> {
    if ref_count_is_shared {
        let mut cloned = assets.get(&instance.asset)?.clone();
        cloned.source_uri = None;
        cloned.source_dirty = true;
        let new_handle = assets.add(cloned);
        instance.asset = new_handle;
    }
    let asset = assets.get_mut(&instance.asset)?;
    asset.source_dirty = true;
    asset.ensure_mutable_world();
    Some(asset)
}

// ---------------------------------------------------------------------------
// Exact CPU Local-Space Raycast
// ---------------------------------------------------------------------------

/// Result of an exact CPU raycast against a transformed [`VoxelVolumeInstance`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InstanceVoxelHit {
    /// World-space ray parameter `t` (distance along unit `world_dir`).
    pub t_world: f32,
    /// World-space hit position.
    pub world_pos: Vec3,
    /// Unit outward world-space normal at the hit surface.
    pub world_normal: Vec3,
    /// Hit voxel integer coordinate in local `[0, 2^max_depth)³` space.
    pub local_voxel: IVec3,
    /// Outward face normal in local voxel space (axis-aligned unit `IVec3`).
    pub local_normal: IVec3,
    /// Material stored at the hit leaf.
    pub material: VoxelMaterial,
}

#[derive(Clone, Copy)]
struct LocalDdaFrame {
    node_idx: usize,
    aabb_min: Vec3,
    aabb_size: f32,
    t0: Vec3,
    t1: Vec3,
    next_oct: u32,
}

#[inline]
fn mirror_ray(ro: Vec3, rd: Vec3) -> (u32, Vec3, Vec3) {
    let mut mask = 0u32;
    let mut ro_m = ro;
    let mut rd_m = rd;
    if rd_m.x < 0.0 {
        mask |= 1;
        ro_m.x = 1.0 - ro_m.x;
        rd_m.x = -rd_m.x;
    }
    if rd_m.y < 0.0 {
        mask |= 2;
        ro_m.y = 1.0 - ro_m.y;
        rd_m.y = -rd_m.y;
    }
    if rd_m.z < 0.0 {
        mask |= 4;
        ro_m.z = 1.0 - ro_m.z;
        rd_m.z = -rd_m.z;
    }
    let inv_d = Vec3::new(
        1.0 / rd_m.x.max(1e-12),
        1.0 / rd_m.y.max(1e-12),
        1.0 / rd_m.z.max(1e-12),
    );
    let t0 = -ro_m * inv_d;
    let t1 = (Vec3::ONE - ro_m) * inv_d;
    (mask, t0, t1)
}

#[inline]
fn first_octant(t0: Vec3, tm: Vec3) -> u32 {
    let t_enter = t0.x.max(t0.y).max(t0.z).max(0.0);
    let mut oct = 0u32;
    if t_enter >= tm.x {
        oct |= 1;
    }
    if t_enter >= tm.y {
        oct |= 2;
    }
    if t_enter >= tm.z {
        oct |= 4;
    }
    oct
}

#[inline]
fn advance_octant(oct: u32, tm: Vec3, t1: Vec3) -> u32 {
    let cx = if oct & 1 != 0 { t1.x } else { tm.x };
    let cy = if oct & 2 != 0 { t1.y } else { tm.y };
    let cz = if oct & 4 != 0 { t1.z } else { tm.z };
    if cx <= cy && cx <= cz {
        if oct & 1 != 0 { 8 } else { oct | 1 }
    } else if cy <= cz {
        if oct & 2 != 0 { 8 } else { oct | 2 }
    } else if oct & 4 != 0 {
        8
    } else {
        oct | 4
    }
}

/// Exact parametric DDA raycast through a popcount-packed [`CompressedSvo`]
/// in normalized `[0, 1]³` SVO space.
///
/// Returns `(t_svo, local_voxel, local_normal_vec3, material)`.
pub fn raycast_compressed_svo_local(
    svo: &CompressedSvo,
    ro_svo: Vec3,
    rd_svo_unit: Vec3,
    max_t_svo: f32,
) -> Option<(f32, IVec3, Vec3, VoxelMaterial)> {
    if svo.nodes.is_empty() || max_t_svo <= 0.0 {
        return None;
    }

    let (mirror_mask, root_t0, root_t1) = mirror_ray(ro_svo, rd_svo_unit);
    let root_enter = root_t0.x.max(root_t0.y).max(root_t0.z);
    let root_exit = root_t1.x.min(root_t1.y).min(root_t1.z);
    if root_enter >= root_exit || root_exit <= 0.0 || root_enter > max_t_svo {
        return None;
    }

    let side = (1u32 << svo.max_depth) as f32;
    let mut stack = [LocalDdaFrame {
        node_idx: 0,
        aabb_min: Vec3::ZERO,
        aabb_size: 1.0,
        t0: Vec3::ZERO,
        t1: Vec3::ZERO,
        next_oct: 8,
    }; 16];
    let mut sp = 0usize;

    let root_tm = (root_t0 + root_t1) * 0.5;
    stack[0] = LocalDdaFrame {
        node_idx: 0,
        aabb_min: Vec3::ZERO,
        aabb_size: 1.0,
        t0: root_t0,
        t1: root_t1,
        next_oct: first_octant(root_t0, root_tm),
    };
    sp += 1;

    while sp > 0 {
        let top = sp - 1;
        let frame = stack[top];
        let Some(&node) = svo.nodes.get(frame.node_idx) else {
            sp -= 1;
            continue;
        };
        let cmask = node.child_mask();

        if cmask == 0 {
            sp -= 1;
            if node.color_data != 0 {
                let t_enter =
                    frame.t0.x.max(frame.t0.y).max(frame.t0.z).max(0.0);
                let t_exit = frame.t1.x.min(frame.t1.y).min(frame.t1.z);
                if t_enter <= max_t_svo && t_exit > 0.0 {
                    let normal = if frame.t0.x >= frame.t0.y
                        && frame.t0.x >= frame.t0.z
                    {
                        Vec3::new(
                            if rd_svo_unit.x >= 0.0 { -1.0 } else { 1.0 },
                            0.0,
                            0.0,
                        )
                    } else if frame.t0.y >= frame.t0.z {
                        Vec3::new(
                            0.0,
                            if rd_svo_unit.y >= 0.0 { -1.0 } else { 1.0 },
                            0.0,
                        )
                    } else {
                        Vec3::new(
                            0.0,
                            0.0,
                            if rd_svo_unit.z >= 0.0 { -1.0 } else { 1.0 },
                        )
                    };
                    let cell = (frame.aabb_min * side).round().as_ivec3();
                    return Some((
                        t_enter,
                        cell,
                        normal,
                        VoxelMaterial::unpack(node.color_data),
                    ));
                }
            }
            continue;
        }

        let tm = (frame.t0 + frame.t1) * 0.5;
        let mut oct = frame.next_oct;
        let mut descended = false;

        while oct < 8 {
            let next = advance_octant(oct, tm, frame.t1);
            let real_ci = (oct ^ mirror_mask) as u8;
            if (cmask & (1u8 << real_ci)) != 0 {
                let ct0 = Vec3::new(
                    if oct & 1 != 0 { tm.x } else { frame.t0.x },
                    if oct & 2 != 0 { tm.y } else { frame.t0.y },
                    if oct & 4 != 0 { tm.z } else { frame.t0.z },
                );
                let ct1 = Vec3::new(
                    if oct & 1 != 0 { frame.t1.x } else { tm.x },
                    if oct & 2 != 0 { frame.t1.y } else { tm.y },
                    if oct & 4 != 0 { frame.t1.z } else { tm.z },
                );
                let c_enter = ct0.x.max(ct0.y).max(ct0.z);
                let c_exit = ct1.x.min(ct1.y).min(ct1.z);
                if c_enter < c_exit && c_exit > 0.0 && c_enter <= max_t_svo {
                    stack[top].next_oct = next;
                    let rank =
                        (cmask & ((1u8 << real_ci) - 1)).count_ones() as usize;
                    let child_size = frame.aabb_size * 0.5;
                    let child_min = frame.aabb_min
                        + Vec3::new(
                            (real_ci & 1) as f32,
                            ((real_ci >> 1) & 1) as f32,
                            ((real_ci >> 2) & 1) as f32,
                        ) * child_size;
                    let ctm = (ct0 + ct1) * 0.5;
                    stack[sp] = LocalDdaFrame {
                        node_idx: node.first_child_index() + rank,
                        aabb_min: child_min,
                        aabb_size: child_size,
                        t0: ct0,
                        t1: ct1,
                        next_oct: first_octant(ct0, ctm),
                    };
                    sp += 1;
                    descended = true;
                    break;
                }
            }
            oct = next;
        }

        if !descended {
            sp -= 1;
        }
    }

    None
}

/// Exact CPU local-space raycast against a transformed [`VoxelVolumeAsset`].
pub fn raycast_volume_instance(
    asset: &VoxelVolumeAsset,
    global_tf: &GlobalTransform,
    voxel_scale: f32,
    world_origin: Vec3,
    world_dir: Vec3,
    max_dist: f32,
) -> Option<InstanceVoxelHit> {
    let dir_len = world_dir.length();
    if dir_len < 1e-12 || max_dist <= 0.0 {
        return None;
    }
    let rd_world = world_dir / dir_len;
    let w2l = asset.world_to_local_svo_matrix(global_tf, voxel_scale);
    let ro_svo = w2l.transform_point3(world_origin);
    let rd_svo_raw = w2l.transform_vector3(rd_world);
    let rd_svo_len = rd_svo_raw.length();
    if rd_svo_len < 1e-12 {
        return None;
    }
    let rd_svo = rd_svo_raw / rd_svo_len;
    let max_t_svo = max_dist * rd_svo_len;

    let (t_svo, local_voxel, local_nrm_f, material) =
        raycast_compressed_svo_local(&asset.svo, ro_svo, rd_svo, max_t_svo)?;

    let t_world = t_svo / rd_svo_len;
    if t_world > max_dist {
        return None;
    }
    let world_pos = world_origin + rd_world * t_world;
    let nrm_mat = VoxelVolumeAsset::local_to_world_normal_matrix(w2l);
    let world_normal = (nrm_mat * local_nrm_f).normalize_or_zero();

    Some(InstanceVoxelHit {
        t_world,
        world_pos,
        world_normal,
        local_voxel,
        local_normal: local_nrm_f.round().as_ivec3(),
        material,
    })
}

/// Collect all occupied `(local_pos, VoxelMaterial)` leaves from a
/// popcount-packed [`CompressedSvo`].
pub fn collect_compressed_svo_voxels(
    svo: &CompressedSvo
) -> Vec<(IVec3, VoxelMaterial)> {
    let mut out = Vec::new();
    if svo.nodes.is_empty() {
        return out;
    }
    let mut stack = vec![(0usize, 0u32, IVec3::ZERO)];
    while let Some((idx, depth, origin)) = stack.pop() {
        let Some(&node) = svo.nodes.get(idx) else {
            continue;
        };
        if depth >= svo.max_depth {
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
        let half = 1i32 << (svo.max_depth - depth - 1);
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

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn red() -> VoxelMaterial {
        VoxelMaterial::new(220, 40, 40, 12)
    }

    fn blue() -> VoxelMaterial {
        VoxelMaterial::new(40, 90, 220, 16)
    }

    fn sample_world() -> VoxelWorld {
        let mut w = VoxelWorld::new(5);
        for x in 2..6 {
            for y in 0..4 {
                for z in 2..6 {
                    w.set_voxel(IVec3::new(x, y, z), red());
                }
            }
        }
        w
    }

    #[test]
    fn blueprint_to_volume_asset_roundtrip() {
        let w = sample_world();
        let socket = BlueprintSocket {
            name: "turret_mount".into(),
            kind: "mount".into(),
            local_pos: [2.0, 4.0, 2.0],
            local_forward: [0.0, 0.0, 1.0],
        };
        let bp = AssetBlueprint::from_world_region(
            &w,
            IVec3::new(2, 0, 2),
            IVec3::new(5, 3, 5),
            "crate_4x4",
            "Crate 4x4",
            vec!["prop".into()],
            vec![socket.clone()],
        )
        .expect("non-empty blueprint");

        let asset = VoxelVolumeAsset::from_blueprint(&bp);
        assert_eq!(asset.dimensions, UVec3::new(4, 4, 4));
        assert_eq!(asset.origin_anchor, Vec3::new(2.0, 0.0, 2.0));
        assert_eq!(asset.sockets, vec![socket]);
        assert_eq!(asset.material_palette, vec![red()]);
        assert_eq!(asset.collect_voxels().len(), 64);

        let rt = asset.to_blueprint("crate_4x4", "Crate 4x4", vec!["prop".into()]);
        assert_eq!(rt.dimensions, [4, 4, 4]);
        assert_eq!(rt.origin_anchor, [2.0, 0.0, 2.0]);
        assert_eq!(rt.sockets.len(), 1);
        assert_eq!(rt.collect_voxels().len(), 64);
    }

    #[test]
    fn cow_fork_isolates_shared_instances() {
        let w = sample_world();
        let asset =
            VoxelVolumeAsset::from_world_region(&w, IVec3::new(2, 0, 2), IVec3::new(5, 3, 5))
                .expect("non-empty asset");

        let mut assets = Assets::<VoxelVolumeAsset>::default();
        let shared = assets.add(asset);
        let mut inst_a = VoxelVolumeInstance::new(shared.clone());
        let inst_b = VoxelVolumeInstance::new(shared.clone());

        let orig_rev = assets.get(&inst_b.asset).unwrap().revision;
        assert_eq!(inst_a.asset.id(), inst_b.asset.id());

        // Edit instance A with CoW fork (shared = true)
        {
            let a_mut =
                fork_volume_asset_for_edit(&mut inst_a, &mut assets, true)
                    .expect("fork succeeds");
            assert!(a_mut.set_local_voxel(IVec3::new(0, 0, 0), None));
            assert!(a_mut.set_local_voxel(IVec3::new(1, 0, 0), Some(blue())));
        }

        // Handle diverged; A has updated voxels & incremented revision; B is untouched.
        assert_ne!(inst_a.asset.id(), inst_b.asset.id());
        let a = assets.get(&inst_a.asset).unwrap();
        let b = assets.get(&inst_b.asset).unwrap();
        assert_eq!(a.get_local_voxel(IVec3::new(0, 0, 0)), None);
        assert_eq!(a.get_local_voxel(IVec3::new(1, 0, 0)), Some(blue()));
        assert!(a.revision > orig_rev);

        assert_eq!(b.get_local_voxel(IVec3::new(0, 0, 0)), Some(red()));
        assert_eq!(b.get_local_voxel(IVec3::new(1, 0, 0)), Some(red()));
        assert_eq!(b.revision, orig_rev);
    }

    #[test]
    fn local_raycast_matches_transformed_entity() {
        // 4x4x4 solid cube with origin_anchor = (2, 0, 2)
        let w = sample_world();
        let asset =
            VoxelVolumeAsset::from_world_region(&w, IVec3::new(2, 0, 2), IVec3::new(5, 3, 5))
                .expect("non-empty asset");

        // Translated to (10, 2, 5), rotated 45 deg around Y, scaled by 0.5x via voxel_scale
        let rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_4);
        let tf = GlobalTransform::from(
            Transform::from_translation(Vec3::new(10.0, 2.0, 5.0))
                .with_rotation(rot),
        );
        let voxel_scale = 0.5;

        // Shoot a ray from outside along the rotated -X face normal (+X in local space)
        // aiming at the center of the rotated cube's height (y = 2.0 + 2.0 * 0.5 = 3.0)
        let local_face_dir = rot * Vec3::X;
        let target = Vec3::new(10.0, 3.0, 5.0);
        let ray_origin = target - local_face_dir * 6.0;
        let ray_dir = local_face_dir;

        let hit = raycast_volume_instance(
            &asset,
            &tf,
            voxel_scale,
            ray_origin,
            ray_dir,
            20.0,
        )
        .expect("ray should hit transformed voxel instance");

        // Half-extent in local X is 2 voxels * 0.5 = 1.0 m, so hit is at t = 6.0 - 1.0 = 5.0
        assert!(
            (hit.t_world - 5.0).abs() < 1e-3,
            "expected t_world ≈ 5.0, got {}",
            hit.t_world
        );
        assert_eq!(hit.local_voxel.x, 0);
        assert_eq!(hit.local_normal, -IVec3::X);
        let expected_world_nrm = -(rot * Vec3::X);
        assert!(
            (hit.world_normal - expected_world_nrm).length() < 1e-3,
            "expected world_normal {:?}, got {:?}",
            expected_world_nrm,
            hit.world_normal
        );
        assert_eq!(hit.material, red());
    }
}
