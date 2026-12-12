# 1.1 — Unified UI Shell & Functional Design System

> Parent: [Phase 1 Index](./README.md) · [Plan 02 Index](../README.md) · Execution Split: [Phase 1A Tasks](./04-phase-1a-task-breakdown.md) | [Phase 1B Deferred](./05-phase-1b-deferred-scope.md)

---

## Goal

Evolve `crates/ui-shell` from a minimal Dioxus-over-Bevy host (`GlassPanel`, `TreeSection`) into **one powerful, functional, high-information-density UI system** shared across the Level Editor, Context Graph Viewer, and Strategy RPG Game — working identically on **Native** (Blitz + Vello CPU) and **Web** (`wasm32` DOM).

## Design Direction

- **Functional look & feel:** Crisp typography, compact spacing, clear visual hierarchy, dark/light/high-contrast theme tokens synchronized with `ThemePalette`. Visual polish serves readability and operator speed, not decorative bloat.
- **Zero-leak input routing:** `UiInputState` (`pointer_over_ui`, `keyboard_captured`) guarantees that dragging a slider, typing in a query box, or clicking a unit card never triggers 3D camera movement or world clicks.
- **Declarative, typed ECS bridge:** Keep the lock-free `UiCommands<C>` / `UiState<S>` pattern, adding batched/throttled snapshot publishing so high-frequency simulation data (FPS, unit counts, economy flows) never stalls the UI thread.

## Reusable Component Library (`crates/ui-shell/src/components/`)

1. **Workspace, In-Game HUD & Layout Primitives**
   - `DockLayout` / collapsible sidebars (left hierarchy, right inspector, bottom timeline/console, top toolbar, bottom Hint Bar) with resizable splitters for editor and live-debugger workbenches.
   - `HudOverlayLayout` — full-viewport click-through (`pointer-events: none`) in-game UI scene shell with safe-area corner/edge anchors (`top_*`, `bottom_*` hotbars/unit cards, `center` reticle, and `modal` layer for pause/settings/inventory) so UI scenes work directly as final in-game UIs as well as toggleable debug workbenches.
   - Floating/pinned `ToolWindow` panels with collapse, opacity, and position persistence.
   - `TabBar` and `SplitPane` for multi-view workflows (e.g., split-screen graphics debugger or side-by-side graph diff).
2. **Data & Parameter Controls (Compile-Time Single-Owner by Construction)**
   - `PropertyGrid` / `InspectorRow` + standalone `FieldControl` (numeric drag-scrubbers, bounded sliders, color swatches, enum dropdowns, bitflag toggles, read-only badges) governed by compile-time `const UiSceneSpec::validate()` and move-only `FieldToken<T, F>` handles so duplicate controls in a UI scene fail to compile unless explicitly exempted (`duplicate_fields` / `allow_duplicate`).
   - `VirtualTree` / `TreeSection` for large hierarchies (scene graphs, thousands of DAG vertices, faction unit rosters).
   - `DataTable` with sort/filter (economy ledgers, entity lists, profiling timings).
3. **Command & Timeline Controls**
   - `CommandPalette` (Ctrl+K / `/` fuzzy command runner) for editor tools, strict graph commands, and debug actions.
   - `TimelineScrubber` (play/pause, step forward/back, speed multiplier, event markers, keyframe jump) — shared between Context Graph log replay, Strategy RPG battle replay, and perf trace inspection.
   - `LogConsole` (filterable structured tracing stream with level/target badges and click-to-focus entity/node).
4. **3D-Anchored Overlays**
   - `ProjectedOverlayLayer`: efficient batch projection of 3D world positions to 2D screen coordinates for crisp Dioxus labels, unit health/resource bars, DAG node badges, and gizmo readouts.

## Verification

- `cargo test -p ui-shell --features native-ui` (headless Blitz/Vello render + hit-testing tests for every new widget).
- `cargo check -p ui-shell --target wasm32-unknown-unknown`.
- All 3 apps reuse `ui-shell` components without app-local CSS hacks diverging between Native and Web.
