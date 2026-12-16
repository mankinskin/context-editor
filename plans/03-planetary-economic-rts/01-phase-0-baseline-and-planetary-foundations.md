# Phase 0 (`P0`) — Baseline Sign-Off & Planetary Structural Foundations

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Active Next Phase (Deepened & Ready for Execution)**

**Why `P0` comes before `P1` (Economy & Pioneer Loop):**
Plan 02 closed with the initial `sim-core` / `econ-rts` / `level-editor` R0 bootstrap (`379c0bf`, L1 passing on Native + `wasm32`). Codebase audit revealed four foundational items that must be locked before `P1`–`P7` build economy, biosphere, hydrology, and planetary streaming tables on top of `crates/sim-core`:
1. **Zero Authoritative Floats:** Remove host `f32::atan2` and `f32::cos` from authoritative `SimWorld` state (`world.rs`, `clock.rs`) via deterministic fixed-point math (`WorldPos`, fixed-point velocities, `Bam16` angles, `isqrt`, LUT trig).
2. **Hydrology-, Substrate- & Tunnel-Ready Terrain Contract:** Upgrade `TerrainQuery` from a bare `(x, z) -> Option<f32>` heightmap to an altitude-aware `SurfaceSample(near_pos: WorldPos)` carrying `SurfaceFrame`, `water_surface_y`, biome, crustal substrate, and moisture—ready for `P2` river ecology and `P4` dynamic shallow-water tiles without another trait rewrite.
3. **Protagonist Possession + Strategic RTS Input Parity:** Wire `ControlMode` (`Autonomous | DirectSquad | Possessed`), `SimCommand::DirectInput`, `ActionState<EconRtsAction>`, true 3D entity/terrain raycast picking, and seamless 3rd-person WASD follow (+ optional 1st-person toggle) ↔ RTS `OrbitFocus` zoom from day 1.
4. **Living Specs & Browser Gate:** Establish `.workflow-tools/spec/` contracts for `sim-core` and `econ-rts` (`spec-mcp`) and close R0/P0 L2/L3 browser verification.

---

## Task Breakdown (`P0.1`–`P0.6`)

### `P0.1` — Deterministic `fixed_math`, `WorldPos` (`i64`) & Rich `SurfaceSample` / `SurfaceTopology`
- **Owner:** `Engine & Systems Architect` (trait/type contract) + `Simulation & Gameplay Engineer` (`crates/sim-core`: `src/fixed_math.rs`, `src/coords.rs`, `src/topology.rs`, `src/entity.rs`, `src/terrain_query.rs`)
- **Design:**
  - Introduce `fixed_math`: `FIXED_SCALE: i64 = 1024` (`1 unit = 1/1024 m ≈ 0.98 mm`), `WorldPos { x: i64, y: i64, z: i64 }`, fixed-point velocity `WorldVel { x: i32, y: i32, z: i32 }` (`mm/s` or `1/1024 m/s`), binary angle `Bam16(pub u16)` (`0..65536 = 0..2π`), exact integer `isqrt_u128`, and quarter-wave LUT `sin_cos_q15` + `atan2_bam16(dy: i64, dx: i64) -> Bam16`. Remove all `f32` columns and `canonical_f32_bits` from `SimWorld::state_hash()`.
  - Provide presentation helpers (`from_meters`, `to_meters_f64`, `relative_to_f32(origin: WorldPos) -> Vec3`, `distance_sq_i128`).
  - Introduce `SurfaceFrame { pos: WorldPos, normal_up: Vec3, tangent_u: Vec3, tangent_v: Vec3 }`, `SurfaceSample { frame: SurfaceFrame, water_surface_y: Option<i64>, substrate_material: u16, biome_id: u8, moisture_q8: u8, temperature_q8: i8 }`, and `SurfaceTopology`:
    - `FlatPlane` (active default for bounded/open-world valley maps & editor presets; `normal_up = (0, 1, 0)`).
    - `CubeSpherePlanet { radius_meters: f64 }` (cube-face `(face: u8, u, v) ↔ unit_dir`, radial `normal_up`, antipodal math unit-tested now; full brick streaming enabled in `P6`).
  - Migrate `EntityTable` positions, velocities, yaws, radii, speeds, and `move_targets` to deterministic fixed-point types, and update `TerrainQuery` to query `sample_surface(near_pos: WorldPos) -> Option<SurfaceSample>` (keeping ergonomic `FlatPlane` helpers).
