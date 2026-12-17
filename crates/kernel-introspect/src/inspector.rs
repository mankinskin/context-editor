//! Reflection/descriptor-driven parameter & entity inspector registry,
//! compile-time UI scene ownership validation, and `AppIntrospectExt`.
//!
//! # Compile-time doc-comment enforcement
//!
//! Every non-skipped field in `#[derive(Inspectable)]` must have a `///` doc
//! comment or `#[inspect(desc = "...")]`:
//!
//! ```compile_fail
//! use kernel_introspect::Inspectable;
//!
//! #[derive(Inspectable)]
//! struct MissingTooltip {
//!     pub undocumented: f32,
//! }
//! ```

use bevy::prelude::*;

use crate::selection::SelectedEntities;

/// Typed value carried in an [`InspectorField`] snapshot or [`InspectorEdit`].
#[derive(Clone, Debug, PartialEq)]
pub enum InspectorValue {
    Float(f32),
    Int(i32),
    Bool(bool),
    Enum(String),
    Color([f32; 4]),
    Vec3([f32; 3]),
    ReadOnly(String),
}

/// Control metadata for an [`InspectorField`].
#[derive(Clone, Debug, PartialEq)]
pub enum InspectorFieldKind {
    FloatScrubber {
        min: f32,
        max: f32,
        step: f32,
    },
    Slider {
        min: f32,
        max: f32,
        step: f32,
    },
    IntStepper {
        min: i32,
        max: i32,
        step: i32,
    },
    Toggle,
    Select {
        options: Vec<String>,
    },
    ColorSwatch,
    Vec3 {
        step: f32,
    },
    ReadOnlyBadge,
}

/// One inspectable field inside an [`InspectorSection`].
#[derive(Clone, Debug, PartialEq)]
pub struct InspectorField {
    pub id: String,
    pub label: String,
    pub tooltip: String,
    pub kind: InspectorFieldKind,
    pub value: InspectorValue,
}

/// Serializable group of inspectable fields consumable by `ui_shell::PropertyGrid`.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectorSection {
    pub id: String,
    pub title: String,
    pub default_open: bool,
    pub fields: Vec<InspectorField>,
}

/// Typed mutation sent back from a UI control to [`InspectableRegistry::apply_edit`].
#[derive(Clone, Debug, PartialEq)]
pub struct InspectorEdit {
    pub section_id: String,
    pub field_id: String,
    pub value: InspectorValue,
}

// ---------------------------------------------------------------------------
// Compile-time schema & traits
// ---------------------------------------------------------------------------

/// Stable, `const`-comparable identifier for a single inspectable field.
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

/// Attribute metadata forwarded to [`InspectValue::field_kind`] by
/// `#[derive(Inspectable)]`.
#[derive(Clone, Copy, Debug, Default)]
pub struct FieldMeta {
    pub read_only: bool,
    pub slider: Option<(f32, f32, f32)>,
    pub range_f32: Option<(f32, f32, f32)>,
    pub range_i32: Option<(i32, i32, i32)>,
    pub step: Option<f32>,
}

/// Implemented automatically by `#[derive(Inspectable)]`.
pub trait Inspectable: Send + Sync + 'static {
    const SCHEMA: SectionSchema;

    fn snapshot_fields(&self) -> Vec<InspectorField>;
    fn apply_field(
        &mut self,
        field_id: &str,
        value: &InspectorValue,
    ) -> bool;
}

/// Implemented automatically by `#[derive(InspectEnum)]`.
pub trait InspectEnum: Copy + Sized + 'static {
    /// `(label, tooltip)` pairs for all unit variants in declaration order.
    const VARIANTS: &'static [(&'static str, &'static str)];

    fn variant_label(self) -> &'static str;
    fn from_variant_label(label: &str) -> Option<Self>;
}

/// Type-level widget mapping so every Rust field type maps cleanly to UI controls.
pub trait InspectValue: Sized {
    fn field_kind(meta: &FieldMeta) -> InspectorFieldKind;
    fn to_inspector_value(&self) -> InspectorValue;
    fn apply_inspector_value(
        &mut self,
        value: &InspectorValue,
    ) -> bool;

    /// Human-readable formatting used when a field is marked `#[inspect(read_only)]`.
    fn format_read_only(&self) -> String {
        match self.to_inspector_value() {
            InspectorValue::Float(v) => format!("{v:.2}"),
            InspectorValue::Int(v) => v.to_string(),
            InspectorValue::Bool(b) => if b { "On" } else { "Off" }.to_string(),
            InspectorValue::Enum(s) | InspectorValue::ReadOnly(s) => s,
            InspectorValue::Color(c) => {
                format!("[{:.2}, {:.2}, {:.2}, {:.2}]", c[0], c[1], c[2], c[3])
            },
            InspectorValue::Vec3(v) => {
                format!("({:.2}, {:.2}, {:.2})", v[0], v[1], v[2])
            },
        }
    }
}

