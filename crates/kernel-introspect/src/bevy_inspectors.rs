//! Standard Bevy component inspector adapters (`Transform`, and optional
//! `DirectionalLight` under the `bevy_light` feature) so every app using
//! `kernel-introspect` + `ui-shell::PropertyGrid` gets consistent entity
//! inspection without duplicating boilerplate.

use bevy::prelude::*;

use crate::inspector::{
    InspectableRegistry,
    InspectorField,
    InspectorFieldKind,
    InspectorValue,
};
use crate::selection::SelectedEntities;

/// Registers the standard `selected_transform` section for the primary entity
/// in [`SelectedEntities`].
pub fn register_selected_transform_inspector(
    registry: &mut InspectableRegistry
) {
    registry.register_section(
        "selected_transform",
        "Selected Transform",
        true,
        |world| {
            let Some(entity) = world
                .get_resource::<SelectedEntities>()
                .and_then(SelectedEntities::primary)
            else {
                return Vec::new();
            };
            let Some(tf) = world.get::<Transform>(entity) else {
                return Vec::new();
            };
            let (rx, ry, rz) = tf.rotation.to_euler(EulerRot::XYZ);
            vec![
                InspectorField {
                    id: "translation".into(),
                    label: "Position".into(),
                    tooltip:
                        "World-space XYZ translation of the selected entity."
                            .into(),
                    kind: InspectorFieldKind::Vec3 { step: 0.5 },
                    value: InspectorValue::Vec3([
                        tf.translation.x,
                        tf.translation.y,
                        tf.translation.z,
                    ]),
                },
                InspectorField {
                    id: "rotation_deg".into(),
                    label: "Rotation (deg)".into(),
                    tooltip: "Local XYZ Euler rotation in degrees of the selected entity."
                        .into(),
                    kind: InspectorFieldKind::Vec3 { step: 5.0 },
                    value: InspectorValue::Vec3([
                        (rx.to_degrees() * 10.0).round() / 10.0,
                        (ry.to_degrees() * 10.0).round() / 10.0,
                        (rz.to_degrees() * 10.0).round() / 10.0,
                    ]),
                },
                InspectorField {
                    id: "scale".into(),
                    label: "Scale".into(),
                    tooltip: "Local XYZ scale multiplier of the selected entity."
                        .into(),
                    kind: InspectorFieldKind::Vec3 { step: 0.1 },
                    value: InspectorValue::Vec3([
                        tf.scale.x, tf.scale.y, tf.scale.z,
                    ]),
                },
            ]
        },
        |world, field_id, value| {
            let Some(entity) = world
                .get_resource::<SelectedEntities>()
                .and_then(SelectedEntities::primary)
            else {
                return false;
            };
            let Some(mut tf) = world.get_mut::<Transform>(entity) else {
                return false;
            };
            match (field_id, value) {
                ("translation", InspectorValue::Vec3([x, y, z])) => {
                    tf.translation = Vec3::new(*x, *y, *z);
                    true
                },
                ("rotation_deg", InspectorValue::Vec3([x, y, z])) => {
                    tf.rotation = Quat::from_euler(
                        EulerRot::XYZ,
                        x.to_radians(),
                        y.to_radians(),
                        z.to_radians(),
                    );
                    true
                },
                ("scale", InspectorValue::Vec3([x, y, z])) => {
                    tf.scale = Vec3::new(x.max(0.01), y.max(0.01), z.max(0.01));
                    true
                },
                _ => false,
            }
        },
    );
}

/// Registers the `selected_directional_light` section for the primary entity
/// in [`SelectedEntities`].
#[cfg(feature = "bevy_light")]
pub fn register_selected_directional_light_inspector(
    registry: &mut InspectableRegistry
) {
    registry.register_section(
        "selected_directional_light",
        "Directional Light",
        true,
        |world| {
            let Some(entity) = world
                .get_resource::<SelectedEntities>()
                .and_then(SelectedEntities::primary)
            else {
                return Vec::new();
            };
            let Some(light) = world.get::<DirectionalLight>(entity) else {
                return Vec::new();
            };
            vec![
                InspectorField {
                    id: "illuminance".into(),
                    label: "Illuminance".into(),
                    tooltip: "Directional sun illuminance in lux.".into(),
                    kind: InspectorFieldKind::FloatScrubber {
                        min: 0.0,
                        max: 100_000.0,
                        step: 500.0,
                    },
                    value: InspectorValue::Float(light.illuminance),
                },
                InspectorField {
                    id: "shadows_enabled".into(),
                    label: "Shadows".into(),
                    tooltip:
                        "Enable shadow map casting for this directional light."
                            .into(),
                    kind: InspectorFieldKind::Toggle,
                    value: InspectorValue::Bool(light.shadows_enabled),
                },
            ]
        },
        |world, field_id, value| {
            let Some(entity) = world
                .get_resource::<SelectedEntities>()
                .and_then(SelectedEntities::primary)
            else {
                return false;
            };
            let Some(mut light) = world.get_mut::<DirectionalLight>(entity)
            else {
                return false;
            };
            match (field_id, value) {
                ("illuminance", InspectorValue::Float(v)) => {
                    light.illuminance = *v;
                    true
                },
                ("shadows_enabled", InspectorValue::Bool(b)) => {
                    light.shadows_enabled = *b;
                    true
                },
                _ => false,
            }
        },
    );
}

/// Registers all enabled standard Bevy component inspectors (`Transform`, and
/// `DirectionalLight` when the `bevy_light` feature is enabled).
pub fn register_standard_bevy_inspectors(registry: &mut InspectableRegistry) {
    register_selected_transform_inspector(registry);
    #[cfg(feature = "bevy_light")]
    register_selected_directional_light_inspector(registry);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspector::InspectorEdit;

    #[test]
    fn selected_transform_inspector_round_trips_translation_and_scale() {
        let mut world = World::new();
        let mut registry = InspectableRegistry::default();
        register_standard_bevy_inspectors(&mut registry);

        let ent = world.spawn(Transform::from_xyz(1.0, 2.0, 3.0)).id();
        let mut sel = SelectedEntities::default();
        sel.select_single(ent);
        world.insert_resource(sel);

        let sections = registry.snapshot(&world);
        let tf_sec = sections
            .iter()
            .find(|s| s.id == "selected_transform")
            .expect("selected_transform section");
        assert_eq!(tf_sec.fields.len(), 3);

        assert!(registry.apply_edit(
            &mut world,
            &InspectorEdit {
                section_id: "selected_transform".into(),
                field_id: "translation".into(),
                value: InspectorValue::Vec3([10.0, 20.0, 30.0]),
            },
        ));
        assert!(registry.apply_edit(
            &mut world,
            &InspectorEdit {
                section_id: "selected_transform".into(),
                field_id: "scale".into(),
                value: InspectorValue::Vec3([0.0, 2.0, 3.0]),
            },
        ));

        let tf = world.get::<Transform>(ent).unwrap();
        assert_eq!(tf.translation, Vec3::new(10.0, 20.0, 30.0));
        assert_eq!(tf.scale, Vec3::new(0.01, 2.0, 3.0));
    }
}
