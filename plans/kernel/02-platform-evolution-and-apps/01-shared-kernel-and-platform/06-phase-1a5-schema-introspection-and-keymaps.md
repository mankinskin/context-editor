# 1.6 — Phase 1A.5: Schema-Driven Introspection, `kernel-input` Keymaps & In-Game UI Scenes

> Parent: [Phase 1 Index](./README.md) · [Plan 02 Index](../README.md) · [Verification Strategy](../VERIFICATION-STRATEGY.md)
>
> **Status: Next Stage** (follows completed Phase 1A `4a30b5f`; prerequisite for [Phase 2 Tasks 2.4–2.8](../02-level-asset-editor-debugger/03-execution-tasks-and-blueprint-spec.md))
>
> **Detailed Plan Folder:** [phase-1a5/README.md](./phase-1a5/README.md)

This stage resolves four structural issues uncovered during the Phase 1A live workbench review (duplicated controls across panels, viewport pointer-lock hijacking & drag leaks, `KeyE` binding collision, and missing cross-platform tooltips / in-game UI scene framing) using compile-time verified Rust primitives.

## Deep Task Specifications

| Task | Specification | Primary Crates | Key Invariants |
|---|---|---|---|
| **1A.5.1** | [01-task-1a5-1-inspectable-and-ui-scenes.md](./phase-1a5/01-task-1a5-1-inspectable-and-ui-scenes.md) | `crates/kernel-introspect-derive`, `crates/kernel-introspect`, `crates/voxel-render`, `crates/editor-tools` | Exhaustive `#[derive(Inspectable)]` & `#[derive(InspectEnum)]`, mandatory `///` doc-comment tooltips (`compile_error!`), `#[inspect(with = "...")]` foreign adapters, `const UiSceneSpec::validate()` (zero runtime lease panics), flattened `CameraRigSettings` + single `render_scale` |
| **1A.5.2** | [02-task-1a5-2-kernel-input-and-keymaps.md](./phase-1a5/02-task-1a5-2-kernel-input-and-keymaps.md) | New `crates/kernel-input`, `crates/editor-tools`, `apps/level-editor/index.html` | Strictly standalone `kernel-input`, `const`-comparable `Key`/`MouseBtn` + `const fn validate_profile`, open `CaptureTargetId` + `const CaptureChain`, composable `AppAction` + `KernelInputCorePlugin`, focus-loss flush, Web DOM drag/keyboard bridge, `FixedUpdate` latching |
| **1A.5.3** | [03-task-1a5-3-tooltips-and-in-game-hud.md](./phase-1a5/03-task-1a5-3-tooltips-and-in-game-hud.md) | `crates/ui-shell` | Unified `kernel-introspect` schema types (no `Property*` duplication), cross-platform `HoverHint` + HTML `title`, `DockLayout` slim `HintBar`, `ActionButton`, standalone `FieldControl`, and click-through `HudOverlayLayout` in-game UI shell |
| **1A.5.4** | [04-task-1a5-4-level-editor-workbench-and-play-hud.md](./phase-1a5/04-task-1a5-4-level-editor-workbench-and-play-hud.md) | `apps/level-editor` | Compile-time validated `LEVEL_EDITOR_EDIT_SCENE` (`DockLayout`) + `LEVEL_EDITOR_PLAY_SCENE` (`HudOverlayLayout`), deduplicated Left (`Scene & World`) vs. Right (exhaustive `PropertyGrid`), `Tab` mode switch, and L1/L3/L4 sign-off |

---

*Back to [Phase 1A.5 Detailed Index](./phase-1a5/README.md) · [Phase 1 Index](./README.md) · [Phase 2 Execution Tasks](../02-level-asset-editor-debugger/03-execution-tasks-and-blueprint-spec.md)*
