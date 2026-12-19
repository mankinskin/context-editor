# 00 — Current-State Testing Map & Research Verdict

> Historical research snapshot. For the current RTS testing commands and coverage after IT-4c, see the [migration inventory](04-rts-behavioral-inventory.md).

> **Status: Baseline Analysis — Gate A Scope Approved (`2026-12-18`), Unimplemented**
> Part of the [Interaction Testing Track](./README.md). Maps verified repository state as of `2026-12-18` and evaluates the user-provided local working-tree research note [`research/INTERACTION_TESTING.md`](../../research/INTERACTION_TESTING.md) *(untracked in git; referenced as local draft input only)* plus upstream Bevy `0.18.1` BRP / `bevy_brp` `v0.19.0` options.

---

## 1. Verified L1–L4 Testing Hierarchy Across the Workspace

### 1.1 L1 — Rust Unit, Headless Integration & Lockstep Gates (`557` `#[test]` total)

| Crate / App | `#[test]` Count | Special Entry Points / Feature Gates | Key Coverage & Verified Limitations |
|---|---:|---|---|
| `crates/world-geo` | 12 | Default `cargo test` | Fixed-point math, geology, surface wear (`wear.rs`: 4, `lib.rs`: 8) |
| `crates/voxel-svo` | 89 | Default `cargo test` | SVO ops, paging, DAG, physics, world gen, LOD, region pager, `.svob` blueprints, `SceneManifest` |
| `crates/voxel-render` | 25 | Default `cargo test` | Runtime params, upload dirty ranges, depth bridge, SVO transform, ray-march, TLAS |
| `crates/diagram-render` | 2 | Default `cargo test` | Line/overlay buffer smoke |
| `crates/kernel-introspect` | 9 | `derive` crate has 0 direct tests (exercised here) | `Inspectable`, `UiSceneSpec`, `SelectedEntities`, `LogRingBuffer`, standard Bevy inspectors |
| `crates/kernel-input` | 8 | Default `cargo test` | Keymap validation, capture chain resolution, focus-loss flush |
| `crates/camera-rig` | 9 | Default `cargo test` | Orbit/ortho/free-fly math & clamping |
| `crates/editor-tools` | 67 | Default `cargo test` | Static SVO DDA + `VoxelVolumeInstance` picking (`selection.rs`: 12, `core.rs`: 7), gizmo (`5`), undo (`2`), SDF cutting (`13`), UX (`10`), debug overlays (`10`) |
| `crates/sim-core` | 30 | `benches/sim_tick.rs`; `examples/p0_lockstep_hash.rs`; **`--features bevy`** gates `6` tests (`bevy_bridge.rs`: 5, `picking.rs`: 1) | Lockstep scenarios (`lockstep.rs`: 6), world/economy/commands (`12`), analytical picking (`4`). **Gap:** bare `cargo test -p sim-core` skips the `6` `bevy`-gated tests including canonical pick-bounds parity |
| `crates/ui-shell` | 18 | **`--features native-ui`** gates `4` Blitz/Vello tests in `native_ui.rs` | Bridge channels (`2`), asset store (`2`), widgets (`10`), native paint/hit-test (`4`, serialized via `static PAINT_TEST_LOCK: Mutex<()>`) |
| `crates/experimental` | 266 | Default `cargo test` | Legacy/experimental UI, multiplayer, splat, LLM, context-graph modules |
| `apps/econ-rts` | 10 | `cargo test -p econ-rts` | `keymap.rs` (`3`) + `interaction.rs` (`7`, of which only **`4`** use `InteractionTestHarness`) |
| `apps/level-editor` | 7 | `cargo test -p level-editor` | `presets.rs` (`3`), `world/mod.rs` (`1`), `world/scene_io.rs` (`1`), `world/commands.rs` (`2`) |
| `apps/turnbased-rpg` | 3 | `cargo test -p turnbased-rpg` | `battlefield.rs` unit checks only; zero interaction harness |
| `apps/graph-editor` | 2 | `cargo test -p graph-editor` | `graph.rs` unit checks only; zero interaction harness |
| `apps/svo-demo` | 0 | None | Compile/check only |

