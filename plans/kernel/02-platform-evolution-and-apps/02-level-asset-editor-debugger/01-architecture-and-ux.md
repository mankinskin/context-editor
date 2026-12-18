# 2.1 — Level Editor Architecture, Camera, Selection & Inspector

> Parent: [Phase 2 Index](./README.md) · [Plan 02 Index](../README.md)

---

## 1. Relocation & Consolidation

- Move `sandbox-app/` → `apps/level-editor/` in workspace `Cargo.toml`.
- Keep `apps/svo-demo/` as a minimal zero-physics renderer benchmark/demo, while `apps/level-editor/` becomes the full-featured authoring and debugging workbench.
- Replace ad-hoc `LevelEditorSnapshot` / `GlassPanel` boilerplate with the shared `ui-shell` `DockLayout` (Scene Tree left, Inspector right, Console/Timeline bottom, Mode Toolbar top).

## 2. Camera & Viewport Controls (Tickets `20670af1`, `bf84b044`)

- **Modes:** Free-Fly, FPS Character (with Rapier physics), Orbit-around-Selection, and Top-Down/Side Orthographic.
- **Projection & Resolution:** Live FOV slider, Perspective/Ortho toggle, internal render-scale selector (0.25x, 0.5x, 0.75x, 1.0x) to test both crisp editor views and low-fi pixel-art game rendering.
- **Bookmarks:** Save/recall camera viewpoints for repeatable debugging and visual regression baselines.

## 3. Generic Selection & Transform Gizmos (Tickets `95416cf9`, `c826b457`)

- **3D Raycast Picking:** Unified raycast hitting both Bevy entities (lights, triggers, dynamic props, characters) and SVO voxels (`voxel-svo` traversal).
- **Selection Modes:** Single click, Shift-multi-select, box/region voxel selection (`IVec3` min/max bounds).
- **Transform Gizmo:** Translate / Rotate / Scale axes rendered via the shared `diagram-render` X-ray pass, supporting snapping (grid/angle) and group transforms.

## 4. Live Entity & Parameter Inspector

- Powered by `kernel-introspect` + `ui-shell::PropertyGrid`:
  - **Scene Tree:** Browse all spawned entities (lights, cameras, physics bodies, dynamic voxel instances, world presets).
  - **Component Inspector:** Edit `Transform`, `PointLight`/`DirectionalLight` color/intensity/shadows, `RigidBody`/`Collider` settings, and custom domain components live.
  - **Runtime Render & Theme Inspector:** Edit `VoxelRenderSettings`, `ThemePalette`, and `MaterialRefMap` with instant visual feedback.
