# 4.4 — R0 Task Breakdown: Rebrand, Headless `sim-core`, Open-World Terrain, Clock & `level-editor` Sim Controls

> Parent: [Phase 4 Index](./README.md) · [Incremental Milestones](./03-incremental-milestones.md) · [Plan 02 Index](../README.md)

This document deepens **Milestone R0** into concrete, independently verifiable engineering tasks (`R0.1`–`R0.6`) with exact crate boundaries, public API contracts, and L1–L4 verification gates.

---

## R0 Exit Criteria (Definition of Done)

1. `apps/strategy-rpg` is cleanly rebranded to `apps/turnbased-rpg` and still compiles on Native + `wasm32` with its M0 smoke test green.
2. `crates/sim-core` is a pure, deterministic, UI-free, renderer-free simulation crate compiling cleanly on Native and `wasm32`, passing bit-identical lockstep state-hash tests across repeated runs.
3. `SimClock` advances fixed ticks through Day/Night and Year/Season cycles and exposes real-time economic multipliers (`diurnal_solar_mult`, `diurnal_work_mult`, `seasonal_growth_mult`) from tick 0.
4. `crates/voxel-svo` supports both **region-paged procedural open-world streaming** (`64³`/`128³` regions around active focus points) and **bounded small-map generation**, with configurable per-game voxel scale (`0.25m–0.5m` default for `econ-rts`) and deterministic surface-height / walkability / placement queries.
5. `apps/level-editor` exposes live R0 simulation controls (Play / Pause / Single-Tick / Speed, Seed & Map-Mode switcher, Voxel Scale, Day/Night + Year scrubber) and renders live `sim-core` entities via `VoxelVolumeInstance` + `diagram-render`.
6. `apps/econ-rts` launches on Native and `wasm32`, renders the procedural world with day/night lighting, and lets the player select and move free-moving units and place free or grid-snapped stationary structures.
7. Living specs in `.workflow-tools/spec/` are updated for all modified/added subsystems.

---

## Task R0.1 — Rebrand `apps/strategy-rpg` → `apps/turnbased-rpg`

**Goal:** Archive the existing `24×24` tile-grid prototype under an accurate name so it remains a working multi-app kernel smoke test without conflicting with the new real-time Economic RTS.

**Concrete Changes:**
- Rename directory `apps/strategy-rpg/` → `apps/turnbased-rpg/`.
- Update package name and binary metadata in `apps/turnbased-rpg/Cargo.toml` (`name = "turnbased-rpg"`), window title in `apps/turnbased-rpg/src/main.rs`, and workspace member entry in root `Cargo.toml`.
- Update references in `crates/voxel-svo/examples/generate_assets.rs`, `apps/level-editor/src/world/ui.rs` (if any), and `.workflow-tools/spec/` entries pointing to `apps/strategy-rpg`.
- Keep all existing `apps/turnbased-rpg/src/` functionality intact (mutable SVO battlefield, `VoxelVolumeInstance` TLAS units, camera presets).

**Verification (L1):**
- `cargo check -p turnbased-rpg`
- `cargo check -p turnbased-rpg --target wasm32-unknown-unknown`

---

## Task R0.2 — Create `crates/sim-core` (Deterministic Lockstep Kernel, `SimClock` & R0 Entities)

**Goal:** Establish the headless simulation kernel with zero `wgpu`, `dioxus`, or `bevy_render` dependencies, designed from tick 0 for deterministic lockstep replay, SoA scalability, and Bevy integration.

**Crate Structure (`crates/sim-core`):**
- Add `"crates/sim-core"` to workspace `Cargo.toml` (dependencies: `glam`, `serde`, `ron`, `thiserror`; optional `bevy` feature for `SimBevyPlugin` + `Inspectable` derives).
- **`src/clock.rs` — `SimClock` & `CycleMultipliers`:**
  - Fixed tick rate (`DEFAULT_TICK_HZ = 20`, `dt_secs = 0.05` or configurable fixed `dt`).
  - `tick: u64`, `ticks_per_day: u32`, `days_per_year: u32`.
  - Derived normalized values: `time_of_day() -> f32` (`[0.0, 1.0)`), `day_of_year() -> u32`, `year() -> u32`, `season() -> Season` (`Spring`, `Summer`, `Autumn`, `Winter`).
  - `CycleMultipliers` computed deterministically from `SimClock`:
    - `diurnal_solar_mult: f32` (`0.0` at night, smooth curve peaking at noon)
    - `diurnal_work_mult: f32` (daytime `1.0`, reduced at night unless mitigated by light fields in R3)
    - `seasonal_growth_mult: f32` (Spring/Summer high, Autumn moderate, Winter low/dormant)
  - `sun_direction() -> Vec3`, `sky_tint() -> [f32; 3]`, `ambient_intensity() -> f32` for renderer sync.
