//! Capture and restore a complete Bevy [`World`] scene as a versioned
//! [`voxel_svo::SceneManifest`] (`.ctxscene`).

use std::collections::HashMap;

use bevy::prelude::*;
use editor_tools::{
    camera_rig::{
        CameraBookmark,
        CameraModeKind,
        CameraRigSettings,
    },
    character::PlayerPawn,
    TransformUndoStack,
    VoxelUndoStack,
};
use kernel_introspect::SelectedEntities;
use voxel_svo::{
    SceneCameraBookmark,
    SceneLight,
    SceneLightKind,
    SceneManifest,
    ScenePlayerSpawn,
    SceneVolumeInstance,
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VoxelWorld,
};

use super::state::BlueprintAssetCache;

/// Snapshot the live `level-editor` world (terrain SVO, deduplicated
/// `VoxelVolumeInstance` blueprints & socket links, lights, camera bookmarks,
/// and `PlayerPawn` spawn) into a self-contained [`SceneManifest`].
pub(super) fn capture_scene_manifest(
    world: &mut World,
    name: &str,
) -> SceneManifest {
    let mut manifest = SceneManifest::new(name, world.resource::<VoxelWorld>());
    manifest
        .metadata
        .push(("authored_by".into(), "level-editor".into()));

    // 1. Collect VoxelVolumeInstance entities and deduplicate their assets.
    let mut entity_to_id: HashMap<Entity, u32> = HashMap::new();
    let raw_instances: Vec<(
        Entity,
        String,
        AssetId<VoxelVolumeAsset>,
        Transform,
        f32,
        [f32; 4],
        u32,
        Option<Entity>,
    )> = {
        let mut q = world.query::<(
            Entity,
            Option<&Name>,
            &Transform,
            &VoxelVolumeInstance,
            Option<&ChildOf>,
        )>();
        q.iter(world)
            .enumerate()
            .map(|(idx, (e, name, tf, inst, parent))| {
                entity_to_id.insert(e, idx as u32);
                (
                    e,
                    name.map(|n| n.as_str().to_string())
                        .unwrap_or_else(|| format!("Volume {idx}")),
                    inst.asset.id(),
                    *tf,
                    inst.voxel_scale,
                    inst.tint,
                    inst.flags,
                    parent.map(|p| p.parent()),
                )
            })
            .collect()
    };

    let mut asset_id_map: HashMap<AssetId<VoxelVolumeAsset>, String> =
        HashMap::new();
    if let Some(assets) = world.get_resource::<Assets<VoxelVolumeAsset>>() {
        for (idx, (_, inst_name, aid, tf, voxel_scale, tint, flags, parent)) in
            raw_instances.into_iter().enumerate()
        {
            let bp_id = if let Some(existing) = asset_id_map.get(&aid) {
                existing.clone()
            } else {
                let Some(asset) = assets.get(aid) else {
                    continue;
                };
                let new_id = format!("scene-asset-{}", manifest.blueprints.len());
                let bp = asset.to_blueprint(
                    new_id.clone(),
                    inst_name.clone(),
                    vec!["scene-instance".into()],
                );
                manifest.blueprints.push(bp);
                asset_id_map.insert(aid, new_id.clone());
                new_id
            };

            let parent_id = parent.and_then(|pe| entity_to_id.get(&pe).copied());
            manifest.instances.push(SceneVolumeInstance {
                id: idx as u32,
                name: inst_name,
                asset_id: bp_id,
                translation: tf.translation.to_array(),
                rotation: tf.rotation.to_array(),
                scale: tf.scale.to_array(),
                voxel_scale,
                tint,
                flags,
                parent_id,
                socket_name: None,
            });
        }
    }

    // 2. Collect DirectionalLight & PointLight entities.
    {
        let mut q =
            world.query::<(Option<&Name>, &Transform, &DirectionalLight)>();
        for (name, tf, light) in q.iter(world) {
            let lin = light.color.to_linear();
            manifest.lights.push(SceneLight {
                name: name
                    .map(|n| n.as_str().to_string())
                    .unwrap_or_else(|| "Directional Light".into()),
                kind: SceneLightKind::Directional,
                translation: tf.translation.to_array(),
                rotation: tf.rotation.to_array(),
                color: [lin.red, lin.green, lin.blue],
                intensity: light.illuminance,
                shadows_enabled: light.shadows_enabled,
            });
        }
    }
    {
        let mut q = world.query::<(Option<&Name>, &Transform, &PointLight)>();
        for (name, tf, light) in q.iter(world) {
            let lin = light.color.to_linear();
            manifest.lights.push(SceneLight {
                name: name
                    .map(|n| n.as_str().to_string())
                    .unwrap_or_else(|| "Point Light".into()),
                kind: SceneLightKind::Point,
                translation: tf.translation.to_array(),
                rotation: tf.rotation.to_array(),
                color: [lin.red, lin.green, lin.blue],
                intensity: light.intensity,
                shadows_enabled: light.shadows_enabled,
            });
        }
    }

    // 3. Collect Camera Bookmarks.
    if let Some(rig) = world.get_resource::<CameraRigSettings>() {
        for bm in &rig.bookmarks {
            manifest.camera_bookmarks.push(SceneCameraBookmark {
                name: bm.name.clone(),
                position: bm.position.to_array(),
                yaw: bm.yaw,
                pitch: bm.pitch,
                fov_degrees: rig.fov_degrees,
            });
        }
    }

    // 4. Collect PlayerPawn spawn pose.
    {
        let mut q = world.query::<(&Transform, &PlayerPawn)>();
        if let Some((tf, pawn)) = q.iter(world).next() {
            let (yaw, _, _) = tf.rotation.to_euler(EulerRot::YXZ);
            manifest.player_spawn = Some(ScenePlayerSpawn {
                translation: tf.translation.to_array(),
                yaw,
                eye_height: pawn.eye_height,
            });
        }
    }

    manifest
}

