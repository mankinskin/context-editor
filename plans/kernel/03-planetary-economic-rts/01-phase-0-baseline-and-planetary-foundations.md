# Phase 0 (`P0`) — Baseline Sign-Off & Planetary Structural Foundations

> Parent: [Plan 03 Index](./README.md) · [Architecture & Invariants](./00-architecture-and-invariants.md)
> **Status: Complete (`P0.0`–`P0.6` · L1/L2/L3 Verified; Ready for L4 Human Milestone Checkpoint · `P1` Next)**

**Why `P0` comes before `P1` (Economy & Pioneer Loop):**
Plan 02 closed with the initial `sim-core` / `econ-rts` / `level-editor` R0 bootstrap (`379c0bf`, L1 passing on Native + `wasm32`). Codebase audit against the full living-world & planetary vision revealed **five foundational prerequisites** that must be locked before `P1`–`P7` build economy, biosphere, hydrology, and planetary streaming tables on top of `crates/sim-core`:
1. **Zero Authoritative Floats & Acyclic Leaf Crate (`crates/world-geo`, Option A2):** Remove host `f32::atan2`, `f32::cos`, and `powf` from `SimWorld` / `SimClock`, **and** eliminate `voxel-svo`'s `f32` terrain noise from authoritative simulation queries by placing deterministic integer/fixed-point `fixed_math`, `WorldPos`, `WorldVel`, `Bam16`, `SurfaceTopology`, `SurfaceSample`, `SubstrateKind`, `SectorId`, `SectorWeather`, `ProceduralGeology`, and `TerrainEditOp` / `TerrainEditLog` in zero-Bevy leaf crate **`crates/world-geo`**—consumed directly by both `crates/voxel-svo` and `crates/sim-core` (re-exported by `sim-core`) so the workspace Cargo DAG remains strictly acyclic from `P0` through `P6` `BrickPool`.
2. **Watershed River, Aquifer, Substrate & Fertility Terrain Contract:** Upgrade `TerrainQuery` from a bare `(x, z) -> Option<f32>` heightmap to an altitude-aware `SurfaceSample(near_pos: WorldPos)` carrying `SurfaceFrame`, **sloped upland river channels + basin `water_surface_y` & `water_flow_dir_bam`**, **`water_table_depth_q8` & `soil_depth_q8`**, `SubstrateKind`, `soil_fertility_q8`, `moisture_q8`, `canopy_q8`, and `trample_wear_q8`—ready for `P1` farming/wells/desire-paths, `P2` river fish/wildlife, and `P4` shallow-water tiles & analytical `SvoRayMarch` grass shading without another trait rewrite. Default surface voxel scale in `P0` = **`0.5m`**.
3. **Unified `FloatingOrigin` ↔ SVO Render-Space Alignment:** Reconcile `WorldPos` (fixed-point meters) with `VoxelWorld`'s voxel-unit space (`svo_origin`, `inv_voxel_scale`) so `SimEntityVisual`, `RegionPager`, `camera-rig`, 3D picking, and `diagram-render` align without scale/offset drift.
4. **Locked Protagonist ↔ Strategic Camera, `MMB` Orbit & Selection-Drawer UX:** Wire layered keymaps (`PROFILE_POSSESSED` vs. `PROFILE_STRATEGIC_RTS`) through `ActionState<EconRtsAction>`: cursor-aimed 3rd-person follow + `V` 1st-person toggle + `LMB` primary + `RMB` secondary + hold-`MMB` free-look unlock in `Possessed` view; `LMB` select/deselect/`RTS_MARQUEE` + `RMB` instant contextual orders + hold-`MMB` camera orbit + `WASD` pan + **`B` Build Drawer** (`R` rotate, `G` snap) + **`1–9` Control Groups** (`Ctrl+A` = Select All) + **Selection-Dependent Command Drawer** (zero hold-RMB radial menu) in `Strategic` view, backed by true 3D `PickTarget` raycasting. Marquee selection selects all autonomous citizens for grouped Role Roster inspection / autonomous stance assignment, consuming `DirectSquad` Influence Bandwidth slots only when issuing direct tactical unit orders.
5. **Living Specs, `econ-rts` E2E Harness & Runtime Native==WASM Hash Gate:** Seed `.workflow-tools/spec/` contracts (`spec-mcp`), bootstrap `apps/econ-rts/e2e/`, expose `state_hash` in telemetry/DOM to assert runtime Native == Browser WASM bit-exactness, and close R0/P0 L2/L3 verification.