- **L1 Tests:** Earth-radius (`6,371,000 m`) round-trip precision (`< 1 mm`), antipodal `CubeSpherePlanet` normals, `relative_to_f32` precision, and bit-exact `sin_cos_q15` / `atan2_bam16` / `isqrt_u128` across Native & `wasm32`.

### `P0.2` — `SectorId` Partitioning, Per-Sector Sub-RNGs & Deterministic Spatial Hash Grid
- **Owner:** `Simulation & Gameplay Engineer` (`crates/sim-core`: `src/sector.rs`, `src/spatial_hash.rs`, `src/rng.rs`, `src/world.rs`)
- **Design:**
  - Introduce `SectorId { face: u8, gx: i32, gz: i32 }` (`64 m × 64 m` configurable sector grid on `FlatPlane` with `face = 0`; `face ∈ 0..6` on `CubeSpherePlanet`) and track `sector_ids: Vec<SectorId>` in `EntityTable`.
  - Add `SimRng::sector_rng(world_seed: u64, tick: u64, sector: SectorId) -> SimRng` so future sector ecology (`P2`) and read-only visual rehydration (`P7`) never depend on global entity count or camera state.
  - Replace the `O(N²)` pairwise separation loop in `SimWorld::step_movement` with a deterministic fixed-cell `SpatialHashGrid` (sorted cell/slot order + integer fixed-point separation math).
- **L1 Tests:** 2,000-unit separation correctness/benchmark test + bit-identical `state_hash()` across repeated runs.

### `P0.3` — Layered `TerrainEditOp` Log & Unified Geological/Water Substrate (`WorldGenConfig`)
- **Owner:** `Simulation & Gameplay Engineer` (`crates/sim-core/src/terrain_edit.rs`) + `Voxel & Graphics Engineer` (`crates/voxel-svo/src/world/region_pager.rs`)
- **Design:**
  - Add a deterministic, serializable `TerrainEditLog` to `SimWorld` containing `TerrainEditOp` variants:
    - `SphereCarve { center: WorldPos, radius_mm: u32, tick: u64 }`
    - `CraterImpact { center: WorldPos, radius_mm: u32, depth_mm: u32, rim_height_mm: u32, seed: u64, tick: u64 }`
    - `FlattenPad { center: WorldPos, half_extents_mm: [u32; 2], target_elevation: i64, tick: u64 }`
    - `VoxelDelta { origin: WorldPos, material_id: u16, tick: u64 }`
  - Add `SimCommand::ApplyTerrainEdit(TerrainEditOp)` routed through `CommandLog` and hashed into `state_hash()`.
  - Extend `WorldGenConfig` / `RegionPager` / `VoxelTerrainQuery` with deterministic **sea/river water table (`sea_level_voxels`) + elevation/temperature/moisture biome & crustal substrate** evaluation layered with `TerrainEditLog`, dirtying overlapping loaded regions immediately when a crater or pad is applied (exposing water when a crater carves below the water table).
- **L1 Tests:** `CraterImpact` lowers interior terrain, raises rim, exposes `water_surface_y` when carved below water level, updates walkability deterministically, and matches bit-for-bit on command-log replay.

### `P0.4` — Deterministic Planetary `SimClock::multipliers_at` & Weather Baseline
- **Owner:** `Simulation & Gameplay Engineer` (`crates/sim-core/src/clock.rs`)
- **Design:**
  - Replace `f32::cos` inside `SimClock::multipliers` / `multipliers_at(surface_normal)` with deterministic fixed-point LUT math (`u16`/`i32` permille/Q15 multipliers in `CycleMultipliers`, with convenience `to_f32()` getters for UI/lighting).
  - Compute local solar elevation `dot(surface_normal, sun_dir)`, latitude-aware seasonal growth & baseline ambient temperature, and deterministic sector wind vector `(wind_dir_bam: Bam16, wind_speed_q8: u16)` hooks.
