# Phase 1: Cleanup & Dead-Code Removal

## Goal

Strip out leftover code from the abandoned Gaussian/voxel-splat + tiled-rasteriser architecture so the codebase accurately reflects the active **SVO Ray March + Depth Bridge + Wireframe Overlay + Dioxus UI** pipeline before splitting crates.

---

## 1. Remove Dead Render-Graph Nodes & Unused Shaders

In `kernel/src/render/mod.rs`:

- **Remove `BufferSwapNode` (`stub_node!(BufferSwapNode)`)**: The SVO double-buffer swap already happens in `PostUpdate` via `double_buffer_swap_system` in `kernel/src/svo/upload.rs`. The render-graph node is a pure no-op.
- **Remove `UiCompositeNode` and `kernel/src/render/ui_composite.rs` / `ui_composite.wgsl`**: `UiCompositeNode::run` is a stub waiting for the old tiled rasteriser. Both Web (DOM overlay) and Native (`NativeUiPlugin` via Blitz + Vello CPU) already composite 2D UI cleanly without this pass.
- **Remove `generate_mipmaps` stub** in `kernel/src/render/mod.rs`.
- **Audit and remove `ParticleComputeNode` (`kernel/src/render/particle_inject.rs` + `particle_inject.wgsl`) and `kernel/src/splat/`**:
  - `ParticleComputeNode` writes into a `VoxelSplat` buffer that `SvoRayMarchNode` never reads.
  - `kernel/src/splat/mod.rs` (`VoxelSplat`, `SplatParams`, `ProjectedSplat`, `CameraUniforms`) and `kernel/src/splat/force_compute.rs` (`force_compute.wgsl`) belong to the old splat pipeline.
  - Either delete them cleanly or move them into an archive/experimental module if you intend to revive GPU particles later.
  - Also remove the stale `seed_ambient_emitter` call in `sandbox-app/src/world.rs` / `sandbox-app/src/bootstrap.rs` (which still targets old coordinates `512, 261, 540` instead of `2048, 1024, 2048`).
- **Audit `kernel/src/render/glass.rs` & `kernel/src/ui/bridge.rs`**:
  - `UiBridgePlugin` extracts DOM rects via `web_sys` into `UiPanelBuffer` solely for the stubbed `UiCompositeNode`.
  - `GlassPanelBuffer` was built for the old tiled rasteriser's glass pre-loop.
  - Remove both from the default render graph until/unless 3D in-world glass panels are actually implemented in a real render pass.
- **Check `kernel/src/render/pbr_material.wgsl` and `kernel/src/render/svo_common.wgsl`**:
  - `svo_ray_march.wgsl` currently inlines its own copies of `svo_child_mask`, `svo_first_child`, PBR functions, etc. Verify whether `pbr_material.wgsl` and `svo_common.wgsl` are actually imported anywhere; remove unused shader files or deduplicate via Bevy shader imports (`#import`).

Resulting clean render graph:

```text
EndMainPass → SvoRayMarch → DepthBridge → WireframeOverlay → Tonemapping
```

---

## 2. Remove Empty Placeholders & Stale Comments

- Delete `kernel/src/net/mod.rs` (empty placeholder file with only comments).
- Update stale module doc comments in `kernel/src/svo/mod.rs`, `kernel/src/svo/upload.rs`, `kernel/src/physics/mod.rs`, `kernel/src/editor/core.rs`, and `sandbox-app/src/bootstrap.rs` that still say "Gaussian splatting" or "tiled rasteriser".
- Remove the unused `PaletteMesh` component / `sync_palette_materials` dead path in `sandbox-app/src/bootstrap.rs` if no forward-rendered meshes use it (or keep it intentionally if mixing Bevy PBR meshes with voxels).

---

## 3. Clean Up `kernel/src/lib.rs` Re-exports

- Remove the flat backward-compatibility re-export block at the top of `kernel/src/lib.rs` (lines 22–72) once internal callers use canonical module paths (`crate::editor::debug_overlay`, `crate::world::theme`, etc.).

---

## Verification

- `cargo test -p context-editor-kernel`
- `cargo test -p context-editor-kernel --features native-ui --lib`
- `cargo run -p sandbox-app` — verify scene renders identically and debug panel works.
- `cargo check -p sandbox-app --target wasm32-unknown-unknown`
