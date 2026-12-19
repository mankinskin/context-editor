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

## Visual verification

Requires a hardware WebGPU adapter (software/SwiftShader hosts fail closed with `HARDWARE_GPU_REQUIRED` exit `3`; native and browser hosts require a hardware GPU with zero CPU fallback, while headless Rust tests require no GPU). From the `context-editor` repository root:

```bash
node apps/level-editor/e2e/probe-hardware.mjs
node apps/level-editor/e2e/verify-visual-baseline.mjs
```
