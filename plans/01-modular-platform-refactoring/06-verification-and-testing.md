# Verification & Testing Strategy

This document defines how changes across Phases 1–5 are verified: what is tested automatically, how tests are written, and where human checkpoints are required.

---

## 1. Automated Verification Layers

### Layer A — Pure Logic & Data-Structure Unit Tests (`cargo test --workspace`)
Colocated `#[cfg(test)]` modules testing deterministic logic with zero GPU or window dependencies:

- **SVO & Brickmap Invariants (`voxel-svo`):**
  - `set_voxel` / `remove_voxel` round-trips, `INTERIOR_FLAG` classification, compact/popcount child indexing, brick free-list allocation/reuse, DAG deduplication, and dirty-page tracking.
- **Traversal Parity (`voxel-svo`):**
  - CPU reference implementation of parametric 3D DDA / ESVO traversal compared against brute-force voxel intersection on edge cases: axis-aligned rays, negative ray directions, rays originating inside geometry, octree/brick boundaries, and depth-12 corners.
- **Physics & World Gen (`voxel-svo`):**
  - Deterministic noise/template generation and greedy box-merge collider counts.
- **GPU Struct Layout (`voxel-render`):**
  - `std::mem::size_of` and `bytemuck::Pod` alignment checks matching WGSL uniforms and storage structs.
- **Crate Boundary Hygiene:**
  - Verify `cargo tree -p ui-shell` has no voxel/physics/multiplayer deps and `cargo tree -p voxel-svo` has no Dioxus/WGPU/Blitz deps.

### Layer B — Headless Bevy ECS & Native UI Integration Tests (`cargo test -p ui-shell --features native-ui`)
Construct a headless `bevy::prelude::App` with `MinimalPlugins`, insert resources/entities, call `app.update()`, and assert on state transitions:

- **Native UI Rendering & Input Routing:** Mount Dioxus into `DioxusDocument` + `VelloCpuImageRenderer`, inject synthetic mouse/keyboard events, verify `UiInputState` (`pointer_over_ui`, `keyboard_captured`), and verify non-empty RGBA pixel output.
- **Typed UI ↔ ECS Bridge:** Trigger a Dioxus callback → verify command arrives in `UiCommands<C>` → run `app.update()` → verify `UiState<T>` snapshot version increments and reflects the new ECS state.
- **Editor Commands & Undo/Redo:** Paint/carve/preset commands mutate `VoxelWorld` and mark only the touched bricks/pages dirty.

### Layer C — Cross-Target Compilation & WGSL Validation
- **WASM Build Gate:** `cargo check --workspace --target wasm32-unknown-unknown` to catch native-only dependencies or APIs leaking into WASM.
- **Static WGSL Validation (to add in `voxel-render`):** Unit test using `naga` (already in `wgpu`'s dependency graph) to parse and validate every `.wgsl` shader during `cargo test`, catching WGSL syntax/type/binding errors in < 1 s without needing a GPU.

### Layer D — Headless GPU Readback & Visual Regression Tests
- **Browser Visual Baseline (`sandbox-app/e2e/verify-visual-baseline.mjs`):**
  - Spawns `trunk serve`, opens headless Chromium via Playwright, waits 30 frames for SVO upload + buffer swap, and compares the canvas screenshot against the committed baseline.
  - **Planned upgrade (Phase 4):** Replace the exact SHA-256 byte-hash check with a **per-pixel tolerance / SSIM diff** (saving a diff image on failure) so minor driver/AA variance doesn't cause false positives, and intentionally re-baseline at visual milestones.
- **Headless `wgpu` Compute Readback Tests (to add in Phase 4):**
  - Create an offscreen `wgpu::Device`, upload a small deterministic SVO/brick scene, dispatch `svo_ray_march.wgsl`, read back color & depth outputs, and assert expected pixel colors/depths at known ray coordinates (solid hit, sky miss, shadow occlusion, LOD fallback).

### Layer E — Performance Benchmarks (`cargo bench`)
- **CPU Benchmarks (`benches/cpu_prepare.rs` via Criterion):**
  - Measures `take_dirty_ranges`, incremental dirty-page upload preparation, brick compression, and uniform packing.
- **GPU Frame & Pass Timings (Phase 4):**
  - `wgpu` timestamp queries (and/or 100-frame fixed camera-rail averages) surfaced in the Graphics Debugger to track before/after ms/frame, MRays/s, and VRAM MB.

---

## 2. Human Verification Checkpoints

Automated tests catch crashes, regressions, and math errors, but cannot judge **interactive feel, visual artifacts in motion, UI ergonomics, or real-hardware frame pacing**. Manual verification is concentrated at 5 explicit checkpoints:

| Checkpoint | Trigger | What to Verify (~2–5 min) |
|---|---|---|
| **CP1 — Cleanup Parity** | End of [Phase 1](./01-cleanup-and-dead-code.md) | Run `cargo run -p sandbox-app` (and optionally `trunk serve`). Confirm scene visuals, debug panel, and wireframes match pre-cleanup behavior with no new console/driver warnings. |
| **CP2 — UI Shell Feel** | End of [Phase 3](./03-ui-shell-and-app-host.md) | Run the `ui-shell` minimal example + migrated app on Native and Web. Confirm mouse/keyboard capture feels natural (typing never moves the camera; 3D dragging never sticks on invisible overlays), window resize stays sharp, and native Blitz+Vello UI has no layout/input lag. |
| **CP3 — Ray Tracer Visuals & Speed** | After Phase 4.2 (DDA) & 4.3 (Bricks/Paging) | Fly through scenes and paint/carve voxels live. Inspect for seam cracks at brick/octree boundaries, shadow acne, LOD popping in motion, edit-frame stutter, and real GPU FPS on target hardware (verify adapter is not `llvmpipe`). Approve updated visual baselines. |
| **CP4 — SDF Meshlets & LOD Quality** | End of [Phase 4](./04-svo-renderer-overhaul.md) | Inspect close-up vs. distant transitions, silhouette smoothness, reflection/shadow quality, and Graphics Debugger heatmaps (traversal steps, LOD level, brick residency). |
| **CP5 — Per-App Experience** | First playable milestone of each [Phase 5](./05-target-applications.md) app | Playtest UX & art direction: pixel-art crispness & camera snapping (Strategy RPG), 3D node picking/dragging & label readability (Graph Editor), undo/redo & authoring workflow (Level Editor). |