impl InspectValue for bool {
    fn field_kind(meta: &FieldMeta) -> InspectorFieldKind {
        if meta.read_only {
            InspectorFieldKind::ReadOnlyBadge
        } else {
            InspectorFieldKind::Toggle
        }
    }

    fn to_inspector_value(&self) -> InspectorValue {
        InspectorValue::Bool(*self)
    }

    fn apply_inspector_value(
        &mut self,
        value: &InspectorValue,
    ) -> bool {
        if let InspectorValue::Bool(b) = value {
            *self = *b;
            true
        } else {
            false
        }
    }
}

impl InspectValue for f32 {
    fn field_kind(meta: &FieldMeta) -> InspectorFieldKind {
        if let Some((min, max, step)) = meta.slider {
            InspectorFieldKind::Slider { min, max, step }
        } else if let Some((min, max, step)) = meta.range_f32 {
            InspectorFieldKind::FloatScrubber { min, max, step }
        } else {
            InspectorFieldKind::FloatScrubber {
                min: -10_000.0,
                max: 10_000.0,
                step: meta.step.unwrap_or(0.1),
            }
        }
    }

    fn to_inspector_value(&self) -> InspectorValue {
        InspectorValue::Float(*self)
    }

    fn apply_inspector_value(
        &mut self,
        value: &InspectorValue,
    ) -> bool {
        if let InspectorValue::Float(v) = value {
            if v.is_finite() {
                *self = *v;
                return true;
            }
        }
        false
    }
}

impl InspectValue for f64 {
    fn field_kind(meta: &FieldMeta) -> InspectorFieldKind {
        f32::field_kind(meta)
    }

    fn to_inspector_value(&self) -> InspectorValue {
        InspectorValue::Float(*self as f32)
    }

    fn apply_inspector_value(
        &mut self,
        value: &InspectorValue,
    ) -> bool {
        if let InspectorValue::Float(v) = value {
            if v.is_finite() {
                *self = f64::from(*v);
                return true;
            }
        }
        false
    }
}

impl InspectValue for i32 {
    fn field_kind(meta: &FieldMeta) -> InspectorFieldKind {
        let (min, max, step) = meta.range_i32.unwrap_or((i32::MIN / 2, i32::MAX / 2, 1));
        InspectorFieldKind::IntStepper { min, max, step }
    }

    fn to_inspector_value(&self) -> InspectorValue {
        InspectorValue::Int(*self)
    }

    fn apply_inspector_value(
        &mut self,
        value: &InspectorValue,
    ) -> bool {
        if let InspectorValue::Int(v) = value {
            *self = *v;
            true
        } else {
            false
        }
    }
}

impl InspectValue for u32 {
    fn field_kind(meta: &FieldMeta) -> InspectorFieldKind {
        let (min, max, step) = meta.range_i32.unwrap_or((0, i32::MAX / 2, 1));
        InspectorFieldKind::IntStepper {
            min: min.max(0),
            max: max.max(0),
            step: step.max(1),
        }
    }

    fn to_inspector_value(&self) -> InspectorValue {
        InspectorValue::Int((*self).min(i32::MAX as u32) as i32)
    }

    fn apply_inspector_value(
        &mut self,
        value: &InspectorValue,
    ) -> bool {
        if let InspectorValue::Int(v) = value {
            *self = (*v).max(0) as u32;
            true
        } else {
            false
        }
    }
}

impl InspectValue for usize {
    fn field_kind(meta: &FieldMeta) -> InspectorFieldKind {
        u32::field_kind(meta)
    }

    fn to_inspector_value(&self) -> InspectorValue {
        InspectorValue::Int((*self).min(i32::MAX as usize) as i32)
    }

    fn apply_inspector_value(
        &mut self,
        value: &InspectorValue,
    ) -> bool {
        if let InspectorValue::Int(v) = value {
            *self = (*v).max(0) as usize;
            true
        } else {
            false
        }
    }

    fn format_read_only(&self) -> String {
        self.to_string()
    }
}

impl InspectValue for i64 {
    fn field_kind(meta: &FieldMeta) -> InspectorFieldKind {
        if meta.read_only {
            return InspectorFieldKind::ReadOnlyBadge;
        }
        let (min, max, step) = meta.range_i32.unwrap_or((i32::MIN / 2, i32::MAX / 2, 1));
        InspectorFieldKind::IntStepper { min, max, step }
    }

