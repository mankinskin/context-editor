//! Double-buffered SVO GPU upload systems.
//!
//! Implements T7b: Double-Buffered SVO Upload — BACK-Buffer Write + Swap System.
//! Extended by Phase 4a with paged upload via [`PageManager`].
//!
//! # Systems (run in [`bevy::app::PostUpdate`] schedule)
//!
//! ```text
//! init_svo_buffer_system
//! init_page_table_system
//! svo_resize_system  →  svo_paged_upload_system  →  double_buffer_swap_system
//! ```
//!
//! - **`svo_resize_system`**: Recreates both buffers when the octree outgrows capacity.
//! - **`svo_paged_upload_system`**: Runs color propagation if needed, builds the
//!   compact packed GPU buffer + page table via [`PageManager`], and uploads both.
//! - **`double_buffer_swap_system`**: Pointer-flips FRONT ↔ BACK (`< 0.01 ms`).

use bevy::{
    prelude::*,
    render::renderer::{
        RenderDevice,
        RenderQueue,
    },
};
use bytemuck::cast_slice;

use crate::gpu::{
    SvoDoubleBuffer,
    SvoPageTableBuffer,
};
use voxel_svo::svo::{
    paging::PageManager,
    VoxelWorld,
};

pub use paging_resource::SvoPageManagerResource;

// ---------------------------------------------------------------------------
// PageManager Bevy resource wrapper
// ---------------------------------------------------------------------------

mod paging_resource {
    use super::PageManager;
    use bevy::prelude::Resource;

    /// Wraps [`PageManager`] as a Bevy resource so it can be accessed from systems.
    #[derive(Resource)]
    pub struct SvoPageManagerResource(pub PageManager);

    impl Default for SvoPageManagerResource {
        fn default() -> Self {
            Self(PageManager::new(4))
        }
    }
}

// ---------------------------------------------------------------------------
// Flag: tracks whether svo_paged_upload_system wrote data this frame
// ---------------------------------------------------------------------------

/// When `true`, `double_buffer_swap_system` performs the FRONT ↔ BACK swap.
/// Reset to `false` after each swap.
#[derive(Resource, Default)]
pub struct SvoUploadedThisFrame(pub bool);

/// Tracks double-buffered incremental upload state so edits only upload dirty
/// byte ranges instead of rebuilding and re-uploading the entire octree.
#[derive(Resource, Debug)]
pub struct SvoUploadState {
    /// How many buffers (0, 1, or 2) still need a full upload (e.g., at startup,
    /// after buffer resize, or after a world preset reset).
    full_sync_remaining: u8,
    /// Dirty byte ranges written to the previous BACK (now FRONT) buffer that
    /// still need to be replayed onto the other buffer on the next edit.
    prev_dirty: Vec<(usize, usize)>,
    /// Last uploaded node count; a decrease indicates a world reset.
    last_node_count: usize,
    /// Last seen GPU buffer capacity; a change indicates a resize.
    last_capacity: usize,
    /// Last uploaded `compact_dag` mode; toggling triggers a full re-upload.
    last_compact_dag: bool,
}

impl Default for SvoUploadState {
    fn default() -> Self {
        Self {
            full_sync_remaining: 2,
            prev_dirty: Vec::new(),
            last_node_count: 0,
            last_capacity: 0,
            last_compact_dag: false,
        }
    }
}

/// Decision produced by [`SvoUploadState::plan_upload`].
#[derive(Debug, PartialEq, Eq)]
pub enum UploadPlan {
    /// Upload the full node slice `[0..total_bytes]`.
    Full,
    /// Upload only the merged dirty byte ranges.
    Incremental(Vec<(usize, usize)>),
}

impl SvoUploadState {
    /// Mark both buffers as requiring a full upload (e.g. after resize/reset).
    pub fn invalidate_all(&mut self) {
        self.full_sync_remaining = 2;
        self.prev_dirty.clear();
    }