- **`src/rng.rs` — `SimRng`:**
  - Deterministic seeded PRNG (`SplitMix64` / `ChaCha`-style pure Rust, zero platform variance across Native & `wasm32`).
- **`src/command.rs` — Lockstep `SimCommand` & `CommandLog`:**
  - Serializable command enum stamped with `exec_tick: u64` and `faction: FactionId`:
    - `MoveUnits { entity_ids: Vec<SimEntityId>, target: Vec3 }`
    - `PlaceStructure { archetype_id: ArchetypeId, pos: Vec3, yaw: f32, snap_grid: Option<f32> }`
    - `SpawnEntity { archetype_id: ArchetypeId, faction: FactionId, pos: Vec3 }`
    - `SetClock { time_of_day: Option<f32>, day_of_year: Option<u32> }` (editor/debug command)
  - Commands are sorted deterministically by `(exec_tick, faction, sequence)` before application.
- **`src/entity.rs` — SoA `EntityTable` (R0 Minimal Slice):**
  - Generational `SimEntityId(u32, u32)` with deterministic sorted iteration order.
  - SoA columns for R0: `positions: Vec<Vec3>`, `velocities: Vec<Vec3>`, `yaws: Vec<f32>`, `move_targets: Vec<Option<Vec3>>`, `max_speeds: Vec<f32>`, `radii: Vec<f32>`, `is_stationary: Vec<bool>`, `factions: Vec<FactionId>`, `archetype_ids: Vec<ArchetypeId>`.
  - *(R1 extends this table with `BuildSpec`, `StorageSpec`, `ProductionSpec`, `CombatSpec`, `EmitterSpec`, and `BehaviorSpec` without breaking the SoA layout.)*
- **`src/terrain_query.rs` — `TerrainQuery` Trait:**
  - Pure trait decoupling `sim-core` from `voxel-svo` internals:
    - `surface_height(&self, x: f32, z: f32) -> Option<f32>`
    - `is_walkable(&self, x: f32, z: f32, radius: f32) -> bool`
    - `can_place_footprint(&self, center: Vec3, half_extents: Vec3) -> bool`
  - Includes a trivial `FlatTerrainQuery` mock for fast headless unit tests.
- **`src/world.rs` — `SimWorld` & Deterministic State Hash:**
  - `SimWorld::new(seed: u64, config: SimConfig)`
  - `SimWorld::enqueue_command(&mut self, cmd: SimCommand)`
  - `SimWorld::step(&mut self, terrain: &dyn TerrainQuery)`:
    1. Apply due `SimCommand`s for current tick.
    2. Advance `SimClock` and recompute `CycleMultipliers`.
    3. Step free-moving mobile units (direct steering + basic local separation + terrain surface clamping via `TerrainQuery`).
  - `SimWorld::state_hash(&self) -> u64`: deterministic FNV-1a / xxHash-style digest over `tick`, `rng` state, and all active SoA entity columns.

**Verification (L1):**
- `cargo test -p sim-core`:
  - **Determinism test:** Two `SimWorld` instances with the same seed and identical `CommandLog` stepped 1,000 ticks produce bit-identical `state_hash()`.
  - **Clock & multiplier test:** Verify `SimClock` wraps days → seasons → years accurately and `CycleMultipliers` stay within expected bounds across all 4 seasons and 24 hours.
  - **Placement & movement test:** Verify free-moving units converge to continuous `Vec3` targets (no tile grid lock) and structures support both free coordinates and grid-snapped coordinates (`snap_grid: Some(1.0)`).
- `cargo check -p sim-core --target wasm32-unknown-unknown`

---

## Task R0.3 — Region-Paged Open-World & Bounded-Map Terrain (`crates/voxel-svo`)

**Goal:** Extend `crates/voxel-svo`'s procedural world generator (`crates/voxel-svo/src/world/world_gen.rs`) to support both **unbounded region-paged open worlds** and **bounded small maps**, with configurable voxel scale (`0.25m–0.5m`) and a `TerrainQuery` implementation for `sim-core`.

