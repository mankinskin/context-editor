# Interaction test server

Run from the repository root. The binary uses a separate Cargo workspace so its SDK and async dependencies stay outside app builds. It imports the xtask registry and the transport-free trace contract by path.

```sh
cargo build --locked --manifest-path tools/context-test-mcp/Cargo.toml
tools/context-test-mcp/target/debug/context-test-mcp list
tools/context-test-mcp/target/debug/context-test-mcp run econ-rts/worker-harvest
tools/context-test-mcp/target/debug/context-test-mcp run G1
cargo test --locked --manifest-path tools/context-test-mcp/Cargo.toml
```

Configure the built binary with no arguments as a stdio MCP server. Rebuild when relocating the checkout or changing the registry. Call `discover` with an empty object, then `test_run` with e.g. `{"version":1,"id":"worker_harvest"}`. Use MCP request cancellation to interrupt a run. Runs have a ten-minute deadline. The stdio server opens no network listener. Browser checks use xtask's own Playwright lifecycle and hardware requirements.

Each run writes under `target/interaction-runs/<run>/`. The response contains the selected node reports and xtask exit code, including unavailable (3). The worker proof also returns a versioned trace. Other scenarios advertise no trace support.

The stdio integration test launches a real process, negotiates the protocol, checks tool discovery and invalid calls, runs the worker proof, checks trace shape and cancels a second request. On 2026-12-19 the CLI also executed all three IT-5 scenarios and G1. The worker hash matched direct Rust execution at `0xbcb7a7a5f1526fd4`.

## Native worker fixture

Use the `native_session` tool with version 1. Start with `{"version":1,"action":"launch"}`. Launch builds the opt-in debug test executable and verifies its fingerprint. Inspect with `query` set to `snapshot`, `worker_1` or `deposit_1`. Submit the advertised actions with `{"version":1,"action":"submit","job":"example"}`. Use the same job for status, trace, cancellation or replay. Replay checks the recorded steps in a fresh Rust process. Stop releases the session. A one-shot fixture accepts one successful harvest. Launch again for a new world.

An external controller may provide `CTX_BRP_ADDR` and `CTX_BRP_KEY` to the server for `attach`. Only IPv4 loopback and the matching fixture build are accepted. Never include a key in agent tool arguments. Read-only inspection precedes lease acquisition. Submission starts a 30-second control lease. The fixture has a 90-second overall watchdog. Its manual clock stays frozen while the controller inspects state.

```sh
cargo test --locked -p context-test-native --features e2e-brp
cargo test --locked --manifest-path tools/context-test-mcp/Cargo.toml --test stdio -- --ignored
```

## Controlling a native fixture

The three MCP tools are `discover`, `native_session` and `test_run`. The client sends one JSON object per call. Get fixture names from `discover.native_fixtures`. Use the version, viewport, supported queries, controls, domain commands and limits from the launch response. Unsupported capabilities have reasons in `capabilities.unavailable`. The test process runs Bevy with manual time and a mock window. The desktop compositor and DOM run outside this process.

Example sequence of arguments for `native_session`, one call per line.

```jsonl
{"version":1,"action":"launch","fixture":"graph-editor/sample-graph"}
{"version":1,"action":"inspect","query":"checkpoint"}
{"version":1,"action":"submit","job":"select","actions":[{"op":"domain","command":{"select":1}},{"op":"assert","field":"selected","equals":1}]}
{"version":1,"action":"status","job":"select"}
{"version":1,"action":"trace","job":"select"}
{"version":1,"action":"stop"}
```

Wait for a terminal status before requesting the trace. A queued reply confirms admission only. Supply the checkpoint's `revision` on submit to guard against intervening jobs. Query `{"kind":"diff","since":"<revision>"}` for changed snapshot fields. The host retains the latest job and previous snapshot. Export results before another submit. Earlier job IDs cannot run again during the lease. A failed batch can have applied earlier steps. Inspect its trace or reset the owned process. Attached sessions leave process lifetime to their owner. Reattach after release to obtain the new epoch.

