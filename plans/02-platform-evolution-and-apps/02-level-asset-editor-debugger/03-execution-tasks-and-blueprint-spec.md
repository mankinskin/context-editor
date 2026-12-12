# 2.3 — Phase 2 Execution Tasks & `.svo` Asset Blueprint Spec

> Parent: [Phase 2 Index](./README.md) · [Plan 02 Index](../README.md) · [Verification Strategy](../VERIFICATION-STRATEGY.md)

This document turns [01-architecture-and-ux.md](./01-architecture-and-ux.md) and [02-voxel-authoring-and-debugger.md](./02-voxel-authoring-and-debugger.md) into an ordered, ticket-mapped execution sequence with explicit test gates.

---

## 1. Ordered Execution Sequence

### Task 2.1 — Visual Defect Triage & Viewport Resolution/Resize Plumbing
- **Tickets:** `9d754852`, `20670af1`
- **Depends on:** Phase 1A.2 (`render_scale` & resize safety)
- **Scope:**
  - Re-run `apps/level-editor/e2e/verify-visual-baseline.mjs` against the current DDA ray-marcher, catalog any remaining visual defects from `9d754852`, and fix confirmed rendering bugs.
  - Wire viewport resize & render-scale (`0.25x`, `0.5x`, `0.75x`, `1.0x`) controls into `apps/level-editor`.
- **Verification:**
  - **L1/L2:** `cargo test --workspace` + updated visual baseline pass.
  - **L3 (Agent Browser Test):** Resize viewport and cycle render scales in browser; verify zero WebGPU errors and crisp/scaled canvas output.

### Task 2.2 — Camera Projection Controls & Orbit Mode
- **Ticket:** `bf84b044`
- **Depends on:** Phase 1A.2 (`CameraRigPlugin`)
- **Scope:**
  - Wire `FreeFly`, `FpsCharacter`, `OrbitFocus`, and `Orthographic` modes + FOV slider + Perspective/Ortho toggle + camera bookmarks into `apps/level-editor`.
- **Verification:**
  - **L1:** Camera projection/orbit unit tests.
  - **L3 (Agent Browser Test):** Switch all 4 camera modes, toggle Ortho/Perspective, recall a bookmark, verify screenshot changes.
  - **L4 (Human):** Test Free-Fly, FPS, and Orbit feel & mouse sensitivity on Native + Web.

### Task 2.3 — Unified Workbench UI (`DockLayout`, `PropertyGrid`, `LogConsole`)
- **Depends on:** Phase 1A.1 (`ui-shell` core widgets), Phase 1A.4 (`kernel-introspect`)
- **Scope:**
  - Replace ad-hoc `LevelEditorSnapshot` / `GlassPanel` layout in `apps/level-editor` with `DockLayout`: Scene Tree (left), `PropertyGrid` Inspector (right), `LogConsole` (bottom), Mode/Tool Toolbar (top), `CommandPalette` (`Ctrl+K`).
  - Register `VoxelRenderSettings`, `ThemePalette`, `MaterialRefMap`, `Transform`, `DirectionalLight`/`PointLight`, and physics settings in `InspectableRegistry`.
- **Verification:**
  - **L1:** `cargo test -p ui-shell --features native-ui` + WASM check.
  - **L3 (Agent Browser Test):** Select scene entities in Scene Tree, edit light color & render settings in `PropertyGrid`, verify live visual update and zero input leak.

### Task 2.4 — Generic Voxel/Entity Selection & Group Editing
- **Ticket:** `95416cf9`
- **Depends on:** Phase 1A.3 (`diagram-render`), Phase 1A.4 (`SelectedEntities`), Task 2.3
- **Scope:**
  - Unified 3D raycast picking: hits both Bevy entities (lights, dynamic bodies, props) and SVO voxels (`voxel-svo` traversal).
  - Single click, Shift-multi-select, and box/region voxel selection (`IVec3` min/max bounds rendered via `diagram-render::aabb`).
  - Voxel group operations: Copy, Cut, Paste, Rotate 90°, Mirror, Fill — all pushed onto `VoxelUndoStack`.
- **Verification:**
  - **L1:** Unit tests for raycast picking priority, group copy/rotate/mirror math, and undo/redo round-trips.
  - **L3 (Agent Browser Test):** Click entity & voxel region, trigger Fill + Undo via toolbar/`CommandPalette`, verify visual state changes and reverts.

### Task 2.5 — Interactive Transform Gizmo
- **Ticket:** `c826b457`
- **Depends on:** Phase 1A.3 (`diagram-render` X-ray pass), Task 2.4 (`SelectedEntities`)
- **Scope:**
  - Render Translate / Rotate / Scale gizmo axes in the `diagram-render` X-ray pass around the active `SelectedEntities` pivot.
  - Handle pointer ray-axis/plane intersection for dragging, with optional grid (`0.25`/`1.0`) and angle (`15°`/`45°`) snapping and undo support.
- **Verification:**
  - **L1:** Unit tests for ray-axis projection, plane drag deltas, and grid/angle snapping.
  - **L3 (Agent Browser Test):** Select a light/prop entity, drag a gizmo axis in browser, assert `Transform` updates in `PropertyGrid` and scene screenshot shifts.
  - **L4 (Human):** Verify gizmo drag ergonomics, visual clarity, and snapping feel.