- **L1 Tests:** Antipodal normals (`+X` vs `-X`) experience opposite diurnal phases simultaneously; latitude tilt produces opposite summer/winter hemispheres; `FlatPlane` `(0, 1, 0)` preserves diurnal/seasonal invariants.

### `P0.5` — Seamless Protagonist Possession ↔ RTS Zoom, True Raycast Picking & Debug Tooling
- **Owner:** `Simulation & Gameplay Engineer` (`crates/sim-core/src/bevy_bridge.rs`, `apps/econ-rts/src/interaction.rs`) + `Voxel & Graphics Engineer` (`crates/camera-rig`) + `Editor & UI Engineer` (`apps/econ-rts/src/{ui.rs,keymap.rs}`, `apps/level-editor`)
- **Design:**
  - Add `ControlMode` (`Autonomous`, `DirectSquad`, `Possessed`) to `EntityTable` and `SimCommand::DirectInput { entity_id, move_dir_q15: [i16; 2], aim_yaw: Bam16 }` so direct WASD avatar control executes deterministically through `CommandLog`.
  - Add `FloatingOrigin { world_origin: WorldPos }` in `SimBevyPlugin` so all Bevy entity `Transform`s render via `entity_pos.relative_to_f32(origin.world_origin)`.
  - Upgrade `camera-rig` / `apps/econ-rts` to support **`seamless_third_person_and_rts_zoom`**: smooth scroll-zoom transition from close-up 3rd-person protagonist WASD follow (with optional 1st-person toggle) out to angled strategic RTS `OrbitFocus` view, seamlessly handing off protagonist `ControlMode` (`Possessed` ↔ `DirectSquad`/`Autonomous`).
  - Fix `apps/econ-rts` input & picking: wire `ActionState<EconRtsAction>` to `ECON_RTS_PROFILE` (removing raw `KeyCode` polling) and replace the flat-plane cursor raycast with true 3D entity-capsule + layered terrain/water raycast picking (allowing selection of both mobile units and stationary structures).
  - Add **Sector Grid** toggle (`diagram-render`), **Test Crater (`TerrainEditOp`)** tool, and floating-origin / `WorldPos` / water-depth readout to `apps/level-editor`'s Simulation panel.
- **L1 Tests:** Lockstep replay test mixing `DirectInput` protagonist movement, `MoveUnits` RTS orders, `PlaceStructure`, and `ApplyTerrainEdit` produces identical `state_hash()`.

### `P0.6` — Living Specs (`spec-mcp`) & R0/P0 L2/L3 Browser Gate
- **Owner:** `Engine & Systems Architect` (`.workflow-tools/spec/` via `spec-mcp`) + `QA, Determinism & Perf Director` (`apps/*/e2e/`)
- **Verification & Specs:**
  - Author living specs in `.workflow-tools/spec/` for `crates/sim-core` and `apps/econ-rts` and clean up `strategy-rpg` → `turnbased-rpg` references (`spec_health` green).
  - Add targeted Playwright L2 behavioral checks covering `apps/level-editor` Simulation & Crater controls (`#btn-sim-play`, `#btn-sim-step`, `#sim-tod-slider`, `#btn-sim-map-mode`, crater edit) and `apps/econ-rts` boot, true raycast selection, structure placement, and Protagonist Possession ↔ RTS camera transition.
  - Run live `trunk serve` browser sanity check (L3): zero console errors, zero WASM panics, zero WebGPU validation errors, and clean helper PID shutdown.

---

## Exit Criteria (`P0` Complete)

- [ ] `cargo test -p sim-core --features bevy` and `cargo test -p voxel-svo` pass all new `WorldPos`, `CubeSpherePlanet`, `SpatialHashGrid`, `TerrainEditOp`, and antipodal `SimClock` tests.
- [ ] `cargo check --workspace --target wasm32-unknown-unknown` passes with 0 new warnings.
- [ ] Targeted L2 E2E tests and L3 live browser verification pass for both `apps/level-editor` and `apps/econ-rts`.
- [ ] `.workflow-tools/spec/` updated and healthy; L4 human checkpoint sign-off before deepening `P1`.
