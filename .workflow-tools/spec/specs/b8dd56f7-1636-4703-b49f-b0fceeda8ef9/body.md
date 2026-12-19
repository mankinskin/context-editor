# crates/voxel-render — Single-Pass SVO Compute Ray-Marcher & DepthBridge

## Behavioral Contract
- **Shader & Uniforms (`crates/voxel-render/src/svo_ray_march.wgsl`, `crates/voxel-render/src/svo_ray_march.rs`):**
  - Single compute pass writing `rgba16float` color and NDC `depth_buffer`, followed by `DepthBridge` (`crates/voxel-render/src/depth_bridge.rs`) writing Bevy `Depth32Float`.
  - `RayMarchUniformData` is strictly 256 bytes and 16-byte-aligned (`std::mem::size_of::<RayMarchUniformData>() == 256`), including `env_wind_time: [f32; 4]` and `env_weather: [f32; 4]` for living-world foliage/atmosphere hooks.
- **WebGPU Storage Budget:** `group(0)` uses **6 storage buffers ≤ 8** WebGPU guaranteed minimum: `@binding(0)` `octree`, `@binding(3)` `depth_buffer`, `@binding(5)` `page_table`, `@binding(6)` `instance_nodes`, `@binding(7)` `instances`, `@binding(8)` `tlas_nodes`.
- **Dynamic Instance TLAS (`crates/voxel-render/src/gpu/instance_tlas.rs`):** `InstanceNodePool` shares one GPU slab per `AssetId<VoxelVolumeAsset>` with a 4-frame deferred reclamation ring buffer (`DEFERRED_FREE_FRAMES = 4`); CPU flat binary BVH `build_tlas` packs `GpuVoxelInstance` (160 B) + `TlasNode` (32 B) and emits `TlasStats`; `sync_instance_tlas_system` is dirty-gated against `last_uploaded` packed instance bytes so idle frames skip BVH rebuild and GPU buffer uploads; `traverse_tlas` / `traverse_svo_local` / `tlas_trace_occlusion` integrate unified primary visibility, shadows, reflections, and `DepthBridge` NDC depth in one compute pass (early-outing in 1 branch when `instance_count == 0`).
- **Hardware-Only GPU Defaults & Cached Bind Groups (`crates/voxel-render/src/lib.rs`, `crates/voxel-render/src/svo_ray_march/pipeline.rs`):**
  - Automatic CPU/software adapter stepdown (`VoxelRenderAdapterProfile`, `check_render_adapter_system`, `DeviceType::Cpu` downscaling) is **removed**. Rendering hosts require a hardware GPU enforced by `crates/ui-shell` (`HardwareGpuPolicyPlugin`), with zero CPU fallback. `VoxelRenderSettings::default()` always targets hardware GPU rendering; any lower behavioral render quality (`?e2e=1` query overrides in app entrypoints) is explicit opt-in on hardware GPUs only. Headless Rust unit tests require no GPU.
  - `rebuild_ray_march_bind_groups` caches compute (`ComputeBindGroupKey`) and blit (`TextureViewId`) bind groups and recreates them only when bound buffer or texture-view IDs change.
- **Precision & Visual Invariants:**
  - Analytical ray–sphere intersection (`intersect_sdf_leaf`) shifts ray origin to `p_enter = ro_svo + rd_svo * t_enter` and uses perpendicular-vector discriminant `disc = half² - dot(perp, perp)` so Orthographic mode (`near = -1000`) has zero `f32` cancellation artifacts.
  - SDF shadow/self-shadow rays intersect exact SDF shapes (not full voxel boxes); completely enclosed SDF voxels remain visible.
  - No grey seam borders between adjacent voxels across render scales (`0.25x`–`1.0x`) or in metallic reflections.
  - Camera projection matrices match Bevy's main camera with zero SVO/diagram jitter during fast camera movement.
- **Render Scale & Resize:** Dynamic `render_scale` (`0.25x`, `0.5x`, `0.75x`, `1.0x`) and viewport resize rebuild textures/bind groups cleanly with zero WebGPU validation errors.

## Verification
- `cargo test -p voxel-render --features voxel-svo/rapier` (headless; requires no GPU)
- Browser E2E (`cd apps/level-editor/e2e && npm run test:behavioral` and `npm run verify-visual-baseline`) requires a hardware WebGPU adapter (`HARDWARE_GPU_REQUIRED` exit `3` on software/SwiftShader hosts; Linux Chromium SwiftShader is unsupported and hardware browser verification on Linux remains pending).
