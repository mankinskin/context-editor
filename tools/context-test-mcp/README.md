# Interaction test server

Run from the repository root. The binary uses a separate Cargo workspace so its SDK and async dependencies stay outside app builds. It imports the xtask registry and the transport-free trace contract by path.

```sh
cargo build --locked --manifest-path tools/context-test-mcp/Cargo.toml
tools/context-test-mcp/target/debug/context-test-mcp list
tools/context-test-mcp/target/debug/context-test-mcp run econ-rts/worker-harvest
tools/context-test-mcp/target/debug/context-test-mcp run G1
cargo test --locked --manifest-path tools/context-test-mcp/Cargo.toml
```

Configure the built binary with no arguments as a stdio MCP server. Rebuild when relocating the checkout or changing the registry. Call `discover` with an empty object, then `test_run` with e.g. `{"version":1,"id":"worker_harvest"}`. Use MCP request cancellation to interrupt a run. Runs have a ten-minute deadline. The server opens no network listener. Browser checks use xtask's own Playwright lifecycle and hardware requirements.

Each run writes under `target/interaction-runs/<run>/`. The response contains the selected node reports and xtask exit code, including unavailable (3). The worker proof also returns a versioned trace. Other scenarios advertise no trace support. Native attachment remains unavailable until the transport gate passes.

The stdio integration test launches a real process, negotiates the protocol, checks tool discovery and invalid calls, runs the worker proof, checks trace shape and cancels a second request. On 2026-12-19 the CLI also executed all three IT-5 scenarios and G1. The worker hash matched direct Rust execution at `0xbcb7a7a5f1526fd4`.
