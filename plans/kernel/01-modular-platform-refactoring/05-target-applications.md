# Phase 5: Blueprints for the Target Applications

All four target experiences share `crates/ui-shell` (2D Dioxus UI over 3D Bevy on Native + Web) while picking only the 3D rendering and domain crates they need.

---

## App 1: Level Editor & Graphics Debugger (`apps/level-editor`) — *Build First*

**Why first:** Evolves directly from `sandbox-app` and gives you visual inspection, profiling, and world-authoring tools that accelerate all other apps.

- **Crates used:** `ui-shell`, `voxel-svo`, `voxel-render`, `editor-tools`.
- **3D Rendering:** `VoxelRenderPlugin` + `WireframeOverlay` + Bevy gizmos (selection bounds, transform axes, ray debug lines, frustum visualization).
- **2D UI (Dioxus):**
  - Top bar: Play/Edit mode toggle, Save/Load world (`.svo` / chunk serialization), Undo/Redo stack.
  - Left panel: World presets, scene/brush palette, SDF CSG tool selector (paint, carve, smooth, stamp template).
  - Right panel: **Graphics Debugger** — live GPU pass timings, heatmap debug views (traversal step count, LOD level, brick residency, normals, depth), shader feature flags, camera bookmarking.
- **Key additions needed:**
  - World save/load format in `voxel-svo`.
  - Undo/Redo command history in `editor-tools`.
  - Debug visualization modes in `voxel-render` (`DebugViewMode`: Lit, Normals, Depth, TraversalSteps, LodLevel, PageId).

---

## App 2: SVO / Ray Tracing / SDF Meshlets / LOD Graphics Demo (`apps/svo-demo`)

- **Crates used:** `ui-shell`, `voxel-svo`, `voxel-render`, optional `editor-tools` (stats/wireframe only).
- **3D Rendering:** Full Phase 4 renderer — compressed 64-tree/DAG + leaf bricks + SDF meshlets + cone-widened shadows/reflections + continuous LOD.
- **2D UI (Dioxus):**
  - Minimal, sleek showcase HUD: preset camera flythroughs, split-screen comparison slider (e.g., Lit vs. Traversal Cost vs. LOD Level vs. Wireframe), VRAM / compression ratio / MRays-per-second readout, live LOD & SDF-blend sliders.
- **Key additions needed:**
  - Offline/startup DAG & brick compressor in `voxel-svo`.
  - SDF meshlet generator (convert procedural CSG or triangle meshes into brick-bounded SDFs).
  - Automated camera rail & benchmark mode for reproducible performance testing.

---

## App 3: 3D Low-Fi Pixel-Art Strategy RPG with Mutable Terrain (`apps/strategy-rpg`)

- **Crates used:** `ui-shell`, `voxel-svo` (mutable terrain authority + Rapier/grid pathfinding), plus either:
  - **Option A (Fastest to ship, classic low-fi look):** Standard Bevy 3D rendering to a **low-resolution offscreen render target** (e.g., 320×180 or 480×270 with nearest-neighbor upscaling + optional dithering/palette quantization) using greedy-meshed voxel terrain chunks + pixel-art billboard/low-poly unit sprites.
  - **Option B (Unified voxel look):** Low-resolution `voxel-render` pass (nearest-neighbor upscaled, flat/stepped cel-shading, crisp pixel-grid camera snapping) with units rendered as either dynamic voxel sprites or Bevy meshes composited via `DepthBridge`.
- **2D UI (Dioxus):**
  - Pixel-art styled CSS theme (via `AppShellConfig::native_stylesheet`).
  - Tactical HUD: turn order strip, selected unit stats/abilities, action bar, terrain elevation/tile inspector, dialogue box.
- **Domain crates:** Promote and refactor what's useful from `experimental-rpg` (`combat`, `inventory`, `skill`) into a clean `crates/rpg-core` with turn-based / tactical grid rules, A* pathfinding over `voxel-svo` height/walkability, and terrain-mutating abilities (crater explosions, raising stone walls, flooding tiles).
- **Key additions needed:**
  - Isometric / tactical orbit-and-pan camera controller with pixel-snapped projection.
  - Tile/voxel cursor picking + movement/attack range highlight overlay.
  - Low-res pixel-art post-process / upscale pass (keeps 2D Dioxus UI crisp at native resolution or optionally pixelated to match).

---

## App 4: 3D Graph Editor (`apps/graph-editor`)

- **Crates used:** `ui-shell`, standard Bevy 3D (`bevy_pbr` / instanced meshes + `bevy_gizmos` or custom instanced edge/node shader), and `experimental-graph` promoted to `crates/graph-core`.
- **Why NOT force SVO ray tracing here?**
  - A 3D graph editor benefits from crisp instanced spheres/rounded-boxes, anti-aliased Bezier/straight edges, fast ray-sphere/ray-cylinder picking, and smooth 60–120 FPS layout animation — standard Bevy instanced rendering + `ui-shell` is far simpler and faster than voxelizing graph nodes into an SVO. (You can still optionally render a voxel backdrop or export graphs to voxels later.)
- **2D UI (Dioxus):**
  - Search & filter bar, node/edge property inspector, layout algorithm controls (force-directed, hierarchical/layered, radial), import/export (JSON / DOT / context-engine hypergraph).
- **Key additions needed:**
  - Orbit/pan/focus camera controller.
  - 3D picking (ray-sphere / BVH) + drag-to-move nodes + click-drag edge creation.
  - 3D-to-2D projected node labels (rendered cleanly in Dioxus via screen-space coordinates pushed through `UiState`, avoiding blurry 3D text).

---

## Shared Crates That Emerge Naturally

As you build Apps 1–4, two small helper crates will pay for themselves immediately:
- **`crates/camera-kit`**: Reusable camera controllers (Free-fly/FPS, Orbit/Inspect, Tactical Isometric) that all respect `ui-shell`'s `UiInputState`.
- **`crates/pixel-post`** (if doing Option A/B for the Strategy RPG): Low-res render target + nearest-neighbor upscale + optional palette/dither pass that runs *before* `ui-shell` composites the 2D HUD.
