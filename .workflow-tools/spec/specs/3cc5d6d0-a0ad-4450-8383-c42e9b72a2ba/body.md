# crates/voxel-render — Paged GPU Upload & Double Bind Groups

## Behavioral Contract
- **Paged Incremental Upload (`crates/voxel-render/src/upload.rs`, `gpu/svo_page_table.rs`, `gpu/double_bind_groups.rs`):**
  - Drains dirty SVO page ranges once per frame and uploads only modified ranges via `queue.write_buffer`.
  - Uses double-buffered bind groups to swap safely without stalling or referencing freed buffers on resize.
- **Planned (Task 2.7b.2):** `InstanceNodePool` slab allocator with 4-frame deferred ring-buffer reclamation so in-flight GPU frames never read overwritten dynamic entity nodes.

## Verification
- `cargo test -p voxel-render --features voxel-svo/rapier`
- Live/E2E voxel editing and preset switching produce zero WebGPU buffer errors.
