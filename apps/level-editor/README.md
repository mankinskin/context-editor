# Context Editor — Level & Asset Editor (`apps/level-editor`)

This application hosts the modular `context-editor` platform (`ui-shell`, `voxel-svo`, `voxel-render`, `editor-tools`) in a native desktop window or WebGPU browser tab. Evolved from `sandbox-app`, it serves as the primary level/asset authoring workbench and graphics debugger.

## Overview

- Renders a 3D SVO/Block-DAG voxel world via `voxel-render` with Rapier chunk physics (`voxel-svo`)
- Hosts the Dioxus 2D HUD via `ui-shell` (Blitz + Vello CPU on Native; DOM on `wasm32`)
- Registers voxel world presets, brush/SDF editing, Undo/Redo, `.svo` I/O, and graphics debugger heatmaps via `editor-tools`
- Serves as the visual-regression validation target (`e2e/verify-visual-baseline.mjs`)

## Run natively (Linux / WSL2)

From the `context-editor` repository root:

```bash
cargo run -p level-editor
```

On Ubuntu, install the window-system dependencies if needed:

```bash
sudo apt-get update
sudo apt-get install -y libwayland-dev libxkbcommon-dev libxkbcommon-x11-0
```

## Run in the browser

From `apps/level-editor/`:

```bash
trunk serve
```

## Build (WASM)

```bash
trunk build --release
```

## Validate workspace

From the `context-editor` repository root:

```bash
cargo test --workspace
cargo test -p ui-shell --features native-ui
cargo check --workspace --target wasm32-unknown-unknown
```

## Visual & Browser E2E Verification

Browser verification requires a hardware WebGPU adapter (software/SwiftShader hosts fail closed with `HARDWARE_GPU_REQUIRED` exit `3`; native and browser hosts require a hardware GPU with zero CPU fallback, while headless Rust tests require no GPU).

On **WSL2**, `cargo xtask test --browser` defaults (`--browser-backend auto`) to the Windows-native Playwright backend (`wsl-win-runner.mjs`, zero Linux Playwright/`xvfb-run` required). Provision the isolated Windows Playwright directory (`%LOCALAPPDATA%\context-editor\playwright-e2e`) and cached Windows Chromium once before running browser tests:

```bash
# WSL2 one-time Windows Playwright setup & check (never auto-installed mid-test)
node apps/level-editor/e2e/setup-win-playwright.mjs --check
node apps/level-editor/e2e/setup-win-playwright.mjs

# WSL2 Windows-native probe & orchestrated xtask browser runs
node apps/level-editor/e2e/wsl-win-runner.mjs --mode probe --script apps/level-editor/e2e/probe-hardware.mjs
cargo xtask test --filter L1,L2,L3
cargo xtask test --filter L4
```

On **native desktop hosts** (`--browser-backend local`) or direct standalone leaf invocations from the `context-editor` repository root:

```bash
node apps/level-editor/e2e/probe-hardware.mjs
node apps/level-editor/e2e/verify-behavioral.mjs
node apps/level-editor/e2e/verify-visual-baseline.mjs
```

Diagnostics: exit `3` indicates missing/mismatched Windows tooling (`WIN_TOOLING_REQUIRED`), unreachable WSL2 loopback (`LOOPBACK_UNREACHABLE`), or unavailable/software WebGPU (`HARDWARE_GPU_REQUIRED`); exit `4` indicates a stale/mismatched build fingerprint (`STALE_FINGERPRINT`); exit `5` indicates a watchdog timeout.
