//! Capture and restore a complete Bevy [`World`] scene as a versioned
//! [`voxel_svo::SceneManifest`] (`.ctxscene` v2) referencing external `.svob`
//! assets in [`ui_shell::AssetStore`].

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
use ui_shell::{
    slugify_asset_uri,
    AssetStore,
    StorageBackend,
};
use voxel_svo::{
    content_hash_bytes,
    AssetBlueprint,
    SceneAssetRef,
    SceneCameraBookmark,
    SceneLight,
    SceneLightKind,
    SceneLoadError,
    SceneManifest,
    ScenePlayerSpawn,
    SceneVolumeInstance,
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VoxelWorld,
};

use super::state::BlueprintAssetCache;

/// Construct the workspace [`AssetStore`] with all shipped `.svob` blueprints
/// registered as fallback bytes for `wasm32` / portable runs (on Native, files
/// in `<workspace>/assets/blueprints/*.svob` on disk take precedence).
pub(crate) fn build_level_editor_asset_store() -> AssetStore {
    let mut store = AssetStore::new_workspace();
    store.register_shipped(
        "blueprints/stone_pillar.svob",
        include_bytes!("../../../../assets/blueprints/stone_pillar.svob"),
    );
    store.register_shipped(
        "blueprints/wood_crate.svob",
        include_bytes!("../../../../assets/blueprints/wood_crate.svob"),
    );
    store.register_shipped(
        "blueprints/showcase_crate.svob",
        include_bytes!("../../../../assets/blueprints/showcase_crate.svob"),
    );
    store.register_shipped(
        "blueprints/turret_base.svob",
        include_bytes!("../../../../assets/blueprints/turret_base.svob"),
    );
    store.register_shipped(
        "blueprints/turret_barrel.svob",
        include_bytes!("../../../../assets/blueprints/turret_barrel.svob"),
    );
    store.register_shipped(
        "blueprints/gothic_watchtower.svob",
        include_bytes!("../../../../assets/blueprints/gothic_watchtower.svob"),
    );
    store.register_shipped(
        "blueprints/heavy_mech_turret.svob",
        include_bytes!("../../../../assets/blueprints/heavy_mech_turret.svob"),
    );
    store.register_shipped(
        "blueprints/layered_pine_tree.svob",
        include_bytes!("../../../../assets/blueprints/layered_pine_tree.svob"),
    );
    store.register_shipped(
        "blueprints/rpg_player_knight.svob",
        include_bytes!("../../../../assets/blueprints/rpg_player_knight.svob"),
    );
    store.register_shipped(
        "blueprints/rpg_player_ranger.svob",
        include_bytes!("../../../../assets/blueprints/rpg_player_ranger.svob"),
    );
    store.register_shipped(
        "blueprints/rpg_enemy_brute.svob",
        include_bytes!("../../../../assets/blueprints/rpg_enemy_brute.svob"),
    );
    store.register_shipped(
        "blueprints/rpg_enemy_shaman.svob",
        include_bytes!("../../../../assets/blueprints/rpg_enemy_shaman.svob"),
    );
    store.register_shipped(
        "blueprints/rpg_cover_crate.svob",
        include_bytes!("../../../../assets/blueprints/rpg_cover_crate.svob"),
    );
    store
}

/// Load a [`VoxelVolumeAsset`] from `store` by relative `.svob` URI, preserving
/// `source_uri` provenance.
pub(crate) fn load_volume_asset_from_store(
    store: &AssetStore,
    uri: &str,
) -> Result<VoxelVolumeAsset, String> {
    let bytes = store.read_bytes(uri)?;
    let bp = AssetBlueprint::from_bytes(&bytes)
        .map_err(|e| format!("failed to decode '{uri}': {e}"))?;
    Ok(VoxelVolumeAsset::from_blueprint(&bp).with_source_uri(uri))
}