### 1.2 L2–L4 — Scripted Browser E2E, Visual Baselines, Agent & Human Checks

| App | Scripted L2 Behavioral E2E | L2 Visual Baselines | L3 / L4 Status |
|---|---|---|---|
| `apps/econ-rts` | `apps/econ-rts/e2e/verify-behavioral.mjs` + `static-server.mjs` (legacy suite + 5 `--group` gates via `?e2e=1`) | None (saves ad-hoc QA screenshots under `QA_SCREENSHOT_DIR`) | **Plan 03 `P1.7` Open:** final browser revalidation (incl. `--group picking-stress`) and repeat L4 playtest pending |
| `apps/level-editor` | `apps/level-editor/e2e/verify-behavioral.mjs` (`T1–T10`, `--only`/`--grep`) + shared `e2e/lib/harness.mjs` | `apps/level-editor/e2e/verify-visual-baseline.mjs` (`7` scenarios under `e2e/baselines/`) | Active; `T1/T8/T10` exercised during `P1.6` |
| `apps/turnbased-rpg` | **None** *(Gap vs. `VERIFICATION-STRATEGY.md`, which references retained smoke tests)* | None | Uncovered by scripted E2E |
| `apps/graph-editor` | **None** *(Gap vs. `VERIFICATION-STRATEGY.md`, which references retained smoke tests)* | None | Uncovered by scripted E2E |
| `apps/svo-demo` | **None** | None | Uncovered by scripted E2E |

---

## 2. Deep-Dive Audit: Gaps, Cost Drivers & Unproven Claims

### 2.1 `econ-rts` Headless Rust Tests & `sim-core` Lockstep Builders

1. **Only 4 of 10 `econ-rts` tests exercise `InteractionTestHarness`:** The other 6 test keymap definitions (`keymap.rs`: 3), SVO/camera setup math (`1`), `placement_status_and_reason` (`1`), and `try_place_blueprint` (`1`).
2. **Schedule & input bypasses in `InteractionTestHarness` (`apps/econ-rts/src/interaction.rs`):**
   - Boots `MinimalPlugins` + a dummy `Window` + manually precomputed `Camera.computed.target_info` and `Camera.computed.clip_from_view` (does **not** run `CameraUpdateSystems`, `TransformSystems::Propagate`, `CameraRigPlugin`, or `SimBevyPlugin`).
   - Mutates `ResMut<ButtonInput<MouseButton>>` directly and calls `.clear()` after `app.update()`, bypassing `bevy::input::InputSystems` and raw `MouseButtonInput` / `CursorMoved` / `MouseWheel` / `KeyboardInput` messages.
   - Advances simulation via direct `h.step_sim_once()` (`sim.step(&terrain)`), bypassing `SimSet::{InputCapture, CommandEnqueue, StepWorld, SyncTerrainEdits, SyncVisualsAndLighting, Telemetry}` and `PostUpdate` badge projection (`project_rts_overlays`).
3. **`sim-core` lockstep builders (`crates/sim-core/src/lockstep.rs`, `examples/p0_lockstep_hash.rs`):**
   - Excellent for bit-exact Native == WASM `state_hash()` parity, but enqueue pre-built `SimCommand`s directly into `SimWorld` and step in batch—never testing pointer raycasts, capture precedence, camera transforms, or UI bridges.
