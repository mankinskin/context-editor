# Kernel inspection, interaction and transport decision

The [custom Rust MCP server](../../tools/context-test-mcp/README.md) uses restricted BRP for five opt-in native fixtures. Gate B-BRP passed for this scope on 2026-12-19. The evaluation below distinguishes the original experiments against `1099d0d` from integrated results.

## Which channel owns a check?

| Question | Required evidence | Other channels |
|---|---|---|
| Did the kernel select the right generation of an entity, accept a command and advance the simulation correctly? | Headless Rust scenario through production systems with independent expectations | Native BRP can inspect a failure and replay equivalent actions |
| What did the live app see, and why did it ignore my click? | Native session probes before input, after routing, after picking and after simulation | A Rust test can reproduce the first incorrect state transition |
| Did the browser deliver the event through CSS, pointer capture and focus to the canvas? | Playwright real input plus read-only WASM snapshot, DOM observations and console evidence | BRP cannot establish browser delivery |
| Do native and WASM simulations agree? | Same fixture, seed, content, command stream and target tick. Rust produces the reference hashes and W2 observes WASM | Keep P0 with and without camera input and both P1 scenarios |
| Were fonts, pixels, shaders or overlays actually drawn correctly? | Browser DOM measurement or approved visual comparison for that host, native paint or GPU evidence for native output | A render setting or draw counter alone cannot prove pixels |

**Share facts and outcomes, separate controls.** Use a common scenario ID and revision, fixture digest, seed, app and build fingerprints, step IDs, clock mode, tick, frame, camera revision, viewport, logical/physical units, DPR, render scale, backend and artifact references. Distinguish an unavailable observation from an empty collection. Compare hashes only at matching deterministic boundaries. Compare floats with explicit units and tolerances. An unconstrained live frame has no equality obligation to a headless frame.

Playwright runs through xtask, independently of BRP. MCP may request a named browser check and collect its report. Playwright owns the browser process, event injection and observations. No BRP listener in WASM, browser-side world writes, duplicate JS oracle, or one-to-one tool mapping. A browser-specific failure stays a browser regression. For a shared bug, capture the first divergent semantic step and minimize it in Rust. Keep a browser reproducer if delivery or layout matters. Neither path silently substitutes a lower fidelity action when a required capability is missing.

## Native design and kernel coverage

Use MCP over stdio between agent and `tools/context-test-mcp`. Keep the BRP client in the tool and a small native plugin at the application boundary. Keep shared Rust types, probes, command validation and deterministic execution independent of MCP and BRP. The server may also launch registered headless scenarios. Reuse `kernel-introspect` for registered fields, selection, logs and metrics, `kernel-test-support` for interaction, independent geometry, trace and wait contracts, and app adapters for domain state. Move reusable test-only types to a transport-free module if needed by opt-in builds. Do not import integration-test binaries into app code.

Inventory `kernel-input`, `kernel-introspect` and its derive macros, `camera-rig`, `world-geo`, `sim-core`, `voxel-svo`, `voxel-render`, `diagram-render`, `ui-shell`, `editor-tools` and app configuration and assets. Map each to an app provider or document why it has no runtime surface.

Treat the following as a coverage checklist. The names describe capabilities grouped behind a few typed tools. For each row inventory owned state, public actions, provider, read and write policies, channel, fidelity, units and a named acceptance test. Require every applicable operation to have an implementation and positive and negative evidence before declaring kernel coverage. Review omissions explicitly. A capability manifest cannot make an unimplemented requirement pass.