### Task 2.6 — Movable-Entity Physics & World/Camera Collision
- **Ticket:** `76f0bfec`
- **Depends on:** Task 2.2, Task 2.4
- **Scope:**
  - Verify and harden dynamic rigid bodies, kinematic FPS character, and test projectiles colliding against mutable `16³` SVO Rapier chunk colliders.
  - Auto-spawn and despawn `VoxelChunkCollider` entities from `DirtyChunks` via a `HashMap<IVec3, Entity>` chunk-entity map in `crates/voxel-svo/src/physics.rs`, and remove/despawn `Collider` when a chunk becomes empty.
  - Fix the single-box local `center` offset drop in `rebuild_chunk_collider` (always preserve `(center, Quat::IDENTITY, cuboid)` via `Collider::compound(boxes)`).
  - Wire `DirtyChunks::mark` into all SVO mutation paths (initial scene bootstrap, world presets, brush Paint/Carve, group Fill/Paste, and Undo/Redo) without frame stalls, and reconcile `FLOOR_Y` / `SVO_GROUND_Y` so SVO chunk colliders replace the static flat `Ground Collider` in `apps/level-editor/src/bootstrap.rs`.
  - Decouple the editor camera (`EditorCamera`, direct `Transform` control with zero Rapier collider so `FreeFly` is truly unconstrained) from the physical `PLAY`-mode `PlayerPawn` (owns capsule `Collider`, `KinematicCharacterController`, and `vertical_velocity`), and unify camera pose (`yaw`/`pitch`) under `CameraRigPlugin` while removing the legacy `DebugOverlayState::free_fly` mirror.
  - Add a "Dynamic Physics Drop" scenario preset in `apps/level-editor/src/presets.rs`.
- **Verification:**
  - **L1:** Rapier integration tests (body rests on voxel floor, falls through after floor voxels are carved).
  - **L3 (Agent Browser Test):** Load Physics Drop preset, carve floor under a dynamic body, verify body falls in subsequent frames.

### Task 2.7 — `.svo` Asset Blueprint Format & Asset Browser
- **Depends on:** Task 2.4 (voxel region selection)
- **Scope:**
  - Implement `.svo` blueprint export/import (schema in Section 2 below) in `crates/voxel-svo` (pure serialization) and `crates/editor-tools` (extract/stamp commands with undo).
  - Add an Asset Browser tab in `apps/level-editor` to list, preview metadata, and stamp saved blueprints into the scene.
- **Verification:**
  - **L1:** Round-trip serialize/deserialize tests for `AssetBlueprint` (including sockets & material tags) and stamp/undo tests.
  - **L3 (Agent Browser Test):** Extract a voxel region as a blueprint, stamp it at a new position, verify screenshot shows duplicated structure.

### Task 2.8 — Graphics Debugger HUD & Multi-Scenario Regression Suite
- **Depends on:** Tasks 2.1–2.7
- **Scope:**
  - Wire full debug visualization modes (`Lit`, `Normals`, `Depth`, `TraversalSteps`, `LodLevel`), SVO wireframe depth filter, and `FrameMetrics` telemetry panel.
  - Expand `apps/level-editor/e2e/verify-visual-baseline.mjs` to capture & verify multiple scenario presets and debug modes.
- **Verification:**
  - **L1/L2:** All unit tests + multi-scenario visual baseline suite passes.
  - **L3 (Agent Browser Test):** Cycle all debug visualization modes in browser and verify telemetry updates.
  - **L4 (Human — Phase 2 Sign-off):** Complete end-to-end scene authoring, blueprint stamping, physics test, and debugger session on both Native (`native-ui`) and Web (`wasm32`).

---

## 2. `.svo` Asset Blueprint Schema (Contract for Level Editor & Strategy RPG)

Each reusable voxel asset (tree, rock, building, turret, ship hull) is stored as a self-contained `AssetBlueprint` (binary `.svo` payload + JSON/RON metadata header or single versioned container):

```rust
pub struct AssetBlueprint {
    pub format_version: u32,            // starts at 1
    pub id: String,                     // stable kebab-case identifier
    pub name: String,                   // display name
    pub dimensions: [u32; 3],           // bounding voxel extent (x, y, z)
    pub origin_anchor: [f32; 3],        // local pivot / ground-contact anchor
    pub tags: Vec<String>,              // e.g. ["building", "t1", "extractor"]
    pub material_palette: Vec<VoxelMaterial>,
    pub sockets: Vec<BlueprintSocket>,  // attachment points for turrets, belts, doors
    pub svo: CompressedSvo,             // popcount-packed Block-DAG payload
}

pub struct BlueprintSocket {
    pub name: String,                   // e.g. "turret_mount_0", "belt_in"
    pub kind: String,                   // semantic socket type
    pub local_pos: [f32; 3],
    pub local_forward: [f32; 3],
}
```

- **Why this matters:** Authoring buildings, props, and vehicles with this schema in `apps/level-editor` lets `apps/strategy-rpg` (Phase 4 M3+) load and construct the exact same `.svo` blueprints without a separate asset pipeline.

---

*Back to [Phase 2 Index](./README.md) · [Phase 1A Tasks](../01-shared-kernel-and-platform/04-phase-1a-task-breakdown.md)*
