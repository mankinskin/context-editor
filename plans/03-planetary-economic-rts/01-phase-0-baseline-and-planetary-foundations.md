# Phase 0 (`P0`) — Baseline Sign-Off & Planetary Structural Foundations

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Active Next Phase (Deepened & Ready for Execution)**

**Why `P0` comes before `P1` (Economy):**
Plan 02 closed with the initial `sim-core` / `econ-rts` / `level-editor` R0 bootstrap (`379c0bf`, L1 passing on Native + `wasm32`). Before `P1` builds unified `EntityArchetype` tables, inventories, and stockpiles on top of `crates/sim-core`, `P0` closes R0's L2/L3 verification + living specs and locks the **cheap-now, expensive-later planetary invariants** (`i64` fixed-point `WorldPos`, `SurfaceTopology`/`SurfaceFrame`, `SectorId` + deterministic spatial hash, `TerrainEditOp` log, and local solar `SimClock`) so `P1`–`P4` never need a coordinate or terrain rewrite.

---

## Task Breakdown (`P0.1`–`P0.6`)

### `P0.1` — `WorldPos` (`i64` Fixed-Point) & `SurfaceTopology` / `SurfaceFrame`
- **Crate:** `crates/sim-core` (`src/coords.rs`, `src/topology.rs`, `src/entity.rs`, `src/terrain_query.rs`)
- **Design:**
  - Introduce `WorldPos { x: i64, y: i64, z: i64 }` with fixed scale `FIXED_SCALE: i64 = 1024` (`1/1024 m ≈ 0.98 mm` resolution, range `±9×10¹² km`, bit-exact across Native & WASM CPUs). Provide deterministic helpers (`from_meters`, `to_meters_f64`, `relative_to_f32(origin: WorldPos) -> Vec3`, `distance_sq_i128`).
  - Introduce `SurfaceFrame { pos: WorldPos, normal_up: Vec3, tangent_u: Vec3, tangent_v: Vec3 }` and `SurfaceTopology` enum/trait:
    - `FlatPlane` (active default for bounded/open-world maps & editor presets; `normal_up = (0, 1, 0)`).
    - `CubeSpherePlanet { radius_meters: f64 }` (math contract defined and unit-tested now: cube-face projection `(face: u8, u, v) ↔ unit_dir`, radial `normal_up`, antipodal test; full streaming enabled in `P5`).
  - Migrate `EntityTable::positions` and `move_targets` to `WorldPos` and update `TerrainQuery` to return `Option<SurfaceFrame>` (preserving a convenience `surface_height` helper for `FlatPlane`).
- **L1 Tests:** Earth-radius (`6,371,000 m`) round-trip precision test (`< 1 mm` error at surface), antipodal `CubeSpherePlanet` normal test, camera-relative floating-origin `relative_to_f32` precision test.

### `P0.2` — `SectorId` Partitioning & Deterministic Spatial Hash Grid
- **Crate:** `crates/sim-core` (`src/sector.rs`, `src/spatial_hash.rs`, `src/world.rs`)
- **Design:**
  - Introduce `SectorId { face: u8, gx: i32, gz: i32 }` (on `FlatPlane`, `face = 0` and `(gx, gz)` is a configurable sector grid, e.g., `64 m × 64 m`; on `CubeSpherePlanet`, `face ∈ 0..6`).
  - Track `sector_ids: Vec<SectorId>` in `EntityTable`.
  - Replace the `O(N²)` pairwise separation loop in `SimWorld::step_movement` with a deterministic fixed-cell `SpatialHashGrid` (sorted cell iteration / entity slot order so `state_hash()` remains bit-identical).
- **L1 Tests:** 2,000-unit separation step benchmark/correctness test + bit-identical `state_hash()` across repeated runs.