---

## Serialized Slice Breakdown (`P0.0`–`P0.6`)

> Obeys the Studio Charter's exclusive `WRITE_SCOPE` boundaries and single-checkout Cargo-lock serialization rule (`.agents/instructions/studio-workflow.instructions.md`).

### `P0.0` — Architecture & Spec Contract Gate (Stage 2)
- **Owner:** `Engine & Systems Architect` (+ `Gameplay & UX Designer` review on HUD/keymap ergonomics)
- **Write Scope:** `plans/kernel/03-planetary-economic-rts/`, `.workflow-tools/spec/` (via `spec-mcp/*`), `Cargo.toml`, `crates/world-geo/{Cargo.toml,src/lib.rs}`
- **Deliverables:**
  - Create zero-Bevy leaf crate `crates/world-geo` wired into workspace `[workspace.members]` and `[workspace.dependencies]`, locking exact Rust signatures for `fixed_math`, `WorldPos`, `WorldVel`, `Bam16`, `SurfaceTopology`, `SurfaceFrame`, `SurfaceSample` (incl. `water_table_depth_q8` & `soil_depth_q8`), `SubstrateKind`, `SectorId`, `SectorWeather`, `ProceduralGeology`, `TerrainEditOp` / `TerrainEditLog`, plus `ControlMode`, `AvatarStance`, `PickTarget`, and `FloatingOrigin` ↔ SVO render-space conversion (`0.5m` default surface voxel scale).
  - Seed initial living specs in `.workflow-tools/spec/` for `crates/world-geo`, `crates/sim-core`, `crates/camera-rig`, and `apps/econ-rts`, update `crates/voxel-svo` notes, clean up stale `strategy-rpg` → `turnbased-rpg` references, and confirm `spec_health`.

### `P0.1` — Deterministic `fixed_math`, `WorldPos` (`i64`), `SurfaceTopology` & Planetary `SimClock`
- **Owner:** `Simulation & Gameplay Engineer`
- **Write Scope:** `crates/world-geo/src/`, `crates/sim-core/Cargo.toml`, `crates/sim-core/src/{clock.rs,rng.rs,lib.rs}`
- **Design:**
  - Complete `world_geo::fixed_math` (`FIXED_SCALE: i64 = 1024`, exact `isqrt_u128`, 256-entry quarter-wave LUT `sin_cos_q15`, bit-exact octant LUT `atan2_bam16`) and `SurfaceTopology` (`FlatPlane` & `CubeSpherePlanet { radius_mm: i64 }` cube-face `(face, u, v) ↔ unit_dir`, radial `normal_up`, antipodal math unit-tested now; full brick streaming in `P6`), re-exported by `crates/sim-core`.
  - Add `SimRng::sector_rng(world_seed: u64, tick: u64, face: u8, gx: i32, gz: i32) -> SimRng` and integer range helpers (`next_u32`, `range_i32`).
  - Replace `f32::cos` / `powf` in `SimClock` with deterministic LUT fixed-point math (`CycleMultipliers` storing Q15/permille integers with read-only `to_f32()` UI/lighting getters), `multipliers_at(surface_normal)`, latitude-aware seasonal temperature/growth, and deterministic `SectorWeather`.
