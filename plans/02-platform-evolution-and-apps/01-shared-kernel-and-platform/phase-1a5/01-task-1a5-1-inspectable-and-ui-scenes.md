# Task 1A.5.1 — Exhaustive `#[derive(Inspectable)]`, `#[derive(InspectEnum)]` & Compile-Time UI Scene Ownership

> Parent: [Phase 1A.5 Index](./README.md) · [Phase 1 Index](../README.md) · Next: [Task 1A.5.2](./02-task-1a5-2-kernel-input-and-keymaps.md)

---

## Objective

Eliminate manual, error-prone inspector wiring by introducing a type-driven introspection proc-macro (`crates/kernel-introspect-derive/`) and compile-time UI scene ownership verification (`const UiSceneSpec::validate()` + move-only `FieldToken<T, F>`). Adding or changing a field on any annotated Bevy `Resource` or `Component` automatically updates the inspector schema, enforces mandatory tooltip documentation at compile time, and guarantees no UI scene renders the same field twice unless explicitly exempted.

---

## Crate & File Layout

| Path | Action | Responsibility |
|---|---|---|
| `Cargo.toml` | Update | Add `crates/kernel-introspect-derive` to workspace members |
| `crates/kernel-introspect-derive/Cargo.toml` | Create | `proc-macro = true`; dependencies: `syn = { version = "2", features = ["full"] }`, `quote = "1"`, `proc-macro2 = "1"` |
| `crates/kernel-introspect-derive/src/lib.rs` | Create | `#[proc_macro_derive(Inspectable, attributes(inspect))]` and `#[proc_macro_derive(InspectEnum, attributes(inspect))]` |
| `crates/kernel-introspect/Cargo.toml` | Update | Re-export `kernel-introspect-derive` macros so downstream crates only depend on `kernel-introspect` |
| `crates/kernel-introspect/src/inspector.rs` | Update | Add `tooltip: String` to `InspectorField`, `Inspectable` / `InspectEnum` / `InspectValue` traits, `FieldRef`, `SectionSchema`, `UiSlotSpec`, `UiSceneSpec::validate()`, `FieldToken<T, F>`, and `AppIntrospectExt` |
| `crates/voxel-render/src/lib.rs` | Update | Derive `Inspectable` on `VoxelRenderSettings`, `InspectEnum` on `DebugViewMode` |
| `crates/editor-tools/src/camera_rig.rs` | Update | Derive `Inspectable` on `CameraRigSettings`, `InspectEnum` on `OrthoAxis` (and camera mode selector) |
| `crates/editor-tools/src/core.rs` | Update | Derive `Inspectable` on `EditorState`, `InspectEnum` on `EditorTool` |
| `crates/kernel-introspect/src/metrics.rs` | Update | Derive `Inspectable` (all `read_only`) on `FrameMetrics` |

---

## Detailed Design

### 1. Core Traits (`crates/kernel-introspect/src/inspector.rs`)

```rust
/// Stable, const-comparable identifier for a single inspectable field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FieldRef {
    pub section: &'static str,
    pub field: &'static str,
}

/// Compile-time schema descriptor emitted by `#[derive(Inspectable)]`.
#[derive(Clone, Copy, Debug)]
pub struct SectionSchema {
    pub id: &'static str,
    pub title: &'static str,
    pub default_open: bool,
    pub fields: &'static [FieldRef],
}

/// Implemented automatically by `#[derive(Inspectable)]`.
pub trait Inspectable: Send + Sync + 'static {
    const SCHEMA: SectionSchema;

    fn snapshot_fields(&self) -> Vec<InspectorField>;
    fn apply_field(&mut self, field_id: &str, value: &InspectorValue) -> bool;
}

/// Implemented automatically by `#[derive(InspectEnum)]`.
pub trait InspectEnum: Copy + Sized + 'static {
    const VARIANTS: &'static [(&'static str, &'static str)]; // (label, tooltip)
    fn variant_label(self) -> &'static str;
    fn from_variant_label(label: &str) -> Option<Self>;
}

