# crates/diagram-render — Depth-Tested & X-Ray 3D Overlays

## Behavioral Contract
- Renders batched 3D line segments, AABBs, wireframes, and transform gizmos in both depth-tested (respecting `voxel-render::VoxelRenderLabel::DepthBridge`) and X-ray passes.
- Shares the exact main-camera projection matrix so 3D diagram overlays stay locked to world geometry with zero jitter during fast camera motion.

## Verification
- `cargo test -p diagram-render`
- `cd apps/level-editor/e2e && npm run test:behavioral`