    fn to_inspector_value(&self) -> InspectorValue {
        if *self >= i32::MIN as i64 && *self <= i32::MAX as i64 {
            InspectorValue::Int(*self as i32)
        } else {
            InspectorValue::ReadOnly(self.to_string())
        }
    }

    fn apply_inspector_value(
        &mut self,
        value: &InspectorValue,
    ) -> bool {
        if let InspectorValue::Int(v) = value {
            *self = i64::from(*v);
            true
        } else {
            false
        }
    }

    fn format_read_only(&self) -> String {
        self.to_string()
    }
}

impl InspectValue for u64 {
    fn field_kind(meta: &FieldMeta) -> InspectorFieldKind {
        if meta.read_only {
            return InspectorFieldKind::ReadOnlyBadge;
        }
        u32::field_kind(meta)
    }

    fn to_inspector_value(&self) -> InspectorValue {
        if *self <= i32::MAX as u64 {
            InspectorValue::Int(*self as i32)
        } else {
            InspectorValue::ReadOnly(self.to_string())
        }
    }

    fn apply_inspector_value(
        &mut self,
        value: &InspectorValue,
    ) -> bool {
        if let InspectorValue::Int(v) = value {
            *self = (*v).max(0) as u64;
            true
        } else {
            false
        }
    }

    fn format_read_only(&self) -> String {
        self.to_string()
    }
}

impl InspectValue for [f32; 4] {
    fn field_kind(_meta: &FieldMeta) -> InspectorFieldKind {
        InspectorFieldKind::ColorSwatch
    }

    fn to_inspector_value(&self) -> InspectorValue {
        InspectorValue::Color(*self)
    }

    fn apply_inspector_value(
        &mut self,
        value: &InspectorValue,
    ) -> bool {
        if let InspectorValue::Color(rgba) = value {
            *self = *rgba;
            true
        } else {
            false
        }
    }
}

impl InspectValue for Vec3 {
    fn field_kind(meta: &FieldMeta) -> InspectorFieldKind {
        InspectorFieldKind::Vec3 {
            step: meta.step.unwrap_or(0.1),
        }
    }

    fn to_inspector_value(&self) -> InspectorValue {
        InspectorValue::Vec3([self.x, self.y, self.z])
    }

    fn apply_inspector_value(
        &mut self,
        value: &InspectorValue,
    ) -> bool {
        if let InspectorValue::Vec3([x, y, z]) = value {
            if x.is_finite() && y.is_finite() && z.is_finite() {
                *self = Vec3::new(*x, *y, *z);
                return true;
            }
        }
        false
    }
}

// ---------------------------------------------------------------------------
// Compile-time UI Scene Specification & Validation
// ---------------------------------------------------------------------------

/// Describes which inspectable fields populate a single UI slot.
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

/// One slot placement inside a [`UiSceneSpec`].
#[derive(Clone, Copy, Debug)]
pub struct UiSlotSpec {
    pub slot_id: &'static str,
    pub source: UiSlotSource,
    /// When `false` (default), any field also appearing in another slot fails
    /// compile-time validation. Set `true` via [`UiSlotSpec::duplicate_fields`]
    /// to explicitly mirror a field in an additional slot.
    pub allow_duplicate: bool,
}

impl UiSlotSpec {
    pub const fn section(
        slot_id: &'static str,
        schema: SectionSchema,
    ) -> Self {
        Self {
            slot_id,
            source: UiSlotSource::Section(schema),
            allow_duplicate: false,
        }
    }

    pub const fn section_except(
        slot_id: &'static str,
        schema: SectionSchema,
        excluded: &'static [FieldRef],
    ) -> Self {
        Self {
            slot_id,
            source: UiSlotSource::SectionExcept { schema, excluded },
            allow_duplicate: false,
        }
    }

    pub const fn fields(
        slot_id: &'static str,
        fields: &'static [FieldRef],
    ) -> Self {
        Self {
            slot_id,
            source: UiSlotSource::Fields(fields),
            allow_duplicate: false,
        }
    }

    pub const fn duplicate_fields(
        slot_id: &'static str,
        fields: &'static [FieldRef],
    ) -> Self {
        Self {
            slot_id,
            source: UiSlotSource::Fields(fields),
            allow_duplicate: true,
        }
    }
}

/// Compile-time validated UI scene layout mapping inspectable fields to named slots.
#[derive(Clone, Copy, Debug)]
pub struct UiSceneSpec {
    pub scene_id: &'static str,
    pub slots: &'static [UiSlotSpec],
}

const fn str_eq(
    a: &str,
    b: &str,
) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut i = 0;
    while i < ab.len() {
        if ab[i] != bb[i] {
            return false;
        }
        i += 1;
    }
    true
}