/// Type-level widget mapping so every Rust field type maps cleanly to UI controls.
pub trait InspectValue: Sized {
    fn field_kind(meta: &FieldMeta) -> InspectorFieldKind;
    fn to_inspector_value(&self) -> InspectorValue;
    fn apply_inspector_value(&mut self, value: &InspectorValue) -> bool;
}
```

#### Built-in `InspectValue` Mappings
| Rust Type | Default `InspectorFieldKind` | Attribute Override |
|---|---|---|
| `bool` | `Toggle` | `#[inspect(read_only)]` → `ReadOnlyBadge` |
| `f32`, `f64` | `FloatScrubber { min, max, step }` | `#[inspect(slider(min = 0.0, max = 1.0, step = 0.05))]` → `Slider` |
| `u32`, `i32`, `usize` | Integer stepper (`FloatScrubber` / `IntStepper`) | `#[inspect(range(min = 1, max = 8))]`, `#[inspect(read_only)]` |
| `T: InspectEnum` | `Select { options }` | Automatic variant labels + descriptions |
| `[f32; 4]`, `LinearRgba`, `VoxelMaterial` | `ColorSwatch` | Clamped `[0.0, 1.0]` per channel |
| `Vec3` | 3-axis scrubber (`x`, `y`, `z`) | `#[inspect(step = 0.1)]` |
| Nested `T: Inspectable` | Flattened prefixed fields or collapsible sub-section | `#[inspect(nested)]` |

---

### 2. Proc-Macro Grammar & Compile-Time Rules (`crates/kernel-introspect-derive`)

#### Struct-level attributes
```rust
#[derive(Resource, Inspectable)]
#[inspect(id = "voxel_render", title = "Voxel Render", default_open = true)]
pub struct VoxelRenderSettings { ... }
```

#### Field-level attributes
- `/// Doc comment` (mandatory unless `#[inspect(skip)]` or `#[inspect(desc = "...")]` is provided) → extracted, trimmed, and joined into `InspectorField::tooltip`. **Missing doc comment emits `compile_error!("Field `<name>` must have a /// doc comment or #[inspect(desc = \"...\")]")`.**
- `#[inspect(skip)]` — explicitly exclude internal/non-parameter fields (e.g., `CameraRigSettings::bookmarks`).
- `#[inspect(label = "Custom Label")]` — override auto-title-cased field name.
- `#[inspect(slider(min = 0.25, max = 1.0, step = 0.05))]` — bounded slider widget.
- `#[inspect(range(min = 1, max = 8, step = 1))]` — bounded scrubber/stepper.
- `#[inspect(read_only)]` — renders as `ReadOnlyBadge` and rejects edits in `apply_field`.

#### Generated Constants & Typed Field Tokens
For every non-skipped field `foo` on `StructName`, the macro emits:
1. `pub const FIELD_FOO: FieldRef = FieldRef { section: Self::SCHEMA.id, field: "foo" };`
2. A move-only (`!Clone`, `!Copy`), `#[must_use]` `<StructName>Fields` struct containing `pub foo: FieldToken<StructName, ...>` for hand-composed toolbars or HUDs:
   - `FieldToken::allow_duplicate(&self, reason: &'static str) -> Self` (explicit editable duplicate)
   - `FieldToken::read_only_mirror(&self) -> ReadOnlyFieldToken` (explicit read-only HUD/status mirror)

---

### 3. Compile-Time UI Scene Validation (`const UiSceneSpec::validate()`)

```rust
#[derive(Clone, Copy, Debug)]
pub enum UiSlotSource {
    /// Every field in `schema`.
    Section(SectionSchema),
    /// Every field in `schema` except `excluded` (must all belong to `schema`).
    SectionExcept {
        schema: SectionSchema,
        excluded: &'static [FieldRef],
    },
    /// Explicit list of individual fields.
    Fields(&'static [FieldRef]),
}

#[derive(Clone, Copy, Debug)]
pub struct UiSlotSpec {
    pub slot_id: &'static str,
    pub source: UiSlotSource,
    /// When `false` (default), any field also appearing in another slot fails compilation.
    /// Set `true` via `UiSlotSpec::duplicate_fields(...)` to explicitly allow a duplicate.
    pub allow_duplicate: bool,
}

pub struct UiSceneSpec {
    pub scene_id: &'static str,
    pub slots: &'static [UiSlotSpec],
}
```