    /// Compute whether this frame needs a full upload or can upload only the
    /// merged `(prev_dirty ∪ curr_dirty)` byte ranges to the BACK buffer.
    pub fn plan_upload(
        &mut self,
        node_count: usize,
        buffer_capacity: usize,
        curr_dirty: Vec<(usize, usize)>,
    ) -> UploadPlan {
        if buffer_capacity != self.last_capacity
            || node_count < self.last_node_count
        {
            self.invalidate_all();
        }
        self.last_capacity = buffer_capacity;
        self.last_node_count = node_count;

        let total_bytes = node_count * std::mem::size_of::<voxel_svo::OctreeNode>();

        if self.full_sync_remaining > 0 {
            self.full_sync_remaining -= 1;
            // After a full upload to BACK (soon FRONT), the *other* buffer
            // still needs either its own full sync (if remaining == 1) or
            // `curr_dirty` on the next edit (if remaining == 0).
            self.prev_dirty = if self.full_sync_remaining == 0 {
                curr_dirty
            } else {
                Vec::new()
            };
            return UploadPlan::Full;
        }

        let mut combined = Vec::with_capacity(
            self.prev_dirty.len() + curr_dirty.len(),
        );
        combined.extend_from_slice(&self.prev_dirty);
        combined.extend_from_slice(&curr_dirty);
        combined.sort_by_key(|r| r.0);

        let mut merged: Vec<(usize, usize)> = Vec::new();
        for (start, end) in combined {
            let clamped_end = end.min(total_bytes);
            if start >= clamped_end {
                continue;
            }
            if let Some(last) = merged.last_mut() {
                if start <= last.1 {
                    last.1 = last.1.max(clamped_end);
                    continue;
                }
            }
            merged.push((start, clamped_end));
        }

        self.prev_dirty = curr_dirty;
        UploadPlan::Incremental(merged)
    }
}

// ---------------------------------------------------------------------------
// Bevy Plugin
// ---------------------------------------------------------------------------

/// Registers the SVO upload systems into the Bevy app.
pub struct SvoUploadPlugin;

impl Plugin for SvoUploadPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.init_resource::<SvoUploadedThisFrame>();
        app.init_resource::<SvoPageManagerResource>();
        app.init_resource::<SvoUploadState>();
        app.add_systems(
            PostUpdate,
            (
                init_svo_buffer_system,
                init_page_table_system,
                (
                    svo_resize_system,
                    svo_paged_upload_system,
                    double_buffer_swap_system,
                )
                    .chain()
                    .run_if(
                        |svo: Option<Res<crate::gpu::SvoDoubleBuffer>>| {
                            svo.is_some()
                        },
                    ),
            ),
        );
    }
}

// ---------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------

/// Initialise the `SvoDoubleBuffer` once `RenderDevice` becomes available.
pub fn init_svo_buffer_system(
    mut commands: Commands,
    device: Option<Res<RenderDevice>>,
    svo_buffer: Option<Res<SvoDoubleBuffer>>,
) {
    if svo_buffer.is_none() {
        if let Some(device) = device {
            commands.insert_resource(SvoDoubleBuffer::new(
                &device,
                crate::gpu::SVO_CAPACITY_NODES,
            ));
        }
    }
}

/// Initialise the `SvoPageTableBuffer` once `RenderDevice` becomes available.
pub fn init_page_table_system(
    mut commands: Commands,
    device: Option<Res<RenderDevice>>,
    existing: Option<Res<SvoPageTableBuffer>>,
) {
    if existing.is_none() {
        if let Some(device) = device {
            commands.insert_resource(SvoPageTableBuffer::new(&device, 0));
        }
    }
}

/// Grow both GPU buffers when the octree overflows current capacity.
///
/// Doubling on resize amortises future allocations.  The packed GPU buffer
/// is always ≤ the flat CPU buffer, so comparing against `nodes.len()` is
/// conservative and correct.
pub fn svo_resize_system(
    voxel_world: Res<VoxelWorld>,
    mut svo_buffer: ResMut<SvoDoubleBuffer>,
    device: Res<RenderDevice>,
) {
    if voxel_world.nodes.len() > svo_buffer.capacity_nodes {
        let new_capacity =
            (voxel_world.nodes.len() * 2).max(crate::gpu::SVO_CAPACITY_NODES);
        *svo_buffer = SvoDoubleBuffer::new(&device, new_capacity);
    }
}

