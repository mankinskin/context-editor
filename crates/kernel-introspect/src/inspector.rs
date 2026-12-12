//! Reflection/descriptor-driven parameter & entity inspector registry.

use bevy::prelude::*;

/// Typed value carried in an [`InspectorField`] snapshot or [`InspectorEdit`].
#[derive(Clone, Debug, PartialEq)]
pub enum InspectorValue {
    Float(f32),
    Int(i32),
    Bool(bool),
    Enum(String),
    Color([f32; 4]),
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
    Toggle,
    Select {
        options: Vec<String>,
    },
    ColorSwatch,
    ReadOnlyBadge,
}

/// One inspectable field inside an [`InspectorSection`].
#[derive(Clone, Debug, PartialEq)]
pub struct InspectorField {
    pub id: String,
    pub label: String,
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
        (InspectorFieldKind::ColorSwatch, InspectorValue::Color(rgba)) => {
            InspectorValue::Color([
                rgba[0].clamp(0.0, 1.0),
                rgba[1].clamp(0.0, 1.0),
                rgba[2].clamp(0.0, 1.0),
                rgba[3].clamp(0.0, 1.0),
            ])
        },
        _ => value.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct TestRenderConfig {
        exposure: f32,
        wireframe: bool,
    }

    #[test]
    fn snapshot_edit_and_bounds_clamping_round_trip() {
        let mut world = World::new();
        world.insert_resource(TestRenderConfig {
            exposure: 1.0,
            wireframe: false,
        });

        let mut registry = InspectableRegistry::default();
        registry.register_section(
            "test_render",
            "Test Render",
            true,
            |w| {
                let Some(cfg) = w.get_resource::<TestRenderConfig>() else {
                    return Vec::new();
                };
                vec![
                    InspectorField {
                        id: "exposure".into(),
                        label: "Exposure".into(),
                        kind: InspectorFieldKind::Slider {
                            min: 0.1,
                            max: 4.0,
                            step: 0.1,
                        },
                        value: InspectorValue::Float(cfg.exposure),
                    },
                    InspectorField {
                        id: "wireframe".into(),
                        label: "Wireframe".into(),
                        kind: InspectorFieldKind::Toggle,
                        value: InspectorValue::Bool(cfg.wireframe),
                    },
                ]
            },
            |w, field_id, val| {
                let Some(mut cfg) = w.get_resource_mut::<TestRenderConfig>()
                else {
                    return false;
                };
                match (field_id, val) {
                    ("exposure", InspectorValue::Float(v)) => {
                        cfg.exposure = *v;
                        true
                    },
                    ("wireframe", InspectorValue::Bool(b)) => {
                        cfg.wireframe = *b;
                        true
                    },
                    _ => false,
                }
            },
        );

        let snap = registry.snapshot(&world);
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].fields.len(), 2);

        // Out-of-range float edit is clamped to max (4.0).
        let applied = registry.apply_edit(
            &mut world,
            &InspectorEdit {
                section_id: "test_render".into(),
                field_id: "exposure".into(),
                value: InspectorValue::Float(99.0),
            },
        );
        assert!(applied);
        assert!((world.resource::<TestRenderConfig>().exposure - 4.0).abs() < 1e-6);

        // Toggle edit mutates bool.
        assert!(registry.apply_edit(
            &mut world,
            &InspectorEdit {
                section_id: "test_render".into(),
                field_id: "wireframe".into(),
                value: InspectorValue::Bool(true),
            },
        ));
        assert!(world.resource::<TestRenderConfig>().wireframe);

        // Unknown field returns false.
        assert!(!registry.apply_edit(
            &mut world,
            &InspectorEdit {
                section_id: "test_render".into(),
                field_id: "nonexistent".into(),
                value: InspectorValue::Bool(false),
            },
        ));
    }
}