### `P0.3` — Layered `TerrainEditOp` Log (`Base + EditStack`)
- **Crate:** `crates/sim-core` (`src/terrain_edit.rs`, `src/world.rs`) & `crates/voxel-svo` (`src/world/region_pager.rs`)
- **Design:**
  - Add a deterministic, serializable `TerrainEditLog` to `SimWorld` containing `TerrainEditOp` variants:
    - `SphereCarve { center: WorldPos, radius_m: f32, tick: u64 }`
    - `CraterImpact { center: WorldPos, radius_m: f32, depth_m: f32, rim_height_m: f32, seed: u64, tick: u64 }`
    - `FlattenPad { center: WorldPos, half_extents_m: Vec2, target_elevation_m: f32, tick: u64 }`
    - `VoxelDelta { origin: WorldPos, material_id: u16, tick: u64 }`
  - Add `SimCommand::ApplyTerrainEdit(TerrainEditOp)` so terrain deformation goes through the lockstep `CommandLog` and feeds into `state_hash()`.
  - Update `WorldGenConfig` / `RegionPager` / `VoxelTerrainQuery` to evaluate `Base Procedural + TerrainEditLog` for both surface queries and chunk/region generation, dirtying overlapping loaded regions for immediate re-generation.
- **L1 Tests:** Applying a `CraterImpact` lowers terrain inside the crater, raises the rim, updates `TerrainQuery::surface_frame` & walkability deterministically, and matches bit-for-bit on command-log replay.

### `P0.4` — Planetary Local `SimClock::multipliers_at(surface_normal)`
- **Crate:** `crates/sim-core` (`src/clock.rs`)
- **Design:**
  - Keep `SimClock::multipliers()` as a thin wrapper calling `multipliers_at(Vec3::Y)` so existing `FlatPlane` callers work unchanged.
  - Implement `SimClock::sun_dir()` and `SimClock::multipliers_at(surface_normal: Vec3)` computing local solar elevation (`dot(surface_normal, sun_dir)`), local daylight/solar output, and latitude-aware seasonal growth multipliers.
- **L1 Tests:** Antipodal normals (`+X` vs `-X`) experience opposite diurnal phases simultaneously (noon on one hemisphere = midnight on the other); `FlatPlane` `(0, 1, 0)` preserves existing diurnal/seasonal invariants.

### `P0.5` — `apps/level-editor` & `apps/econ-rts` Floating-Origin + Crater Debug Tooling
- **Apps:** `apps/level-editor`, `apps/econ-rts`, `crates/sim-core/src/bevy_bridge.rs`
- **Design:**
  - Add `FloatingOrigin { world_origin: WorldPos }` resource in `SimBevyPlugin` so all Bevy entity `Transform`s are computed via `entity_pos.relative_to_f32(origin.world_origin)` (even on `FlatPlane`, proving the pipeline early).
  - Add a **Sector Grid** toggle (`diagram-render` lines) and a **Test Crater (`TerrainEditOp`)** button/click tool in `apps/level-editor`'s Simulation panel, plus floating-origin coordinate readout.
  - Ensure `apps/econ-rts` renders units/structures cleanly through the updated `WorldPos` + `TerrainEditLog` pipeline.

### `P0.6` — R0/P0 L2/L3 Browser Verification & Living Spec Sync
- **Verification & Specs:**
  - Add targeted Playwright E2E checks (L2) covering `apps/level-editor` Simulation controls (`#btn-sim-play`, `#btn-sim-step`, `#sim-tod-slider`, `#btn-sim-map-mode`, crater edit) and `apps/econ-rts` boot/selection/placement smoke check.
  - Run live `trunk serve` browser check (L3): zero console errors, zero WASM panics, zero WebGPU validation errors.
  - Update `.workflow-tools/spec/` to reflect the `strategy-rpg` → `turnbased-rpg` rebrand and document `crates/sim-core` + `apps/econ-rts`.

---

## Exit Criteria (`P0` Complete)

- [ ] `cargo test -p sim-core --features bevy` and `cargo test -p voxel-svo` pass all new `WorldPos`, `CubeSpherePlanet`, `SpatialHashGrid`, `TerrainEditOp`, and antipodal `SimClock` tests.
- [ ] `cargo check --workspace --target wasm32-unknown-unknown` passes with 0 new warnings.
- [ ] Targeted L2 E2E tests and L3 live browser verification pass for both `apps/level-editor` and `apps/econ-rts`.
- [ ] `.workflow-tools/spec/` updated and healthy; L4 human checkpoint sign-off before deepening `P1`.