4. **Verified extent of canonical pick-bounds check (`crates/sim-core/src/picking.rs::tests::canonical_archetype_pick_bounds_match_procedural_volumes`):**
   - Gated behind `#[cfg(feature = "bevy")]` (skipped by default `cargo test -p sim-core`).
   - Checks **20 canonical `(ArchetypeId, stage)` pairs** (`stage 0` for 19 archetypes + `stage 1` for `BERRY_BUSH`) against `build_all_stage_volumes()` within `<= 0.25 m` per axis (`ext_x`, `ext_y`, `ext_z`), plus explicit unit checks for `STOCKPILE` `Blueprint` (`1.00 m` height), `WORKBENCH` `UnderConstruction` (`1.75 m` height), and a fallback `ArchetypeId(9999)`.
   - **What it does NOT verify:** alternate visual stages in `procedural_meshes.rs` (multi-stage `PIONEER`/`PROTAGONIST`, `BERRY_BUSH` stage `0`, `GROUND_PILE` non-zero stages, `HANDCART` stage `1`, `CAMPFIRE` stage `1`, multi-stage `STOCKPILE`/`FARM_PLOT`, and construction stages `200..=202`), local origin/yaw offset drift between visual volume and pick-bound base, or future `.svob` rigged models.

### 2.2 Distinct Picking & Coordinate Semantics Across Apps

| Dimension | `apps/econ-rts` (`sim-core::picking`) | `apps/level-editor` (`editor-tools::{core,selection}`) | Architectural Implication |
|---|---|---|---|
| **3D Picking Model** | Analytical ray vs. entity OBB/cylinder (`EntityPickBounds`) + stepped/binary-refined `ProceduralGeology` terrain/water march (`PickTarget`) | Exact static octree DDA (`VoxelWorld::raycast_dda`) + exact local-SVO raycast on dynamic `VoxelVolumeInstance` (`resolve_pick_with_instances`) | Never unify into one fake picker; each app's oracle must match its own picking semantics |
| **Scale & Units** | `i64` fixed-point `WorldPos` (`FIXED_SCALE = 1024`) ↔ SVO render units via `FloatingOrigin` & `voxel_scale` (`0.5 m` default); viewport in CSS logical px vs. physical px / DPR | Direct SVO world units; `editor_pick_ray` uses `Window` cursor vs. locked viewport center | Tests must explicitly track physical meters, render units, logical viewport px, and `scale_factor` (DPR) |
| **Marquee Semantics** | Screen-space projection (`cam.world_to_viewport`) of friendly mobile units' `rpos` into drag rect—**no single-pick occlusion test** | Box-selection of editor entities/voxels | **Do not change marquee product policy;** test marquee against its actual projection contract |

### 2.3 Why `econ-rts` (`P1.7`) Browser E2E Is Slow, Brittle & Incomplete

- **Web hook & partial oracle independence:** `?e2e=1` installs read-only `window.__econRtsE2E.{readSnapshot, sampleTerrain}` (`#[cfg(target_arch = "wasm32")]`). Playwright's `independentOracle` independently reconstructs screen rays, OBB/cylinder hits, and a coarse terrain march (`step = 12 or 20 / worldScale`, 10-step bisection), **but** still consumes production-emitted `ndc_from_world`, `viewport`, `render_pos`, `pick_bounds_render`, and Rust `sampleTerrain().can_place_archetype` (`validate_blueprint_placement`).
- **Membership vs. exactness mismatch:** `assertRealPick` (used by `--group picking` and `orders`) asserts exact single-entity selection (`assert.deepEqual(actual, [entityKey(target)])`), whereas `--group picking-stress` only checks membership (`selected.selected_units?.some(...)`), which could mask stray multi-selection bugs.
- **Scatter & unit-cap coverage gaps:**
  - `structures` excludes scatter slugs and `--group picking` smoke never tests a scatter entity; `--group picking-stress` tests `scatterAdjacent` directly, but does not systematically verify click-near-scatter boundary precision against non-scatter neighbors.
  - `populate_sandbox_world` spawns **4** mobile units (`1` Protagonist + `3` Pioneers) while `DEFAULT_RETINUE_CAP = 5`, so browser `--group orders` **never saturates the 5-slot `DirectSquad` cap** (only Rust `InteractionTestHarness` does).
  - Browser E2E lacks coverage for marquee box-select, `Possessed`/`ThirdPersonFollow` picking, and non-harvest `ContextualOrder` targets (construction sites, ground piles, handcarts).
