//! GPU `InstanceNodePool`, flat CPU BVH TLAS, and `GpuVoxelInstance` upload
//! for dynamic [`VoxelVolumeInstance`] entities (Task 2.7b.2).
//!
//! Keeps total storage buffers in `svo_ray_march.wgsl` group(0) at **6 ≤ 8**
//! (WebGPU guaranteed minimum):
//! - `@binding(6)` `instance_nodes: array<vec2u>`
//! - `@binding(7)` `instances: array<GpuVoxelInstance>`
//! - `@binding(8)` `tlas_nodes: array<TlasNode>`

use std::collections::{
    HashMap,
    HashSet,
    VecDeque,
};

use bevy::{
    prelude::*,
    render::{
        extract_resource::ExtractResource,
        render_resource::{
            Buffer,
            BufferDescriptor,
            BufferUsages,
        },
        renderer::{
            RenderDevice,
            RenderQueue,
        },
    },
};
use bytemuck::{
    Pod,
    Zeroable,
};
use voxel_svo::{
    OctreeNode,
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VOLUME_FLAG_CAST_SHADOWS,
    VOLUME_FLAG_GHOST,
    VOLUME_FLAG_HIGHLIGHT,
};

/// Re-exported instance flag bits shared with `svo_ray_march.wgsl`.
pub const INST_FLAG_CAST_SHADOWS: u32 = VOLUME_FLAG_CAST_SHADOWS;
pub const INST_FLAG_GHOST: u32 = VOLUME_FLAG_GHOST;
pub const INST_FLAG_HIGHLIGHT: u32 = VOLUME_FLAG_HIGHLIGHT;

/// Number of frames a freed slab waits in the ring buffer before reuse so
/// in-flight GPU frames never read overwritten node data.
pub const DEFERRED_FREE_FRAMES: u64 = 4;

/// Initial capacity (in `OctreeNode`s) of the GPU `instance_nodes` slab buffer.
const INITIAL_POOL_CAPACITY_NODES: usize = 4096;
/// Initial capacity of the GPU `instances` storage buffer.
const INITIAL_INSTANCE_CAPACITY: usize = 64;
/// Initial capacity of the GPU `tlas_nodes` storage buffer.
const INITIAL_TLAS_CAPACITY: usize = 128;

// ---------------------------------------------------------------------------
// GPU structs (must match `svo_ray_march.wgsl` byte-for-byte)
// ---------------------------------------------------------------------------

/// Per-instance transform, normal matrix, tint, and local SVO slab descriptor.
///
/// 160 bytes, 16-byte aligned.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct GpuVoxelInstance {
    /// World space → normalized `[0, 1]³` local SVO space (column-major).
    pub world_to_local_svo: [[f32; 4]; 4], // 64 B
    /// Upper 3×3 inverse-transpose normal matrix packed as 3 `vec4f` columns (`w = 0`).
    pub local_to_world_nrm: [[f32; 4]; 3], // 48 B
    /// Per-instance RGB tint multiplier + blend weight.
    pub tint: [f32; 4], // 16 B
    /// Reserved `[amp_x, amp_z, freq, height_inv]` for analytical ray bending.
    pub bend_params: [f32; 4], // 16 B
    /// Start node index in `instance_nodes`.
    pub node_base: u32, //  4 B
    /// Local SVO depth (`1..=8`).
    pub max_depth: u32, //  4 B
    /// Instance bitfield (`CAST_SHADOWS`, `ENABLE_RAY_BEND`, `COLLIDABLE`).
    pub flags: u32, //  4 B
    /// Approximate world size of 1 local leaf voxel (for secondary-ray LOD).
    pub voxel_world_size: f32, //  4 B
}

const _: () = assert!(
    std::mem::size_of::<GpuVoxelInstance>() == 160,
    "GpuVoxelInstance must be 160 bytes"
);

/// Flat binary BVH node over active [`GpuVoxelInstance`] world AABBs.
///
/// 32 bytes, 16-byte aligned.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct TlasNode {
    pub aabb_min: [f32; 3],
    /// Internal node (`count == 0`): left child index (`right = left + 1`).
    /// Leaf node (`count > 0`): first index in `instances`.
    pub left_or_first: u32,
    pub aabb_max: [f32; 3],
    /// `0` = internal node; `> 0` = number of contiguous leaf instances.
    pub count: u32,
}

