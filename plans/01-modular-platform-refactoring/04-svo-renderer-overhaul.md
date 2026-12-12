# Phase 4: SVO Ray-Tracing Renderer Overhaul

## Current Bottlenecks (Verified in Code)

1. **Uncompressed 8-slot octree** (`kernel/src/svo/mod.rs:248`): `descend_and_allocate` allocates 8 `OctreeNode`s per subdivided parent even if only 1 child is occupied.
2. **Full-tree rebuild & upload on every edit** (`kernel/src/svo/upload.rs:155`): `svo_paged_upload_system` ignores `dirty_ranges` offsets, rebuilds the entire GPU buffer via `PageManager::build(&voxel_world, None)` (no frustum culling), and re-uploads all bytes.
3. **Inefficient WGSL traversal** (`kernel/src/render/svo_ray_march.wgsl:484`):
   - Per internal node: loops all 8 children, runs `ray_aabb_slab` on each, and **insertion-sorts** them in registers.
   - Fixed stack `array<StackEntry, 12>` can overflow on depth-12 trees when pushing multiple children per level.
   - `FEAT_NEIGHBOR_BLEND` does 6–9 full `O(max_depth)` root-to-leaf `svo_lookup` walks per hit pixel.
4. **Extra memory bandwidth & blit pass**: Compute shader writes `4 × f32` per pixel to a linear `array<f32>` storage buffer, then a fullscreen render pass reads it back to blit to `ViewTarget`.

---

## Upgrade Roadmap (Staged for Benchmarking)

### Stage 4.1 — Direct Storage Texture Output & Profiling Baseline
- Add GPU timestamp queries (or frame-time + pass-time telemetry in `DebugStats`) and a deterministic benchmark camera path.
- Replace `color_buffer: array<f32>` + fullscreen blit with a `texture_storage_2d<rgba16float, write>` (or `rgba8unorm`) written directly by the compute pass, composited cleanly with Bevy's `ViewTarget`.
- Keep `depth_buffer` as a `r32float` texture or tight `f32` buffer feeding `DepthBridgeNode` so standard Bevy meshes/gizmos/wireframes depth-test accurately against ray-traced voxels.

### Stage 4.2 — Fast Parametric 3D DDA / ESVO Traversal
Replace the stack-sort traversal in `svo_ray_march.wgsl`:
- Implement **Laine & Karras (ESVO) parametric octree traversal** using ray-octant mirroring (`octant_mask` XOR) and `(tx0, ty0, tz0) .. (tx1, ty1, tz1)` midpoint planes `(txm, tym, tzm)`:
  - Visits children strictly front-to-back with **zero** child AABB slab intersections and **zero** sorting.
  - Stack stores only `(parent_idx, t_max)` per tree level (1 entry per depth level → guaranteed no overflow at depth 12, tiny register footprint).
- Add **empty-space skipping** via bitmask / mip occupancy and **primary-ray beam optimization** (optional 1/4-res coarse pre-pass that advances primary rays close to the first surface hit).

### Stage 4.3 — Compressed SVO / Brickmap & Incremental GPU Paging
Move away from flat 8-slot allocation:
- **Compact child storage (popcount indexing)** or **64-tree / 4³–8³ Leaf Bricks**:
  - Top levels: sparse octree / 64-tree with popcount-packed child offsets (only occupied children allocated).
  - Leaf level: dense `4×4×4` or `8×8×8` **bricks** (bitmask occupancy + palette-indexed materials).
  - Benefits:
    - 4×–10× memory reduction & vastly better GPU L1/L2 cache locality.
    - Neighbor queries (`blend_with_neighbors`, normals, AO) become cheap local brick bit-shifts instead of `O(max_depth)` root-to-leaf walks.
    - Enables **DAG (Directed Acyclic Graph) deduplication** for identical subtrees/bricks in static or semi-static scenes (huge win for the Graphics Demo).
- **True Incremental Dirty-Page Uploads**:
  - Allocate fixed-size GPU pages/bricks via a free-list allocator (`BrickPool` / `PagePool`).
  - On voxel edit, mark only the touched brick + its ancestor chain dirty and issue targeted `queue.write_buffer(buf, page_offset, bytes)` calls.
  - Wire actual camera frustum + distance priority into `PageManager` streaming so large worlds only keep visible/nearby pages resident.

### Stage 4.4 — SDF Meshlets & Hierarchical LOD
To support your **compressed SVO + ray tracing + SDF meshlets + LOD** graphics demo:
- **Brick-level SDF / Hermite data or Analytic SDF Meshlet Attachments**:
  - Leaf bricks (or dedicated meshlet chunks) can store quantized SDF values (e.g., `i8` per corner on an `8³` brick for trilinearly interpolated smooth surfaces) *or* a compact list of parametric SDF primitives/CSG ops ("SDF Meshlets") bounded by the brick's AABB.
  - Ray traversal uses the SVO/64-tree for fast coarse empty-space skipping, then sphere-traces inside the hit brick/meshlet.
- **Continuous Hierarchical LOD**:
  - Store filtered attributes per internal node (average albedo, roughness, metallic, normal cone / coverage) rather than a single flat color.
  - Use cone-traced / pixel-footprint LOD selection with smooth cross-fading (or temporal TAA/reprojection) instead of noisy per-pixel stochastic popping alone.
- **Secondary Rays**:
  - Cast shadow, AO, and reflection rays at coarser LOD levels (cone-widening with distance) so secondary rays are 3×–5× cheaper than primary rays.

---

## Verification & Benchmarks

- Benchmark every stage on a fixed camera flythrough across `Default Scene`, `Terrain`, and a high-detail stress scene (e.g., 10M+ voxels):
  - Record primary ray ms, shadow/reflection ms, CPU edit-to-GPU upload ms, and VRAM footprint.
- Update `sandbox-app/e2e/verify-visual-baseline.mjs` baselines intentionally at each visual-quality milestone.
- Unit-test ESVO traversal parity against CPU reference raycast (`voxel-svo`) on edge cases (axis-aligned rays, rays starting inside geometry, negative ray directions, octree boundaries).
