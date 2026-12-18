# apps/econ-rts — Planetary Economic RTS App (Controls, Picking, HUD & Telemetry)

## Purpose
Flagship playable Earth-scale Planetary Economic Strategy & Living-World application built on `crates/world-geo`, `crates/sim-core`, `crates/voxel-svo`, `crates/voxel-render`, `crates/camera-rig`, `crates/kernel-input`, and `crates/ui-shell`.

## Behavioral Contract (`P0`, `P1` & `P1.7` Implemented)
- **Tri-Mode Control Spectrum & Layered Keymaps (`apps/econ-rts/src/{main.rs,keymap.rs,interaction.rs}`):**
  - `PROFILE_POSSESSED`: Cursor-aimed 3rd-person follow (`WASD` → `SimCommand::DirectInput`, `V` 1st-person toggle, `LMB` primary harvest/interact verb, `E` interact/hitch `Handcart`, `Q` drop/deposit cargo, `C` hand-craft popover, hold `MMB` free-look unlock).
  - `PROFILE_STRATEGIC_RTS`: Smooth scroll-out to `OrbitFocus` (auto-switching protagonist to `AvatarStance::SelfCareAndLocalLead`); `MMB`-only camera orbit capture, `WASD` pan, `LMB` true 3D `PickTarget` selection / empty-ground deselection / marquee box-select via `CaptureTargetId("econ_rts.marquee")`, `RMB` instant contextual orders (move, harvest, haul, build, hitch — **zero hold-RMB radial menu**).
  - `PROFILE_RTS_MODAL`: Active during modal build/overlay contexts (`B` RON-driven Build Drawer with `R` rotate & `G` snap, `L` Economy Ledger), keeping **`1–9`** reserved for RTS Control Groups and **`Ctrl+A`** for Select All. All keymaps pass compile-time `const fn` collision checks in `kernel-input`.
- **Schedule Ordering, Bridge Split & Native Telemetry (`apps/econ-rts/src/{main.rs,interaction.rs}`):**
  - `RtsBridge` splits ECS→UI channels into `state` (`RtsSnapshot`), `overlays` (`ProjectedOverlayState`), and `cmds` (`UiCommandSender<RtsUiCmd>`), enabling 0 ms waker-driven projected overlays independently of throttled HUD snapshot pushes. `push_rts_snapshot` (`SimSet::Telemetry`) flushes interactive HUD/selection/build state changes immediately while throttling background HUD snapshot updates to `0.25 s` intervals (with `prev == next` dedupe).
  - `Update` enforces camera-before-input ordering (`camera_rig_orbit_and_ortho_system` → `enforce_rts_camera_clearance` → `SimSet::InputCapture` / `SimSet::CommandEnqueue` / `SimSet::Telemetry`) so picking and orders read the current frame's camera pose.
  - `PostUpdate` schedules `project_rts_overlays` strictly `.after(TransformSystems::Propagate).before(NativeUiSet::Paint)` for zero-lag 1-CSS-px screen-space overlay projection.
  - Native opt-in perf benchmark (`ECON_RTS_PERF_BENCH_FRAMES` / `ECON_RTS_PERF_WARMUP_FRAMES`) runs `perf_bench_setup_window_system` on `Startup` (configuring the `PrimaryWindow` to `PresentMode::AutoNoVsync` in bench mode) alongside `perf_bench_orbit_system` (75% steady valley view / 25% smooth pan bursts) and `perf_bench_telemetry_system` to emit `ECON_RTS_N1_TELEMETRY_JSON` (`present_mode`, `mean_fps`, `mean_ms`, `p50_ms`, `p95_ms`, `p99_ms`, and adapter info) and exit cleanly. This benchmark-only `AutoNoVsync` mixed-camera run is not directly comparable to continuous-orbit runs under normal window/vsync settings.
