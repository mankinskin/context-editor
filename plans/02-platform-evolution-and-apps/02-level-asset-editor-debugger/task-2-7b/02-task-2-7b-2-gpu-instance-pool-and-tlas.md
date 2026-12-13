# Task 2.7b.2 — GPU `InstanceNodePool`, Flat CPU BVH TLAS & Single-Pass `svo_ray_march.wgsl`

> Parent: [Task 2.7b Index](./README.md) · Depends on: [Task 2.7b.1](./01-task-2-7b-1-volume-asset-and-cow.md) · Crate: `crates/voxel-render`

---

## Goal

Render any number of transformed `VoxelVolumeInstance` entities inside the **existing single compute ray-march pass** (`svo_ray_march.wgsl`) with unified primary visibility, hard/soft shadows, metallic reflections, and `DepthBridge` NDC depth — staying within WebGPU's 8-storage-buffer limit (`6 ≤ 8`) and adding `< 0.5 ms` CPU TLAS overhead per frame.

---

## 1. GPU Storage Layout & Alignment (`crates/voxel-render/src/gpu/instance_tlas.rs`)

### Bind Group 0 Budget (Total: 6 Storage Buffers ≤ 8 WebGPU Minimum)
Existing bindings (unchanged):
- `@binding(0)` `octree: array<vec2u>` (storage, read)
- `@binding(1)` `uniforms: RayMarchUniforms` (uniform)
- `@binding(2)` `svo_tf: SvoTransform` (uniform)
- `@binding(3)` `depth_buffer: array<f32>` (storage, read_write)
- `@binding(4)` `color_texture: texture_storage_2d<rgba16float, write>` (storage texture)
- `@binding(5)` `page_table: array<u32>` (storage, read)

New bindings:
- `@binding(6)` `instance_nodes: array<vec2u>` (storage, read) — slab pool of local `CompressedSvo` nodes (`OctreeNode` = 8 bytes = `vec2u`).
- `@binding(7)` `instances: array<GpuVoxelInstance>` (storage, read) — active per-instance transforms and metadata.
- `@binding(8)` `tlas_nodes: array<TlasNode>` (storage, read) — flat binary BVH over active instance world AABBs.

*(When 0 instances exist, bind valid 1-element sentinel buffers and set `instance_count = 0` in `RayMarchUniforms` so `traverse_tlas` early-outs in 1 branch with zero overhead.)*

### `GpuVoxelInstance` (`#[repr(C)]`, `bytemuck::Pod + Zeroable`, 160 bytes, 16-byte aligned)
```rust
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct GpuVoxelInstance {
    pub world_to_local_svo: [[f32; 4]; 4], // 64 B: world → [0, 1]³ local SVO space
    pub local_to_world_nrm: [[f32; 4]; 3], // 48 B: upper 3×3 inverse-transpose in xyz, w=0
    pub tint: [f32; 4],                    // 16 B: RGB multiplier + blend
    pub bend_params: [f32; 4],             // 16 B: reserved for analytical ray bending
    pub node_base: u32,                    //  4 B: start index in instance_nodes
    pub max_depth: u32,                    //  4 B: local SVO depth (1..=8)
    pub flags: u32,                        //  4 B: CAST_SHADOWS | ENABLE_RAY_BEND | ...
    pub voxel_world_size: f32,             //  4 B: world size of 1 local leaf voxel (for LOD)
}
```

### `TlasNode` (`#[repr(C)]`, `bytemuck::Pod + Zeroable`, 32 bytes, 16-byte aligned)
```rust
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct TlasNode {
    pub aabb_min: [f32; 3],
    pub left_or_first: u32, // internal: left child index; leaf: first instance index
    pub aabb_max: [f32; 3],
    pub count: u32,         // 0 = internal node (right child = left_or_first + 1); >0 = leaf count
}
```

---

## 2. `InstanceNodePool` Slab Allocator with Deferred Ring-Buffer GC

- Tracks `HashMap<AssetId<VoxelVolumeAsset>, SlabEntry { node_base: u32, node_len: u32, revision: u64 }>`.
- **Sharing:** Multiple `VoxelVolumeInstance` entities referencing the same `AssetId` share one `SlabEntry` (zero duplicate GPU memory).
- **Deferred reclamation (from `DEFORMABLE_SVO_ENTITIES.md`):** When an asset is updated (CoW edit) or despawned, its old `(node_base, node_len)` range is pushed onto a 4-frame ring buffer (`pending_frees: VecDeque<(u64, FreeRange)>`) and only merged back into the coalescing free-list once `frame_index >= freed_at + 4`. This prevents in-flight GPU frames from reading overwritten nodes and eliminates synchronous GC stalls.
- **Dirty upload:** Only newly allocated or updated `SlabEntry` ranges are written via `queue.write_buffer` (growing the GPU buffer geometrically by 2× only when capacity is exceeded, triggering `DoubleBindGroups` rebuild).

