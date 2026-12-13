# crates/editor-tools — Camera Rig, Selection, Gizmos & Voxel Authoring

## Behavioral Contract
- **Camera Rig (`crates/editor-tools/src/camera_rig.rs`, `character.rs`):**
  - Supports `FreeFly`, `FpsCharacter` (via decoupled `PlayerPawn` with Rapier capsule collider), `OrbitFocus`, and `Orthographic` (`Isometric`/`Top`/`Front`/`Right`).
  - Scroll zoom uses symmetric exponential scaling `(-scroll_y * 0.08).exp()` (~8% per wheel notch).
  - `OrbitFocus` and `Orthographic` modes move `orbit_target` via `WASD` (camera-relative XZ, with screen-up fallback for `Top` view), `Q`/`E` (world `±Y`), and `ShiftLeft` (2× sprint).
- **Selection & Gizmos (`selection.rs`, `gizmo.rs`):**
  - Unified raycast picking for ECS entities and SVO voxels, plus `IVec3` box selection and group ops (Copy, Cut, Paste, Rotate 90°, Mirror, Fill) on `VoxelUndoStack`.
  - X-ray Translate/Rotate/Scale gizmo for entities and live-updating integer-step Move Gizmo for selected voxel regions with atomic single-step Undo/Redo.
- **Authoring & Blueprints (`advanced_tools.rs`, `sdf_cutting.rs`, `blueprint.rs`, `undo.rs`):**
  - Paint, Carve, Smooth, Replace Material, SDF stamp/cut, and `.svo` blueprint extract/stamp commands with full undo/redo.

## Verification
- `cargo test -p editor-tools --features voxel-svo/rapier`
- `cd apps/level-editor/e2e && npm run test:behavioral`