- **L1 Tests:** Earth-radius (`6,371,000 m`) round-trip precision (`< 1 mm`), antipodal `CubeSpherePlanet` normals & opposite simultaneous noon/midnight + summer/winter phases, and bit-exact `sin_cos_q15` / `atan2_bam16` / `isqrt_u128` across Native & `wasm32`.

### `P0.2` — Fixed-Point `ProceduralGeology` (Upland Rivers & Aquifers), `TerrainEditLog`, `SectorId` & `SpatialHashGrid`
- **Owner:** `Simulation & Gameplay Engineer`
- **Write Scope:** `crates/world-geo/src/`, `crates/sim-core/src/{terrain_query.rs,spatial_hash.rs,entity.rs,command.rs,world.rs}`
- **Design:**
  - Complete pure integer/fixed-point `ProceduralGeology` inside `crates/world-geo` (zero `f32` noise): deterministic elevation, temperature, moisture, **sloped upland watershed river channels + lowland basin `water_surface_y` & `water_flow_dir_bam`**, **`water_table_depth_q8` & `soil_depth_q8`**, `SubstrateKind`, `soil_fertility_q8`, `canopy_q8`, and `trample_wear_q8` hooks—usable directly by headless `sim-core` scenarios and `voxel-svo`'s `RegionPager` without Bevy or cyclic deps.
  - Layer `TerrainEditLog` + `SimCommand::ApplyTerrainEdit(TerrainEditOp)` (`SphereCarve`, `CraterImpact`, `FlattenPad`, `VoxelDelta`) into `ProceduralGeology::sample_surface(near_pos: WorldPos, edits: &TerrainEditLog) -> Option<SurfaceSample>` and hash into `state_hash()`.
  - Wire `SectorId` (`64 m × 64 m` default) + `SpatialHashGrid` replacing `O(N²)` pairwise separation in `SimWorld::step_movement` with deterministic sorted-cell fixed-point separation + wading drag when `water_surface_y > ground_y`.
  - Migrate `EntityTable` and `SimCommand` to fixed-point types (`WorldPos`, `WorldVel`, `Bam16`, `ControlMode::{Autonomous, DirectSquad, Possessed}`, `AvatarStance`, `SimCommand::DirectInput { entity_id, move_dir_q15: [i16; 2], aim_yaw: Bam16, primary_act: bool, secondary_act: bool }`) and remove all `f32` / `canonical_f32_bits` from `SimWorld::state_hash()`.
- **L1 Tests:** River-channel downhill continuity (`water_surface_y > riverbed_y` on sloped valleys), `CraterImpact` carving below water level, 2,000-unit `SpatialHashGrid` separation benchmark/hash test, and mixed `DirectInput` + `MoveUnits` + `PlaceStructure` + `ApplyTerrainEdit` command-log replay parity.

### `P0.3` — `voxel-svo` Geology Sync (`world-geo`) & `camera-rig` Cursor-Aimed Possession ↔ `MMB`-Orbit RTS Zoom
- **Owner:** `Voxel & Graphics Engineer`
- **Write Scope:** `crates/voxel-svo/` (`Cargo.toml` + `src/world/`), `crates/camera-rig/src/` (+ minimal compile-only downstream call-site updates if `CameraRigSettings` changes)
- **Design:**
  - Wire `crates/voxel-svo` to depend directly on `world-geo` (`workspace = true`) and update `WorldGenConfig` / `RegionPager` to sample `world_geo::ProceduralGeology` + `TerrainEditLog` directly at `0.5m` default surface voxel scale (filling `MATERIAL_WATER` up to `water_surface_y` in upland rivers and flooded craters, coloring strata/biomes by `SubstrateKind` / `soil_fertility_q8` / `moisture_q8` / `trample_wear_q8`, and dirtying only overlapping loaded regions when a `TerrainEditOp` arrives). Reserve `VOLUME_FLAG_ENABLE_RAY_BEND` and `INST_FLAG_GHOST` / `INST_FLAG_HIGHLIGHT` hooks for `P1`/`P4`.
  - Upgrade `camera-rig` for the locked Plan 03 camera contract:
    - **Strategic `OrbitFocus`:** Configurable orbit capture button so `econ-rts` orbits on **Hold `MMB`** (freeing `LMB` for selection/marquee and `RMB` for orders without conflict while preserving editor defaults where configured).
    - **Seamless 3rd-Person Possession ↔ RTS Zoom (`ThirdPersonFollow` / `seamless_third_person_and_rts_zoom`):** Smooth scroll-wheel transition from over-shoulder / cursor-aimed 3rd-person protagonist follow (+ `V` 1st-person toggle and **Hold `MMB` free-look unlock** decoupled from character aim) out to angled strategic `OrbitFocus`.