- **Fixed waits & high-cost repeats:**
  - Remaining fixed waits (`setTimeout(1200)`, `setTimeout(350)`, `setTimeout(90)`, `setTimeout(70)`, `click(..., { delay: 100 })`) inflate runtime and introduce timing sensitivity.
  - Legacy default mode runs `cargo run -p sim-core --example p0_lockstep_hash` **3 separate times** synchronously (`p0`, `01_bootstrap_loop`, `02_depletion_and_farming`) before launching Chromium (`--scenario all` exists in the example binary already!).
  - Each `--group` spawns a fresh static server + Xvfb/Chromium + sandbox click; `--group picking-stress` performs 100 real multi-frame pointer clicks + periodic camera orbit/pan with a `300 s` deadline.
- **Stale bundle blindness:** `E2E_BUILD_ID` is hardcoded as `concat!(env!("CARGO_PKG_NAME"), "-", env!("CARGO_PKG_VERSION"), "-p1.7")` and checked only against `/-p1\.7$/`. Any stale prebuilt `apps/econ-rts/dist/` from an earlier P1.7 commit silently passes the boot check.
- **Preserved gates:** Independent `--group` isolation and opt-in `--group picking-stress` prevent runaway default runtime and **must be preserved**; `P1.7` remains open pending final browser revalidation and L4 repeat.

### 2.4 `level-editor` E2E & Visual Baseline Findings

- `apps/level-editor/e2e/verify-behavioral.mjs` runs `T1–T10` **sequentially on a single browser page** (later tests inherit preset/selection/camera state from earlier tests) and scrapes rendered HUD text (`readLabeledValue`, `readOrbitTarget`, `/SVO Nodes:\s*[1-9]\d*/`) rather than querying structured state/readiness probes.
- `apps/level-editor/e2e/verify-visual-baseline.mjs` covers `7` presets (`sandbox-default-scene`, `calibration-grid`, `dynamic-entities`, `lod-showcase`, `physics-drop`, `debug-normals`, `debug-lod`), **but silently creates missing baseline PNG/JSON files and exits 0** (`if (updateBaseline || !existsSync(baselinePng) || !existsSync(baselineJson))`), masking accidentally deleted baselines in CI.
- `apps/level-editor/e2e/lib/harness.mjs` is clean and reusable (`ensureXvfb`, ephemeral-port streaming `dist/` HTTP server, `--url`/`--build` flags, WebGPU Chromium flags) and should be reused rather than duplicated.

---

## 3. Verdict on [`research/INTERACTION_TESTING.md`](../../research/INTERACTION_TESTING.md) *(Local Untracked Research)* & Upstream Bevy BRP/MCP

### 3.1 Unreal → Bevy Transferability Matrix

| Concept in [`research/INTERACTION_TESTING.md`](../../research/INTERACTION_TESTING.md) | Verdict | Grounded Rationale in `context-editor` |
|---|---|---|
| Semantic entity locators & structured state queries (no VLM screen scraping) | **Adopt** | Eliminates vision-model parsing overhead and resolution/camera fragility |
| Deterministic small fixtures + world-to-screen projection + condition waits | **Adopt** | Maps cleanly onto `SimWorld` seeds, `Camera::world_to_viewport`, and tick/frame predicates |
| Layered driver split (headless in-process vs. browser/packaged E2E) | **Adopt** | *Hypothesis (to be measured in `IT-1a`/`IT-1b`/`IT-4`):* shifts non-DOM/non-WebGPU interaction logic regressions out of Chromium into headless Rust tests, leaving browser gates focused on Web DOM, DPR, and WebGPU parity |
| Unreal Slate / `IAutomationDriver` / Bevy `ComputedNode` UI hit-testing | **Reject** | This workspace uses **Dioxus 0.7** (native Blitz/Vello via `ui-shell` + Web DOM), **not** `bevy_ui` (`ComputedNode`) or Slate |
| Stock `bevy_picking` / physics-collider picking (`avian3d` / `bevy_rapier3d`) | **Reject** | `econ-rts` uses custom analytical `sim-core::picking`; `level-editor` uses static SVO DDA + `VoxelVolumeInstance` raycasts |
| Headless Vulkan 1×1 GPU color-ID picking readback | **Defer / Narrow Only** | Neither app uses color-ID picking; reserve GPU/visual checks for narrow ROI shader/LOD/compositing validation only |

