//! World preset registry for switching scenes from the debug/editor panel.

use std::sync::{
    Arc,
    Mutex,
};

use bevy::prelude::Component;
use voxel_svo::{
    physics::ChunkColliderMap,
    VoxelWorld,
};

/// Marks transient entities spawned by a world preset (e.g. dynamic physics
/// test crates) so [`apply_registered_preset`] automatically despawns them
/// before loading another preset.
#[derive(Component, Debug, Default, Clone, Copy)]
pub struct PresetTransient;

/// A callback that paints a world preset into the Bevy ECS.
pub type WorldPresetFn = Arc<dyn Fn(&mut bevy::prelude::World) + Send + Sync>;

static PRESET_REGISTRY: Mutex<Vec<(String, WorldPresetFn)>> =
    Mutex::new(Vec::new());

/// Register selectable world presets before launching the app.
pub fn register_world_presets(
    presets: impl IntoIterator<
        Item = (
            impl Into<String>,
            impl Fn(&mut bevy::prelude::World) + Send + Sync + 'static,
        ),
    >
) {
    let mut reg = PRESET_REGISTRY.lock().unwrap();
    for (name, f) in presets {
        reg.push((name.into(), Arc::new(f)));
    }
}

/// Returns the names of all registered presets in registration order.
pub fn world_preset_names() -> Vec<String> {
    PRESET_REGISTRY
        .lock()
        .unwrap()
        .iter()
        .map(|(n, _)| n.clone())
        .collect()
}

/// Resets [`VoxelWorld`], despawns [`PresetTransient`] entities, schedules a
/// physics chunk-collider reset, and applies preset `index`.
pub fn apply_registered_preset(
    index: u32,
    world: &mut bevy::prelude::World,
) {
    let transient: Vec<bevy::prelude::Entity> = world
        .query_filtered::<bevy::prelude::Entity, bevy::prelude::With<PresetTransient>>()
        .iter(world)
        .collect();
    for entity in transient {
        world.despawn(entity);
    }

    if let Some(mut chunk_map) = world.get_resource_mut::<ChunkColliderMap>() {
        chunk_map.request_reset();
    }

    let max_depth = world.resource::<VoxelWorld>().max_depth;
    *world.resource_mut::<VoxelWorld>() = VoxelWorld::new(max_depth);
    let reg = PRESET_REGISTRY.lock().unwrap();
    if let Some((_, f)) = reg.get(index as usize) {
        let f = f.clone();
        drop(reg);
        f(world);
    }
}