/// Snapshot the live `level-editor` world (terrain SVO, external `.svob`
/// `SceneAssetRef`s, dynamic `VoxelVolumeInstance` transforms & socket links,
/// lights, camera bookmarks, and `PlayerPawn` spawn) into a reference-based
/// [`SceneManifest`] v2.
///
/// Any CoW-forked or unsaved `VoxelVolumeAsset` is persisted into [`AssetStore`]
/// as a `.svob` file and referenced by URI so `.ctxscene` never duplicates
/// asset voxel payloads.
pub(super) fn capture_scene_manifest(
    world: &mut World,
    name: &str,
) -> SceneManifest {
    let mut manifest = SceneManifest::new(name, world.resource::<VoxelWorld>());
    manifest
        .metadata
        .push(("authored_by".into(), "level-editor".into()));

    // 1. Collect VoxelVolumeInstance entities and deduplicate their external .svob refs.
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
    let mut pending_saves: Vec<(AssetId<VoxelVolumeAsset>, String, Vec<u8>)> =
        Vec::new();

    for (idx, (_, inst_name, aid, tf, voxel_scale, tint, flags, parent)) in
        raw_instances.into_iter().enumerate()
    {
        let ref_id = if let Some(existing) = asset_id_map.get(&aid) {
            existing.clone()
        } else {
            let (existing_uri, is_dirty, bp_bytes) = {
                let Some(assets) =
                    world.get_resource::<Assets<VoxelVolumeAsset>>()
                else {
                    continue;
                };
                let Some(asset) = assets.get(aid) else {
                    continue;
                };
                let uri = asset.source_uri.clone();
                let dirty = asset.source_dirty;
                let bp = asset.to_blueprint(
                    slugify_asset_uri("", &inst_name, "svob")
                        .trim_end_matches(".svob")
                        .to_string(),
                    inst_name.clone(),
                    vec!["scene-instance".into()],
                );
                (uri, dirty, bp.to_bytes())
            };

            let (uri, hash) = match existing_uri {
                Some(u) if !is_dirty => {
                    let bytes = world
                        .get_resource::<AssetStore>()
                        .and_then(|s| s.read_bytes(&u).ok())
                        .unwrap_or_else(|| {
                            pending_saves.push((aid, u.clone(), bp_bytes.clone()));
                            bp_bytes.clone()
                        });
                    (u, content_hash_bytes(&bytes))
                },
                Some(u) => {
                    // Dirty edited asset with existing URI: persist updated bytes
                    // to a new variant URI so the original shipped .svob is not
                    // clobbered unexpectedly.
                    let base = u
                        .trim_start_matches("blueprints/")
                        .trim_end_matches(".svob");
                    let variant_uri = next_free_variant_uri(
                        world.get_resource::<AssetStore>(),
                        base,
                    );
                    let hash = content_hash_bytes(&bp_bytes);
                    pending_saves.push((aid, variant_uri.clone(), bp_bytes));
                    (variant_uri, hash)
                },
                None => {
                    let base = slugify_asset_uri("", &inst_name, "svob");
                    let base = base.trim_end_matches(".svob");
                    let new_uri = next_free_variant_uri(
                        world.get_resource::<AssetStore>(),
                        base,
                    );
                    let hash = content_hash_bytes(&bp_bytes);
                    pending_saves.push((aid, new_uri.clone(), bp_bytes));
                    (new_uri, hash)
                },
            };

            let new_id = format!("asset-{}", manifest.asset_refs.len());
            manifest.asset_refs.push(SceneAssetRef {
                asset_id: new_id.clone(),
                uri,
                content_hash: hash,
            });
            asset_id_map.insert(aid, new_id.clone());
            new_id
        };

        let parent_id = parent.and_then(|pe| entity_to_id.get(&pe).copied());
        manifest.instances.push(SceneVolumeInstance {
            id: idx as u32,
            name: inst_name,
            asset_id: ref_id,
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

    // Persist any newly forked/unsaved .svob assets into AssetStore and mark
    // their VoxelVolumeAsset provenance clean.
    for (aid, uri, bytes) in pending_saves {
        if let Some(mut store) = world.get_resource_mut::<AssetStore>() {
            let _ = store.write_bytes(&uri, &bytes);
        }
        if let Some(mut assets) =
            world.get_resource_mut::<Assets<VoxelVolumeAsset>>()
        {
            if let Some(asset) = assets.get_mut(aid) {
                asset.mark_saved(uri);
            }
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

fn next_free_variant_uri(store: Option<&AssetStore>, base: &str) -> String {
    let base = if base.is_empty() { "custom_asset" } else { base };
    let first = format!("blueprints/{base}.svob");
    let Some(store) = store else {
        return first;
    };
    if !store.exists(&first) {
        return first;
    }
    for n in 1..10_000u32 {
        let candidate = format!("blueprints/{base}_v{n}.svob");
        if !store.exists(&candidate) {
            return candidate;
        }
    }
    format!("blueprints/{base}_variant.svob")
}

/// Restore a reference-based [`SceneManifest`] v2 into the live `level-editor`
/// world. Resolves **every** external `.svob` URI in [`AssetStore`] before
/// mutating the world so missing assets fail cleanly without clobbering the
/// current scene.
pub(super) fn restore_scene_manifest(
    world: &mut World,
    manifest: &SceneManifest,
) -> Result<String, SceneLoadError> {
    manifest.validate_refs().map_err(SceneLoadError::Manifest)?;
    let loaded_world = manifest
        .decode_world()
        .map_err(SceneLoadError::Manifest)?;
    let node_count = loaded_world.nodes.len();

    // 1. Resolve all external .svob asset references atomically before mutating.
    let mut resolved_assets: Vec<(String, String, VoxelVolumeAsset)> =
        Vec::with_capacity(manifest.asset_refs.len());
    let mut missing_uris: Vec<String> = Vec::new();
    {
        let store = world.get_resource::<AssetStore>();
        for aref in &manifest.asset_refs {
            let loaded = store
                .ok_or_else(|| format!("AssetStore unavailable for '{}'", aref.uri))
                .and_then(|s| load_volume_asset_from_store(s, &aref.uri));
            match loaded {
                Ok(asset) => resolved_assets.push((
                    aref.asset_id.clone(),
                    aref.uri.clone(),
                    asset,
                )),
                Err(_) => missing_uris.push(aref.uri.clone()),
            }
        }
    }
    if !missing_uris.is_empty() {
        return Err(SceneLoadError::MissingAssets(missing_uris));
    }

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

    // Insert resolved external .svob assets into Assets<VoxelVolumeAsset>.
    let mut bp_handles: HashMap<String, Handle<VoxelVolumeAsset>> =
        HashMap::new();
    for (asset_id, uri, asset) in resolved_assets {
        if let Some(mut assets) =
            world.get_resource_mut::<Assets<VoxelVolumeAsset>>()
        {
            let handle = assets.add(asset);
            bp_handles.insert(asset_id, handle.clone());
            if let Some(mut cache) =
                world.get_resource_mut::<BlueprintAssetCache>()
            {
                cache.handles.insert(uri, handle);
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

/// Decode a v2 [`SceneManifest`] (`.ctxscene`) and restore it into `world`,
/// requiring every referenced `.svob` asset to resolve in [`AssetStore`].
pub(super) fn restore_scene_bytes(
    world: &mut World,
    bytes: &[u8],
) -> Result<String, SceneLoadError> {
    let manifest =
        SceneManifest::from_bytes(bytes).map_err(SceneLoadError::Manifest)?;
    restore_scene_manifest(world, &manifest)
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
    fn capture_and_restore_scene_manifest_v2_round_trip_in_bevy_world() {
        let mut world = World::new();
        let mut vw = VoxelWorld::new(5);
        let mat = VoxelMaterial::new(180, 120, 80, 16);
        vw.set_voxel(IVec3::new(2, 1, 2), mat);
        world.insert_resource(vw);
        world.insert_resource(AssetStore::new_memory());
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

        let manifest = capture_scene_manifest(&mut world, "Unit Scene");
        assert_eq!(manifest.asset_refs.len(), 1);
        assert!(manifest.asset_refs[0].uri.ends_with(".svob"));
        let bytes = manifest.to_bytes();

        // Wipe world and entities, then restore from AssetStore-backed .svob ref.
        *world.resource_mut::<VoxelWorld>() = VoxelWorld::new(5);
        let msg = restore_scene_bytes(&mut world, &bytes)
            .expect("restore scene v2");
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

        // Missing .svob asset must fail cleanly without clobbering live world.
        world.insert_resource(AssetStore::new_memory());
        let err = restore_scene_bytes(&mut world, &bytes).unwrap_err();
        assert!(matches!(err, SceneLoadError::MissingAssets(uris) if uris.len() == 1));
        assert_eq!(
            world.resource::<VoxelWorld>().get_voxel(IVec3::new(2, 1, 2)),
            Some(mat),
            "failed load must not clobber existing VoxelWorld"
        );
    }
}