/// Restore a [`SceneManifest`] into the live `level-editor` world.
pub(super) fn restore_scene_manifest(
    world: &mut World,
    manifest: &SceneManifest,
) -> Result<String, String> {
    let loaded_world = manifest
        .decode_world()
        .map_err(|e| format!("failed to decode world SVO: {e}"))?;
    let node_count = loaded_world.nodes.len();

    if let Some(mut chunk_map) =
        world.get_resource_mut::<voxel_svo::physics::ChunkColliderMap>()
    {
        chunk_map.request_reset();
    }
    *world.resource_mut::<VoxelWorld>() = loaded_world;
    if let Some(mut undo) = world.get_resource_mut::<VoxelUndoStack>() {
        undo.clear();
    }
    if let Some(mut t_undo) = world.get_resource_mut::<TransformUndoStack>() {
        t_undo.clear();
    }
    if let Some(mut sel) = world.get_resource_mut::<SelectedEntities>() {
        sel.clear_all();
    }

    // Despawn existing dynamic VoxelVolumeInstance entities before spawning loaded ones.
    let existing_instances: Vec<Entity> = {
        let mut q = world.query_filtered::<Entity, With<VoxelVolumeInstance>>();
        q.iter(world).collect()
    };
    for e in existing_instances {
        if world.get_entity(e).is_ok() {
            world.despawn(e);
        }
    }

    // Load deduplicated AssetBlueprints into Assets<VoxelVolumeAsset>.
    let mut bp_handles: HashMap<String, Handle<VoxelVolumeAsset>> =
        HashMap::new();
    for bp in &manifest.blueprints {
        let asset = VoxelVolumeAsset::from_blueprint(bp);
        if let Some(mut assets) =
            world.get_resource_mut::<Assets<VoxelVolumeAsset>>()
        {
            let handle = assets.add(asset);
            bp_handles.insert(bp.id.clone(), handle.clone());
            if let Some(mut cache) =
                world.get_resource_mut::<BlueprintAssetCache>()
            {
                cache.handles.insert(bp.id.clone(), handle);
            }
        }
    }

    // Pass 1: spawn all instances.
    let mut id_to_entity: HashMap<u32, Entity> = HashMap::new();
    let mut pending_parents: Vec<(Entity, u32)> = Vec::new();
    for inst in &manifest.instances {
        let Some(handle) = bp_handles.get(&inst.asset_id).cloned() else {
            continue;
        };
        let mut comp = VoxelVolumeInstance::new(handle);
        comp.voxel_scale = inst.voxel_scale;
        comp.tint = inst.tint;
        comp.flags = inst.flags;

        let tf = Transform {
            translation: Vec3::from_array(inst.translation),
            rotation: Quat::from_array(inst.rotation).normalize(),
            scale: Vec3::from_array(inst.scale),
        };
        let e = world.spawn((Name::new(inst.name.clone()), tf, comp)).id();
        id_to_entity.insert(inst.id, e);
        if let Some(pid) = inst.parent_id {
            pending_parents.push((e, pid));
        }
    }

    // Pass 2: re-link socket parent/child hierarchy.
    for (child, pid) in pending_parents {
        if let Some(&parent) = id_to_entity.get(&pid) {
            world.entity_mut(child).insert(ChildOf(parent));
        }
    }

    // Restore primary DirectionalLight if present in manifest.
    if let Some(dir_spec) = manifest
        .lights
        .iter()
        .find(|l| l.kind == SceneLightKind::Directional)
    {
        let existing_dir = {
            let mut q =
                world.query_filtered::<Entity, With<DirectionalLight>>();
            q.iter(world).next()
        };
        let tf = Transform {
            translation: Vec3::from_array(dir_spec.translation),
            rotation: Quat::from_array(dir_spec.rotation).normalize(),
            scale: Vec3::ONE,
        };
        let color = Color::linear_rgb(
            dir_spec.color[0],
            dir_spec.color[1],
            dir_spec.color[2],
        );
        if let Some(e) = existing_dir {
            if let Some(mut t) = world.get_mut::<Transform>(e) {
                *t = tf;
            }
            if let Some(mut l) = world.get_mut::<DirectionalLight>(e) {
                l.color = color;
                l.illuminance = dir_spec.intensity;
                l.shadows_enabled = dir_spec.shadows_enabled;
            }
        }
    }

    // Restore Camera Bookmarks.
    if !manifest.camera_bookmarks.is_empty() {
        if let Some(mut rig) = world.get_resource_mut::<CameraRigSettings>() {
            rig.bookmarks = manifest
                .camera_bookmarks
                .iter()
                .map(|bm| CameraBookmark {
                    name: bm.name.clone(),
                    position: Vec3::from_array(bm.position),
                    yaw: bm.yaw,
                    pitch: bm.pitch,
                    mode: CameraModeKind::FreeFly,
                })
                .collect();
        }
    }

    // Restore PlayerPawn spawn pose.
    if let Some(ps) = &manifest.player_spawn {
        let pawn_entity = {
            let mut q = world.query_filtered::<Entity, With<PlayerPawn>>();
            q.iter(world).next()
        };
        if let Some(e) = pawn_entity {
            if let Some(mut tf) = world.get_mut::<Transform>(e) {
                tf.translation = Vec3::from_array(ps.translation);
                tf.rotation = Quat::from_rotation_y(ps.yaw);
            }
            if let Some(mut pawn) = world.get_mut::<PlayerPawn>(e) {
                pawn.eye_height = ps.eye_height;
                pawn.vertical_velocity = 0.0;
            }
        }
    }

    Ok(format!(
        "Loaded scene '{}' ({node_count} nodes, {} instances, {} lights)",
        manifest.name,
        manifest.instances.len(),
        manifest.lights.len(),
    ))
}

