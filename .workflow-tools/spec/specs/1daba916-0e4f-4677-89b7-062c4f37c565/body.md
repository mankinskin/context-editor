# apps/econ-rts — Planetary Economic RTS App (Controls, Picking, HUD & Telemetry)

## Purpose
Flagship playable Earth-scale Planetary Economic Strategy & Living-World application built on `crates/world-geo`, `crates/sim-core`, `crates/voxel-svo`, `crates/voxel-render`, `crates/camera-rig`, `crates/kernel-input`, and `crates/ui-shell`.

## Behavioral Contract (`P0` & `P1` Implemented)
- **Tri-Mode Control Spectrum & Layered Keymaps (`apps/econ-rts/src/{main.rs,keymap.rs,interaction.rs}`):**
  - `PROFILE_POSSESSED`: Cursor-aimed 3rd-person follow (`WASD` → `SimCommand::DirectInput`, `V` 1st-person toggle, `LMB` primary harvest/interact verb, `E` interact/hitch `Handcart`, `Q` drop/deposit cargo, `C` hand-craft popover, hold `MMB` free-look unlock).
  - `PROFILE_STRATEGIC_RTS`: Smooth scroll-out to `OrbitFocus` (auto-switching protagonist to `AvatarStance::SelfCareAndLocalLead`); `MMB`-only camera orbit capture, `WASD` pan, `LMB` true 3D `PickTarget` selection / empty-ground deselection / marquee box-select via `CaptureTargetId("econ_rts.marquee")`, `RMB` instant contextual orders (move, harvest, haul, build, hitch — **zero hold-RMB radial menu**).
  - `PROFILE_RTS_MODAL`: Active during modal build/overlay contexts (`B` RON-driven Build Drawer with `R` rotate & `G` snap, `L` Economy Ledger), keeping **`1–9`** reserved for RTS Control Groups and **`Ctrl+A`** for Select All. All keymaps pass compile-time `const fn` collision checks in `kernel-input`.
- **Marquee Selection vs. Influence Bandwidth Cap:**
  - Box-selecting autonomous citizens selects all of them for grouped Role Roster inspection (`DataTable`) and autonomous stance assignment.
  - `DirectSquad` Influence Bandwidth slots are consumed **only** when issuing a direct tactical unit order, with 1-click *Release to Autonomous*.
- **True 3D `PickTarget` Raycasting:**
  - Entity capsule/bounds hit-testing for mobile units and stationary structures + stepped ray-vs-`SurfaceSample` terrain/water intersection via `raycast_pick_target` and canonical `world_pos_to_render_vec3` (`0.5m` default surface voxel scale).
- **HUD Shell, Physical Stockpiles & Scenario Parity (`apps/econ-rts/src/ui.rs`):**
  - `#bar-local-stocks` — `"Known Stockpiles (Local Sum)"` readout aggregating physical stockpile inventories (never global magic resources).
  - `#pill-protagonist` — persistent Protagonist Status Pill (mode badge, retinue cap, + 1-click return to `Possessed`).
  - `#card-selection` — Selection Inspector (unit job, equipped tool + repair, carry stack, construction site progress, stockpile `DataTable`, and multi-unit Role Roster `DataTable`).
  - `#drawer-commands` — Selection-dependent Command Drawer.
  - `#drawer-build` — RON-driven Build Drawer (`B` toggle, `R` rotate, `G` snap, live `#badge-build-suitability`).
  - `#popover-hand-craft` — Hand-Craft popover (`C`).
  - `#panel-economy-ledger` — Economy Ledger (`L`) with Stockpile & Contract `DataTable`s and live `#rts-conservation-badge`.
  - `#rts-state-hash` — live hex `state_hash()` telemetry badge exposed in DOM.
  - `#btn-rts-lockstep-p0`, `#btn-rts-scenario-01`, `#btn-rts-scenario-02` — batch-stepped browser scenario parity triggers verifying Native == Browser WASM runtime `state_hash()` and mass conservation.

## Verification
- `cargo check -p econ-rts && cargo check -p econ-rts --target wasm32-unknown-unknown`
- `apps/econ-rts/e2e/verify-behavioral.mjs` (WASM boot, `Possessed` verbs & WASD, zoom-out `MMB`-orbit, 3D `PickTarget`, drawers, Economy Ledger `L`, structure placement, `RMB` contextual orders, and runtime Native == WASM `#rts-state-hash` parity for P0, `01_bootstrap_loop`, and `02_depletion_and_farming` under camera perturbation).
