# Phase 0 — Inventory, Cleanup & Backlog Migration

> **Status: Completed**
>
> Part of [Plan 02 — Platform Evolution & Target Applications](../README.md).
>
> Completed actions:
> - Removed untracked Trunk `dist/` outputs (`dist/` already ignored in `.gitignore`).
> - Relocated `sandbox-app/` → `apps/level-editor/` (`package = "level-editor"`), updated `Cargo.toml`, `Trunk.toml`, `README.md`, `presets.rs`, and `e2e/verify-visual-baseline.mjs`.
> - Added `crates/experimental/README.md` cataloging reusable domain seeds vs. legacy rendering archaeology.
> - Migrated `e7da478e` and `c945101a` from `context-engine/.workflow-tools` into `context-editor/.workflow-tools` via `ticket move`.
> - Cancelled superseded planning tickets `e7da478e` and `e4ff45b1`.
> - Verified `cargo test --workspace` (400 passed), `cargo test -p ui-shell --features native-ui` (3 passed), and `cargo check --workspace --target wasm32-unknown-unknown`.

This phase establishes an accurate baseline of what is currently implemented in `context-editor`, identifies immediate repository hygiene and consolidation tasks, and classifies all existing tickets, specs, and transcript dossiers across `context-editor`, `context-engine`, and `meta-workspace`.

---

## Documents

| Document | Contents |
|---|---|
| [01-codebase-audit-and-cleanup.md](./01-codebase-audit-and-cleanup.md) | Crate-by-crate and app-by-app inventory of current implementation + immediate cleanup & structural changes |
| [02-tickets-specs-and-transcripts.md](./02-tickets-specs-and-transcripts.md) | Full classification of `.workflow-tools` tickets & specs (all 3 stores) and `../../transcripts/` dossiers, with continue / migrate / cancel recommendations |
