# crates/world-geo & crates/sim-core — Planetary Fixed-Point Core & Deterministic Simulation Kernel

## Purpose
Defines the zero-Bevy planetary geometry leaf crate (`crates/world-geo`) and headless deterministic lockstep simulation kernel (`crates/sim-core`) governing Plan 03 (`P0`–`P7`).

## Locked Contracts (`P0`, `P1` & `P1.7` Implemented)
- **Acyclic Crate DAG (`Option A2`):** `crates/world-geo` has zero Bevy/GPU/UI dependencies (`serde` only) and is consumed directly by both `crates/voxel-svo` and `crates/sim-core` (re-exported by `sim-core`).
- **Fixed-Point Math & Coordinates (`crates/world-geo/src/{lib.rs,fixed_math.rs,coords.rs}`):**
  - `FIXED_SCALE: i64 = 1024` (`1/1024 m ≈ 0.98 mm`), `WorldPos { x: i64, y: i64, z: i64 }`, `WorldVel { x: i32, y: i32, z: i32 }`, `Bam16(pub u16)`.
  - Exact integer `isqrt_u128(u128) -> u64`, deterministic quarter-wave LUT `sin_cos_q15`, octant LUT `atan2_bam16`. Zero host `std` float transcendentals (`sin`/`cos`/`atan2`/`powf`) in authoritative `SimWorld` state or `state_hash()`.
- **Topology, Geology, Hydrology, Wear & Terrain Edits (`crates/world-geo/src/{topology.rs,geology.rs,wear.rs}`):**
  - `SurfaceTopology::{FlatPlane, CubeSpherePlanet { radius_mm: i64 }}` and `SurfaceFrame`.
  - `SurfaceSample` carrying `ground_y`, `water_surface_y`, `water_flow_dir_bam`, `water_table_depth_q8`, `soil_depth_q8`, `SubstrateKind`, `soil_fertility_q8`, `moisture_q8`, `canopy_q8`, `trample_wear_q8`.
  - `SurfaceWearMap` (`2 m` cells, `wear_tier`) tracks authoritative footstep/wheel trample wear and overlays onto `ProceduralGeology::sample_surface_with_wear`.
  - `SectorId { face: u8, gx: i32, gz: i32 }` (`64 m × 64 m` default), `SectorWeather`, `ProceduralGeology::sample_surface`, and `TerrainEditOp::{SphereCarve, CraterImpact, FlattenPad, VoxelDelta}` in `TerrainEditLog`.
- **Data-Driven RON Archetypes (`crates/sim-core/assets/p1_archetypes.ron`, `src/archetype.rs`):**
  - `ArchetypeRegistry` loads `EntityArchetype`, `ItemDef`, `RecipeDef`, and `ThemeLabels` (`ThemeId`) from RON with zero hardcoded gameplay tables.
- **Conserved Physical Economy (`crates/sim-core/src/economy.rs`):**
  - Private-quantity `ItemStack`, `MassLedger` (`BTreeMap<ItemKind, ItemLedgerCounts>`), and sparse `BTreeMap` side-tables (`EconomyState`: inventories, equipment, production, construction sites, ground piles, deposit ecology, sector summaries, faction influence).
  - Strict mass conservation enforced by `EconomyState::verify_mass_conservation()` and `SimWorld::verify_mass_conservation()`: every item quantity is accounted for across minted/consumed ledger totals and physical containers (zero global magic resource pools).