### 3.2 Upstream Primary-Source Audit: Bevy `0.18.1` BRP, `bevy_brp` `v0.19.0` & Official Rust MCP SDK

`Cargo.lock` pins **`bevy = "0.18.1"`** with **no `bevy_remote` feature enabled anywhere** today. Primary versioned upstream sources inspected:

- **Bevy `v0.18.1`:**
  - [`crates/bevy_remote/src/lib.rs`](https://github.com/bevyengine/bevy/blob/v0.18.1/crates/bevy_remote/src/lib.rs) (`RemotePlugin`, `RemoteMethods`, `RemoteLast` schedule — notably, `RemotePlugin::default()` registers all built-in write methods while `RemotePlugin::empty()` is private in `0.18.1`)
  - [`crates/bevy_remote/src/http.rs`](https://github.com/bevyengine/bevy/blob/v0.18.1/crates/bevy_remote/src/http.rs) (`RemoteHttpPlugin`, loopback JSON-RPC HTTP transport)
  - [`crates/bevy_remote/src/builtin_methods.rs`](https://github.com/bevyengine/bevy/blob/v0.18.1/crates/bevy_remote/src/builtin_methods.rs) (`rpc.discover`, `world.query`, `+watch`, and built-in write/mutation methods)
  - [`crates/bevy_camera/src/camera.rs`](https://github.com/bevyengine/bevy/blob/v0.18.1/crates/bevy_camera/src/camera.rs) & [`crates/bevy_render/src/camera.rs`](https://github.com/bevyengine/bevy/blob/v0.18.1/crates/bevy_render/src/camera.rs) (`Camera::world_to_viewport`, `viewport_to_world`, `ComputedCameraValues` / `CameraUpdateSystems` — note `Camera::computed` is marked `#[reflect(ignore)]`)
- **`natepiano/bevy_brp` `v0.19.0`** *(Bevy `0.18`-compatible manifest candidates—**not** latest release and **not** compiled or proven locally)*:
  - [Repository tag `v0.19.0`](https://github.com/natepiano/bevy_brp/tree/v0.19.0), [`Cargo.toml`](https://github.com/natepiano/bevy_brp/blob/v0.19.0/Cargo.toml), [`extras/Cargo.toml`](https://github.com/natepiano/bevy_brp/blob/v0.19.0/extras/Cargo.toml)
  - [`extras/src/plugin.rs`](https://github.com/natepiano/bevy_brp/blob/v0.19.0/extras/src/plugin.rs), [`extras/src/mouse.rs`](https://github.com/natepiano/bevy_brp/blob/v0.19.0/extras/src/mouse.rs), [`extras/src/window_event.rs`](https://github.com/natepiano/bevy_brp/blob/v0.19.0/extras/src/window_event.rs)
  - [`mcp/src/tool/tool_name.rs`](https://github.com/natepiano/bevy_brp/blob/v0.19.0/mcp/src/tool/tool_name.rs) (`bevy_brp_mcp` stdio MCP client to native BRP HTTP; `brp_execute` custom method invocation)
- **Official Rust MCP SDK (`rmcp`):**
  - [`modelcontextprotocol/rust-sdk`](https://github.com/modelcontextprotocol/rust-sdk) — evaluated for `tools/context-test-mcp` so the workspace avoids hand-rolling JSON-RPC/MCP framing, tool schema negotiation, and stdio transport boilerplate.

### 3.3 Why Own `tools/context-test-mcp` vs. Stock `bevy_brp_mcp`: Capability Comparison & Verdict

Even if Bevy's native BRP transport (`bevy_remote` `0.18.1`) is reused internally, **domain-specific `ctx_e2e/*` introspection is required regardless of MCP server choice** because:
1. `SimWorld`'s authoritative economy and entity state live in non-`Reflect` SoA structures (`EntityTable`, `ContractLedger`, `TerrainEditLog`), invisible to stock `world.query` / `Reflect`.
2. `Camera::computed` is marked `#[reflect(ignore)]` in Bevy `0.18.1`, so stock BRP reflection cannot read computed projection matrices or perform `world_to_viewport` / `viewport_to_world`.
3. `RemoteLast` provides frame acknowledgement only, **not** deterministic simulation clock control (`SimControl` stepping must remain explicit).
4. `RemotePlugin::default()` exposes unrestricted ECS mutation methods and `RemotePlugin::empty()` is private in `0.18.1`, requiring explicit server-side write refusal verified directly over HTTP.

Owning a thin custom Rust MCP server (`tools/context-test-mcp`) on top of our **Shared Rust Test API**—rather than adopting stock `bevy_brp_mcp` as the testing architecture—gives both AI agents and automated `cargo test` suites the exact same scenarios, 3-level interaction fidelity, semantic probes, local compound execution (`interaction_run`, `wait_until`), boundary diagnostics, and transport portability across Native BRP, In-Process Rust, and Browser Playwright:

| Capability | Standard BRP (`bevy_remote`) | BRP Extras (`bevy_brp_extras`) | Proposed `tools/context-test-mcp` + Shared Rust Test API |
|---|---|---|---|
| **ECS queries** | Yes (`world.query` on `Reflect` types only) | Same as Standard BRP | Yes (unified across Native BRP, In-Process Rust, and `?e2e=1` Browser bridge) |
| **Component inspection** | Yes (`Reflect` components/resources only) | Same as Standard BRP | Yes (`Reflect` ECS + custom read-only `ctx_e2e/*` domain probes) |
| **Synthetic mouse/keyboard input** | No | Yes (Bevy input messages + cursor state; no OS/DOM events) | Yes — explicit 3-level fidelity (`physical_input`, `semantic_input` injecting real Bevy messages, opt-in `domain_command`) across Native, In-Process, and real Playwright DOM |
| **Screenshots** | No | Yes (native screenshot method) | Targeted ROI/failure screenshots only (never per-frame VLM scraping); WebGPU screenshots via Browser Adapter |
| **World-to-screen projection** | No (`Camera::computed` is `#[reflect(ignore)]`) | No | Yes (`ctx_e2e/project` / `world_project` using real Bevy `Camera::world_to_viewport` & DPR) |
| **Deterministic simulation stepping** | No (`RemoteLast` is frame ack only) | No | Yes (explicit `SimControl` pause/step on live apps; exact `ManualDuration` clock in In-Process Driver) |
| **Scenario loading & resetting** | No | No | Yes (`scenario_list`, `scenario_load`, `scenario_reset` with fixed seeds & ready barriers) |
| **Semantic entity identification** | Raw Bevy `Entity` IDs only | Raw Bevy `Entity` IDs only | Yes (stable fixture aliases bound to generation-safe `SimEntityId { index, generation }` and Bevy `Entity`) |
| **Voxel inspection & raycasting** | No | No | Yes (`voxel_inspect`, `world_raycast` matching app-specific analytical picking or SVO DDA + `VoxelVolumeInstance` raycast) |
| **Simulation economy inspection** | No (`SimWorld` SoA `EntityTable`, `ContractLedger`, `TerrainEditLog` are non-`Reflect`) | No | Yes (read-only domain probes over `EntityTable`, `ContractLedger`, `TerrainEditLog`, inventory, worker tasks, `state_hash()`) |
| **Input capture diagnostics** | Partial (only if reflected; no boundary trace) | No | Yes (`UiInputGate`, `PointerCaptureState`, capture owner per step in structured diagnostics) |
| **Local conditional execution (`wait_until`)** | No (requires client-side per-frame RPC polling) | No | Yes (bounded `max_ticks` / `max_frames` / `timeout_ms` predicates + compound `interaction_run` executed locally inside driver/app) |
| **Interaction recording & replay** | No | No | Yes (`trace_record`, `trace_replay` exporting deterministic, seed-pinned traces) |
| **Automated Rust regression test integration** | None (separate external workflow) | None | First-class (`test_run` + direct trace minimization into self-contained `cargo test` regressions with zero MCP/browser/LLM dependency) |

#### Hard Security Boundary & 3-Candidate Comparative Spike (`IT-0`)

1. **Unrestricted writes by default (`RemotePlugin::default()`):** Registers built-in ECS mutation methods (`world.spawn_entity`, `world.despawn_entity`, `world.insert_components`, `world.mutate_components`, `world.mutate_resources`), while `RemotePlugin::empty()` is private in Bevy `0.18.1`. **MCP client-side tool filtering is insufficient** because any local process can POST directly to the HTTP JSON-RPC port.
2. **Mandatory security boundary (for any native listener):**
   - Native-only Cargo feature (`cfg(all(not(target_arch = "wasm32"), feature = "e2e-brp"))`) **plus** explicit runtime test-mode opt-in flag/env var.
   - Loopback only (`127.0.0.1`), ephemeral port, **never** enabled by default, in release builds, or on `wasm32`.
   - **Server-side enforced method allowlist** (explicitly permitting only read-only discovery/query methods + narrow custom `ctx_e2e/*` methods and refusing all `5 / 5` stock write methods via custom `RemoteMethods` configuration or HTTP middleware, verified by direct HTTP refusal tests)—or fallback to a narrow dedicated loopback/stdio transport / zero-listener In-Process CLI.
   - **Web stays read-only JS + real Playwright:** No WASM-to-TCP relay is needed or desirable.
3. **3-Candidate Comparative Spike (`IT-0`, optional & parallel; no dependencies added here):**
   - Evaluates **Candidate A** (existing `bevy_brp_mcp` `v0.19.0` baseline), **Candidate B [Preferred]** (`tools/context-test-mcp` over `bevy_remote` `0.18.1` + server-allowlisted `ctx_e2e/*`), and **Candidate C [Fallback]** (`tools/context-test-mcp` over a narrow dedicated loopback/stdio transport + in-process/CLI backend) against the exact same minimal `econ-rts` end-to-end demonstration (see [03-phased-implementation-and-verification-slices.md](./03-phased-implementation-and-verification-slices.md#slice-it-0--optional-parallel-3-candidate-comparative-mcptransport-spike-gono-go)).
   - **Go/No-Go Criteria for BRP (Candidate B vs. C):**
     - **Compatibility:** Compiles cleanly against workspace-pinned `bevy = 0.18.1` with zero lockfile conflicts on existing workspace crates (`sim-core`, `ui-shell`, `voxel-render`).
     - **Security:** Direct `curl`/HTTP POST to all `5 / 5` stock write methods (`world.spawn_entity`, `world.despawn_entity`, `world.insert_components`, `world.mutate_components`, `world.mutate_resources`) returns JSON-RPC method-not-found / refusal error; `rpc.discover` lists allowlisted methods only; default, `--release`, and `wasm32` builds have zero listener symbols.
     - **Capability:** Complete end-to-end demo (`econ-rts` launch → scenario load → worker inspect & project → pointer-click selection → contextual RMB order → bounded sim advance & progress check → trace export → deterministic replay in Rust driver) succeeds without per-frame polling.
     - **Overhead & Failure Behavior:** Default, `--release`, and `wasm32` builds compile out the adapter via `#[cfg(all(not(target_arch = "wasm32"), feature = "e2e-brp"))]` (verified by symbol/dependency absence); when compiled with `e2e-brp` enabled, `IT-0` measures any residual idle frame-time overhead with the runtime listener disabled vs. active, and verifies clean exit on client disconnect/timeout.
     - **Fallback:** If `bevy_remote` `0.18.1` fails **any** criterion (especially server-side write refusal given private `RemotePlugin::empty()`), reject BRP cleanly and ship `tools/context-test-mcp` in `IT-6` over Candidate C's narrow loopback/stdio + In-Process/CLI + Web Playwright backends.