#### `const fn validate(&self)` invariants (checked in `const _: () = SCENE.validate();`)
1. **Valid exclusions:** Every `FieldRef` in `SectionExcept::excluded` must exist in `schema.fields`; otherwise `const` panic (`"excluded field does not belong to section"`).
2. **Singular ownership:** Iterates all pairs of non-exempt field placements across all slots in `self.slots` (using `const fn str_eq` on `section` and `field`). If the same `FieldRef` appears twice without `allow_duplicate: true` on the duplicate slot, triggers a **`const` panic** (`"duplicate UI field in scene without explicit allow_duplicate exemption"`).
3. **Runtime filtering with zero panics:** `InspectableRegistry::snapshot_for_slot(&world, &SCENE, "right_inspector")` projects the validated `UiSlotSpec` entries directly into `Vec<InspectorSection>` — no string-keyed `take_field` removal, no runtime lease panics.

---

### 4. Exact Covered Structs & Parameters

| Resource | Section ID | Fields (Exhaustive) | Notes |
|---|---|---|---|
| `VoxelRenderSettings` | `"voxel_render"` | `neighbor_blend`, `shadow_rays`, `reflection_rays`, `lod_enabled`, `compact_dag` (`Toggle`); `lod_threshold` (`[1.0, 64.0]`), `lod_softness` (`[0.0, 8.0]`), `split_screen_ratio` (`[0.0, 1.0]`), `render_scale` (`[0.25, 1.0]`); `debug_view_mode` (`Select<DebugViewMode>`) | All 10 fields already have `///` doc comments |
| `CameraRigSettings` | `"camera_rig"` | `mode` (`Select` + mode-specific fields `orbit_target`, `orbit_distance`, `ortho_axis`, `ortho_scale`), `fov_degrees` (`[25.0, 120.0]`), `render_scale` (`[0.25, 1.0]`), `move_speed` (`[1.0, 64.0]`) | `bookmarks` marked `#[inspect(skip)]` (managed by bookmark UI) |
| `EditorState` | `"editor_state"` | `enabled` (`Toggle`), `active_tool` (`Select<EditorTool>`), `brush_size` (`[1, 8]`), `current_material` (`ColorSwatch` / RGBA) | `enabled` promoted to toolbar in `LEVEL_EDITOR_EDIT_SCENE` via `SectionExcept` |
| `FrameMetrics` | `"frame_metrics"` | `fps`, `frame_ms`, `cpu_prepare_ms`, `svo_node_count`, `svo_brick_count`, `entity_count` | All `#[inspect(read_only)]`; `fps` explicitly mirrored in HUD via `duplicate_fields` |

---

### 5. `AppIntrospectExt` Registration API

```rust
pub trait AppIntrospectExt {
    fn register_inspectable_resource<T: Resource + Inspectable>(&mut self) -> &mut Self;
    fn register_inspectable_component<T: Component + Inspectable>(&mut self) -> &mut Self;
}
```
- `register_inspectable_resource::<T>()` asserts unique `T::SCHEMA.id` at startup (preventing silent overwrites) and registers snapshot/apply closures backed by `T::snapshot_fields` / `T::apply_field`.
- `register_inspectable_component::<T>()` snapshots/applies against `SelectedEntities::primary()` automatically when an entity is selected.

---

## Verification Matrix

- **L1 Unit Tests (`crates/kernel-introspect`):**
  - Exhaustive field count matches struct fields minus `#[inspect(skip)]`.
  - Doc comments populate `InspectorField::tooltip` verbatim.
  - `InspectEnum` round-trips all variants and rejects unknown labels safely.
  - Out-of-range float / NaN / color edits are clamped cleanly by `InspectableRegistry::apply_edit`.
  - `UiSceneSpec::validate()` passes on valid non-overlapping scenes, passes when `duplicate_fields` is explicit, and fails on accidental duplicates or invalid `SectionExcept` exclusions.
  - Compile-fail test (`trybuild` or dedicated `#[compile_fail]` doctest) verifying a struct field without a `///` doc comment fails to compile.
- **L1 Workspace Gate:** `cargo test --workspace` + `cargo check --workspace --target wasm32-unknown-unknown`.