const _: () = assert!(
    std::mem::size_of::<TlasNode>() == 32,
    "TlasNode must be 32 bytes"
);

// ---------------------------------------------------------------------------
// InstanceNodePool — slab allocator with 4-frame deferred ring-buffer GC
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct SlabEntry {
    node_base: u32,
    node_len: u32,
    revision: u64,
}

/// CPU-side slab allocator for GPU `instance_nodes`.
///
/// Multiple [`VoxelVolumeInstance`] entities referencing the same
/// `AssetId<VoxelVolumeAsset>` share one GPU slab. Replaced or retired slabs
/// wait [`DEFERRED_FREE_FRAMES`] frames before returning to the coalescing
/// free-list so in-flight GPU frames never read overwritten memory.
#[derive(Resource, Default, Debug)]
pub struct InstanceNodePool {
    slabs: HashMap<AssetId<VoxelVolumeAsset>, SlabEntry>,
    /// Coalesced free ranges `(node_base, node_len)` sorted by `node_base`.
    free_list: Vec<(u32, u32)>,
    /// Deferred frees `(freed_at_frame, node_base, node_len)`.
    pending_frees: VecDeque<(u64, u32, u32)>,
    /// Highest node index ever allocated (minimum required GPU buffer length).
    high_water: u32,
    /// Monotonic frame counter advanced once per sync pass.
    frame_index: u64,
}

impl InstanceNodePool {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn high_water(&self) -> u32 {
        self.high_water
    }

    pub fn unique_assets(&self) -> usize {
        self.slabs.len()
    }

    pub fn nodes_used(&self) -> u32 {
        self.slabs.values().map(|s| s.node_len).sum()
    }

    /// Reclaim any deferred frees older than [`DEFERRED_FREE_FRAMES`] into the
    /// coalesced free-list.
    pub fn reclaim_deferred(&mut self, current_frame: u64) {
        let mut reclaimed = false;
        while let Some(&(freed_at, base, len)) = self.pending_frees.front() {
            if current_frame >= freed_at.saturating_add(DEFERRED_FREE_FRAMES) {
                self.pending_frees.pop_front();
                if len > 0 {
                    self.free_list.push((base, len));
                    reclaimed = true;
                }
            } else {
                break;
            }
        }
        if reclaimed {
            self.coalesce_free_list();
        }
    }

    fn coalesce_free_list(&mut self) {
        self.free_list.sort_by_key(|&(base, _)| base);
        let mut merged: Vec<(u32, u32)> =
            Vec::with_capacity(self.free_list.len());
        for (base, len) in self.free_list.drain(..) {
            if let Some(last) = merged.last_mut() {
                if last.0 + last.1 == base {
                    last.1 += len;
                    continue;
                }
            }
            merged.push((base, len));
        }
        self.free_list = merged;
    }

    fn alloc_range(&mut self, len: u32) -> u32 {
        let len = len.max(1);
        for i in 0..self.free_list.len() {
            let (base, flen) = self.free_list[i];
            if flen >= len {
                if flen == len {
                    self.free_list.remove(i);
                } else {
                    self.free_list[i] = (base + len, flen - len);
                }
                return base;
            }
        }
        let base = self.high_water;
        self.high_water = self.high_water.saturating_add(len);
        base
    }

    /// Ensure `asset_id` has an up-to-date GPU slab for `revision`.
    ///
    /// Returns `(node_base, needs_upload)` where `needs_upload` is `true` if
    /// the caller must write `nodes` to `node_base` in the GPU buffer.
    pub fn sync_asset(
        &mut self,
        asset_id: AssetId<VoxelVolumeAsset>,
        revision: u64,
        node_len: u32,
        current_frame: u64,
    ) -> (u32, bool) {
        if let Some(&entry) = self.slabs.get(&asset_id) {
            if entry.revision == revision {
                return (entry.node_base, false);
            }
            // Defer freeing the old slab so in-flight frames never read stale data.
            self.pending_frees.push_back((
                current_frame,
                entry.node_base,
                entry.node_len,
            ));
        }
        let node_base = self.alloc_range(node_len);
        self.slabs.insert(
            asset_id,
            SlabEntry {
                node_base,
                node_len: node_len.max(1),
                revision,
            },
        );
        (node_base, true)
    }