const fn field_ref_eq(
    a: FieldRef,
    b: FieldRef,
) -> bool {
    str_eq(a.section, b.section) && str_eq(a.field, b.field)
}

const fn slice_contains_field(
    slice: &[FieldRef],
    target: FieldRef,
) -> bool {
    let mut i = 0;
    while i < slice.len() {
        if field_ref_eq(slice[i], target) {
            return true;
        }
        i += 1;
    }
    false
}

const fn slot_contains_field(
    slot: &UiSlotSpec,
    target: FieldRef,
) -> bool {
    match slot.source {
        UiSlotSource::Section(schema) => {
            slice_contains_field(schema.fields, target)
        },
        UiSlotSource::SectionExcept { schema, excluded } => {
            slice_contains_field(schema.fields, target)
                && !slice_contains_field(excluded, target)
        },
        UiSlotSource::Fields(fields) => slice_contains_field(fields, target),
    }
}

const fn slot_field_slice(slot: &UiSlotSpec) -> &'static [FieldRef] {
    match slot.source {
        UiSlotSource::Section(schema) => schema.fields,
        UiSlotSource::SectionExcept { schema, .. } => schema.fields,
        UiSlotSource::Fields(fields) => fields,
    }
}

impl UiSceneSpec {
    /// Compile-time invariant check invoked via `const _: () = SCENE.validate();`.
    ///
    /// Panics at compile time if:
    /// 1. Any `SectionExcept::excluded` field does not belong to `schema.fields`.
    /// 2. Any field appears in two slots where neither slot sets `allow_duplicate: true`.
    /// 3. Any `UiSlotSource::Fields` slot lists the same field twice without `allow_duplicate: true`.
    pub const fn validate(&self) {
        let mut i = 0;
        while i < self.slots.len() {
            let slot_a = &self.slots[i];

            // 1. Validate SectionExcept exclusions belong to schema.
            if let UiSlotSource::SectionExcept { schema, excluded } =
                slot_a.source
            {
                let mut e = 0;
                while e < excluded.len() {
                    if !slice_contains_field(schema.fields, excluded[e]) {
                        panic!("excluded field does not belong to section");
                    }
                    e += 1;
                }
            }

            // 2. Validate no duplicate entries within a single Fields slot.
            if !slot_a.allow_duplicate {
                if let UiSlotSource::Fields(fields) = slot_a.source {
                    let mut fi = 0;
                    while fi < fields.len() {
                        let mut fj = fi + 1;
                        while fj < fields.len() {
                            if field_ref_eq(fields[fi], fields[fj]) {
                                panic!("duplicate UI field in scene without explicit allow_duplicate exemption");
                            }
                            fj += 1;
                        }
                        fi += 1;
                    }
                }
            }

            // 3. Pairwise singular ownership check against all later slots.
            let mut j = i + 1;
            while j < self.slots.len() {
                let slot_b = &self.slots[j];
                if !slot_a.allow_duplicate && !slot_b.allow_duplicate {
                    let candidates = slot_field_slice(slot_a);
                    let mut k = 0;
                    while k < candidates.len() {
                        let f = candidates[k];
                        if slot_contains_field(slot_a, f)
                            && slot_contains_field(slot_b, f)
                        {
                            panic!("duplicate UI field in scene without explicit allow_duplicate exemption");
                        }
                        k += 1;
                    }
                }
                j += 1;
            }

            i += 1;
        }
    }
}

// ---------------------------------------------------------------------------
// Runtime Registry & AppIntrospectExt
// ---------------------------------------------------------------------------

type SnapshotFn = Box<dyn Fn(&World) -> Vec<InspectorField> + Send + Sync>;
type ApplyFn = Box<
    dyn Fn(&mut World, &str, &InspectorValue) -> bool + Send + Sync,
>;

struct RegisteredSection {
    id: String,
    title: String,
    default_open: bool,
    snapshot: SnapshotFn,
    apply: ApplyFn,
}

/// Registry of inspectable Bevy `Resource` and `Component` sections.
#[derive(Resource, Default)]
pub struct InspectableRegistry {
    sections: Vec<RegisteredSection>,
}

impl InspectableRegistry {
    /// Returns `true` if a section with `id` is already registered.
    pub fn contains_section(
        &self,
        id: &str,
    ) -> bool {
        self.sections.iter().any(|s| s.id == id)
    }