---

## 3. CPU Flat BVH TLAS Builder (`build_tlas`)

- Extracts active `(Entity, GlobalTransform, VoxelVolumeInstance)` into render world each frame.
- Computes world-space AABB for each instance by transforming the 8 corners of `(local_aabb_min, local_aabb_max)` by `GlobalTransform`.
- Builds a compact binary BVH (longest-axis midpoint/median split; leaf size ≤ 2) in `< 0.2 ms` for up to 1,000+ instances, reordering `GpuVoxelInstance` indices so leaf ranges are contiguous.
- Emits `TlasStats { instance_count, unique_assets, pool_nodes_used, tlas_node_count, build_time_us }` for Task 2.8's Graphics Debugger HUD.

---

## 4. WGSL Single-Pass Integration (`crates/voxel-render/src/svo_ray_march.wgsl`)

1. **Factor Local SVO Traversal (`traverse_svo_local`):**
   - Mirrors the existing DDA octree traversal + `intersect_sdf_leaf` (preserving the shifted-origin perpendicular-vector sphere precision fix from `58dfe5e` and voxel seam/shadow fixes from `422f272`/`fb3ca73`), reading directly from `instance_nodes[inst.node_base + idx]` without world `page_table` indirection.
   - Accepts a `lod_pixel_threshold: f32` parameter so primary rays can use full/1 px detail while shadow & reflection rays can pass a coarser secondary-ray LOD threshold (per `DEFORMABLE_SVO_ENTITIES.md`).
2. **TLAS Traversal (`traverse_tlas` & `tlas_trace_occlusion`):**
   - Fixed-size stack (`var stack: array<u32, 32>`) traversing `tlas_nodes` front-to-back (near child pushed second so it pops first) with `t_max = world_hit.t`.
   - For each leaf instance whose world AABB intersects `[0, t_max]`:
     - Transform `(ro_world, rd_world)` by `inst.world_to_local_svo`. Note: `rd_local` is **not** normalized when converting `t_local` back so `t_local == t_world` directly (or explicitly rescale `t_world = t_local / length(rd_local)` while normalizing `rd_local` for DDA stability—prefer normalized `rd_local` + explicit `inv_len` rescale so SDF sphere/torus tracing stays exact under non-uniform or sub-meter `voxel_scale`!).
     - Run `traverse_svo_local`; if closer than `best_t`, record hit material (tinted by `inst.tint`), world-space normal (`normalize(local_to_world_nrm * local_normal)`), and `best_t`.
3. **Unified Shading & Depth Output:**
   - **Primary ray:** trace static `VoxelWorld` first → `traverse_tlas(ro, rd, world_hit.t)` → closer hit wins → feed into the exact same PBR lighting, ambient occlusion, metallic reflection, and `depth_buffer` (`DepthBridge`) write.
   - **Shadow ray:** `svo_trace_occlusion` checks static world SVO, then `tlas_trace_occlusion` (early-out on first hit with `CAST_SHADOWS` flag set).
   - **Metallic reflection ray:** traces static world SVO + `traverse_tlas` so dynamic voxel entities appear accurately in reflective floors/mirrors and reflect static terrain.

---

## 5. Verification (L1 & L2)

Unit tests in `crates/voxel-render`:
1. `gpu_struct_alignment_matches_wgsl` — compile-time/runtime size & offset checks for `GpuVoxelInstance` (160 B) and `TlasNode` (32 B).
2. `instance_node_pool_reuses_slabs_after_deferred_frames` — verifies slab sharing across instances, 4-frame deferred reclamation, and coalescing.
3. `tlas_bvh_ray_intersection_matches_brute_force` — builds TLAS over 64 random instances, traces 200 rays on CPU reference traversal, asserts identical closest hit as brute-force scan.
4. `wgsl_shader_compiles_with_naga` — validates `svo_ray_march.wgsl` parses and passes `naga` validation with `@binding(6..=8)` enabled (catches WGSL syntax/type/binding errors in L1 without needing a browser).
