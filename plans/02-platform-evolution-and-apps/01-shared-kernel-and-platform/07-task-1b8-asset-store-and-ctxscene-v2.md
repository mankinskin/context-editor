# Task 1B.8 — Shared Asset Store, `.svob` `AssetLoader` & Reference-Based `.ctxscene` v2

> Parent: [Phase 1B Deferred Scope](./05-phase-1b-deferred-scope.md) · [Phase 1 Index](./README.md) · [Plan 02 Index](../README.md)
>
> **Status:** Planned (recommended before Phase 4 `apps/strategy-rpg` M1 so all units, props, weapons, and levels use persistent file-backed assets from day one).

---

## Goal & Motivation

In Phase 2 Task `2.8`, `SceneManifest` (`.ctxscene` v1) embedded full `AssetBlueprint` (`.svob`) payloads inside every saved scene so single-file browser upload/download worked without an asset store, and all built-in presets/blueprints/units across `apps/level-editor` and `apps/strategy-rpg` remained procedurally generated in Rust at startup.

Task `1B.8` upgrades persistence to a **two-format, zero-duplication, file-backed pipeline**:
- **`.svob` (`AssetBlueprint`)** — the single reusable voxel asset format (popcount-packed Block-DAG `CompressedSvo`, anchor, tags, palette, sockets).
- **`.ctxscene` (`SceneManifest` v2)** — references external `.svob` assets by URI instead of embedding duplicate binary payloads, and requires all referenced `.svob` assets to be loadable.
- **Standalone `.svo` retired** as a user-facing format (`SVO1` remains strictly an internal terrain payload encoding inside `SceneManifest`, or can optionally migrate to `CompressedSvo`).
- **Workspace `assets/` directory** becomes the single source of truth for shipped blueprints and scenes across `apps/level-editor` and `apps/strategy-rpg` on both Native and Web (`wasm32`).

---

## Target Architecture & Format Contract

### 1. `SceneManifest` v2 (`crates/voxel-svo/src/svo/scene_manifest.rs`)

- Bump `SCENE_MANIFEST_VERSION` from `1` → `2` (magic `b"CTXS"`).
- Replace embedded `blueprints: Vec<AssetBlueprint>` with `asset_refs: Vec<SceneAssetRef>`:
  ```rust
  #[derive(Clone, Debug, PartialEq, Eq)]
  pub struct SceneAssetRef {
      /// Local identifier referenced by `SceneVolumeInstance::asset_id`.
      pub asset_id: String,
      /// Canonical asset URI relative to the asset root, e.g. `"blueprints/gothic_watchtower.svob"`.
      pub uri: String,
      /// Optional content hash (`[u8; 32]`, all-zero if unset) for integrity & cache invalidation.
      pub content_hash: [u8; 32],
  }
  ```
- `SceneVolumeInstance::asset_id` continues to reference `SceneAssetRef::asset_id` (no instance placement schema churn).
- Track asset provenance (`source_uri: Option<String>` on `VoxelVolumeAsset` or an `AssetUriRegistry` resource) so `capture_scene_manifest` writes canonical `.svob` URIs instead of synthetic `"scene-asset-N"` IDs.
- **Copy-on-Write (CoW) dirty assets on Save:**
  - If a scene contains a `VoxelVolumeInstance` whose `VoxelVolumeAsset` was forked via CoW and has no saved `.svob` URI yet, saving the scene must either auto-save the forked variant to the asset store (e.g. `blueprints/<name>_variant_<n>.svob`) or return a clear validation error prompting the user to save the asset as a `.svob` first. Never silently drop or embed unreferenced geometry.
- **Strict resolution on Load:**
  - Every `SceneAssetRef::uri` must resolve via the asset store / Bevy `AssetServer`.
  - Missing or unreadable `.svob` files produce a structured `SceneLoadError::MissingAssets(Vec<String>)` surfaced in the HUD and `LogRingBuffer` rather than silently omitting entities.

### 2. Bevy `.svob` `AssetLoader` & Cross-Platform `StorageBackend`

- **`SvobAssetLoader` (`crates/voxel-svo`):**
  - Implements Bevy's `AssetLoader` for the `"svob"` extension → `VoxelVolumeAsset` (decoding via `AssetBlueprint::from_bytes` and recording `source_uri`).
  - Gives automatic handle deduplication, async loading on `wasm32`, and hot-reload on Native.