    /// Register (or replace) an inspectable section by `id`.
    pub fn register_section(
        &mut self,
        id: impl Into<String>,
        title: impl Into<String>,
        default_open: bool,
        snapshot: impl Fn(&World) -> Vec<InspectorField> + Send + Sync + 'static,
        apply: impl Fn(&mut World, &str, &InspectorValue) -> bool
            + Send
            + Sync
            + 'static,
    ) {
        let id = id.into();
        let entry = RegisteredSection {
            id: id.clone(),
            title: title.into(),
            default_open,
            snapshot: Box::new(snapshot),
            apply: Box::new(apply),
        };
        if let Some(existing) = self.sections.iter_mut().find(|s| s.id == id) {
            *existing = entry;
        } else {
            self.sections.push(entry);
        }
    }

    /// Capture a serializable snapshot of all non-empty registered sections.
    pub fn snapshot(
        &self,
        world: &World,
    ) -> Vec<InspectorSection> {
        self.sections
            .iter()
            .filter_map(|sec| {
                let fields = (sec.snapshot)(world);
                if fields.is_empty() {
                    None
                } else {
                    Some(InspectorSection {
                        id: sec.id.clone(),
                        title: sec.title.clone(),
                        default_open: sec.default_open,
                        fields,
                    })
                }
            })
            .collect()
    }

    /// Capture a single field snapshot by [`FieldRef`].
    pub fn snapshot_field(
        &self,
        world: &World,
        field_ref: FieldRef,
    ) -> Option<InspectorField> {
        let sec = self.sections.iter().find(|s| s.id == field_ref.section)?;
        (sec.snapshot)(world)
            .into_iter()
            .find(|f| f.id == field_ref.field)
    }

    /// Project a validated [`UiSceneSpec`] slot into filtered [`InspectorSection`]s.
    /// Zero runtime panics — returns only sections/fields present in the world.
    pub fn snapshot_for_slot(
        &self,
        world: &World,
        scene: &UiSceneSpec,
        slot_id: &str,
    ) -> Vec<InspectorSection> {
        let mut out = Vec::new();
        for slot in scene.slots {
            if slot.slot_id != slot_id {
                continue;
            }
            match slot.source {
                UiSlotSource::Section(schema) => {
                    if let Some(sec) =
                        self.sections.iter().find(|s| s.id == schema.id)
                    {
                        let fields = (sec.snapshot)(world);
                        if !fields.is_empty() {
                            out.push(InspectorSection {
                                id: sec.id.clone(),
                                title: sec.title.clone(),
                                default_open: sec.default_open,
                                fields,
                            });
                        }
                    }
                },
                UiSlotSource::SectionExcept { schema, excluded } => {
                    if let Some(sec) =
                        self.sections.iter().find(|s| s.id == schema.id)
                    {
                        let fields: Vec<InspectorField> = (sec.snapshot)(world)
                            .into_iter()
                            .filter(|f| {
                                !excluded.iter().any(|ex| {
                                    ex.section == sec.id && ex.field == f.id
                                })
                            })
                            .collect();
                        if !fields.is_empty() {
                            out.push(InspectorSection {
                                id: sec.id.clone(),
                                title: sec.title.clone(),
                                default_open: sec.default_open,
                                fields,
                            });
                        }
                    }
                },
                UiSlotSource::Fields(field_refs) => {
                    for fref in field_refs {
                        let Some(sec) =
                            self.sections.iter().find(|s| s.id == fref.section)
                        else {
                            continue;
                        };
                        let Some(field) = (sec.snapshot)(world)
                            .into_iter()
                            .find(|f| f.id == fref.field)
                        else {
                            continue;
                        };
                        if let Some(existing) = out
                            .iter_mut()
                            .find(|s: &&mut InspectorSection| s.id == sec.id)
                        {
                            existing.fields.push(field);
                        } else {
                            out.push(InspectorSection {
                                id: sec.id.clone(),
                                title: sec.title.clone(),
                                default_open: sec.default_open,
                                fields: vec![field],
                            });
                        }
                    }
                },
            }
        }
        out
    }

    /// Apply a typed [`InspectorEdit`] to the Bevy [`World`], clamping numeric
    /// edits against the field's declared bounds before invoking the section's
    /// mutator. Returns `true` if a matching section/field accepted the edit.
    pub fn apply_edit(
        &self,
        world: &mut World,
        edit: &InspectorEdit,
    ) -> bool {
        let Some(sec) =
            self.sections.iter().find(|s| s.id == edit.section_id)
        else {
            return false;
        };

        // Clamp numeric edits against the field's declared bounds so UI input
        // can never push out-of-range values into ECS resources/components.
        let clamped_value = {
            let fields = (sec.snapshot)(world);
            match fields.iter().find(|f| f.id == edit.field_id) {
                Some(field) => clamp_value(&field.kind, &edit.value),
                None => return false,
            }
        };

        (sec.apply)(world, &edit.field_id, &clamped_value)
    }
}