/// Upload modified SVO data to the GPU BACK buffer.
///
/// Uses incremental dirty-range writes (`render_queue.write_buffer` at exact
/// byte offsets) once both double-buffers have been synced, avoiding full-tree
/// copies and multi-megabyte uploads on single-voxel edits.
pub fn svo_paged_upload_system(
    mut voxel_world: ResMut<VoxelWorld>,
    settings: Option<Res<crate::VoxelRenderSettings>>,
    svo_buffer: Option<Res<SvoDoubleBuffer>>,
    page_table_buf: Option<Res<SvoPageTableBuffer>>,
    render_queue: Res<RenderQueue>,
    device: Res<RenderDevice>,
    mut uploaded_flag: ResMut<SvoUploadedThisFrame>,
    mut upload_state: ResMut<SvoUploadState>,
    mut page_manager: ResMut<SvoPageManagerResource>,
    mut commands: Commands,
) {
    let compact_dag = settings.as_deref().is_some_and(|s| s.compact_dag);
    let mode_changed = compact_dag != upload_state.last_compact_dag;

    // Check whether anything changed before doing any work.
    if !mode_changed
        && voxel_world.dirty_ranges.is_empty()
        && !voxel_world.needs_color_propagation
    {
        return;
    }

    if mode_changed {
        upload_state.invalidate_all();
        upload_state.last_compact_dag = compact_dag;
    }

    // Step 1: propagate average colors up the tree for LOD rendering.
    // Modified internal nodes are marked dirty by `propagate_lod_colors`.
    if voxel_world.needs_color_propagation && !voxel_world.is_compact {
        voxel_svo::world::svo_lod::propagate_lod_colors(&mut voxel_world);
        voxel_world.needs_color_propagation = false;
    }

    let dirty = voxel_world.take_dirty_ranges();
    let Some(svo_buffer) = svo_buffer else { return };

    let target = svo_buffer.write_target();

    // When `compact_dag` is enabled on a mutable 8-slot `VoxelWorld`, compress
    // into a popcount-packed Block-DAG for GPU upload while keeping CPU
    // `voxel_world.nodes` mutable for live editing.
    if compact_dag && !voxel_world.is_compact {
        let compressed =
            voxel_svo::svo::CompressedSvo::from_voxel_world(&voxel_world);
        if compressed.nodes.len() > svo_buffer.capacity_nodes {
            return;
        }
        let dag_bytes: &[u8] = cast_slice(&compressed.nodes);
        render_queue.write_buffer(target, 0, dag_bytes);
        // Ensure toggling back to 8-slot mode always re-syncs both buffers.
        upload_state.invalidate_all();
        uploaded_flag.0 = true;
        return;
    }

    let node_count = voxel_world.nodes.len();
    if node_count > svo_buffer.capacity_nodes {
        return;
    }

    let all_bytes: &[u8] = cast_slice(&voxel_world.nodes);

    match upload_state.plan_upload(
        node_count,
        svo_buffer.capacity_nodes,
        dirty,
    ) {
        UploadPlan::Full => {
            render_queue.write_buffer(target, 0, all_bytes);

            // Refresh page table on full syncs for 8-slot SVOs (skip for
            // popcount-packed Block-DAGs, which use compact rank indexing).
            if !compact_dag {
                let (_gpu_nodes, page_table_data) =
                    page_manager.0.build(&voxel_world, None);
                let need_new_pt_buf = page_table_buf
                    .as_ref()
                    .map(|b| b.capacity < page_table_data.len())
                    .unwrap_or(true);
                let pt_size = page_table_data.len();
                if need_new_pt_buf && pt_size > 0 {
                    commands.insert_resource(SvoPageTableBuffer::new(
                        &device, pt_size,
                    ));
                }
                if !page_table_data.is_empty() {
                    if let Some(pt_buf) = page_table_buf {
                        let pt_bytes: &[u8] = cast_slice(&page_table_data);
                        render_queue.write_buffer(&pt_buf.buffer, 0, pt_bytes);
                    }
                }
            }
        },
        UploadPlan::Incremental(ranges) => {
            for (start, end) in ranges {
                render_queue.write_buffer(
                    target,
                    start as u64,
                    &all_bytes[start..end],
                );
            }
        },
    }

    uploaded_flag.0 = true;
}