- **L1 Tests:** `RegionPager` voxel column parity with `ProceduralGeology::sample_surface` (rivers + crater invalidation) and `camera-rig` zoom/handoff/`MMB` capture unit tests.

### `P0.4` — `SimBevyPlugin` Render-Space Bridge, True 3D `PickTarget` & `apps/econ-rts` Controls/Drawer Shell
- **Owner:** `Simulation & Gameplay Engineer` (`bevy_bridge.rs`, `econ-rts` sim/picking/interaction) + `Editor & UI Engineer` (`econ-rts` layered keymaps & HUD Selection Drawer shell) *(serialized)*
- **Write Scope:** `crates/sim-core/src/bevy_bridge.rs`, `apps/econ-rts/src/{main.rs,interaction.rs,keymap.rs,ui.rs}`
- **Design:**
  - Add `FloatingOrigin { world_origin: WorldPos }` in `SimBevyPlugin` with a single canonical `world_pos_to_render_vec3(pos, floating_origin, world_cfg)` helper shared by entity `Transform`s, `RegionPager` focus streaming, camera follow/orbit targets, raycast picking, and `diagram-render` overlays.
  - Replace flat-plane cursor math with true 3D raycasting (`PickTarget`: entity capsule/bounds hit-testing for both mobile units and stationary structures + stepped ray-vs-`SurfaceSample` terrain/water intersection).
  - Replace raw `KeyCode` polling in `apps/econ-rts` with `ActionState<EconRtsAction>` and automatic profile switching between **`PROFILE_POSSESSED`** (`WASD` → `DirectInput`, cursor aim, `V` 1st-person toggle, `LMB` primary, `RMB` secondary, hold `MMB` free-look) and **`PROFILE_STRATEGIC_RTS`** (`WASD` camera pan, `LMB` select/deselect/`RTS_MARQUEE` drag, `RMB` instant contextual move/order with zero hold-RMB radial, hold `MMB` camera orbit, `B` Build Drawer with `R` rotate & `G` snap, `1–9` Control Groups, `Ctrl+A` / HUD select-all).
  - Upgrade `EconRtsHud` with the persistent **Protagonist Status Pill** (mode badge + 1-click return to `Possessed`), **Selection-Dependent Command & Build Drawer (`B`)** (showing grouped Role Roster inspection / autonomous stance assignment on marquee selection, `DirectSquad` Retinue bandwidth indicator with 1-click *Release to Autonomous*, and Stockpile/House placement with `R` rotate & `G` snap), and live `#rts-state-hash` hex badge.
- **L1 Tests:** Keymap `const fn` collision validation across both layers, raycast `PickTarget` accuracy on sloped hills/rivers/structures, and zoom-out `Possessed → Autonomous (AvatarStance::SelfCareAndLocalLead)` handoff test.

### `P0.5` — `apps/level-editor` Live Sim Debugger Upgrades (River Sandbox, Sector Grid & Crater/Pad Tools)
- **Owner:** `Editor & UI Engineer`
- **Write Scope:** `apps/level-editor/src/`
- **Design:**
  - Upgrade Preset 9 (`paint_r0_rts_sandbox`) to showcase an upland river valley with `ProceduralGeology` strata and starter protagonist + worker + structures.
  - Add **Sector Grid** overlay toggle (`diagram-render`), **Test Crater (`CraterImpact`)** & **Test Pad (`FlattenPad`)** debug actions (routed through `SimCommand::ApplyTerrainEdit`), and live inspector readouts for hovered/selected `WorldPos`, `SectorId`, `water_depth`, `SubstrateKind`, `soil_fertility_q8`, `wind_vec`, and `state_hash`.