/// Ergonomic Bevy [`App`] extension for registering `#[derive(Inspectable)]`
/// resources and components with duplicate-ID protection.
pub trait AppIntrospectExt {
    fn register_inspectable_resource<T: Resource + Inspectable>(
        &mut self
    ) -> &mut Self;
    fn register_inspectable_component<
        T: Component<Mutability = bevy::ecs::component::Mutable> + Inspectable,
    >(
        &mut self
    ) -> &mut Self;
}

impl AppIntrospectExt for App {
    fn register_inspectable_resource<T: Resource + Inspectable>(
        &mut self
    ) -> &mut Self {
        self.init_resource::<InspectableRegistry>();
        let mut registry = self.world_mut().resource_mut::<InspectableRegistry>();
        assert!(
            !registry.contains_section(T::SCHEMA.id),
            "Duplicate Inspectable section id `{}` registered on App",
            T::SCHEMA.id
        );
        registry.register_section(
            T::SCHEMA.id,
            T::SCHEMA.title,
            T::SCHEMA.default_open,
            |world| {
                world
                    .get_resource::<T>()
                    .map(Inspectable::snapshot_fields)
                    .unwrap_or_default()
            },
            |world, field_id, value| {
                world
                    .get_resource_mut::<T>()
                    .is_some_and(|mut res| res.apply_field(field_id, value))
            },
        );
        self
    }

    fn register_inspectable_component<
        T: Component<Mutability = bevy::ecs::component::Mutable> + Inspectable,
    >(
        &mut self
    ) -> &mut Self {
        self.init_resource::<InspectableRegistry>();
        let mut registry = self.world_mut().resource_mut::<InspectableRegistry>();
        assert!(
            !registry.contains_section(T::SCHEMA.id),
            "Duplicate Inspectable section id `{}` registered on App",
            T::SCHEMA.id
        );
        registry.register_section(
            T::SCHEMA.id,
            T::SCHEMA.title,
            T::SCHEMA.default_open,
            |world| {
                let Some(entity) = world
                    .get_resource::<SelectedEntities>()
                    .and_then(SelectedEntities::primary)
                else {
                    return Vec::new();
                };
                world
                    .get::<T>(entity)
                    .map(Inspectable::snapshot_fields)
                    .unwrap_or_default()
            },
            |world, field_id, value| {
                let Some(entity) = world
                    .get_resource::<SelectedEntities>()
                    .and_then(SelectedEntities::primary)
                else {
                    return false;
                };
                world
                    .get_mut::<T>(entity)
                    .is_some_and(|mut comp| comp.apply_field(field_id, value))
            },
        );
        self
    }
}