/// Swap BACK → FRONT so the Gaussian generator reads fresh data next frame.
pub fn double_buffer_swap_system(
    mut svo_buffer: ResMut<SvoDoubleBuffer>,
    mut uploaded_flag: ResMut<SvoUploadedThisFrame>,
) {
    if uploaded_flag.0 {
        svo_buffer.swap();
        uploaded_flag.0 = false;
    }
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use voxel_svo::svo::{
        VoxelMaterial,
        VoxelWorld,
    };
    use bevy::math::IVec3;

    #[test]
    fn upload_system_clears_dirty_on_take() {
        let mut world = VoxelWorld::new(4);
        let mat = VoxelMaterial::new(255, 0, 0, 128);
        world.set_voxel(IVec3::ZERO, mat);
        world.set_voxel(IVec3::new(1, 0, 0), mat);

        let ranges = world.take_dirty_ranges();
        assert!(!ranges.is_empty());
        for (start, end) in &ranges {
            assert!(end > start, "range must be non-empty: ({start}, {end})");
        }
        assert!(world.take_dirty_ranges().is_empty());
    }

    #[test]
    fn ranges_do_not_exceed_node_byte_length() {
        let mut world = VoxelWorld::new(4);
        for z in 0..4i32 {
            for y in 0..4i32 {
                for x in 0..4i32 {
                    world.set_voxel(
                        IVec3::new(x, y, z),
                        VoxelMaterial::new(1, 2, 3, 4),
                    );
                }
            }
        }
        let total_bytes = world.nodes.len() * 8; // OctreeNode = 8 bytes
        for (start, end) in world.take_dirty_ranges() {
            assert!(
                end <= total_bytes,
                "range [{start}, {end}) exceeds node buffer size {total_bytes}"
            );
        }
    }

    #[test]
    fn needs_color_propagation_set_on_set_voxel() {
        let mut world = VoxelWorld::new(4);
        assert!(!world.needs_color_propagation);
        world.set_voxel(IVec3::ZERO, VoxelMaterial::new(255, 0, 0, 16));
        assert!(world.needs_color_propagation);
    }

    #[test]
    fn double_buffer_upload_plan_transitions_full_to_incremental_and_resets() {
        use super::{
            SvoUploadState,
            UploadPlan,
        };

        let mut state = SvoUploadState::default();

        // Frame 1: initial full upload to buffer A.
        assert_eq!(state.plan_upload(100, 1024, vec![(0, 80)]), UploadPlan::Full);
        // Frame 2: full upload to buffer B, recording curr_dirty = (16, 24).
        assert_eq!(
            state.plan_upload(100, 1024, vec![(16, 24)]),
            UploadPlan::Full
        );
        // Frame 3: incremental — merges prev_dirty (16, 24) with curr_dirty (24, 32) → (16, 32).
        assert_eq!(
            state.plan_upload(100, 1024, vec![(24, 32)]),
            UploadPlan::Incremental(vec![(16, 32)])
        );
        // Frame 4: incremental — merges prev_dirty (24, 32) with curr_dirty (80, 88).
        assert_eq!(
            state.plan_upload(100, 1024, vec![(80, 88)]),
            UploadPlan::Incremental(vec![(24, 32), (80, 88)])
        );
        // World reset (node count shrinks) invalidates both buffers.
        assert_eq!(
            state.plan_upload(10, 1024, vec![(0, 80)]),
            UploadPlan::Full
        );
        assert_eq!(
            state.plan_upload(10, 1024, vec![(0, 8)]),
            UploadPlan::Full
        );
        // Capacity resize invalidates both buffers.
        assert_eq!(
            state.plan_upload(10, 2048, vec![(0, 8)]),
            UploadPlan::Full
        );
    }

    #[test]
    fn compact_dag_mode_flag_and_invalidation_resync_both_buffers() {
        use super::{
            SvoUploadState,
            UploadPlan,
        };
        use voxel_svo::svo::CompressedSvo;

        let mut world = VoxelWorld::new(4);
        assert!(!world.is_compact);
        world.set_voxel(IVec3::new(1, 2, 3), VoxelMaterial::new(200, 100, 50, 16));

        let compact = CompressedSvo::from_voxel_world(&world);
        assert!(compact.nodes.len() <= world.nodes.len());
        let compact_world = compact.into_voxel_world();
        assert!(compact_world.is_compact);

        let mut state = SvoUploadState::default();
        // Sync both buffers initially
        assert_eq!(state.plan_upload(20, 1024, vec![]), UploadPlan::Full);
        assert_eq!(state.plan_upload(20, 1024, vec![]), UploadPlan::Full);
        assert_eq!(
            state.plan_upload(20, 1024, vec![(0, 8)]),
            UploadPlan::Incremental(vec![(0, 8)])
        );

        // Switching compact_dag invalidates both double-buffers so full upload runs again
        state.invalidate_all();
        assert_eq!(state.plan_upload(20, 1024, vec![]), UploadPlan::Full);
        assert_eq!(state.plan_upload(20, 1024, vec![]), UploadPlan::Full);
    }
}