    /// Retire slabs for any assets no longer referenced by active instances.
    pub fn retain_active(
        &mut self,
        active: &HashSet<AssetId<VoxelVolumeAsset>>,
        current_frame: u64,
    ) {
        let stale: Vec<_> = self
            .slabs
            .keys()
            .copied()
            .filter(|id| !active.contains(id))
            .collect();
        for id in stale {
            if let Some(entry) = self.slabs.remove(&id) {
                self.pending_frees.push_back((
                    current_frame,
                    entry.node_base,
                    entry.node_len,
                ));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// CPU Flat Binary BVH TLAS Builder
// ---------------------------------------------------------------------------

/// Input item for [`build_tlas`].
#[derive(Clone, Copy, Debug)]
pub struct TlasBuildItem {
    pub aabb_min: Vec3,
    pub aabb_max: Vec3,
    pub instance: GpuVoxelInstance,
}

/// Build a compact flat binary BVH TLAS (`leaf size <= 2`, longest-axis
/// median split) and reorder `GpuVoxelInstance`s so leaf ranges are contiguous.
pub fn build_tlas(
    items: &[TlasBuildItem]
) -> (Vec<TlasNode>, Vec<GpuVoxelInstance>) {
    if items.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let mut indices: Vec<usize> = (0..items.len()).collect();
    let mut nodes: Vec<TlasNode> = Vec::with_capacity(items.len() * 2);
    let mut ordered: Vec<GpuVoxelInstance> = Vec::with_capacity(items.len());

    // Push root placeholder.
    nodes.push(TlasNode::default());
    build_tlas_recursive(0, &mut indices, items, &mut nodes, &mut ordered);
    (nodes, ordered)
}

fn build_tlas_recursive(
    node_idx: usize,
    slice: &mut [usize],
    items: &[TlasBuildItem],
    nodes: &mut Vec<TlasNode>,
    ordered: &mut Vec<GpuVoxelInstance>,
) {
    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);
    let mut cmin = Vec3::splat(f32::INFINITY);
    let mut cmax = Vec3::splat(f32::NEG_INFINITY);

    for &idx in slice.iter() {
        let it = &items[idx];
        bmin = bmin.min(it.aabb_min);
        bmax = bmax.max(it.aabb_max);
        let c = (it.aabb_min + it.aabb_max) * 0.5;
        cmin = cmin.min(c);
        cmax = cmax.max(c);
    }

    if slice.len() <= 2 {
        let first = ordered.len() as u32;
        for &idx in slice.iter() {
            ordered.push(items[idx].instance);
        }
        nodes[node_idx] = TlasNode {
            aabb_min: bmin.to_array(),
            left_or_first: first,
            aabb_max: bmax.to_array(),
            count: slice.len() as u32,
        };
        return;
    }

    let cext = cmax - cmin;
    let axis = if cext.x >= cext.y && cext.x >= cext.z {
        0
    } else if cext.y >= cext.z {
        1
    } else {
        2
    };

    let mid = slice.len() / 2;
    slice.select_nth_unstable_by(mid, |&a, &b| {
        let ca = (items[a].aabb_min[axis] + items[a].aabb_max[axis]) * 0.5;
        let cb = (items[b].aabb_min[axis] + items[b].aabb_max[axis]) * 0.5;
        ca.total_cmp(&cb)
    });

    let (left_slice, right_slice) = slice.split_at_mut(mid);
    let left_idx = nodes.len();
    nodes.push(TlasNode::default());
    nodes.push(TlasNode::default());

    nodes[node_idx] = TlasNode {
        aabb_min: bmin.to_array(),
        left_or_first: left_idx as u32,
        aabb_max: bmax.to_array(),
        count: 0,
    };

    build_tlas_recursive(left_idx, left_slice, items, nodes, ordered);
    build_tlas_recursive(left_idx + 1, right_slice, items, nodes, ordered);
}

// ---------------------------------------------------------------------------
// Telemetry + GPU Buffers Resource
// ---------------------------------------------------------------------------

/// Per-frame TLAS telemetry surfaced in Task 2.8's Graphics Debugger HUD.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, kernel_introspect::Inspectable)]
#[inspect(id = "tlas_stats", title = "TLAS & Pool Telemetry", default_open = false)]
pub struct TlasStats {
    /// Active dynamic `VoxelVolumeInstance` entities in the GPU TLAS.
    #[inspect(read_only, label = "Instances")]
    pub instance_count: u32,
    /// Unique deduplicated `VoxelVolumeAsset` slabs resident in `InstanceNodePool`.
    #[inspect(read_only, label = "Unique Assets")]
    pub unique_assets: u32,
    /// Live octree nodes currently occupied across all resident slabs.
    #[inspect(read_only, label = "Pool Nodes Used")]
    pub pool_nodes_used: u32,
    /// Peak high-water octree node offset allocated in `InstanceNodePool`.
    #[inspect(read_only, label = "Pool High-Water")]
    pub pool_high_water: u32,
    /// Flat binary BVH TLAS node count uploaded to the GPU.
    #[inspect(read_only, label = "TLAS Nodes")]
    pub tlas_node_count: u32,
    /// CPU time spent rebuilding the flat binary BVH TLAS this frame (microseconds).
    #[inspect(read_only, label = "TLAS Build (µs)")]
    pub tlas_build_us: f32,
}

/// GPU storage buffers for dynamic [`VoxelVolumeInstance`] rendering.
#[derive(Resource, Clone)]
pub struct InstanceTlasGpuBuffers {
    pub node_pool: Buffer,
    pub node_pool_capacity: usize,
    pub instances: Buffer,
    pub instances_capacity: usize,
    pub tlas_nodes: Buffer,
    pub tlas_nodes_capacity: usize,
    pub instance_count: u32,
    /// CPU shadow copy of `instance_nodes` so geometric buffer growth can
    /// re-upload all live slabs cleanly in one `write_buffer`.
    shadow_nodes: Vec<OctreeNode>,
}

impl ExtractResource for InstanceTlasGpuBuffers {
    type Source = InstanceTlasGpuBuffers;
    fn extract_resource(source: &Self::Source) -> Self {
        // Render world only needs the GPU buffer handles and count; avoid
        // cloning the CPU shadow copy every frame.
        Self {
            node_pool: source.node_pool.clone(),
            node_pool_capacity: source.node_pool_capacity,
            instances: source.instances.clone(),
            instances_capacity: source.instances_capacity,
            tlas_nodes: source.tlas_nodes.clone(),
            tlas_nodes_capacity: source.tlas_nodes_capacity,
            instance_count: source.instance_count,
            shadow_nodes: Vec::new(),
        }
    }
}

impl InstanceTlasGpuBuffers {
    pub fn new(device: &RenderDevice) -> Self {
        let usage = BufferUsages::STORAGE | BufferUsages::COPY_DST;
        let node_pool = device.create_buffer(&BufferDescriptor {
            label: Some("voxel_instance_node_pool"),
            size: (INITIAL_POOL_CAPACITY_NODES * std::mem::size_of::<OctreeNode>()) as u64,
            usage,
            mapped_at_creation: false,
        });
        let instances = device.create_buffer(&BufferDescriptor {
            label: Some("voxel_instances"),
            size: (INITIAL_INSTANCE_CAPACITY * std::mem::size_of::<GpuVoxelInstance>()) as u64,
            usage,
            mapped_at_creation: false,
        });
        let tlas_nodes = device.create_buffer(&BufferDescriptor {
            label: Some("voxel_tlas_nodes"),
            size: (INITIAL_TLAS_CAPACITY * std::mem::size_of::<TlasNode>()) as u64,
            usage,
            mapped_at_creation: false,
        });
        Self {
            node_pool,
            node_pool_capacity: INITIAL_POOL_CAPACITY_NODES,
            instances,
            instances_capacity: INITIAL_INSTANCE_CAPACITY,
            tlas_nodes,
            tlas_nodes_capacity: INITIAL_TLAS_CAPACITY,
            instance_count: 0,
            shadow_nodes: Vec::new(),
        }
    }

    fn ensure_node_pool_capacity(
        &mut self,
        device: &RenderDevice,
        queue: &RenderQueue,
        required_nodes: usize,
    ) {
        if required_nodes <= self.node_pool_capacity {
            return;
        }
        let mut new_cap = self.node_pool_capacity.max(INITIAL_POOL_CAPACITY_NODES);
        while new_cap < required_nodes {
            new_cap *= 2;
        }
        self.node_pool = device.create_buffer(&BufferDescriptor {
            label: Some("voxel_instance_node_pool"),
            size: (new_cap * std::mem::size_of::<OctreeNode>()) as u64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.node_pool_capacity = new_cap;
        if !self.shadow_nodes.is_empty() {
            queue.write_buffer(
                &self.node_pool,
                0,
                bytemuck::cast_slice(&self.shadow_nodes),
            );
        }
    }

    fn ensure_instances_capacity(
        &mut self,
        device: &RenderDevice,
        required: usize,
    ) {
        if required <= self.instances_capacity {
            return;
        }
        let mut new_cap = self.instances_capacity.max(INITIAL_INSTANCE_CAPACITY);
        while new_cap < required {
            new_cap *= 2;
        }
        self.instances = device.create_buffer(&BufferDescriptor {
            label: Some("voxel_instances"),
            size: (new_cap * std::mem::size_of::<GpuVoxelInstance>()) as u64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.instances_capacity = new_cap;
    }

    fn ensure_tlas_capacity(
        &mut self,
        device: &RenderDevice,
        required: usize,
    ) {
        if required <= self.tlas_nodes_capacity {
            return;
        }
        let mut new_cap = self.tlas_nodes_capacity.max(INITIAL_TLAS_CAPACITY);
        while new_cap < required {
            new_cap *= 2;
        }
        self.tlas_nodes = device.create_buffer(&BufferDescriptor {
            label: Some("voxel_tlas_nodes"),
            size: (new_cap * std::mem::size_of::<TlasNode>()) as u64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.tlas_nodes_capacity = new_cap;
    }
}

/// Initialize [`InstanceTlasGpuBuffers`] once the [`RenderDevice`] is available.
pub fn init_instance_tlas_buffers(
    mut commands: Commands,
    device: Option<Res<RenderDevice>>,
    existing: Option<Res<InstanceTlasGpuBuffers>>,
) {
    if existing.is_some() {
        return;
    }
    let Some(device) = device else { return };
    commands.insert_resource(InstanceTlasGpuBuffers::new(&device));
}

/// Sync active [`VoxelVolumeInstance`] entities into [`InstanceNodePool`],
/// upload dirty slabs, rebuild the flat CPU BVH TLAS, and upload instance +
/// TLAS buffers to the GPU.
pub fn sync_instance_tlas_system(
    device: Option<Res<RenderDevice>>,
    queue: Option<Res<RenderQueue>>,
    assets: Option<Res<Assets<VoxelVolumeAsset>>>,
    mut pool: ResMut<InstanceNodePool>,
    mut stats: ResMut<TlasStats>,
    gpu_bufs: Option<ResMut<InstanceTlasGpuBuffers>>,
    query: Query<(&GlobalTransform, &VoxelVolumeInstance)>,
    mut last_uploaded: Local<Option<Vec<GpuVoxelInstance>>>,
) {
    let Some(device) = device else { return };
    let Some(queue) = queue else { return };
    let Some(mut gpu_bufs) = gpu_bufs else {
        return;
    };

    pool.frame_index = pool.frame_index.wrapping_add(1);
    let frame = pool.frame_index;
    pool.reclaim_deferred(frame);

    let Some(assets) = assets else {
        gpu_bufs.instance_count = 0;
        *stats = TlasStats::default();
        *last_uploaded = None;
        return;
    };

    let mut active_assets: HashSet<AssetId<VoxelVolumeAsset>> = HashSet::new();
    let mut dirty_uploads: Vec<(u32, AssetId<VoxelVolumeAsset>)> = Vec::new();
    let mut build_items: Vec<TlasBuildItem> = Vec::new();

    for (global_tf, inst) in query.iter() {
        let asset_id = inst.asset.id();
        let Some(asset) = assets.get(asset_id) else {
            continue;
        };
        if asset.svo.nodes.is_empty() {
            continue;
        }
        active_assets.insert(asset_id);

        let (node_base, needs_upload) = pool.sync_asset(
            asset_id,
            asset.revision,
            asset.svo.nodes.len() as u32,
            frame,
        );
        if needs_upload {
            dirty_uploads.push((node_base, asset_id));
        }

        let w2l = asset.world_to_local_svo_matrix(global_tf, inst.voxel_scale);
        let nrm = VoxelVolumeAsset::local_to_world_normal_matrix(w2l);
        let (aabb_min, aabb_max) = asset.world_aabb(global_tf, inst.voxel_scale);

        // Approximate world voxel size for secondary-ray LOD heuristics.
        let (_, scale_vec, _) = global_tf.to_scale_rotation_translation();
        let max_axis_scale =
            scale_vec.x.abs().max(scale_vec.y.abs()).max(scale_vec.z.abs());
        let voxel_world_size = (inst.voxel_scale * max_axis_scale).max(1e-4);

        let gpu_inst = GpuVoxelInstance {
            world_to_local_svo: w2l.to_cols_array_2d(),
            local_to_world_nrm: [
                [nrm.x_axis.x, nrm.x_axis.y, nrm.x_axis.z, 0.0],
                [nrm.y_axis.x, nrm.y_axis.y, nrm.y_axis.z, 0.0],
                [nrm.z_axis.x, nrm.z_axis.y, nrm.z_axis.z, 0.0],
            ],
            tint: inst.tint,
            bend_params: inst.bend_params,
            node_base,
            max_depth: asset.svo.max_depth,
            flags: inst.flags,
            voxel_world_size,
        };
        build_items.push(TlasBuildItem {
            aabb_min,
            aabb_max,
            instance: gpu_inst,
        });
    }

    pool.retain_active(&active_assets, frame);

    let required_nodes = pool.high_water() as usize;
    if required_nodes > gpu_bufs.shadow_nodes.len() {
        gpu_bufs
            .shadow_nodes
            .resize(required_nodes, OctreeNode::default());
    }

    // Populate `shadow_nodes` BEFORE growing `node_pool` so that if the buffer
    // is recreated, `ensure_node_pool_capacity` uploads the newly added slabs
    // instead of zeroed placeholders.
    for &(node_base, asset_id) in &dirty_uploads {
        if let Some(asset) = assets.get(asset_id) {
            let start = node_base as usize;
            let end = start + asset.svo.nodes.len();
            if end <= gpu_bufs.shadow_nodes.len() {
                gpu_bufs.shadow_nodes[start..end]
                    .copy_from_slice(&asset.svo.nodes);
            }
        }
    }

    let old_cap = gpu_bufs.node_pool_capacity;
    gpu_bufs.ensure_node_pool_capacity(&device, &queue, required_nodes);
    let grew = gpu_bufs.node_pool_capacity != old_cap;

    if !grew {
        for &(node_base, asset_id) in &dirty_uploads {
            if let Some(asset) = assets.get(asset_id) {
                let start = node_base as usize;
                let byte_offset =
                    (start * std::mem::size_of::<OctreeNode>()) as u64;
                queue.write_buffer(
                    &gpu_bufs.node_pool,
                    byte_offset,
                    bytemuck::cast_slice(&asset.svo.nodes),
                );
            }
        }
    }

    let unchanged = dirty_uploads.is_empty()
        && last_uploaded.as_ref().is_some_and(|prev| {
            prev.len() == build_items.len()
                && prev.iter().zip(build_items.iter()).all(|(a, b)| {
                    bytemuck::bytes_of(a) == bytemuck::bytes_of(&b.instance)
                })
        });

    if unchanged {
        stats.tlas_build_us = 0.0;
        return;
    }

    let build_start = bevy::platform::time::Instant::now();
    let (tlas_nodes, ordered_instances) = build_tlas(&build_items);
    let tlas_build_us = build_start.elapsed().as_secs_f32() * 1_000_000.0;
    let inst_count = ordered_instances.len() as u32;
    gpu_bufs.instance_count = inst_count;

    if inst_count > 0 {
        gpu_bufs.ensure_instances_capacity(&device, ordered_instances.len());
        gpu_bufs.ensure_tlas_capacity(&device, tlas_nodes.len());
        queue.write_buffer(
            &gpu_bufs.instances,
            0,
            bytemuck::cast_slice(&ordered_instances),
        );
        queue.write_buffer(
            &gpu_bufs.tlas_nodes,
            0,
            bytemuck::cast_slice(&tlas_nodes),
        );
    }

    *last_uploaded = Some(build_items.iter().map(|it| it.instance).collect());

    *stats = TlasStats {
        instance_count: inst_count,
        unique_assets: pool.unique_assets() as u32,
        pool_nodes_used: pool.nodes_used(),
        pool_high_water: pool.high_water(),
        tlas_node_count: tlas_nodes.len() as u32,
        tlas_build_us,
    };
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_struct_alignment_matches_wgsl() {
        assert_eq!(std::mem::size_of::<GpuVoxelInstance>(), 160);
        assert_eq!(std::mem::align_of::<GpuVoxelInstance>(), 4);
        assert_eq!(std::mem::size_of::<TlasNode>(), 32);
        assert_eq!(std::mem::align_of::<TlasNode>(), 4);
    }

    #[test]
    fn instance_node_pool_reuses_slabs_after_deferred_frames() {
        let mut pool = InstanceNodePool::new();
        let id_a = AssetId::from(bevy::asset::uuid::Uuid::from_u128(1));
        let id_b = AssetId::from(bevy::asset::uuid::Uuid::from_u128(2));

        // Frame 1: allocate A (100 nodes) and B (50 nodes).
        let (base_a, up_a) = pool.sync_asset(id_a, 1, 100, 1);
        assert!(up_a);
        assert_eq!(base_a, 0);
        // Second instance sharing A gets the exact same slab with no upload.
        let (base_a2, up_a2) = pool.sync_asset(id_a, 1, 100, 1);
        assert!(!up_a2);
        assert_eq!(base_a2, base_a);

        let (base_b, up_b) = pool.sync_asset(id_b, 1, 50, 1);
        assert!(up_b);
        assert_eq!(base_b, 100);
        assert_eq!(pool.high_water(), 150);

        // Frame 2: update A (revision 2, 100 nodes) -> old [0..100) deferred, new at 150.
        let (base_a_new, up_a_new) = pool.sync_asset(id_a, 2, 100, 2);
        assert!(up_a_new);
        assert_eq!(base_a_new, 150);
        assert_eq!(pool.high_water(), 250);

        // Frame 4: still < 2 + 4, so [0..100) must NOT be reclaimed yet.
        pool.reclaim_deferred(4);
        assert!(pool.free_list.is_empty());

        // Frame 6: >= 2 + 4, so [0..100) is reclaimed and reused by C.
        pool.reclaim_deferred(6);
        assert_eq!(pool.free_list, vec![(0, 100)]);
        let id_c = AssetId::from(bevy::asset::uuid::Uuid::from_u128(3));
        let (base_c, up_c) = pool.sync_asset(id_c, 1, 60, 6);
        assert!(up_c);
        assert_eq!(base_c, 0);
        assert_eq!(pool.free_list, vec![(60, 40)]);
    }

    fn ray_aabb(ro: Vec3, inv_rd: Vec3, bmin: Vec3, bmax: Vec3) -> Option<f32> {
        let t1 = (bmin - ro) * inv_rd;
        let t2 = (bmax - ro) * inv_rd;
        let tmin = t1.min(t2);
        let tmax = t1.max(t2);
        let enter = tmin.x.max(tmin.y).max(tmin.z);
        let exit = tmax.x.min(tmax.y).min(tmax.z);
        if enter <= exit && exit > 0.0 {
            Some(enter.max(0.0))
        } else {
            None
        }
    }

    fn trace_tlas_cpu(
        nodes: &[TlasNode],
        instances: &[GpuVoxelInstance],
        aabbs: &[(Vec3, Vec3)],
        ro: Vec3,
        rd: Vec3,
    ) -> Option<(u32, f32)> {
        if nodes.is_empty() {
            return None;
        }
        let inv_rd = Vec3::new(
            if rd.x.abs() > 1e-12 { 1.0 / rd.x } else { 1e12 },
            if rd.y.abs() > 1e-12 { 1.0 / rd.y } else { 1e12 },
            if rd.z.abs() > 1e-12 { 1.0 / rd.z } else { 1e12 },
        );
        let mut stack = [0u32; 32];
        let mut sp = 1usize;
        let mut best: Option<(u32, f32)> = None;

        while sp > 0 {
            sp -= 1;
            let n = nodes[stack[sp] as usize];
            let Some(t_node) = ray_aabb(
                ro,
                inv_rd,
                Vec3::from_array(n.aabb_min),
                Vec3::from_array(n.aabb_max),
            ) else {
                continue;
            };
            if let Some((_, bt)) = best {
                if t_node >= bt {
                    continue;
                }
            }
            if n.count > 0 {
                let start = n.left_or_first as usize;
                let end = start + n.count as usize;
                for inst in &instances[start..end] {
                    let id = inst.node_base;
                    let (bmin, bmax) = aabbs[id as usize];
                    if let Some(t) = ray_aabb(ro, inv_rd, bmin, bmax) {
                        if best.map_or(true, |(_, bt)| t < bt) {
                            best = Some((id, t));
                        }
                    }
                }
            } else {
                let l = n.left_or_first;
                stack[sp] = l;
                stack[sp + 1] = l + 1;
                sp += 2;
            }
        }
        best
    }

    #[test]
    fn tlas_bvh_ray_intersection_matches_brute_force() {
        // Deterministic LCG for 64 random AABBs.
        let mut seed = 0x1234_5678u64;
        let mut next_f = || -> f32 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            ((seed >> 33) as f32) / (u32::MAX as f32 * 0.5)
        };

        let mut items = Vec::with_capacity(64);
        let mut aabbs = Vec::with_capacity(64);
        for i in 0..64u32 {
            let cx = (next_f() - 0.5) * 40.0;
            let cy = (next_f() - 0.5) * 40.0;
            let cz = (next_f() - 0.5) * 40.0;
            let hx = 0.5 + next_f() * 1.5;
            let hy = 0.5 + next_f() * 1.5;
            let hz = 0.5 + next_f() * 1.5;
            let bmin = Vec3::new(cx - hx, cy - hy, cz - hz);
            let bmax = Vec3::new(cx + hx, cy + hy, cz + hz);
            aabbs.push((bmin, bmax));
            let mut inst = GpuVoxelInstance::default();
            inst.node_base = i; // tag with original index
            items.push(TlasBuildItem {
                aabb_min: bmin,
                aabb_max: bmax,
                instance: inst,
            });
        }

        let (nodes, ordered) = build_tlas(&items);
        assert_eq!(ordered.len(), 64);

        for _ in 0..200 {
            let ro = Vec3::new(
                (next_f() - 0.5) * 60.0,
                (next_f() - 0.5) * 60.0,
                (next_f() - 0.5) * 60.0,
            );
            let rd = Vec3::new(
                next_f() - 0.5,
                next_f() - 0.5,
                next_f() - 0.5,
            )
            .normalize_or_zero();
            if rd.length_squared() < 0.5 {
                continue;
            }
            let inv_rd = Vec3::new(
                if rd.x.abs() > 1e-12 { 1.0 / rd.x } else { 1e12 },
                if rd.y.abs() > 1e-12 { 1.0 / rd.y } else { 1e12 },
                if rd.z.abs() > 1e-12 { 1.0 / rd.z } else { 1e12 },
            );

            let mut brute: Option<(u32, f32)> = None;
            for (i, &(bmin, bmax)) in aabbs.iter().enumerate() {
                if let Some(t) = ray_aabb(ro, inv_rd, bmin, bmax) {
                    if brute.map_or(true, |(_, bt)| t < bt) {
                        brute = Some((i as u32, t));
                    }
                }
            }
            let bvh = trace_tlas_cpu(&nodes, &ordered, &aabbs, ro, rd);
            assert_eq!(bvh.map(|x| x.0), brute.map(|x| x.0));
            if let (Some((_, tb)), Some((_, tr))) = (bvh, brute) {
                assert!((tb - tr).abs() < 1e-5);
            }
        }
    }
}
