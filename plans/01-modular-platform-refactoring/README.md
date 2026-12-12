# Architecture Refactoring & Evolution Plan

> **Status: Completed & Closed**
>
> Phases 1–3, Phase 4 core (direct `rgba16float` storage texture, parametric 3D octree DDA, incremental dirty-range uploads, Block-DAG popcount compression, 4 SDF meshlet types, cone-widened secondary rays, split-screen debug views), Phase 5 vertical slices for all 4 apps (`sandbox-app`, `apps/svo-demo`, `apps/graph-editor`, `apps/strategy-rpg`), and Phase 6 verification gates are complete and verified on Native + Web (`wasm32`).
>
> Deferred to future dedicated plans when needed: dense `4³`/`8³` leaf bricks + frustum-culled streaming `BrickPool`, 1/4-res coarse beam pre-pass, headless `wgpu` compute readback tests, and per-app gameplay/feature specifications (e.g., `strategy-rpg` pixel-art render pipeline & combat/RPG systems).

This folder contains the step-by-step plan to transform `context-editor` from a monolithic, single-sandbox prototype into a clean, modular **2D UI + 3D World** platform capable of hosting multiple independent applications and games:

1. **Level Editor & Graphics Debugger**
2. **Graphics Demo** (compressed SVOs, ray tracing, SDF meshlets, LOD)
3. **3D Strategy RPG** (low-fidelity pixel-art style, mutable terrain world data)
4. **3D Graph Editor**

---

## Plan Index

| Phase | Document | Focus |
|---|---|---|
| **Phase 1** | [01-cleanup-and-dead-code.md](./01-cleanup-and-dead-code.md) | Remove legacy splat/tiled-rasteriser archaeology, dead stubs, and stale re-exports |
| **Phase 2** | [02-modular-workspace-split.md](./02-modular-workspace-split.md) | Split the 29-plugin `context-editor-kernel` monolith into focused, composable crates |
| **Phase 3** | [03-ui-shell-and-app-host.md](./03-ui-shell-and-app-host.md) | Replace `SandboxWorld` singletons & hardcoded `GlassScaffold` with a flexible 2D-over-3D app shell |
| **Phase 4** | [04-svo-renderer-overhaul.md](./04-svo-renderer-overhaul.md) | Overhaul SVO storage, incremental GPU uploads, parametric DDA traversal, and SDF meshlets/LOD |
| **Phase 5** | [05-target-applications.md](./05-target-applications.md) | Blueprints for how each of the 4 target applications composes the modular crates |
| **Cross-Cutting** | [06-verification-and-testing.md](./06-verification-and-testing.md) | Automated testing layers, WGSL/GPU readback tests, benchmarks, and human verification checkpoints |

---

## Target Workspace Architecture

```text
context-editor/
├── Cargo.toml                  # Workspace root
├── crates/
│   ├── ui-shell/               # Dioxus 0.7 + Native Blitz/Vello CPU + Web DOM + typed UI↔ECS bridge
│   ├── voxel-svo/              # Compressed SVO / brickmap data model, dirty pages, Rapier collider bridge, world gen
│   ├── voxel-render/           # GPU buffers, parametric DDA ray marcher, SDF meshlets, LOD, depth bridge
│   ├── editor-tools/           # Opt-in voxel brush/SDF cutting, wireframe overlay, graphics debugger UI
│   └── experimental/           # Parked ECS prototypes (combat, inventory, skill, context_graph, doc/code/ticket, multiplayer)
└── apps/
    ├── level-editor/           # Evolved from sandbox-app: Level Editor & Graphics Debugger
    ├── svo-demo/               # Compressed SVO + SDF Meshlets + LOD showcase
    ├── strategy-rpg/           # 3D low-fi pixel-art strategy RPG with mutable terrain
    └── graph-editor/           # 3D force-directed / hierarchical graph editor
```

### Crate Dependency Direction (Strict Acyclic DAG)

```text
apps/*
  ├── ui-shell           (zero voxel / game / editor dependencies)
  ├── voxel-render       ──▶ voxel-svo
  ├── editor-tools       ──▶ ui-shell, voxel-svo, voxel-render
  └── experimental/*     ──▶ (opt-in only; never pulled in by default)
```

---

## Recommended Execution Order

1. **Phase 1 (Cleanup)** — Small, low-risk PRs that delete dead code while keeping `cargo test` and `sandbox-app` green.
2. **Phase 3 (UI Shell Decoupling)** *or* **Phase 2 (Workspace Split)** — Extracting `ui-shell` first immediately gives every future app a clean 2D+3D host without touching the SVO internals.
3. **Phase 4 (SVO Renderer Overhaul)** — Once `voxel-svo` and `voxel-render` are isolated crates with benchmarks (`cpu_prepare`) and visual baseline tests, you can iterate rapidly on compression, DDA traversal, and SDF meshlets without breaking UI or unrelated apps.
4. **Phase 5 (Apps)** — Build the **Level Editor & Graphics Debugger** first (evolved from `sandbox-app`), because its inspection tools directly accelerate the Graphics Demo, Strategy RPG, and 3D Graph Editor.

---

## Global Verification Gates

Every phase must keep these checks passing before moving on:

- `cargo test --workspace` (all unit & integration tests)
- `cargo test -p ui-shell --features native-ui` (headless Blitz/Vello native UI rendering & input routing)
- `cargo check --workspace --target wasm32-unknown-unknown` (WASM compatibility preserved)
- `cargo run -p <app>` (native window launches, 3D scene renders, 2D UI captures mouse/keyboard cleanly)
- Visual baseline check via `sandbox-app/e2e/verify-visual-baseline.mjs` (updated intentionally when renderer output improves in Phase 4)
