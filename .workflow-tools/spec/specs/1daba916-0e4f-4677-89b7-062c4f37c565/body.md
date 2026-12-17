# apps/econ-rts — Planetary Economic RTS App (Controls, Picking, HUD & Telemetry)

## Purpose
Flagship playable Earth-scale Planetary Economic Strategy & Living-World application built on `crates/world-geo`, `crates/sim-core`, `crates/voxel-svo`, `crates/voxel-render`, `crates/camera-rig`, `crates/kernel-input`, and `crates/ui-shell`.

## Behavioral Contract (`P0` Implemented)
- **Tri-Mode Control Spectrum & Layered Keymaps (`apps/econ-rts/src/{main.rs,keymap.rs,interaction.rs}`):**
  - `PROFILE_POSSESSED`: Cursor-aimed 3rd-person follow (`WASD` → `SimCommand::DirectInput`, `V` 1st-person toggle, `LMB` primary action, `RMB` secondary action, hold `MMB` free-look unlock).
  - `PROFILE_STRATEGIC_RTS`: Smooth scroll-out to `OrbitFocus` (auto-switching protagonist to `AvatarStance::SelfCareAndLocalLead`); `MMB`-only camera orbit capture, `WASD` pan, `LMB` true 3D `PickTarget` selection / empty-ground deselection / marquee box-select via `CaptureTargetId("econ_rts.marquee")`, `RMB` instant contextual orders (**zero hold-RMB radial menu**).
  - `PROFILE_RTS_MODAL`: Active during modal build/overlay contexts (`B` Build Drawer with `R` rotate & `G` snap), keeping **`1–9`** reserved for RTS Control Groups and **`Ctrl+A`** for Select All. All keymaps pass compile-time `const fn` collision checks in `kernel-input`.
- **Marquee Selection vs. Influence Bandwidth Cap:**
  - Box-selecting autonomous citizens selects all of them for grouped Role Roster inspection and autonomous stance assignment.
  - `DirectSquad` Influence Bandwidth slots are consumed **only** when issuing a direct tactical unit order, with 1-click *Release to Autonomous*.
- **True 3D `PickTarget` Raycasting:**
  - Entity capsule/bounds hit-testing for mobile units and stationary structures + stepped ray-vs-`SurfaceSample` terrain/water intersection via `raycast_pick_target` and canonical `world_pos_to_render_vec3` (`0.5m` default surface voxel scale).
- **HUD Shell & Determinism Telemetry (`apps/econ-rts/src/ui.rs`):**
  - `#pill-protagonist` — persistent Protagonist Status Pill (mode badge + 1-click return to `Possessed`).
  - `#card-selection` — Selection summary card.
  - `#drawer-commands` — Selection-dependent Command Drawer.
  - `#drawer-build` — Build Drawer (`B` toggle, `R` rotate, `G` snap).
  - `#rts-state-hash` — live hex `state_hash()` telemetry badge exposed in DOM.
  - `#btn-rts-lockstep-p0` — canonical P0 lockstep trace trigger for automated Native == Browser WASM runtime hash verification.

## Verification
- `cargo check -p econ-rts && cargo check -p econ-rts --target wasm32-unknown-unknown`
- `apps/econ-rts/e2e/verify-behavioral.mjs` (WASM boot, `Possessed` WASD, zoom-out `MMB`-orbit, 3D `PickTarget`, drawers, structure placement, `RMB` order, and runtime Native == WASM `#rts-state-hash` parity via `#btn-rts-lockstep-p0` under camera perturbation).