- **Same-Frame Picking, Marquee Selection & Unified Blueprint Placement (`apps/econ-rts/src/interaction.rs`):**
  - `update_econ_rts` derives current-frame camera transforms via `GlobalTransform::from(*cam_tf)`, raycasts against sub-tick interpolated visuals via `raycast_pick_target_bevy_interpolated`, and supports same-frame press+release click handling.
  - UI hover/drag (`pointer_over_ui`, `pointer_dragging_ui`) and non-marquee pointer capture (`UI_WIDGET`, `CAMERA_RIG`) block LMB selection, placement, and marquee starts (`lmb_allowed` requires `!ui_blocked` and either `RTS_MARQUEE` or no capture owner).
  - LMB release resolves the drag endpoint from the release-frame cursor (`cursor_pos.unwrap_or(marquee_current)`) when distinguishing quick clicks from marquee drags (`> 6.0 px`); box-selecting autonomous citizens selects all of them for grouped Role Roster inspection (`DataTable`) and autonomous stance assignment.
  - RMB dispatches `SimCommand::ContextualOrder` (preserving exact `SimEntityId` index+generation even when `PickTarget::Entity::world_pos()` is `None`, consuming 0 `DirectSquad` slots, and returning `DirectSquad` workers to `ControlMode::Autonomous`) versus `DirectSquad`-capped `SimCommand::MoveUnits` on terrain/ground moves (retaining existing `DirectSquad` members within the 5-slot cap), with 1-click *Release to Autonomous*.
  - Unified blueprint placement works identically across `Strategic`, `ThirdPersonFollow`, and paused states using shared `validate_blueprint_placement` and live `#badge-build-suitability`, `#badge-build-error`, and `#badge-pending-blueprints` feedback; RMB placement cancel overrides same-frame LMB clicks/placement and suppresses same-frame strategic orders and `Possessed` `DirectInput` primary/secondary actions.
- **HUD Shell, Reactive Overlays, Physical Stockpiles & E2E Introspection (`apps/econ-rts/src/{ui.rs,interaction.rs}`):**
  - `RtsProjectedOverlays` mounts `ProjectedOverlayLayer` via `use_ui_state_reactive` against `RtsBridge::overlays` for 0 ms frame-locked floating badges.
  - `#bar-local-stocks` — `"Known Stockpiles (Local Sum)"` readout aggregating physical stockpile inventories (never global magic resources).
  - `#pill-protagonist` — persistent Protagonist Status Pill (mode badge, retinue cap, + 1-click return to `Possessed`).
  - `#card-selection` — Selection Inspector (unit job, equipped tool + repair, carry stack, construction site progress, stockpile `DataTable`, and multi-unit Role Roster `DataTable`).
  - `#drawer-commands` — Selection-dependent Command Drawer.
  - `#drawer-build` — RON-driven Build Drawer (`B` toggle, `R` rotate, `G` snap, live `#badge-build-suitability`, `#badge-build-error`, `#badge-pending-blueprints`).
  - `#popover-hand-craft` — Hand-Craft popover (`C`).
  - `#panel-economy-ledger` — Economy Ledger (`L`) with Stockpile & Contract `DataTable`s and live `#rts-conservation-badge`.
  - `#rts-state-hash` — live hex `state_hash()` telemetry badge exposed in DOM.
  - `#btn-rts-lockstep-p0`, `#btn-rts-scenario-01`, `#btn-rts-scenario-02` — batch-stepped browser scenario parity triggers verifying Native == Browser WASM runtime `state_hash()` and mass conservation.
  - Read-only WASM `?e2e=1` hook (`ensure_e2e_js_hook`) exposes `window.__econRtsE2E.readSnapshot()` (including per-entity physical `pick_bounds` and render-space `pick_bounds_render` scaled by `1 / voxel_scale` to match `render_pos` and camera rays) and `window.__econRtsE2E.sampleTerrain(rx, rz)` (backed by `sample_e2e_terrain_json`, returning map bounds, ground/water render heights, substrate/hydrology metrics, and per-archetype `validate_blueprint_placement` suitability and snapped render coordinates) for deterministic Playwright pointer, terrain, and state verification without mutating simulation state.

## Verification
- `rtk cargo check -p econ-rts && rtk cargo check -p econ-rts --target wasm32-unknown-unknown`
- Fast headless Bevy & keymap unit tests: `rtk cargo test -p econ-rts` (10 passed, including 4 Bevy input-to-command tests covering `> 5` `DirectSquad` cap retention, quick click vs marquee drag, UI/`CAMERA_RIG` capture exclusion, exact-generation entity `ContextualOrder`, and placement cancel precedence).
- Prebuilt browser E2E (`node apps/econ-rts/e2e/verify-behavioral.mjs`, serves prebuilt `dist/`, supports offline `--list` and `--dry-run`):
  - Default (no `--group`): legacy behavioral workflows + Native/WASM P0 & P1 (`01_bootstrap_loop`, `02_depletion_and_farming`) lockstep parity.
  - Separate real-pointer smoke groups: `--group picking`, `--group orders`, `--group badges`, `--group placement`.
  - Explicit opt-in 100-case seeded stress gate: `--group picking-stress` (not part of the default suite; still required for `P1.7` signoff).
