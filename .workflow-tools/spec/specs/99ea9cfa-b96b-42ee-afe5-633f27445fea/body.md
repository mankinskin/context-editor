# crates/world-geo & crates/sim-core — Planetary Fixed-Point Core & Deterministic Simulation Kernel

## Purpose
Defines the zero-Bevy planetary geometry leaf crate (`crates/world-geo`) and headless deterministic lockstep simulation kernel (`crates/sim-core`) governing Plan 03 (`P0`–`P7`).

## Locked Contracts (`P0` Implemented)
- **Acyclic Crate DAG (`Option A2`):** `crates/world-geo` has zero Bevy/GPU/UI dependencies (`serde` only) and is consumed directly by both `crates/voxel-svo` and `crates/sim-core` (re-exported by `sim-core`).
- **Fixed-Point Math & Coordinates (`crates/world-geo/src/{lib.rs,fixed_math.rs,coords.rs}`):**
  - `FIXED_SCALE: i64 = 1024` (`1/1024 m ≈ 0.98 mm`), `WorldPos { x: i64, y: i64, z: i64 }`, `WorldVel { x: i32, y: i32, z: i32 }`, `Bam16(pub u16)`.
  - Exact integer `isqrt_u128(u128) -> u64`, deterministic quarter-wave LUT `sin_cos_q15`, octant LUT `atan2_bam16`. Zero host `std` float transcendentals (`sin`/`cos`/`atan2`/`powf`) in authoritative `SimWorld` state or `state_hash()`.
- **Topology, Geology, Hydrology & Terrain Edits (`crates/world-geo/src/{topology.rs,geology.rs}`):**
  - `SurfaceTopology::{FlatPlane, CubeSpherePlanet { radius_mm: i64 }}` and `SurfaceFrame`.
  - `SurfaceSample` carrying `ground_y`, `water_surface_y`, `water_flow_dir_bam`, `water_table_depth_q8`, `soil_depth_q8`, `SubstrateKind`, `soil_fertility_q8`, `moisture_q8`, `canopy_q8`, `trample_wear_q8`.
  - `SectorId { face: u8, gx: i32, gz: i32 }` (`64 m × 64 m` default), `SectorWeather`, `ProceduralGeology::sample_surface`, and `TerrainEditOp::{SphereCarve, CraterImpact, FlattenPad, VoxelDelta}` in `TerrainEditLog`.
- **Simulation Kernel (`crates/sim-core/src/{spatial_hash.rs,terrain_query.rs,entity.rs,command.rs,world.rs,picking.rs,lockstep.rs,bevy_bridge.rs}`):**
  - Planetary `SimClock::multipliers_at(surface_normal)` using fixed-point LUT math; `SimRng::sector_rng(world_seed, tick, face, gx, gz)`.
  - `GeologyTerrainQuery` bridges `ProceduralGeology` + `TerrainEditLog` into `SimWorld`.
  - `SpatialHashGrid` deterministic sorted-cell separation & wading drag; `EntityTable`, `ControlMode::{Autonomous, DirectSquad, Possessed}`, `AvatarStance::SelfCareAndLocalLead`, and `SimCommand::{DirectInput, ApplyTerrainEdit, MoveUnits, PlaceStructure}`.
  - True 3D picking via `PickTarget` and `raycast_pick_target` (`picking.rs`).
  - Bevy integration (`bevy_bridge.rs`): `FloatingOrigin { world_origin: WorldPos }` + canonical `world_pos_to_render_vec3` (`DEFAULT_SURFACE_VOXEL_SCALE_M = 0.5`), `SimSet` system ordering, and `SimControl::pause_at_tick` deterministic stop hook.
  - Lockstep determinism harness (`lockstep.rs` + `examples/p0_lockstep_hash.rs`): `build_p0_lockstep_world` and `run_p0_lockstep_headless` verify Native == Browser WASM bit-exact `state_hash()`.

## Budgets
- Native == Web (`wasm32`) bit-exact `state_hash()` regardless of camera movement.
- `20 Hz` Micro tick budget; `< 15 MB` WASM32 macro-sim memory (`P7`); `16×16`+halo sub-tiling for `64×64` GPU tiles within WebGPU's `16 KB` workgroup & `8` storage-buffer/stage limits.

## Verification
- `cargo test -p world-geo && cargo check -p world-geo --target wasm32-unknown-unknown`
- `cargo test -p sim-core --features bevy && cargo check -p sim-core --features bevy --target wasm32-unknown-unknown`
- `cargo run -p sim-core --example p0_lockstep_hash`
