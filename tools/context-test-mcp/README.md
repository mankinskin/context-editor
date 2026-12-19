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