- **Contracts, `O(N)` Worker AI, Placement & Command Hashing (`crates/sim-core/src/{contracts.rs,behavior.rs,entity.rs,command.rs,world.rs}`):**
  - `ContractLedger` (`ContractKind`, deterministic `claim` and fulfillment) coordinates haul, harvest, build, and craft jobs.
  - `SpatialHashGrid` drives deterministic `O(N)` sorted-cell separation, wading drag, and worker AI (`WorkerTask`, `WorkerJobState`).
  - `EntityTable`, `ControlMode::{Autonomous, DirectSquad, Possessed}`, `AvatarStance::SelfCareAndLocalLead`, and `SimCommand` support Possessed `LMB`/`E`/`Q`/`C` verbs, hitchable `Handcart`, `Well` aquifer/irrigation, and `u128` fixed-point crop/flora growth.
  - `PlacementInvalidReason` and shared `validate_blueprint_placement` enforce identical deterministic buildability checks across `SimCommand::PlaceBlueprint`, ghost previews, and pending-blueprint UI.
  - `SimWorld::pending_commands` / `CommandLog::pending_commands` expose queued commands read-only; `SimWorld::is_economic_order_target` classifies economic entity order targets; `SimWorld::handle_contextual_order` transitions `DirectSquad` workers back to `ControlMode::Autonomous` and frees `direct_squad_members` slots on economic entity orders (consuming 0 `DirectSquad` bandwidth).
  - `CommandLog::hash_into` hashes all 15 `SimCommand` variants completely (including `TerrainEditOp` payloads, `SimEntityId::generation`, `Option` discriminants, `target_pos.y`, and `SpawnEntity` speed/radius).
- **True 3D Silhouette-Accurate Picking (`crates/sim-core/src/picking.rs`):**
  - `PickFilter::{All, TerrainAndWaterOnly}` and `EntityPickBounds::{Obb, Cylinder}` computed by `entity_pick_bounds` match `procedural_meshes.rs` silhouettes within `<= 0.25 m` with no `1.5 m` stationary floor.
  - `PickTarget` exposes `PickTarget::entity_id` and `PickTarget::resolve_world_pos`.
  - `raycast_pick_target_filtered` (and convenience wrapper `raycast_pick_target`) enforces deterministic `(index, generation)` tie-breaking, and `raycast_surface` clamps the final step cleanly to `max_dist_m`.
- **Bevy Bridge, Sub-Tick Visual Interpolation, Silhouettes & Inspector (`crates/sim-core/src/{bevy_bridge.rs,procedural_meshes.rs}`):**
  - `FloatingOrigin { world_origin: WorldPos }`, canonical `world_pos_to_render_vec3` (`DEFAULT_SURFACE_VOXEL_SCALE_M = 0.5`), `SimSet` system ordering, `SimControl::pause_at_tick`, and `build_sim_entity_inspector_sections` for `PropertyGrid` entity inspection.
  - Presentation-only `SimVisualInterpolation` interpolates between ticks without touching `SimWorld::step()` or `state_hash()`; `raycast_terrain_target_bevy` and `raycast_pick_target_bevy_interpolated` align 3D picking with interpolated visuals.
  - `PendingBlueprintVisual` and `sync_pending_blueprint_visuals_system` render queued blueprint ghost volumes immediately even while paused.
  - `build_all_stage_volumes` deduplicates procedural voxel silhouettes by `(ArchetypeId, u8)` stage key.
- **Lockstep Determinism & Canonical Scenarios (`crates/sim-core/src/lockstep.rs`, `examples/p0_lockstep_hash.rs`):**
  - `build_p0_lockstep_world` / `run_p0_lockstep_headless`, `build_s01_bootstrap_world` (`01_bootstrap_loop`), `build_s02_depletion_world` (`02_depletion_and_farming`), and `run_canonical_scenario_headless` verify Native == Browser WASM bit-exact `state_hash()` and mass conservation.

## Budgets
- Native == Web (`wasm32`) bit-exact `state_hash()` regardless of camera movement.
- `20 Hz` Micro tick budget; `< 15 MB` WASM32 macro-sim memory (`P7`); `16×16`+halo sub-tiling for `64×64` GPU tiles within WebGPU's `16 KB` workgroup & `8` storage-buffer/stage limits.

## Verification
- `cargo test -p world-geo && cargo check -p world-geo --target wasm32-unknown-unknown`
- `cargo test -p sim-core --features bevy && cargo check -p sim-core --features bevy --target wasm32-unknown-unknown`
- `cargo run -p sim-core --example p0_lockstep_hash`