- **`StorageBackend` (`crates/ui-shell/src/file_io.rs` or dedicated module):**
  - Unified read/write/list contract for user-authored `.svob` and `.ctxscene` files:
    - **Native:** `std::fs` rooted at the workspace `assets/` directory (and user project dir), optionally with native OS file picker dialogs (`rfd`) for Export/Import.
    - **Web (`wasm32`):** Shipped workspace `assets/` copied into `dist/assets/` via Trunk (`<link data-trunk rel="copy-dir" href="../../assets" />`) and fetched via Bevy `AssetServer` / HTTP; user-authored `.svob` and `.ctxscene` files persisted in **OPFS / IndexedDB** with manual Blob download / `<input type="file">` upload for portable export/import.
- **Async Scene Restore State Machine:**
  - On `wasm32` (and async Native `AssetServer`), loading a `.ctxscene` enters a lightweight `PendingSceneLoad { manifest, pending_handles }` state; once all `Handle<VoxelVolumeAsset>` handles reach `LoadState::Loaded`, instances are spawned; if any reaches `LoadState::Failed`, the load aborts with `MissingAssets`.

---

## Concrete Sub-Tasks

| Sub-Task | Scope | Deliverables |
|---|---|---|
| **1B.8a** | `crates/voxel-svo` | `SceneManifest` v2 (`SceneAssetRef`, strict URI validation, `to_bytes`/`from_bytes` round-trip tests), `source_uri` provenance on `VoxelVolumeAsset`, and Bevy `SvobAssetLoader` for `.svob`. |
| **1B.8b** | `crates/ui-shell` | Unified `StorageBackend` trait (Native `std::fs` + WASM shipped `assets/` fetch + OPFS/IndexedDB user store + manual download/upload) and Trunk `copy-dir` wiring for `apps/level-editor` & `apps/strategy-rpg`. |
| **1B.8c** | `apps/level-editor` & `apps/strategy-rpg` | Reference-based `capture_scene_manifest` / async `PendingSceneLoad` restore with `MissingAssets` error reporting, CoW-dirty asset save policy, standalone `.svob` Save / Export / Import in the Asset Browser, and retirement of user-facing `.svo` labels & fallbacks. |
| **1B.8d** | `assets/` + apps | Create workspace `assets/blueprints/*.svob` and `assets/scenes/*.ctxscene`; move existing procedural builders (`Gothic Watchtower`, `Heavy Mech Turret`, `Layered Pine Tree`, `Stone Pillar`, `Wood Crate`, `strategy-rpg` unit & cover assets, and starter scenes) into a deterministic generator tool/test that populates `assets/`; switch `level-editor` and `strategy-rpg` startup/presets to load from `assets/`. |

---

## Verification Gates

- **L1 (Unit & WASM):**
  - `SceneManifest` v2 round-trip tests (valid refs, empty refs, corrupt magic/version, missing-asset error path).
  - `SvobAssetLoader` round-trip test loading real `.svob` bytes into `VoxelVolumeAsset` with LOD colors & sockets intact.
  - Generator determinism test verifying checked-in `assets/blueprints/*.svob` deserialize cleanly and have non-zero internal LOD colors.
  - Workspace `cargo check --target wasm32-unknown-unknown` with zero warnings.
- **L2 (Automated Browser E2E):**
  - Behavioral E2E verifying `level-editor` loads shipped `.svob` blueprints from `assets/`, saves a `.ctxscene` v2 referencing them, reloads it with all instances restored, and reports a clear error when loading a `.ctxscene` with an unresolvable `.svob` URI.
  - Visual baseline parity for `lod-showcase` and `dynamic-entities` after migrating to file-backed `.svob` assets.
- **L3 (Live Browser Sanity Check):**
  - Verify `level-editor` and `strategy-rpg` both load shared `.svob` assets and `.ctxscene` v2 scenes in the browser with zero console, WASM, or WebGPU errors.

---

*Back to [Phase 1B Deferred Scope](./05-phase-1b-deferred-scope.md) · [Phase 1 Index](./README.md)*
