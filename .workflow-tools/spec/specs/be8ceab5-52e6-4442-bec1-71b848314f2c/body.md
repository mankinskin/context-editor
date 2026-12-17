# crates/camera-rig — Multi-Mode 3D Camera Rig (Possession ↔ Strategic Orbit)

## Purpose
Shared Bevy 3D camera rig with zero voxel/physics dependencies (`crates/camera-rig/src/lib.rs`), serving `apps/level-editor`, `apps/econ-rts`, `apps/turnbased-rpg`, and `apps/graph-editor`.

## Supported Modes & Contracts (`P0.3` Implemented)
- **`FreeFly`:** Unconstrained 6-DOF editor navigation.
- **`FpsCharacter`:** First-person ground character view (used in `level-editor` PLAY mode and `econ-rts` `V` 1st-person toggle).
- **`CameraModeKind::ThirdPersonFollow`:** Cursor-aimed over-shoulder 3rd-person protagonist follow with hold-`MMB` free-look unlock (decoupling camera orbit from character aim) and continuous scroll-wheel handoff into `OrbitFocus` via `handoff_third_person_to_orbit` and `handoff_orbit_to_third_person`.
- **`OrbitFocus`:** Configurable orbit capture flags on `CameraRigSettings` (`orbit_allow_rmb`, `orbit_allow_mmb`, `max_orbit_distance`) so editor workflows keep `RMB` orbit while `apps/econ-rts` uses `MMB`-only orbit (`orbit_allow_rmb = false`, `orbit_allow_mmb = true`), preventing conflicts with `LMB` selection/marquee and `RMB` instant contextual orders.
- **`Orthographic`:** Isometric / top-down orthographic projection for graph/diagram/editor views.
- **`PlanetaryZoom` (`P6` planned):** Logarithmic altitude scaling from `1m` surface detail to `50,000+ km` orbit with Reverse-Z infinite projection.

## Verification
- `cargo test -p camera-rig && cargo check -p camera-rig --target wasm32-unknown-unknown`
- Downstream compile compatibility verified across `apps/level-editor`, `apps/econ-rts`, `apps/turnbased-rpg`, and `apps/graph-editor`.