**Concrete Changes:**
- Add `WorldGenConfig` (serializable + `#[derive(Inspectable)]`):
  - `seed: u64`
  - `mode: WorldMapMode` (`OpenWorld { region_size: u32, active_radius_regions: u32 }` vs. `BoundedMap { size_x: u32, size_z: u32 }`)
  - `voxel_scale: f32` (default `0.5` m; configurable `0.25m–0.5m` for `econ-rts`, or custom per game)
  - `region_size: u32` (`64` or `128` voxels per horizontal region edge)
- Add `RegionPager` resource in `crates/voxel-svo/src/world/`:
  - Tracks loaded `(rx: i32, rz: i32)` region keys around one or more focus positions (e.g., camera target / active settlement).
  - Deterministically generates and streams regions into `VoxelWorld` with a per-frame region-generation budget (avoiding frame stalls on Native & Web).
  - Evicts out-of-range unmodified regions cleanly in `OpenWorld` mode; generates the full finite map once in `BoundedMap` mode.
- Implement `VoxelTerrainQuery` (bridging `VoxelWorld` + `WorldGenConfig::voxel_scale` to `sim-core`'s `TerrainQuery` trait):
  - Fast column/surface height lookup, slope walkability check, and footprint clearance check in world meters (converting via `voxel_scale`).

**Verification (L1):**
- `cargo test -p voxel-svo`:
  - Same seed generates identical terrain heights across repeated `RegionPager` loads.
  - `OpenWorld` mode loads regions around focus `(0, 0)`, streams new regions as focus moves to `(200m, 0)`, and evicts distant regions without leaking memory.
  - `BoundedMap` mode strictly clamps voxels inside `[0..size_x, 0..size_z]` and rejects out-of-bounds placement queries.
  - `voxel_scale` (`0.25` vs `0.5`) scales world-meter `surface_height` and `can_place_footprint` accurately.

---

## Task R0.4 — Day/Night Lighting Sync & `SimBevyPlugin` Bridge

**Goal:** Connect `crates/sim-core` to Bevy, `voxel-render`, and `VoxelVolumeInstance` so both `apps/level-editor` and `apps/econ-rts` share the exact same runtime bridge.

**Concrete Changes:**
- **Lighting Sync (`crates/voxel-render`):**
  - Ensure `voxel-render` reads directional sun vector, sun color/intensity, and sky/ambient tint from Bevy's primary `DirectionalLight` / ambient resource (or a lightweight `VoxelLightingUniforms` resource synced each frame) so `SimClock::sun_direction()` and `sky_tint()` visibly drive day/night lighting and shadows on both Native and `wasm32`.
- **Bevy Bridge (`crates/sim-core` behind `feature = "bevy"`):**
  - `SimControl` resource (`#[derive(Inspectable)]`):
    - `paused: bool`
    - `speed_multiplier: f32` (`0.25`–`10.0`)
    - `step_once_requested: bool`
    - `accumulator_secs: f32`
  - `SimBevyPlugin`:
    - Runs fixed-tick accumulation in `Update` (honoring `paused`, `speed_multiplier`, and `step_once_requested` with a max catch-up tick cap per frame so tabs returning from background never spiral).
    - Syncs `SimClock` → `DirectionalLight` transform/color + ambient lighting.
    - Syncs `SimWorld` SoA entities → Bevy `Entity` + `Transform` + `VoxelVolumeInstance` (reusing shared `.svob` blueprints from `assets/blueprints/`).
    - Exposes read-only telemetry (`tick`, `time_of_day`, `season`, `entity_count`, `sim_tick_ms`, `CycleMultipliers`) for `ui-shell` HUDs and `level-editor` inspectors.

**Verification (L1):**
- `cargo test -p sim-core --features bevy`
- `cargo check -p voxel-render --target wasm32-unknown-unknown`

---

## Task R0.5 — `apps/level-editor` Phase 2+ Live Simulation Controls

**Goal:** Make `apps/level-editor` immediately capable of running, pausing, stepping, regenerating, and inspecting R0 simulations.

**Concrete Changes:**
- Mount `SimBevyPlugin` and `RegionPager` in `apps/level-editor/src/world/mod.rs` (disabled/paused by default when opening static authoring scenes; activatable via a new **Sim** toolbar group or preset).
- Add a **Simulation Controls** section to `apps/level-editor` (registered cleanly through `UiSceneSpec` with zero duplicated controls):
  - **Transport bar:** `Play / Pause`, `Step +1 Tick`, `Speed` selector (`0.25x`, `1x`, `2x`, `5x`, `10x`), `Reset Seed`.
  - **World Generator panel:** `Seed` input, `Map Mode` (`OpenWorld` / `BoundedMap`), `Voxel Scale` (`0.25m` / `0.5m`), `Regenerate World` button.
  - **Clock & Cycle panel:** Live `Time of Day` slider (`00:00–24:00`), `Day of Year` / `Season` scrubber, and read-only badges showing active `CycleMultipliers` (`Solar`, `Work`, `Growth`).
  - **R0 Test Preset:** Add an `"R0 Open-World RTS Sandbox"` preset spawning starter mobile units and stationary structures on procedural terrain so the live clock, movement, and lighting can be inspected in one click.
- Draw selection rings and active move-target lines for `sim-core` entities using `diagram-render`.

**Verification (L1–L3):**
- **L1:** `cargo check -p level-editor` + `cargo check -p level-editor --target wasm32-unknown-unknown`.
- **L2:** Extend `apps/level-editor/e2e/verify-behavioral.mjs` with an R0 sim-control case (load R0 preset → click `Step +1 Tick` → assert `tick` increments by 1 → toggle `Play` → assert `tick` advances → scrub `Time of Day` → assert lighting/telemetry updates → zero console/WebGPU errors).
- **L3:** Live browser check via `trunk serve` inspecting day/night lighting transitions, region streaming, and UI/camera input isolation.

---

## Task R0.6 — Scaffold `apps/econ-rts` (Real-Time RTS App Vertical Slice)

**Goal:** Stand up the new `apps/econ-rts` application on the shared kernel (`sim-core`, `voxel-svo`, `voxel-render`, `diagram-render`, `camera-rig`, `kernel-input`, `ui-shell`) exercising free real-time movement and free/grid-snapped structure placement.

**Concrete Changes:**
- Create `apps/econ-rts/` (`Cargo.toml`, `Trunk.toml`, `index.html`, `src/main.rs`, `src/keymap.rs`, `src/interaction.rs`, `src/ui.rs`) and add to workspace `Cargo.toml`.
- **`keymap.rs`:** Compile-time checked `ECON_RTS_PROFILE` with RTS camera pan/rotate/zoom, `Space` pause/resume, `G` toggle structure grid-snap, `Esc` cancel placement, and `CaptureChain` `[UI_WIDGET, BLUEPRINT_PLACE, RTS_BOX_SELECT, CAMERA_RIG]`.
- **`interaction.rs`:**
  - Left-click / drag box-select for player mobile units (rendered with `diagram-render` selection halos).
  - Right-click terrain raycast issuing `SimCommand::MoveUnits` to continuous world coordinates (drawing destination markers).
  - Structure placement mode with live `diagram-render` footprint preview (green = valid via `TerrainQuery::can_place_footprint`, red = blocked), toggling between **free placement** and **grid-snapped placement** (`G`), issuing `SimCommand::PlaceStructure`.
- **`ui.rs` (`HudOverlayLayout`):**
  - Top bar: Day/Night clock, Season, `CycleMultipliers` badges, Pause/Speed buttons, FPS & tick telemetry.
  - Bottom bar: Selected unit summary, Structure placement buttons + Grid-Snap toggle, Map Mode (`OpenWorld` / `BoundedMap`) indicator.

**Verification (L1–L4):**
- **L1:** `cargo check -p econ-rts` + `cargo check -p econ-rts --target wasm32-unknown-unknown`.
- **L2:** Add `apps/econ-rts` behavioral E2E smoke test (canvas loads, zero console/WebGPU errors, select unit, issue move command, place free + grid-snapped structure, toggle pause/speed).
- **L3:** Live browser sanity check on `wasm32` verifying smooth camera navigation over streamed open-world regions, visible day/night shadow sweep, and zero pointer leaks between HUD and 3D canvas.
- **L4 (R0 Human Sign-off):** Hands-on test on Native + Web covering open-world feel, `0.25m–0.5m` voxel scale readability, day/night lighting, unit movement responsiveness, and `level-editor` sim debugging controls.

---

## Execution Order & Dependencies

```text
R0.1 (Rebrand strategy-rpg → turnbased-rpg)   [independent]
R0.2 (crates/sim-core deterministic kernel)   [independent]
R0.3 (voxel-svo region pager + TerrainQuery)  [depends on R0.2 TerrainQuery trait]
R0.4 (voxel-render lighting + SimBevyPlugin)  [depends on R0.2, R0.3]
R0.5 (level-editor Phase 2+ sim controls)     [depends on R0.4]
R0.6 (apps/econ-rts vertical slice)           [depends on R0.4]
```

*Back to [Phase 4 Index](./README.md) · [Incremental Milestones](./03-incremental-milestones.md)*