/// Decode either a v1 [`SceneManifest`] (`.ctxscene`) or fall back to a legacy
/// raw `.svo` [`VoxelWorld`] byte buffer.
pub(super) fn restore_scene_or_legacy_svo(
    world: &mut World,
    bytes: &[u8],
) -> Result<String, String> {
    if bytes.starts_with(b"CTXS") {
        let manifest = SceneManifest::from_bytes(bytes)
            .map_err(|e| format!("SceneManifest decode error: {e}"))?;
        return restore_scene_manifest(world, &manifest);
    }

    let loaded = VoxelWorld::from_bytes(bytes)
        .map_err(|e| format!("Legacy SVO decode error: {e:?}"))?;
    let node_count = loaded.nodes.len();
    if let Some(mut chunk_map) =
        world.get_resource_mut::<voxel_svo::physics::ChunkColliderMap>()
    {
        chunk_map.request_reset();
    }
    *world.resource_mut::<VoxelWorld>() = loaded;
    if let Some(mut undo) = world.get_resource_mut::<VoxelUndoStack>() {
        undo.clear();
    }
    Ok(format!("Loaded legacy .svo ({node_count} nodes)"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_svo::{
        AssetBlueprint,
        BlueprintSocket,
        VoxelMaterial,
    };

    #[test]
    fn capture_and_restore_scene_manifest_round_trip_in_bevy_world() {
        let mut world = World::new();
        let mut vw = VoxelWorld::new(5);
        let mat = VoxelMaterial::new(180, 120, 80, 16);
        vw.set_voxel(IVec3::new(2, 1, 2), mat);
        world.insert_resource(vw);
        world.init_resource::<Assets<VoxelVolumeAsset>>();
        world.init_resource::<BlueprintAssetCache>();
        world.init_resource::<CameraRigSettings>();
        world.init_resource::<VoxelUndoStack>();
        world.init_resource::<TransformUndoStack>();
        world.init_resource::<SelectedEntities>();

        let bp = AssetBlueprint::from_world_region(
            world.resource::<VoxelWorld>(),
            IVec3::new(2, 1, 2),
            IVec3::new(2, 1, 2),
            "block-1",
            "Block",
            vec![],
            vec![BlueprintSocket {
                name: "top".into(),
                kind: "mount".into(),
                local_pos: [0.5, 1.0, 0.5],
                local_forward: [0.0, 1.0, 0.0],
            }],
        )
        .unwrap();
        let handle = world
            .resource_mut::<Assets<VoxelVolumeAsset>>()
            .add(VoxelVolumeAsset::from_blueprint(&bp));
        let parent = world
            .spawn((
                Name::new("Parent Block"),
                Transform::from_xyz(5.0, 2.0, 6.0),
                VoxelVolumeInstance::new(handle.clone()),
            ))
            .id();
        world.spawn((
            Name::new("Child Block"),
            Transform::from_xyz(0.5, 1.0, 0.5),
            VoxelVolumeInstance::new(handle),
            ChildOf(parent),
        ));
        world.spawn((
            Name::new("Player Character"),
            Transform::from_xyz(3.0, 4.0, 5.0),
            PlayerPawn {
                eye_height: 0.72,
                vertical_velocity: 0.0,
            },
        ));

        let bytes = capture_scene_manifest(&mut world, "Unit Scene").to_bytes();

        // Wipe world and entities, then restore.
        *world.resource_mut::<VoxelWorld>() = VoxelWorld::new(5);
        let msg = restore_scene_or_legacy_svo(&mut world, &bytes)
            .expect("restore scene");
        assert!(msg.contains("Unit Scene"));
        assert_eq!(
            world.resource::<VoxelWorld>().get_voxel(IVec3::new(2, 1, 2)),
            Some(mat)
        );
        let mut q = world.query::<(&Name, &VoxelVolumeInstance, Option<&ChildOf>)>();
        let restored: Vec<_> = q.iter(&world).collect();
        assert_eq!(restored.len(), 2);
        assert_eq!(restored.iter().filter(|(_, _, p)| p.is_some()).count(), 1);

        let mut pq = world.query::<(&Transform, &PlayerPawn)>();
        let (ptf, ppawn) = pq.single(&world).unwrap();
        assert!((ptf.translation - Vec3::new(3.0, 4.0, 5.0)).length() < 1e-4);
        assert!((ppawn.eye_height - 0.72).abs() < 1e-4);
    }
}