| Area | Inspect | Control through supported paths | Proof |
|---|---|---|---|
| App, ECS and schedule | World identity, hierarchy, components, resources, schema, relationships, change revisions, schedule phases and events | Launch, attach, detach, load/reset, create or remove fixture entities, edit registered fields via validated app commands | Round trip an editable field, reject stale generation and read-only edits |
| Input, selection and UI | Physical and logical positions, buttons, modifiers, focus, bindings, capture owner, hover, gate, selection and drag state | Move, press, release, click, wheel, drag, chords, text, focus, cancel, semantic actions | UI-covered click blocked, drag release and cancellation clear capture |
| Camera, world and geography | Matrices, floating origin, viewport, ray, all candidate hits, terrain samples, occlusion and transforms | Focus, pan, orbit, zoom, switch mode, gizmo manipulation and terrain edits | Project and pick across origin changes and DPRs, report nearest and occluded hits |
| Simulation and economy | Clock, seed and hash, commands, tasks, path, control modes, inventory, ledger, terrain edits and construction | Pause, step bounded ticks, resume, orders, placement and scenario commands | Worker harvest and invalid placement invariants, no changes during observational queries |
| Voxels, assets and rendering | SVO/DAG nodes, bounds, materials, instances, residency, LOD, culling, frame counters and GPU diagnostics where exposed | Select preset, stamp, carve, bake, change debug view and render settings | Inspect changed region and undo, verify rendering separately on a capable host |
| Editor, graph and application extensions | Inspector schema, graph nodes/edges, undo history, tactical tiles, path and turn state | Palette, transform, undo/redo, node selection and graph edits, move unit and end turn | Editor undo and each IT-5 app scenario exercise registered probes and commands |
| Diagnostics and replay | Bounded logs, metrics, errors, step outcomes, diffs, trace and artifacts | Record, stop, export, replay, cancel and run named checks | Reconstruct the first mismatch from a trace without polling every frame |

Use descriptive capability IDs and schema versions. Include explicit reasons for unsupported surfaces, such as no renderer in a headless process. Provide filtered and paginated snapshots plus revision-based diffs with size limits. Use stable aliases and generation-safe handles scoped to session, world and reset epoch. Invalidate old handles on reset. Never identify an entity by a recycled index alone. Large region dumps are explicit bounded artifact requests.

### Command and lifecycle contract

1. Discover protocol versions, capabilities and schemas. Reject incompatible major versions before any write. Read-only inspection is the default. Require an explicit control lease for mutation. Authorize and validate each typed operation in the app, including direct BRP requests. Use one controller per world. Distinguish attached apps from owned processes.
2. Submit one bounded sequence with action fidelity, expected revision, request ID, deadline and cancellation. The native handler queues it, returns a job ID and lets the normal schedule advance. Acknowledge queueing separately from application. Inject input before the relevant input systems and publish effects after the corresponding systems. Never block the Bevy main thread waiting for its own next tick.
3. Return per-step outcomes, timestamps, capture and ray diagnostics, command acceptance, before/after state and first divergence. Deduplicate repeated request IDs. Reject conflicting reuse. Bound ticks, frames, wall time and queue depth independently. Handle paused clocks, disconnects, version mismatch, stale references and partial execution explicitly.
4. On timeout, detach or lease loss, stop pending inputs, release held keys/buttons, restore owned overrides and remove temporary endpoints. Stop only processes the tool launched. Verify teardown after normal exit, cancellation and app crash.

### BRP implementation constraints

