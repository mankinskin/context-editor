# 4.2 — Turn-Based Tactical RPG Track (`apps/turnbased-rpg`)

> Parent: [Plan 04 Index](./README.md) · [Kernel Track](../README.md)
> **Status: Paused Secondary Track**

---

## Current State

- Rebranded from `apps/strategy-rpg` to `apps/turnbased-rpg` during Plan 02 R0 (`379c0bf`), serving on `Trunk.toml` port `8093`.
- Retains its working M0 `24×24` tile-grid tactical prototype and continues to compile on both Native and `wasm32` as a secondary multi-app kernel smoke test.

## Future Options (Post-Plan 03)

- Either evolve `apps/turnbased-rpg` into a standalone tactical turn-based RPG sharing `.svob` blueprints, `ui-shell`, `kernel-input`, and `voxel-render` with `apps/econ-rts` and `apps/level-editor`, or retire it once `apps/econ-rts` and `apps/graph-editor` cover multi-app kernel validation.