fn clamp_f32_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn clamp_value(
    kind: &InspectorFieldKind,
    value: &InspectorValue,
) -> InspectorValue {
    match (kind, value) {
        (
            InspectorFieldKind::FloatScrubber { min, max, .. }
            | InspectorFieldKind::Slider { min, max, .. },
            InspectorValue::Float(v),
        ) => {
            let safe = if v.is_finite() {
                v.clamp(*min, *max)
            } else {
                *min
            };
            InspectorValue::Float(safe)
        },
        (
            InspectorFieldKind::IntStepper { min, max, .. },
            InspectorValue::Int(v),
        ) => InspectorValue::Int((*v).clamp(*min, *max)),
        (InspectorFieldKind::ColorSwatch, InspectorValue::Color(rgba)) => {
            InspectorValue::Color([
                clamp_f32_unit(rgba[0]),
                clamp_f32_unit(rgba[1]),
                clamp_f32_unit(rgba[2]),
                clamp_f32_unit(rgba[3]),
            ])
        },
        (InspectorFieldKind::Vec3 { .. }, InspectorValue::Vec3(v)) => {
            InspectorValue::Vec3([
                if v[0].is_finite() { v[0] } else { 0.0 },
                if v[1].is_finite() { v[1] } else { 0.0 },
                if v[2].is_finite() { v[2] } else { 0.0 },
            ])
        },
        _ => value.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        InspectEnum,
        Inspectable,
    };

    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, InspectEnum)]
    enum TestMode {
        /// Standard mode.
        #[default]
        Standard,
        /// High-contrast debug mode.
        #[inspect(label = "High Contrast")]
        HighContrast,
    }

    #[derive(Resource, Inspectable)]
    #[inspect(id = "test_render", title = "Test Render", default_open = true)]
    struct TestRenderConfig {
        /// Exposure multiplier for tone mapping.
        #[inspect(slider(min = 0.1, max = 4.0, step = 0.1))]
        exposure: f32,
        /// Draw wireframe overlay.
        wireframe: bool,
        /// Brush radius in voxels.
        #[inspect(range(min = 1, max = 8, step = 1))]
        brush_size: u32,
        /// Active shading mode.
        mode: TestMode,
        /// World-space target offset.
        #[inspect(step = 0.25)]
        offset: Vec3,
        /// Read-only frame counter.
        #[inspect(read_only)]
        frames: usize,
        #[inspect(skip)]
        _internal: u64,
    }

    #[test]
    fn derive_inspectable_snapshot_tooltips_and_clamping() {
        let mut app = App::new();
        app.insert_resource(TestRenderConfig {
            exposure: 1.0,
            wireframe: false,
            brush_size: 2,
            mode: TestMode::Standard,
            offset: Vec3::new(1.0, 2.0, 3.0),
            frames: 42,
            _internal: 999,
        });
        app.register_inspectable_resource::<TestRenderConfig>();

        // Exhaustive field count matches struct fields minus #[inspect(skip)].
        assert_eq!(TestRenderConfig::SCHEMA.fields.len(), 6);

        let snap = app
            .world()
            .resource::<InspectableRegistry>()
            .snapshot(app.world());
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].fields.len(), 6);
        assert_eq!(
            snap[0].fields[0].tooltip,
            "Exposure multiplier for tone mapping."
        );
        assert_eq!(snap[0].fields[5].value, InspectorValue::ReadOnly("42".into()));

        // Out-of-range float & NaN edits are clamped cleanly.
        let registry_applied = {
            let mut world = std::mem::take(app.world_mut());
            let applied = world.resource_scope(|w, reg: Mut<InspectableRegistry>| {
                let a = reg.apply_edit(
                    w,
                    &InspectorEdit {
                        section_id: "test_render".into(),
                        field_id: "exposure".into(),
                        value: InspectorValue::Float(99.0),
                    },
                );
                let b = reg.apply_edit(
                    w,
                    &InspectorEdit {
                        section_id: "test_render".into(),
                        field_id: "brush_size".into(),
                        value: InspectorValue::Int(999),
                    },
                );
                let c = reg.apply_edit(
                    w,
                    &InspectorEdit {
                        section_id: "test_render".into(),
                        field_id: "mode".into(),
                        value: InspectorValue::Enum("High Contrast".into()),
                    },
                );
                let d = reg.apply_edit(
                    w,
                    &InspectorEdit {
                        section_id: "test_render".into(),
                        field_id: "offset".into(),
                        value: InspectorValue::Vec3([f32::NAN, 5.0, f32::INFINITY]),
                    },
                );
                let ro = reg.apply_edit(
                    w,
                    &InspectorEdit {
                        section_id: "test_render".into(),
                        field_id: "frames".into(),
                        value: InspectorValue::Int(0),
                    },
                );
                (a, b, c, d, ro)
            });
            *app.world_mut() = world;
            applied
        };

        assert_eq!(registry_applied, (true, true, true, true, false));
        let cfg = app.world().resource::<TestRenderConfig>();
        assert!((cfg.exposure - 4.0).abs() < 1e-6);
        assert_eq!(cfg.brush_size, 8);
        assert_eq!(cfg.mode, TestMode::HighContrast);
        assert_eq!(cfg.offset, Vec3::new(0.0, 5.0, 0.0));
        assert_eq!(cfg.frames, 42);
    }

    #[test]
    fn inspect_enum_round_trips_and_rejects_unknown() {
        assert_eq!(TestMode::VARIANTS.len(), 2);
        assert_eq!(
            TestMode::from_variant_label(TestMode::HighContrast.variant_label()),
            Some(TestMode::HighContrast)
        );
        assert_eq!(TestMode::from_variant_label("Unknown"), None);
    }

    const VALID_SCENE: UiSceneSpec = UiSceneSpec {
        scene_id: "valid",
        slots: &[
            UiSlotSpec::fields("toolbar", &[TestRenderConfig::FIELD_WIREFRAME]),
            UiSlotSpec::section_except(
                "inspector",
                TestRenderConfig::SCHEMA,
                &[TestRenderConfig::FIELD_WIREFRAME],
            ),
            UiSlotSpec::duplicate_fields("hud", &[TestRenderConfig::FIELD_FRAMES]),
        ],
    };
    const _: () = VALID_SCENE.validate();

    #[test]
    fn ui_scene_snapshot_for_slot_filters_cleanly() {
        let mut app = App::new();
        app.insert_resource(TestRenderConfig {
            exposure: 1.0,
            wireframe: true,
            brush_size: 2,
            mode: TestMode::Standard,
            offset: Vec3::ZERO,
            frames: 7,
            _internal: 0,
        });
        app.register_inspectable_resource::<TestRenderConfig>();

        let reg = app.world().resource::<InspectableRegistry>();
        let toolbar = reg.snapshot_for_slot(app.world(), &VALID_SCENE, "toolbar");
        assert_eq!(toolbar.len(), 1);
        assert_eq!(toolbar[0].fields.len(), 1);
        assert_eq!(toolbar[0].fields[0].id, "wireframe");

        let inspector =
            reg.snapshot_for_slot(app.world(), &VALID_SCENE, "inspector");
        assert_eq!(inspector.len(), 1);
        assert_eq!(inspector[0].fields.len(), 5);
        assert!(inspector[0].fields.iter().all(|f| f.id != "wireframe"));
    }

    #[test]
    #[should_panic(expected = "duplicate UI field in scene")]
    fn ui_scene_validate_rejects_accidental_duplicate() {
        const BAD: UiSceneSpec = UiSceneSpec {
            scene_id: "dup",
            slots: &[
                UiSlotSpec::fields("toolbar", &[TestRenderConfig::FIELD_WIREFRAME]),
                UiSlotSpec::section("inspector", TestRenderConfig::SCHEMA),
            ],
        };
        BAD.validate();
    }

    #[test]
    #[should_panic(expected = "excluded field does not belong to section")]
    fn ui_scene_validate_rejects_invalid_exclusion() {
        const FOREIGN: FieldRef = FieldRef {
            section: "other",
            field: "nope",
        };
        const BAD: UiSceneSpec = UiSceneSpec {
            scene_id: "bad_excl",
            slots: &[UiSlotSpec::section_except(
                "inspector",
                TestRenderConfig::SCHEMA,
                &[FOREIGN],
            )],
        };
        BAD.validate();
    }

    #[derive(Resource, Inspectable)]
    #[inspect(id = "test_64bit", title = "Test 64-Bit", default_open = true)]
    struct Test64BitConfig {
        /// Fixed-point world X coordinate.
        #[inspect(range(min = -1000, max = 1000, step = 1))]
        world_x_fp: i64,
        /// Large fixed-point coordinate exceeding i32 range.
        large_pos_fp: i64,
        /// Deterministic world seed.
        #[inspect(read_only)]
        seed: u64,
        /// Small unsigned counter.
        #[inspect(range(min = 0, max = 500, step = 10))]
        counter: u64,
    }

    #[test]
    fn inspect_value_i64_and_u64_support() {
        let mut app = App::new();
        app.insert_resource(Test64BitConfig {
            world_x_fp: -256,
            large_pos_fp: 6_371_000_000,
            seed: 0xDEAD_BEEF_CAFE_BABE,
            counter: 40,
        });
        app.register_inspectable_resource::<Test64BitConfig>();

        let snap = app
            .world()
            .resource::<InspectableRegistry>()
            .snapshot(app.world());
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].fields.len(), 4);
        assert_eq!(snap[0].fields[0].value, InspectorValue::Int(-256));
        assert_eq!(
            snap[0].fields[1].value,
            InspectorValue::ReadOnly("6371000000".into())
        );
        assert_eq!(
            snap[0].fields[2].kind,
            InspectorFieldKind::ReadOnlyBadge
        );
        assert_eq!(
            snap[0].fields[2].value,
            InspectorValue::ReadOnly(0xDEAD_BEEF_CAFE_BABE_u64.to_string())
        );
        assert_eq!(snap[0].fields[3].value, InspectorValue::Int(40));

        let applied = {
            let mut world = std::mem::take(app.world_mut());
            let res = world.resource_scope(|w, reg: Mut<InspectableRegistry>| {
                let a = reg.apply_edit(
                    w,
                    &InspectorEdit {
                        section_id: "test_64bit".into(),
                        field_id: "world_x_fp".into(),
                        value: InspectorValue::Int(-2000),
                    },
                );
                let b = reg.apply_edit(
                    w,
                    &InspectorEdit {
                        section_id: "test_64bit".into(),
                        field_id: "counter".into(),
                        value: InspectorValue::Int(120),
                    },
                );
                let ro = reg.apply_edit(
                    w,
                    &InspectorEdit {
                        section_id: "test_64bit".into(),
                        field_id: "seed".into(),
                        value: InspectorValue::Int(0),
                    },
                );
                (a, b, ro)
            });
            *app.world_mut() = world;
            res
        };
        assert_eq!(applied, (true, true, false));
        let cfg = app.world().resource::<Test64BitConfig>();
        assert_eq!(cfg.world_x_fp, -1000);
        assert_eq!(cfg.counter, 120);
        assert_eq!(cfg.seed, 0xDEAD_BEEF_CAFE_BABE);
    }
}
