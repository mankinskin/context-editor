# crates/voxel-render — Single-Pass SVO Compute Ray-Marcher & DepthBridge

## Behavioral Contract
- **Shader (`crates/voxel-render/src/svo_ray_march.wgsl`):** Single compute pass writing `rgba16float` color and NDC `depth_buffer`, followed by `DepthBridge` (`crates/voxel-render/src/depth_bridge.rs`) writing Bevy `Depth32Float`.
- **WebGPU Storage Budget:** `group(0)` currently uses 3 storage buffers (`@binding(0)` `octree`, `@binding(3)` `depth_buffer`, `@binding(5)` `page_table`); must remain `≤ 8` (Task 2.7b.2 adds 3 for TLAS = 6 total).
- **Precision & Visual Invariants:**
  - Analytical ray–sphere intersection (`intersect_sdf_leaf`) shifts ray origin to `p_enter = ro_svo + rd_svo * t_enter` and uses perpendicular-vector discriminant `disc = half² - dot(perp, perp)` so Orthographic mode (`near = -1000`) has zero `f32` cancellation artifacts.
  - SDF shadow/self-shadow rays intersect exact SDF shapes (not full voxel boxes); completely enclosed SDF voxels remain visible.
  - No grey seam borders between adjacent voxels across render scales (`0.25x`–`1.0x`) or in metallic reflections.
  - Camera projection matrices match Bevy's main camera with zero SVO/diagram jitter during fast camera movement.
- **Render Scale & Resize:** Dynamic `render_scale` (`0.25x`, `0.5x`, `0.75x`, `1.0x`) and viewport resize rebuild textures/bind groups cleanly with zero WebGPU validation errors.

## Verification
- `cargo test -p voxel-render --features voxel-svo/rapier`
- `cd apps/level-editor/e2e && npm run test:behavioral` (preset switching, render scale, ortho spheres, zero WebGPU errors)
- `cd apps/level-editor/e2e && npm run verify-visual-baseline`