The [Bevy 0.18.1 source](https://docs.rs/bevy_remote/0.18.1/src/bevy_remote/lib.rs.html) registers stock handlers by default. Adding methods is additive and the empty plugin constructor is private. In the isolated evaluation, a fresh `RemoteMethods` resource containing only explicitly registered custom system IDs worked. Build and verify this registry after plugin registration and before opening transport. Fail closed on any later expansion. Keep discovery limited to permitted methods. Do not expose a generic method forwarding tool, arbitrary ECS mutation or arbitrary code execution.

Separate the public MCP contract from the internal `ctx_e2e/*` BRP methods. Keep a stable core of discovery, query, submit, status, cancel, snapshot and trace operations with versioned provider schemas. Standard BRP clients may speak the protocol, but clients relying on stock methods will need an adapter. Test the actual client matrix before claiming compatibility.

Use an explicit native debug/test feature plus runtime opt-in, authenticated local sessions and a process-owned loopback endpoint. Verify the actual bound address and port before publishing readiness. The [HTTP plugin source](https://docs.rs/bevy_remote/0.18.1/src/bevy_remote/http.rs.html) warrants a separate test of port discovery and lifecycle. If necessary use an owned transport around the BRP mailbox. Check default, release including accidental feature enablement, and WASM artifacts for absence of the test listener. Keep the listener off if any prerequisite fails. A dedicated non-BRP transport requires a documented decision if the BRP approach fails.

## IT-0 evaluation record

| Candidate | Evidence and decision |
|---|---|
| A, [community MCP server 0.19.0](https://docs.rs/crate/bevy_brp_mcp/0.19.0) | Reference for existing clients and tooling. Its manifest targets compatible Bevy 0.18.1. Generic reflection alone cannot supply our domain probes and execution contract. Source review found a fixed HTTP path and no credential header. The stock client cannot attach to our restricted endpoint. Its macro dependency could not be fetched for a runtime comparison. |
| B, custom Rust MCP over BRP | Selected and integrated. The live gate below covers typed app methods and serialized worker replay. |
| C, dedicated loopback or stdio | Contingency if the pinned BRP implementation cannot meet the lifecycle or isolation checks. It adds protocol ownership and loses direct BRP compatibility. An isolated stdio implementation completed the same worker proof. See the follow-up below. |

### Isolated checks

- Used a temporary crate outside the workspace with exact `bevy_app`, `bevy_ecs` and `bevy_remote` 0.18.1, remote default features off, `async-channel` 2 and the cached [Rust MCP SDK](https://github.com/modelcontextprotocol/rust-sdk) `rmcp` 0.14.0 with defaults, server and transport-io. This SDK version is a test point, not a production pin. The minimal SDK feature combination without defaults failed to compile in this experiment.
- Registered `ctx_e2e/discover`, copied its handler ID into a new registry, replaced the original before the first update and checked the exact method set. All 19 original methods returned method-not-found through `BrpSender`. The custom call succeeded. This tested the in-memory dispatcher only. HTTP, authentication, agent tool negotiation, watch streams and a live native GUI remain unverified.
- One local unoptimized sample per mode, 100 warmup updates then 10,000 measured updates per mode. Empty app 7.329 µs/update, restricted BRP idle 9.974 µs, one in-memory discovery request and response per update 13.851 µs. No transport latency or representative game budget can be inferred.
- In separate workspace copies, offline Cargo resolution retained Bevy 0.18.1 for BRP alone and BRP plus rmcp. Both changed unrelated locked versions during offline resolution. Review a minimal lockfile diff online before adoption. No dependency or runtime change was made to the working repository.
- In a temporary workspace copy, adapted `worker_harvest_proof` to compare direct clicks with projected coordinates and buttons passed through `ctx_e2e/click` and then injected by the same headless harness. Manually ran `RemoteLast` to avoid extra ticks. Initial, every step and final hashes matched (final `0xbcb7a7a5f1526fd4`). The direct trace passed JSON round-trip. This was an independent second run, with serialized replay and live scheduling still outstanding.

### Native gate follow-up, 2026-12-19

**Proceed with B for controlled native fixtures.** An isolated checkout exercised the actual 0.18.1 mailbox behind an owned Hyper HTTP/1 loopback listener. The integration uses a fresh method registry, ephemeral address, per-process credential and one expiring control lease. The workspace lockfile adds Bevy Remote with the existing HTTP stack, without unrelated version changes. The MCP SDK lives in a separate tools workspace. Its tested version is now 3.12 with default features disabled.

- The HTTP gate rejected an invalid bearer, all 19 stock methods including the five specified writes, wrong build, duplicate controller, conflicting retry and stale epoch. It verified query, queue, cancellation, release, lease expiry, teardown and restart. Default econ-rts and feature-enabled WASM dependency trees excluded the bridge. The feature-enabled release bridge had no listener symbols and the WASM bridge compiled empty.
- A separate controller launched the native worker fixture, observed both projected targets, sent a semantic batch, fetched JSON and replayed it in a fresh process. One local sample took 7.33 ms from submit to completed status and 2.07 ms median per HTTP call. This is diagnostic evidence only. A later real stdio client verified the complete MCP path twice including a duplicate submit. Replay compared actions, per-step diagnostics, command observations, acknowledgements and hashes, ending at `0xbcb7a7a5f1526fd4`. A controlled wrong step hash identified step 1.
- The process mounts the production ECS schedule with a manual clock and a mock window. Only RemoteLast runs while paused for inspection. This does not certify native GUI delivery, real-time scheduling, all app capabilities or parity with arbitrary stock BRP clients. The later comparison below includes a separate stdio run. The tooling gate is limited to this transport and fixture scope.

Reproduce with the [server checks](../../tools/context-test-mcp/README.md). Preserve independent browser and native GUI gates.

## Integrated verification on 2026-12-19

The supported deployment is an opt-in native debug fixture for each of the five apps. See the [version 1 command reference](../../tools/context-test-mcp/README.md) for request examples and the per-fixture catalog. The [real stdio client tests](../../tools/context-test-mcp/tests/stdio.rs) and [host checks](../../tools/context-test-native/tests/gate.rs) are executable evidence. The SDK exposes three tools. The app registers eight BRP methods. No agent arguments specify executables, network destinations or asset output paths.

| Capability | Checks and observed limits |
|---|---|
| Lifecycle and isolation | An external graph process survived two controller leases. Reset of attached state was rejected. Owned reset gave a new scope and rejected stale handles and revisions. The HTTP test exercised rejection, expiration and restart. A separate deterministic test expired the lease at button-down and observed release on the next update. Default native and feature-enabled WASM dependency trees excluded both bridge and Bevy Remote for every app. The optimized bridge contained no exported implementation symbols. |
| ECS and input | Read paged entity details, hierarchy, components, resources, Update systems and retained input message counts. The graph layout toggle round-tripped through the inspector. An FPS write and malformed input failed. Exercised press, move, release, click, drag, scroll, chord, text and focus with no remaining pressed keys or buttons. Valley step 2 exercises the UI input gate. Native fixtures cannot prove DOM focus, OS text input or paint. |
| Camera and world | The client unprojected a pixel, projected a point along the returned ray and checked agreement within 0.1 logical pixel. RTS picking reports sorted hit distances and occlusion for the initial two fixture bounds and sampled terrain. The valley Rust suite owns general terrain, overlap, zoom and DPR 1/2 checks. Tests use a mock window at DPR 1 for live BRP. |
| Simulation and economy | The client checked a frozen pause, four idle frames, one exact tick and resume through the app channel. It exercised stockpile start and cancel, grid, ledger, selection, autonomy and a crater. The harvest proof checks recycled generations, task progression, inventory and ledger. Valley covers invalid placement and possession. |
| Voxels and assets | The editor client filled a bounded region, checked a cell before and after undo and redo, extracted and stamped a blueprint, verified the material at its destination and dispatched spawn, bake, copy, paste and detach. Presets reload using an isolated in-memory copy of blueprint assets. SVO reads expose node records, cell materials and DAG compression totals. The client checked five view modes and LOD, orbit, shadow and reflection settings. GPU residency and culling counters require a renderer, absent here. WebGPU smoke is independent. |
| App workflows | The level editor also ran the production gizmo undo flow, palette, tools and camera modes. Graph tests checked node creation, deletion and selection and dispatched edge and layout commands. The RPG checked active unit and cursor movement and dispatched move, wall, crater and reset. The RPG has continuous movement and no end-turn command. SVO has no registered inspector, keymap, UI gate or metrics/log resources. |
| Diagnostics | One revision of snapshot diffs, latest-job traces, log and metrics probes where mounted, bounded predicates, cancel and failed-step diagnostics. The graph test deliberately exhausted a two-frame predicate. Generic traces record dispatch and snapshots. Only the worker proof compares a serialized recording in a fresh process. Browser G1 passed through MCP. Running without browser tools returned UNAVAILABLE and exit 3. |

The tests distinguish successful command dispatch from verified effects. Individual gameplay invariants stay in the Rust suites. The bridge exposes registered fields, query-specific component values and app commands. Unrestricted writes, arbitrary serialization of private ECS state and arbitrary filesystem I/O are outside the contract. Cancellation is cooperative at driver boundaries. A single synchronous app system can run past a deadline.

### Agent reproduction

A separate stdio session initialized the server, read all five live manifests and ran the following sequence. The local transcript and manifests are under `target/interaction-runs/agent-*/`. Reproduce the recording, wrong checkpoint and recovery with the ignored `native_worker` stdio test. It writes fresh `native-<scope>` directories with `manifest.json`, `trace.json`, `divergence.json` and `recovery.json`. Generated files are outside source control.

1. Launch the 1280 × 720 worker fixture. Inspect a checkpoint. Resolve worker and deposit at approximately (640.00, 335.83) and (712.66, 339.88). Both were first in their independent hit lists.
2. Submit the advertised three-step action list guarded by the checkpoint revision. Read status, economy and trace. The ledger and worker inventory each reached three timber. The worker returned to Idle.
3. Replay with an all-zero hash at zero-based step 1. The first divergence was step 1. Repeat without the override and recover the original hash. The focused Rust regression is `worker_harvest_end_to_end_trace_and_deterministic_replay`.

| Step | Tick | State hash | Command evidence |
|---|---:|---|---|
| 0 select | 2 | `0xbb0e49987b3080a9` | Empty |
| 1 order | 4 | `0x37e68541f728b087` | ContextualOrder issued for tick 2, faction 1, sequence 0, unit 0 generation 0, target 1 generation 2 |
| 2 wait | 42 | `0xbcb7a7a5f1526fd4` | Same single command |

The observer samples between CommandEnqueue and StepWorld because the queue can drain within one update. The regression compares the full stamped command and every recorded step. No replay expectation changes the source trace.

### Provider ownership and acceptance tests

| Runtime surface | Owner, policy and units | Executable checks |
|---|---|---|
| `kernel-input`, `ui-shell` | Read gate and capture state, send physical Bevy messages in logical pixels and domain commands through the app UI channels. Browser focus and CSS pixels belong to Playwright. | `native_apps`, `lost_lease_releases_drag_on_next_update`, `valley_pointer_suite_full_flow_a_dpr_2_0`, G1/R1/S1/W3 |
| `kernel-introspect` and derive | The macro generates field metadata at compile time. The runtime registry owns validation and edits. Queries page records and exclude raw reflection writes. | `native_apps`, `native_rejections` |
| `camera-rig`, `world-geo`, `sim-core` | Read camera matrices in render units and terrain relative to floating origin in meters. Sim commands use the original tick clock and stamped queue. | `native_clock`, `native_worker`, `headless_camera_projection_round_trip_at_dpr_1_and_2`, valley suites and the 39-stage bounds audit |
| `voxel-svo`, `voxel-render`, `diagram-render` | Read integer cells, node records, compression sizes, render settings and CPU diagram vertex counts. Change views through demo commands. Only browser runs exercise the GPU. | `native_domains`, `native_rejections`, S1 and G1 |
| `editor-tools`, app presets and assets | The fixture accepts bounded voxel selections, registered presets and existing blueprint IDs. Editor commands own change history. The in-memory asset store prevents extracted blueprints from writing into the checkout. | `native_domains`, `native_apps`, `native_rejections` |
| `kernel-test-support`, native host and MCP | Manual frames, generation-safe handles, trace and job identity. The kernel crates have no dependency on either transport. | `real_client`, `http_gate`, `attached_controller_does_not_own_process`, `native_worker`, `browser_client`, `unavailable_browser` |

The combined Windows WebGPU run passed 26 nodes with zero reused browser receipts. The first run rebuilt all five WASM apps. A subsequent run rebuilt two. The default headless path passed 11 nodes without Trunk. The runner passed 24 integration tests and two unit tests. These runs exclude optional L4 visual baselines and human approval.

### Follow-up comparison using the worker fixture

| Candidate | Steps 1–8 in the [IT-0 demonstration](./03-phased-implementation-and-verification-slices.md) | Cost and compatibility |
|---|---|---|
| A, community 0.19.0 | Launch of this ignored test target untested. The required session cannot be established, so steps 2–8 were not run through A. | Source declares 47 tool variants including two debug-only variants. Its `brp_execute` takes method, params and port. The client posts to `/jsonrpc` without a bearer header. A matching request returned HTTP 403 on the real fixture. The source became available on retry, but Cargo could not fetch `bevy_brp_mcp_macros`. No client runtime timing or project lockfile changes. |
| B, custom MCP over BRP | All eight passed. Five direct HTTP runs also exported and replayed the worker trace in a separate process. | Median submit-through-completed-status time 7.85 ms over five fresh launches. The bridge adds opt-in Bevy Remote and HTTP dependencies. Three public tools include offline and browser dispatch. |
| C, dedicated stdio | All eight passed in a temporary Rust test using the same worker fixture, actions and serialized replay. | Median synchronous run time 2.25 ms over five fresh launches. Four requests for discovery, query, run and trace, plus quit. No new dependencies. The parent owns both pipes. The prototype lacked external attachment, queued cancellation and MCP integration. |

Times exclude build, startup and replay. Both paths ended at `0xbcb7a7a5f1526fd4`. B was measured directly over loopback including polling. C returned the completed action in one exchange and used the earlier isolated fixture revision. These samples do not isolate protocol overhead. The manual clock runs no gameplay frames while idle. The earlier dispatcher microbench measures update cost separately. No equivalent A or C frame-cost benchmark was obtained.

The original scratch HTTP prototype once closed before flushing its release acknowledgement. The integrated listener gives the response a bounded opportunity to finish during shutdown. All five integrated repeats completed release and replay. Retain B for external attachment, lifecycle control and compatibility with the chosen BRP method contract. C remains a viable option for a future owned-process-only use case.