| Query | Parameters and result |
|---|---|
| `entities`, `entity`, `resources` | Use `{"kind":"entities","name":"Camera","limit":8}` and pass a returned handle as `entity` for hierarchy, components and transforms. Use zero-based `offset` and `limit` up to 64. |
| `schedules`, `events` | List phases or supply `phase` such as `Update` for systems. Events reports retained input message counts. The currently running schedule can be absent while Bevy executes it. |
| `inspector`, `bindings`, `input`, `metrics`, `logs` | Filter fields by `section`, read the active profile and inspect input state, frame metrics or recent logs where registered. |
| `camera`, `project`, `ray` | Supply `world` as three render-space numbers for projection or `logical_px` as two numbers for a ray. |
| `snapshot`, `checkpoint`, `diff` | Read application state, obtain a session-scoped revision or compare the previous job boundary. Revisions track jobs, including failures. |

The `actions` array supports up to 64 operations. Each action has an `op`. Input coordinates are logical pixels and buttons are `Left`, `Right` or `Middle`.

- `move` uses `at`. Add `button` for `click` or `press`. Pair a press with `release` using the same button in the same batch. `drag` takes `from`, `to`, `button` and 1–64 `steps`. `wheel` takes `at` and `delta`.
- `key` takes a letter, Space, Enter, Escape or Delete as `key` and optional `ctrl` and `shift`. `text` takes up to 256 bytes of `text`. `focus` takes boolean `focused`. These inject Bevy messages.
- `frame` takes 1–64 updates as `count`. `assert` checks a snapshot `field` against `equals`. `wait_until` adds `max_frames` from 1 to 64. Batches check a 512-frame and ten-second budget cooperatively. A single app update can exceed the deadline. The worker proof separately bounds its harvest wait to 40 frames and ticks.
- `edit` takes the inspector's `section`, `field` and typed `value`. `domain` takes an advertised `command`. Completion means the driver dispatched the input and advanced the schedule. Assert the resulting state for proof of effect.

| Fixture | Additional probes and example commands |
|---|---|
| `econ-rts/worker-harvest` | `worker_1`, `deposit_1`, `economy`, `placement`, `{"kind":"pick","logical_px":[640,360]}`. The pick oracle covers the two initial alias bounds plus sampled terrain and water. Use `pause`, `step`, `resume`, `stockpile` and `cancel_placement`. Reset before running the scripted harvest. |
| `graph-editor/sample-graph` | `graph` returns positions, labels and edges. Try `add_node`, `{"select":1}`, `focus` and `delete_selected`. |
| `level-editor/dynamic-entities` | `assets` and `{"voxel":[3,60,3]}`. Select `{"region":[[3,60,3],[4,61,4]]}`, then `fill`, `undo`, `redo`, `extract` and `{"stamp":"<id>"}`. Writes use memory. The scripted gizmo flow requires a fresh fixture. |
| `turnbased-rpg/battlefield` | Snapshot contains units, tiles, paths and cursor. Try `cycle`, `{"cursor":[1,0]}`, `move` and `wall`. |
| `svo-demo/showcase` | `{"kind":"nodes","offset":0}` and `{"voxel":[1,1,1]}`. Try `normals`, `depth`, `{"lod":false}` or `{"orbit":true}`. |

For a controlled mismatch on an existing scripted harvest job send `{"version":1,"action":"replay","job":"example","checkpoint":{"step":1,"hash":"0x0000000000000000"}}`. Expect `diverged`. Omit the checkpoint to replay the unchanged recording. Only scripted harvest traces support deterministic process replay. Other traces are diagnostic snapshots.

Run the full client suite including native attachment and the hardware browser check with the following command.

```sh
cargo test --locked --manifest-path tools/context-test-mcp/Cargo.toml -- --include-ignored --test-threads=1
```