- **L1 Tests:** `cargo check -p level-editor` (Native + `wasm32`) and preset/command smoke test.

### `P0.6` — Spec Reconciliation + L1/L2/L3 QA & Runtime Native==WASM `state_hash()` Gate
- **Owner:** `Engine & Systems Architect` (spec reconciliation) → `QA, Determinism & Perf Director` (verification)
- **Write Scope:** `.workflow-tools/spec/` (`spec-mcp`), `apps/econ-rts/e2e/`, `apps/level-editor/e2e/`
- **Verification & Specs:**
  - Reconcile all `P0.1`–`P0.5` `SPEC_DELTA`s via `spec-mcp/*` and verify `spec_health` is green.
  - Bootstrap `apps/econ-rts/e2e/verify-behavioral.mjs` covering WASM boot, `Possessed` `WASD` movement, zoom-out to `Strategic` `MMB`-orbit view, true 3D raycast selection (unit + structure) & `LMB` empty-ground deselection, Selection-Dependent Drawer update, structure placement, `RMB` move order, and **runtime WASM `state_hash` parity** (`#btn-rts-lockstep-p0` / `#rts-state-hash`) against the deterministic canonical tick sequence from `crates/sim-core/examples/p0_lockstep_hash.rs` (`cargo test -p sim-core`, including camera perturbation invariance!).
  - Extend `apps/level-editor/e2e/verify-behavioral.mjs` with Preset 9 Simulation transport (`#btn-sim-play`, `#btn-sim-step`, `#sim-tod-slider`, `#btn-sim-map-mode`, Test Crater `TerrainEditOp`).
  - Run live `trunk serve` browser sanity check (L3) on both apps: zero console errors, zero WASM panics, zero WebGPU validation errors, visual screenshot inspection, and clean helper PID shutdown.

---

## Exit Criteria (`P0` Complete)

- [x] `cargo test -p sim-core --features bevy`, `cargo test -p voxel-svo`, and `cargo test -p camera-rig` pass all new `WorldPos`, `CubeSpherePlanet`, `ProceduralGeology` river-valley, `SpatialHashGrid`, `TerrainEditOp`, `PickTarget`, and antipodal `SimClock` tests *(158 unit tests passing across `world-geo`, `sim-core`, `voxel-svo`, `voxel-render`, `camera-rig`, `kernel-introspect`, `econ-rts`, `level-editor`; `sim_tick.rs` bench `3.44 ms/tick` for 2,000 crowded units vs. `50 ms` ceiling, `8.50 µs/tick` canonical lockstep, `3.25 M samples/s` geology)*.
- [x] Runtime Native (`cargo test`) vs. Chromium WASM (`apps/econ-rts` / `apps/level-editor`) `state_hash()` matches bit-for-bit on the canonical P0 command trace regardless of camera orbit/zoom movement *(`0x94119e1ba1ce9a8d` verified untouched and camera-perturbed)*.
- [x] `cargo check --workspace --target wasm32-unknown-unknown` and `cargo test --workspace --no-run` pass with 0 new warnings.
- [x] Targeted L2 E2E suites (`apps/level-editor/e2e/verify-behavioral.mjs` **10/10 PASS** and `apps/econ-rts/e2e/verify-behavioral.mjs` **3/3 PASS**) and L3 live browser verification pass cleanly.
- [x] `.workflow-tools/spec/` updated and healthy (`spec_health` **14/14 green, 0 issues**).
- [ ] **L4 Human Milestone Checkpoint** sign-off before deepening `P1`.
