# Phase 1A.5 — Schema-Driven Introspection, `kernel-input` Keymaps & In-Game UI Scenes

> Parent: [Phase 1 Index](../README.md) · [Plan 02 Index](../../README.md) · [Verification Strategy](../../VERIFICATION-STRATEGY.md)
>
> **Status: Next Stage** (follows completed Phase 1A `4a30b5f`; prerequisite for [Phase 2 Tasks 2.4–2.8](../../02-level-asset-editor-debugger/03-execution-tasks-and-blueprint-spec.md))

---

## Why This Stage Exists

Live review of the Phase 1A workbench uncovered four structural issues that must be solved systematically at the type/architecture level before building interactive gizmos, selection, and in-game HUDs:

1. **Duplicate controls across panels** — manual per-field UI wiring allowed the same settings to appear in both the Left (`Scene & Debug`) and Right (`Inspector`) panels and risked drifting out of sync when structs change.
2. **Input hijacking & drag leaks** — Left-clicking the viewport grabbed camera pointer-lock instead of interacting with gizmos/selection/tools, and hover-only UI gating (`pointer_over_ui`) did not preserve drag ownership across panel boundaries.
3. **Keybinding collisions** — hardcoded `KeyCode` checks across crates caused `KeyE` to both toggle Edit mode and fly up in Free-Fly mode, with no compile-time check preventing future collisions.
4. **Missing tooltips & workbench-only UI framing** — buttons and parameters lacked mandatory descriptions/shortcuts, and UI scenes need to work directly as **final in-game UIs** (`HudOverlayLayout`) as well as toggleable debug workbenches (`DockLayout`).

---

## Task Index & Execution Order

| Order | Task | File | Primary Crates | Compile-Time Guarantee |
|---|---|---|---|---|
| 1 | **Task 1A.5.1** | [01-task-1a5-1-inspectable-and-ui-scenes.md](./01-task-1a5-1-inspectable-and-ui-scenes.md) | `crates/kernel-introspect-derive`, `crates/kernel-introspect`, `crates/voxel-render`, `crates/editor-tools` | Exhaustive `#[derive(Inspectable)]`, mandatory `///` doc tooltips, `#[inspect(with = "...")]` foreign adapters, `const UiSceneSpec::validate()` (zero runtime lease panics) |
| 2 | **Task 1A.5.2** | [02-task-1a5-2-kernel-input-and-keymaps.md](./02-task-1a5-2-kernel-input-and-keymaps.md) | New `crates/kernel-input`, `crates/editor-tools`, `apps/level-editor/index.html` | `const`-comparable `Key`/`MouseBtn` + `const fn validate_profile`, open `CaptureTargetId` + `const CaptureChain`, composable `AppAction` + `KernelInputCorePlugin`, focus-loss flush, Web DOM drag/keyboard bridge, `FixedUpdate` latching |
| 3 | **Task 1A.5.3** | [03-task-1a5-3-tooltips-and-in-game-hud.md](./03-task-1a5-3-tooltips-and-in-game-hud.md) | `crates/ui-shell` | Unified `kernel-introspect` schema types, cross-platform `HoverHint` + HTML `title`, `DockLayout` Hint Bar, `ActionButton`, standalone `FieldControl`, and click-through `HudOverlayLayout` in-game UI shell |
| 4 | **Task 1A.5.4** | [04-task-1a5-4-level-editor-workbench-and-play-hud.md](./04-task-1a5-4-level-editor-workbench-and-play-hud.md) | `apps/level-editor` | Compile-time validated `LEVEL_EDITOR_EDIT_SCENE` (`DockLayout`) + `LEVEL_EDITOR_PLAY_SCENE` (`HudOverlayLayout`), zero duplicate controls (including single `render_scale`), live keymap hints |

---

## Dependency Graph & Cross-Crate Architecture

```text
crates/kernel-input          (strictly standalone — zero UI/introspect deps)
   ▲                 ▲
   │                 └─────────────────────────┐
   │                                           │
crates/kernel-introspect-derive ──► crates/kernel-introspect
                                               ▲
                    ┌──────────────────────────┼──────────────────────┐
                    │                          │                      │
          crates/voxel-render        crates/editor-tools      crates/ui-shell
                    │                 (uses kernel-input)     (uses kernel-input
                    │                          │               & kernel-introspect)
                    └──────────────────────────┼──────────────────────┘
                                               ▼
                                      apps/level-editor
                           (and future apps/graph-editor, apps/strategy-rpg)
```

### Shared Architectural Pattern: `const` Compile-Time Verification
Both new kernel subsystems enforce invariants using the same zero-runtime-cost Rust pattern:
- **`crates/kernel-input`:** `const _: () = PROFILE.validate();` prevents accidental key/modifier collisions across layered bindings; intentional overrides require explicit `override_lower: true`.
- **`crates/kernel-introspect`:** `const _: () = SCENE.validate();` prevents accidental duplicate UI controls across scene slots; intentional duplicates require explicit `UiSlotSpec::duplicate_fields(...)`.

---

## Exit Gate (Before Phase 2 Tasks 2.4–2.8)

- **L1:** `cargo test --workspace`, `cargo test -p ui-shell --features native-ui`, and `cargo check --workspace --target wasm32-unknown-unknown` all pass with zero warnings.
- **L3 (Agent Browser Test):** Zero console/WebGPU errors; zero duplicated settings between Left & Right panels; Hint Bar updates on every hover with active shortcut badges; `Tab` switches smoothly between `EDIT` (`DockLayout`) and `PLAY` (`HudOverlayLayout`); `RMB` rotates camera without browser context menu; `LMB` does not hijack camera in `EDIT` mode.
- **L4 (Human Sign-off):** Confirm workbench clarity, in-game `PLAY` HUD feel, tooltip usefulness, and `EDIT` vs `PLAY` camera/input ergonomics.

---

*Back to [Phase 1 Index](../README.md) · [Phase 1A.5 Summary](../06-phase-1a5-schema-introspection-and-keymaps.md) · [Plan 02 Index](../../README.md)*
