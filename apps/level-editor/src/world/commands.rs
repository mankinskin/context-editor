use bevy::prelude::*;
use editor_tools::{
    apply_registered_preset,
    bake_entity_to_world,
    camera_rig::{
        CameraModeKind,
        CameraRigSettings,
    },
    core::{
        EditorState,
        EditorTool,
        VoxelHit,
    },
    cut_voxel_region,
    detach_voxel_region_to_entity,
    fill_voxel_region,
    mirror_voxel_region,
    rotate_voxel_region_y90,
    world_preset_names,
    EditorToolAction,
    GizmoMode,
    GizmoSettings,
    LevelEditorAction,
    MirrorAxis,
    TransformUndoStack,
    VoxelClipboard,
    VoxelUndoStack,
};
use kernel_input::{
    AppAction,
    GlobalAction,
    KeymapProfile,
};
use kernel_introspect::{
    CapturedLogLevel,
    FrameMetrics,
    Inspectable,
    InspectableRegistry,
    InspectorField,
    LogRingBuffer,
    SelectedEntities,
};
use ui_shell::{
    slugify_asset_uri,
    AssetStore,
    LogEntry,
    LogLevel,
    PaletteAction,
    StorageBackend,
    UiCommandSender,
    UiCommands,
    UiState,
};
use voxel_render::VoxelRenderSettings;
use voxel_svo::VoxelWorld;

use super::state::{
    BlueprintAssetCache,
    BlueprintEntry,
    LevelEditorCommand,
    LevelEditorSnapshot,
    SavedSvoSlot,
    SceneEntityEntry,
    SimArchetypeEntry,
    SurfaceReadoutSnapshot,
    TelemetrySnapshot,
    TelemetryThrottle,
};
use super::{
    LEVEL_EDITOR_EDIT_SCENE,
    LEVEL_EDITOR_PLAY_SCENE,
};

pub(super) fn process_editor_hud_commands(world: &mut World) {
    let drained = match world.get_resource::<UiCommands<LevelEditorCommand>>() {
        Some(cmds) => cmds.drain(),
        None => return,
    };
    if drained.is_empty() {
        return;
    }

    for cmd in drained {
        match cmd {
            LevelEditorCommand::ToggleEditMode => {
                let enabled = {
                    let mut editor = world.resource_mut::<EditorState>();
                    editor.enabled = !editor.enabled;
                    editor.enabled
                };
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "editor",
                    if enabled {
                        "Switched to EDIT mode"
                    } else {
                        "Switched to PLAY mode"
                    },
                );
            },
            LevelEditorCommand::SetTool(tool) => {
                world.resource_mut::<EditorState>().active_tool = tool;
                let label = match tool {
                    EditorTool::Select => "Select",
                    EditorTool::BoxSelect => "Box Select",
                    EditorTool::Paint => "Paint",
                    EditorTool::Carve => "Carve",
                };
                world.resource_mut::<SavedSvoSlot>().status =
                    format!("Tool: {label}");
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "editor",
                    format!("Tool: {label}"),
                );
            },
            LevelEditorCommand::SetGizmoMode(mode) => {
                world.resource_mut::<GizmoSettings>().mode = mode;
                let msg = format!("Gizmo: {}", mode.label());
                world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "gizmo",
                    msg,
                );
            },
            LevelEditorCommand::Undo => {
                let prefer_transform = world
                    .resource::<SelectedEntities>()
                    .primary()
                    .is_some()
                    || world.resource::<VoxelUndoStack>().undo_len() == 0;
                let t_undone = if prefer_transform {
                    world.resource_scope(
                        |world, mut t_undo: Mut<TransformUndoStack>| {
                            t_undo.undo_world(world)
                        },
                    )
                } else {
                    false
                };
                if t_undone {
                    world.resource_mut::<SavedSvoSlot>().status =
                        "Undid transform".to_string();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "undo",
                        "Undid transform",
                    );
                } else {
                    let undone = VoxelUndoStack::undo_exclusive(world);
                    if undone {
                        world.resource_mut::<SavedSvoSlot>().status =
                            "Undid last stroke".to_string();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "undo",
                            "Undid last stroke",
                        );
                    }
                }
            },
            LevelEditorCommand::Redo => {
                let prefer_transform = world
                    .resource::<SelectedEntities>()
                    .primary()
                    .is_some()
                    || world.resource::<VoxelUndoStack>().redo_len() == 0;
                let t_redone = if prefer_transform {
                    world.resource_scope(
                        |world, mut t_undo: Mut<TransformUndoStack>| {
                            t_undo.redo_world(world)
                        },
                    )
                } else {
                    false
                };
                if t_redone {
                    world.resource_mut::<SavedSvoSlot>().status =
                        "Redid transform".to_string();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "undo",
                        "Redid transform",
                    );
                } else {
                    let redone = VoxelUndoStack::redo_exclusive(world);
                    if redone {
                        world.resource_mut::<SavedSvoSlot>().status =
                            "Redid stroke".to_string();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "undo",
                            "Redid stroke",
                        );
                    }
                }
            },
            LevelEditorCommand::SaveSvo => {
                let manifest =
                    super::scene_io::capture_scene_manifest(world, "Level Scene");
                let bytes = manifest.to_bytes();
                let kb = bytes.len() as f32 / 1024.0;
                #[cfg(not(target_arch = "wasm32"))]
                let file_note = match ui_shell::file_io::save_file_bytes(
                    "scene.ctxscene",
                    &bytes,
                ) {
                    Ok(note) => format!(" ({note})"),
                    Err(_) => String::new(),
                };
                #[cfg(target_arch = "wasm32")]
                let file_note = "";
                let msg = format!(
                    "Saved scene {:.1} KB ({} instances){file_note}",
                    kb,
                    manifest.instances.len()
                );
                {
                    let mut slot = world.resource_mut::<SavedSvoSlot>();
                    slot.status = msg.clone();
                    slot.bytes = Some(bytes);
                }
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "scene_io",
                    msg,
                );
            },
            LevelEditorCommand::ExportSceneFile => {
                let manifest =
                    super::scene_io::capture_scene_manifest(world, "Level Scene");
                let bytes = manifest.to_bytes();
                let kb = bytes.len() as f32 / 1024.0;
                let note = match ui_shell::file_io::save_file_bytes(
                    "scene.ctxscene",
                    &bytes,
                ) {
                    Ok(n) => n,
                    Err(e) => e,
                };
                let msg = format!("Exported scene {:.1} KB ({note})", kb);
                {
                    let mut slot = world.resource_mut::<SavedSvoSlot>();
                    slot.status = msg.clone();
                    slot.bytes = Some(bytes);
                }
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "scene_io",
                    msg,
                );
            },
            LevelEditorCommand::LoadSvo => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let needs_disk =
                        world.resource::<SavedSvoSlot>().bytes.is_none();
                    if needs_disk {
                        if let Ok(disk) = ui_shell::file_io::read_file_bytes_native(
                            "scene.ctxscene",
                        ) {
                            world.resource_mut::<SavedSvoSlot>().bytes =
                                Some(disk);
                        }
                    }
                }
                let maybe_bytes =
                    world.resource::<SavedSvoSlot>().bytes.clone();
                if let Some(bytes) = maybe_bytes {
                    match super::scene_io::restore_scene_bytes(world, &bytes) {
                        Ok(msg) => {
                            world.resource_mut::<SavedSvoSlot>().status =
                                msg.clone();
                            world.resource::<LogRingBuffer>().push(
                                CapturedLogLevel::Info,
                                "scene_io",
                                msg,
                            );
                        },
                        Err(e) => {
                            let msg = format!("Load error: {e}");
                            world.resource_mut::<SavedSvoSlot>().status =
                                msg.clone();
                            world.resource::<LogRingBuffer>().push(
                                CapturedLogLevel::Error,
                                "scene_io",
                                msg,
                            );
                        },
                    }
                } else {
                    world.resource_mut::<SavedSvoSlot>().status =
                        "No saved .ctxscene snapshot yet".to_string();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Warn,
                        "scene_io",
                        "No saved .ctxscene snapshot yet",
                    );
                }
            },
            LevelEditorCommand::ImportSceneBytes { name, bytes } => {
                match super::scene_io::restore_scene_bytes(world, &bytes) {
                    Ok(summary) => {
                        let msg = format!("{name}: {summary}");
                        {
                            let mut slot = world.resource_mut::<SavedSvoSlot>();
                            slot.status = msg.clone();
                            slot.bytes = Some(bytes);
                        }
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "scene_io",
                            msg,
                        );
                    },
                    Err(e) => {
                        let msg = format!("Import '{name}' failed: {e}");
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Error,
                            "scene_io",
                            msg,
                        );
                    },
                }
            },
            LevelEditorCommand::ToggleTestGizmo => {
                let show = {
                    let mut slot = world.resource_mut::<SavedSvoSlot>();
                    slot.show_test_gizmo = !slot.show_test_gizmo;
                    slot.show_test_gizmo
                };
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "diagram",
                    if show {
                        "Enabled depth-tested AABB + X-ray 3-axis gizmo"
                    } else {
                        "Disabled test gizmo"
                    },
                );
            },
            LevelEditorCommand::SetCameraMode(mode) => {
                world.resource_mut::<CameraRigSettings>().mode = mode;
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "camera",
                    format!("Camera mode -> {}", mode.label()),
                );
            },
            LevelEditorCommand::SetRenderScale(scale) => {
                let clamped = scale.clamp(0.25, 1.0);
                world.resource_mut::<VoxelRenderSettings>().render_scale =
                    clamped;
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "render",
                    format!("Render scale -> {clamped:.2}x"),
                );
            },
            LevelEditorCommand::ApplyInspectorEdit(edit) => {
                let applied = world.resource_scope(
                    |world, registry: Mut<InspectableRegistry>| {
                        registry.apply_edit(world, &edit)
                    },
                );
                if applied {
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "inspector",
                        format!(
                            "Updated {}.{}",
                            edit.section_id, edit.field_id
                        ),
                    );
                }
            },
            LevelEditorCommand::SelectEntity(maybe_bits) => {
                let valid_entity = maybe_bits
                    .map(Entity::from_bits)
                    .filter(|&e| world.get_entity(e).is_ok());
                let mut selected = world.resource_mut::<SelectedEntities>();
                selected.clear_entities();
                if let Some(entity) = valid_entity {
                    selected.select_single(entity);
                }
            },
            LevelEditorCommand::SelectionCopy => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                if let Some((min, max)) = region {
                    let clip = VoxelClipboard::copy_from_world(
                        world.resource::<VoxelWorld>(),
                        min,
                        max,
                    );
                    let count = clip.voxel_count();
                    *world.resource_mut::<VoxelClipboard>() = clip;
                    let msg = format!("Copied {count} voxels");
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "selection",
                        msg,
                    );
                }
            },
            LevelEditorCommand::SelectionCut => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                if let Some((min, max)) = region {
                    let clip = world.resource_scope(
                        |world, mut undo: Mut<VoxelUndoStack>| {
                            let mut svo = world.resource_mut::<VoxelWorld>();
                            cut_voxel_region(&mut svo, &mut undo, min, max)
                        },
                    );
                    let count = clip.voxel_count();
                    *world.resource_mut::<VoxelClipboard>() = clip;
                    let msg = format!("Cut {count} voxels");
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "selection",
                        msg,
                    );
                }
            },
            LevelEditorCommand::SelectionPaste => {
                let clip = world.resource::<VoxelClipboard>().clone();
                if !clip.is_empty() {
                    let origin = world
                        .resource::<VoxelHit>()
                        .hit
                        .as_ref()
                        .map(|h| h.cell + h.normal.round().as_ivec3())
                        .or_else(|| {
                            world
                                .resource::<SelectedEntities>()
                                .voxel_region
                                .map(|(min, _)| min)
                        });
                    if let Some(origin) = origin {
                        let count = world.resource_scope(
                            |world, mut undo: Mut<VoxelUndoStack>| {
                                let mut svo =
                                    world.resource_mut::<VoxelWorld>();
                                clip.paste_into_world(
                                    &mut svo,
                                    &mut undo,
                                    origin,
                                    "Paste Region",
                                )
                            },
                        );
                        world
                            .resource_mut::<SelectedEntities>()
                            .set_voxel_region(
                                origin,
                                origin + clip.size - IVec3::ONE,
                            );
                        let msg = format!("Pasted {count} voxels at {origin}");
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "selection",
                            msg,
                        );
                    }
                }
            },
            LevelEditorCommand::SelectionFill => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                let mat = world.resource::<EditorState>().current_material;
                if let Some((min, max)) = region {
                    let count = world.resource_scope(
                        |world, mut undo: Mut<VoxelUndoStack>| {
                            let mut svo = world.resource_mut::<VoxelWorld>();
                            fill_voxel_region(
                                &mut svo, &mut undo, min, max, mat,
                            )
                        },
                    );
                    if count > 0 {
                        let msg = format!("Filled {count} voxels");
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "selection",
                            msg,
                        );
                    }
                }
            },
            LevelEditorCommand::SelectionRotateY => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                if let Some((min, max)) = region {
                    let (new_min, new_max) = world.resource_scope(
                        |world, mut undo: Mut<VoxelUndoStack>| {
                            let mut svo = world.resource_mut::<VoxelWorld>();
                            rotate_voxel_region_y90(
                                &mut svo, &mut undo, min, max,
                            )
                        },
                    );
                    world
                        .resource_mut::<SelectedEntities>()
                        .set_voxel_region(new_min, new_max);
                    let msg = "Rotated voxel region 90° Y".to_string();
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "selection",
                        msg,
                    );
                }
            },
            LevelEditorCommand::SelectionMirror(axis) => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                if let Some((min, max)) = region {
                    world.resource_scope(
                        |world, mut undo: Mut<VoxelUndoStack>| {
                            let mut svo = world.resource_mut::<VoxelWorld>();
                            mirror_voxel_region(
                                &mut svo, &mut undo, min, max, axis,
                            );
                        },
                    );
                    let msg = match axis {
                        MirrorAxis::X => "Mirrored voxel region X".to_string(),
                        MirrorAxis::Z => "Mirrored voxel region Z".to_string(),
                    };
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "selection",
                        msg,
                    );
                }
            },
            LevelEditorCommand::SelectionClear => {
                world.resource_mut::<SelectedEntities>().clear_all();
                let msg = "Cleared selection".to_string();
                world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "selection",
                    msg,
                );
            },
            LevelEditorCommand::DetachSelectionToEntity => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                if let Some((min, max)) = region {
                    if let Some((_entity, count)) =
                        detach_voxel_region_to_entity(world, min, max)
                    {
                        let msg =
                            format!("Detached {count} voxels → Voxel Entity");
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "selection",
                            msg,
                        );
                    }
                }
            },
            LevelEditorCommand::BakeSelectedEntityToWorld => {
                let primary = world.resource::<SelectedEntities>().primary();
                if let Some(entity) = primary {
                    if let Some(written) = bake_entity_to_world(world, entity) {
                        let msg =
                            format!("Baked Voxel Entity → World ({written} voxels)");
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "selection",
                            msg,
                        );
                    }
                }
            },
            LevelEditorCommand::SetBlueprintSpawnMode(as_entity) => {
                world
                    .resource_mut::<SavedSvoSlot>()
                    .blueprint_spawn_as_entity = as_entity;
            },
            LevelEditorCommand::SpawnBlueprintEntity(id) => {
                let bp = world
                    .resource::<editor_tools::BlueprintLibrary>()
                    .get(&id)
                    .cloned();
                if let Some(bp) = bp {
                    let handle = get_or_cache_blueprint_asset(world, &bp);
                    let pos = world
                        .resource::<VoxelHit>()
                        .hit
                        .as_ref()
                        .map(|h| h.position)
                        .unwrap_or_else(|| {
                            Vec3::new(
                                crate::bootstrap::SCENE_X,
                                crate::bootstrap::FLOOR_Y,
                                crate::bootstrap::SCENE_Z + 12.0,
                            )
                        });
                    let e = world
                        .spawn((
                            Name::new(format!("{} (Entity)", bp.name)),
                            Transform::from_translation(pos),
                            voxel_svo::VoxelVolumeInstance::new(handle),
                        ))
                        .id();
                    world.resource_mut::<SelectedEntities>().select_single(e);
                    let msg = format!("Spawned {} as Dynamic Entity", bp.name);
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "blueprint",
                        msg,
                    );
                }
            },
            LevelEditorCommand::AttachBlueprintToSocket {
                socket_index,
                blueprint_id,
            } => {
                let parent_opt =
                    world.resource::<SelectedEntities>().primary();
                let bp = world
                    .resource::<editor_tools::BlueprintLibrary>()
                    .get(&blueprint_id)
                    .cloned();
                if let (Some(parent), Some(bp)) = (parent_opt, bp) {
                    let socket_tf = {
                        let inst =
                            world.get::<voxel_svo::VoxelVolumeInstance>(parent);
                        let assets = world
                            .get_resource::<Assets<voxel_svo::VoxelVolumeAsset>>(
                            );
                        inst.zip(assets).and_then(|(inst, assets)| {
                            let asset = assets.get(&inst.asset)?;
                            let sock = asset.sockets.get(socket_index)?;
                            let local_pos = (Vec3::from_array(sock.local_pos)
                                - asset.origin_anchor)
                                * inst.voxel_scale;
                            let fwd = Vec3::from_array(sock.local_forward)
                                .normalize_or_zero();
                            let rot = if fwd.length_squared() > 0.1 {
                                Quat::from_rotation_arc(Vec3::Z, fwd)
                            } else {
                                Quat::IDENTITY
                            };
                            Some((
                                sock.name.clone(),
                                Transform::from_translation(local_pos)
                                    .with_rotation(rot),
                                inst.voxel_scale,
                            ))
                        })
                    };
                    if let Some((sock_name, local_tf, parent_scale)) = socket_tf
                    {
                        let handle = get_or_cache_blueprint_asset(world, &bp);
                        let mut child_inst =
                            voxel_svo::VoxelVolumeInstance::new(handle);
                        child_inst.voxel_scale = parent_scale;
                        let child = world
                            .spawn((
                                Name::new(format!(
                                    "{} @ {}",
                                    bp.name, sock_name
                                )),
                                local_tf,
                                child_inst,
                                ChildOf(parent),
                            ))
                            .id();
                        world
                            .resource_mut::<SelectedEntities>()
                            .select_single(child);
                        let msg = format!(
                            "Attached {} to socket '{sock_name}'",
                            bp.name
                        );
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "blueprint",
                            msg,
                        );
                    }
                }
            },
            LevelEditorCommand::ExtractBlueprint => {
                let region = world.resource::<SelectedEntities>().voxel_region;
                if let Some((min, max)) = region {
                    let (id, name) = world
                        .resource_mut::<editor_tools::BlueprintLibrary>()
                        .next_generated_identity();
                    let bp = {
                        let svo = world.resource::<VoxelWorld>();
                        editor_tools::extract_blueprint_from_region(
                            &svo,
                            min,
                            max,
                            id,
                            name,
                            vec!["extracted".to_string()],
                            Vec::new(),
                        )
                    };
                    if let Some(bp) = bp {
                        let uri =
                            slugify_asset_uri("blueprints", &bp.name, "svob");
                        if let Some(mut store) =
                            world.get_resource_mut::<AssetStore>()
                        {
                            let _ = store.write_bytes(&uri, &bp.to_bytes());
                        }
                        let msg = format!(
                            "Extracted {} ({}×{}×{}, {} DAG nodes → {uri})",
                            bp.name,
                            bp.dimensions[0],
                            bp.dimensions[1],
                            bp.dimensions[2],
                            bp.svo.nodes.len()
                        );
                        world
                            .resource_mut::<editor_tools::BlueprintLibrary>()
                            .insert(bp);
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "blueprint",
                            msg,
                        );
                    }
                }
            },
            LevelEditorCommand::ExportBlueprintSvob(id) => {
                let bp = world
                    .resource::<editor_tools::BlueprintLibrary>()
                    .get(&id)
                    .cloned();
                if let Some(bp) = bp {
                    let bytes = bp.to_bytes();
                    let uri = slugify_asset_uri("blueprints", &bp.name, "svob");
                    let filename =
                        uri.rsplit('/').next().unwrap_or("asset.svob");
                    if let Some(mut store) =
                        world.get_resource_mut::<AssetStore>()
                    {
                        let _ = store.write_bytes(&uri, &bytes);
                    }
                    let note = match ui_shell::file_io::save_file_bytes(
                        filename, &bytes,
                    ) {
                        Ok(n) => n,
                        Err(e) => e,
                    };
                    let msg = format!(
                        "Exported {} ({:.1} KB, {note})",
                        bp.name,
                        bytes.len() as f32 / 1024.0
                    );
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "blueprint",
                        msg,
                    );
                }
            },
            LevelEditorCommand::ImportBlueprintBytes { name, bytes } => {
                match voxel_svo::AssetBlueprint::from_bytes(&bytes) {
                    Ok(bp) => {
                        let uri =
                            slugify_asset_uri("blueprints", &bp.name, "svob");
                        if let Some(mut store) =
                            world.get_resource_mut::<AssetStore>()
                        {
                            let _ = store.write_bytes(&uri, &bytes);
                        }
                        let msg = format!(
                            "Imported {} from {name} ({} DAG nodes → {uri})",
                            bp.name,
                            bp.svo.nodes.len()
                        );
                        world
                            .resource_mut::<editor_tools::BlueprintLibrary>()
                            .insert(bp);
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "blueprint",
                            msg,
                        );
                    },
                    Err(e) => {
                        let msg = format!("Import .svob '{name}' failed: {e}");
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Error,
                            "blueprint",
                            msg,
                        );
                    },
                }
            },
            LevelEditorCommand::SelectBlueprint(id) => {
                world
                    .resource_mut::<editor_tools::BlueprintLibrary>()
                    .selected_id = Some(id);
            },
            LevelEditorCommand::StampBlueprint(id) => {
                let bp = world
                    .resource::<editor_tools::BlueprintLibrary>()
                    .get(&id)
                    .cloned();
                if let Some(bp) = bp {
                    let origin = world
                        .resource::<SelectedEntities>()
                        .voxel_region
                        .map(|(min, max)| {
                            let lo = min.min(max);
                            let hi = min.max(max);
                            IVec3::new(hi.x + 2, lo.y, lo.z)
                        })
                        .or_else(|| {
                            world
                                .resource::<VoxelHit>()
                                .hit
                                .as_ref()
                                .map(|h| h.cell + h.normal.round().as_ivec3())
                        })
                        .unwrap_or_else(|| {
                            IVec3::new(
                                crate::bootstrap::SCENE_X as i32,
                                crate::bootstrap::FLOOR_Y as i32,
                                crate::bootstrap::SCENE_Z as i32 + 12,
                            )
                        });
                    let stamped = world.resource_scope(
                        |world, mut undo: Mut<VoxelUndoStack>| {
                            let mut svo = world.resource_mut::<VoxelWorld>();
                            editor_tools::stamp_blueprint_into_world(
                                &mut svo, &mut undo, &bp, origin,
                            )
                        },
                    );
                    let dims = IVec3::new(
                        bp.dimensions[0] as i32,
                        bp.dimensions[1] as i32,
                        bp.dimensions[2] as i32,
                    );
                    world
                        .resource_mut::<SelectedEntities>()
                        .set_voxel_region(origin, origin + dims - IVec3::ONE);
                    let msg = format!(
                        "Stamped {} ({stamped} voxels) at {origin}",
                        bp.name
                    );
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "blueprint",
                        msg,
                    );
                }
            },
            LevelEditorCommand::DeleteBlueprint(id) => {
                if world
                    .resource_mut::<editor_tools::BlueprintLibrary>()
                    .remove(&id)
                {
                    let msg = format!("Removed blueprint {id}");
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "blueprint",
                        msg,
                    );
                }
            },
            LevelEditorCommand::ApplyPreset(index) => {
                if let Some(name) = world_preset_names().get(index).cloned() {
                    apply_registered_preset(index as u32, world);
                    world.resource_mut::<VoxelUndoStack>().clear();
                    let msg = format!("Loaded preset: {name}");
                    world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                    world.resource::<LogRingBuffer>().push(
                        CapturedLogLevel::Info,
                        "preset",
                        msg,
                    );
                }
            },
            LevelEditorCommand::SetPaletteOpen(open) => {
                world.resource_mut::<SavedSvoSlot>().palette_open = open;
            },
            LevelEditorCommand::ClearLogs => {
                world.resource::<LogRingBuffer>().clear();
            },
            LevelEditorCommand::SimTogglePlay => {
                if let Some(mut ctrl) =
                    world.get_resource_mut::<sim_core::SimControl>()
                {
                    ctrl.active = true;
                    ctrl.paused = !ctrl.paused;
                }
            },
            LevelEditorCommand::SimStepOnce => {
                if let Some(mut ctrl) =
                    world.get_resource_mut::<sim_core::SimControl>()
                {
                    ctrl.active = true;
                    ctrl.paused = true;
                    ctrl.step_once_requested = true;
                }
            },
            LevelEditorCommand::SimSetSpeed(speed) => {
                if let Some(mut ctrl) =
                    world.get_resource_mut::<sim_core::SimControl>()
                {
                    ctrl.speed_multiplier = speed.clamp(0.25, 10.0);
                }
            },
            LevelEditorCommand::SimSetTimeOfDay(tod) => {
                let mut active_sim = world.resource_mut::<sim_core::SimWorldRes>();
                active_sim.0.clock.set_calendar(Some(tod), None);
                active_sim.0.multipliers = active_sim.0.clock.multipliers();
                let clock = active_sim.0.clock;
                let mult = active_sim.0.multipliers;
                let count = active_sim.0.entities.active_count();
                let hash = active_sim.0.state_hash();
                if let Some(mut ctrl) =
                    world.get_resource_mut::<sim_core::SimControl>()
                {
                    ctrl.active = true;
                }
                if let Some(mut tel) =
                    world.get_resource_mut::<sim_core::SimTelemetry>()
                {
                    tel.tick = clock.tick;
                    tel.time_of_day = clock.time_of_day();
                    tel.day_of_year = clock.day_of_year();
                    tel.year = clock.year();
                    tel.season = Some(clock.season());
                    tel.multipliers = mult;
                    tel.entity_count = count;
                    tel.state_hash = hash;
                }
            },
            LevelEditorCommand::SimSetDayOfYear(day) => {
                let mut active_sim = world.resource_mut::<sim_core::SimWorldRes>();
                active_sim.0.clock.set_calendar(None, Some(day));
                active_sim.0.multipliers = active_sim.0.clock.multipliers();
                let clock = active_sim.0.clock;
                let mult = active_sim.0.multipliers;
                if let Some(mut tel) =
                    world.get_resource_mut::<sim_core::SimTelemetry>()
                {
                    tel.day_of_year = clock.day_of_year();
                    tel.year = clock.year();
                    tel.season = Some(clock.season());
                    tel.multipliers = mult;
                }
            },
            LevelEditorCommand::SimToggleMapMode => {
                let cfg = {
                    let mut cfg =
                        world.resource_mut::<voxel_svo::WorldGenConfig>();
                    cfg.mode = match cfg.mode {
                        voxel_svo::WorldMapMode::OpenWorld { .. } => {
                            voxel_svo::WorldMapMode::BoundedMap {
                                size_x: 64,
                                size_z: 64,
                            }
                        },
                        voxel_svo::WorldMapMode::BoundedMap { .. } => {
                            voxel_svo::WorldMapMode::OpenWorld {
                                region_size: 32,
                                active_radius_regions: 2,
                            }
                        },
                    };
                    *cfg
                };
                if let Some(mut pager) =
                    world.remove_resource::<voxel_svo::RegionPager>()
                {
                    let edits = world
                        .get_resource::<sim_core::SimWorldRes>()
                        .map(|s| s.0.terrain_edits.clone())
                        .unwrap_or_default();
                    let mut vw = world.resource_mut::<VoxelWorld>();
                    pager.reset(&mut vw);
                    pager.stream_around_focus_with_edits(
                        &mut vw, &cfg, Vec2::ZERO, 32, &edits,
                    );
                    world.insert_resource(pager);
                }
            },
            LevelEditorCommand::SimSetVoxelScale(scale) => {
                if let Some(mut cfg) =
                    world.get_resource_mut::<voxel_svo::WorldGenConfig>()
                {
                    cfg.voxel_scale = scale.clamp(0.25, 1.0);
                }
            },
            LevelEditorCommand::SimRegenerateWorld(seed) => {
                let cfg = {
                    let mut cfg =
                        world.resource_mut::<voxel_svo::WorldGenConfig>();
                    cfg.seed = seed;
                    *cfg
                };
                if let Some(mut sim) =
                    world.get_resource_mut::<sim_core::SimWorldRes>()
                {
                    sim.0.seed = seed;
                }
                if let Some(mut pager) =
                    world.remove_resource::<voxel_svo::RegionPager>()
                {
                    let edits = world
                        .get_resource::<sim_core::SimWorldRes>()
                        .map(|s| s.0.terrain_edits.clone())
                        .unwrap_or_default();
                    let mut vw = world.resource_mut::<VoxelWorld>();
                    pager.reset(&mut vw);
                    pager.stream_around_focus_with_edits(
                        &mut vw, &cfg, Vec2::ZERO, 32, &edits,
                    );
                    world.insert_resource(pager);
                }
            },
            LevelEditorCommand::SimToggleSectorGrid => {
                let show = {
                    let mut slot = world.resource_mut::<SavedSvoSlot>();
                    slot.sim_show_sector_grid = !slot.sim_show_sector_grid;
                    slot.sim_show_sector_grid
                };
                if let Some(logs) = world.get_resource::<LogRingBuffer>() {
                    logs.push(
                        CapturedLogLevel::Info,
                        "sim",
                        if show {
                            "Enabled 64m SectorId grid overlay"
                        } else {
                            "Disabled 64m SectorId grid overlay"
                        },
                    );
                }
            },
            LevelEditorCommand::SimSpawnCrater => {
                let base = focus_ground_world_pos(world);
                let scale = sim_core::fixed_math::FIXED_SCALE;
                let mut center = sim_core::WorldPos::new(
                    base.x + 9 * scale,
                    base.y,
                    base.z + 4 * scale,
                );
                let cfg = world
                    .get_resource::<voxel_svo::WorldGenConfig>()
                    .copied()
                    .unwrap_or_default();
                let geology = cfg.geology();
                if let Some(sample) = world
                    .get_resource::<sim_core::SimWorldRes>()
                    .and_then(|sim| geology.sample_surface(center, &sim.0.terrain_edits))
                {
                    center.y = sample.ground_y;
                }
                let op = sim_core::TerrainEditOp::CraterImpact {
                    center,
                    radius_fp: 6 * scale,
                    depth_fp: 4 * scale,
                    rim_height_fp: (3 * scale) / 2,
                };
                enqueue_sim_terrain_edit(world, op, "Spawned test CraterImpact");
                if let Some(mut rig) = world.get_resource_mut::<CameraRigSettings>() {
                    rig.orbit_distance = rig.orbit_distance.max(72.0);
                }
            },
            LevelEditorCommand::SimFlattenPad => {
                let base = focus_ground_world_pos(world);
                let scale = sim_core::fixed_math::FIXED_SCALE;
                let mut center = sim_core::WorldPos::new(
                    base.x - 9 * scale,
                    base.y,
                    base.z + 4 * scale,
                );
                let cfg = world
                    .get_resource::<voxel_svo::WorldGenConfig>()
                    .copied()
                    .unwrap_or_default();
                let geology = cfg.geology();
                if let Some(sample) = world
                    .get_resource::<sim_core::SimWorldRes>()
                    .and_then(|sim| geology.sample_surface(center, &sim.0.terrain_edits))
                {
                    center.y = sample.ground_y;
                }
                let op = sim_core::TerrainEditOp::FlattenPad {
                    center,
                    half_extents_fp: [5 * scale, 5 * scale],
                    target_y: center.y,
                    yaw: sim_core::Bam16::ZERO,
                };
                enqueue_sim_terrain_edit(world, op, "Flattened test FlattenPad");
                if let Some(mut rig) = world.get_resource_mut::<CameraRigSettings>() {
                    rig.orbit_distance = rig.orbit_distance.max(72.0);
                }
            },
            LevelEditorCommand::SimLoadCanonicalScenario(scenario) => {
                let (mut sim, geology_cfg) =
                    sim_core::build_canonical_scenario(scenario);
                let cfg = voxel_svo::WorldGenConfig {
                    seed: geology_cfg.world_seed,
                    mode: voxel_svo::WorldMapMode::OpenWorld {
                        region_size: 32,
                        active_radius_regions: 3,
                    },
                    voxel_scale: sim_core::DEFAULT_SURFACE_VOXEL_SCALE_M,
                    svo_origin: IVec3::new(
                        crate::bootstrap::SCENE_X as i32,
                        crate::bootstrap::SVO_GROUND_Y as i32,
                        crate::bootstrap::SCENE_Z as i32,
                    ),
                    world_origin: sim_core::WorldPos::ZERO,
                    ..Default::default()
                };
                world.insert_resource(cfg);
                world.insert_resource(sim_core::FloatingOrigin {
                    world_origin: cfg.world_origin,
                });
                let geology = cfg.geology();
                let edits_snap = sim.terrain_edits.clone();
                let terrain =
                    sim_core::GeologyTerrainQuery::new(&geology, &edits_snap);
                sim.step(&terrain);
                let river_x_m = geology.river_center_x_fp(0)
                    / sim_core::fixed_math::FIXED_SCALE;
                if let Some(mut pager) =
                    world.remove_resource::<voxel_svo::RegionPager>()
                {
                    let mut vw = world.resource_mut::<VoxelWorld>();
                    pager.reset(&mut vw);
                    pager.stream_around_focus_with_edits(
                        &mut vw,
                        &cfg,
                        Vec2::new(river_x_m as f32, 0.0),
                        64,
                        &sim.terrain_edits,
                    );
                    pager.sync_terrain_edits(&mut vw, &cfg, &sim.terrain_edits);
                    world.insert_resource(pager);
                }
                let telemetry = sim_core::SimTelemetry {
                    tick: sim.clock.tick,
                    time_of_day: sim.clock.time_of_day(),
                    day_of_year: sim.clock.day_of_year(),
                    year: sim.clock.year(),
                    season: Some(sim.clock.season()),
                    multipliers: sim.multipliers,
                    entity_count: sim.entities.active_count(),
                    state_hash: sim.state_hash(),
                };
                world.insert_resource(sim_core::SimWorldRes(sim));
                world.insert_resource(telemetry);
                world.insert_resource(sim_core::SimControl {
                    active: true,
                    paused: true,
                    speed_multiplier: 1.0,
                    step_once_requested: false,
                    pause_at_tick: None,
                    accumulator_secs: 0.0,
                });
                let msg = format!("Loaded scenario: {}", scenario.name());
                world.resource_mut::<SavedSvoSlot>().status = msg.clone();
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "sim",
                    msg,
                );
            },
            LevelEditorCommand::SimToggleTrampleOverlay => {
                let show = {
                    let mut slot = world.resource_mut::<SavedSvoSlot>();
                    slot.sim_show_trample_wear = !slot.sim_show_trample_wear;
                    slot.sim_show_trample_wear
                };
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "sim",
                    if show {
                        "Enabled SurfaceWearMap trample overlay"
                    } else {
                        "Disabled SurfaceWearMap trample overlay"
                    },
                );
            },
            LevelEditorCommand::SimToggleHaulRoutes => {
                let show = {
                    let mut slot = world.resource_mut::<SavedSvoSlot>();
                    slot.sim_show_haul_routes = !slot.sim_show_haul_routes;
                    slot.sim_show_haul_routes
                };
                world.resource::<LogRingBuffer>().push(
                    CapturedLogLevel::Info,
                    "sim",
                    if show {
                        "Enabled worker haul-route overlay"
                    } else {
                        "Disabled worker haul-route overlay"
                    },
                );
            },
            LevelEditorCommand::SimSelectArchetype(id) => {
                world.resource_mut::<SavedSvoSlot>().sim_selected_archetype_id =
                    Some(id);
            },
            LevelEditorCommand::SimSpawnSelectedArchetype => {
                if let Some(id) =
                    world.resource::<SavedSvoSlot>().sim_selected_archetype_id
                {
                    let arch_id = sim_core::ArchetypeId(u32::from(id));
                    let pos = focus_ground_world_pos(world);
                    let arch_opt = world
                        .get_resource::<sim_core::SimWorldRes>()
                        .and_then(|s| s.0.registry.archetype(arch_id).cloned());
                    if let Some(arch) = arch_opt {
                        let cmd = if arch.build_spec.is_some() {
                            sim_core::SimCommand::PlaceBlueprint {
                                archetype_id: arch_id,
                                pos,
                                yaw: sim_core::Bam16::ZERO,
                                snap_grid_fp: Some(
                                    sim_core::fixed_math::FIXED_SCALE,
                                ),
                            }
                        } else {
                            let flags = match arch.category {
                                sim_core::ArchetypeCategory::Unit
                                | sim_core::ArchetypeCategory::Vehicle => {
                                    sim_core::EntityFlags::MOBILE
                                },
                                sim_core::ArchetypeCategory::Flora => {
                                    sim_core::EntityFlags::STATIONARY
                                        .union(sim_core::EntityFlags::FLORA)
                                },
                                _ => sim_core::EntityFlags::STATIONARY,
                            };
                            let speed = arch
                                .mobility_spec
                                .map_or(0, |m| m.base_speed_fp_s as i32);
                            sim_core::SimCommand::SpawnEntity {
                                archetype_id: arch_id,
                                pos,
                                yaw: sim_core::Bam16::ZERO,
                                flags,
                                max_speed_units_s: speed,
                                radius_units: arch.radius_fp as i32,
                            }
                        };
                        if let Some(mut sim) =
                            world.get_resource_mut::<sim_core::SimWorldRes>()
                        {
                            let tick = sim.0.clock.tick;
                            sim.0.enqueue_command(
                                tick,
                                sim_core::FactionId(1),
                                cmd,
                            );
                        }
                        if let Some(mut ctrl) =
                            world.get_resource_mut::<sim_core::SimControl>()
                        {
                            ctrl.active = true;
                            ctrl.step_once_requested = true;
                        }
                        let msg = format!(
                            "Spawned archetype {} (#{id})",
                            arch.labels.label(sim_core::ThemeId::Medieval)
                        );
                        world.resource_mut::<SavedSvoSlot>().status =
                            msg.clone();
                        world.resource::<LogRingBuffer>().push(
                            CapturedLogLevel::Info,
                            "sim",
                            msg,
                        );
                    }
                }
            },
        }
    }
}

pub(super) fn sync_editor_hud_state(world: &mut World) {
    // Keep FrameMetrics::svo_node_count synced with VoxelWorld.
    let node_count = world
        .get_resource::<VoxelWorld>()
        .map_or(0, |v| v.nodes.len());
    if let Some(mut metrics) = world.get_resource_mut::<FrameMetrics>() {
        metrics.svo_node_count = node_count;
    }

    // Throttle high-frequency telemetry (FPS / frame_ms / FrameMetrics) to ~5 Hz
    // so Dioxus never re-renders PropertyGrid dropdowns/sliders at 60 FPS.
    let dt = world
        .get_resource::<Time>()
        .map(|t| t.delta())
        .unwrap_or_default();
    let telemetry_tick = world
        .resource_mut::<TelemetryThrottle>()
        .timer
        .tick(dt)
        .just_finished();

    if telemetry_tick {
        // Compute Block-DAG deduplication ratio without stalling:
        // prefer live deduplicated VoxelVolumeAsset stats if present, or
        // cache world CompressedSvo ratio when node_count changes (<= 100k nodes).
        let asset_ratio = world
            .get_resource::<Assets<voxel_svo::VoxelVolumeAsset>>()
            .and_then(|assets| {
                let mut raw = 0usize;
                let mut dag = 0usize;
                for (_, a) in assets.iter() {
                    raw += a.svo.stats.raw_nodes;
                    dag += a.svo.stats.dag_nodes;
                }
                (dag > 0).then(|| raw as f32 / dag as f32)
            });

        let cached_world_ratio = {
            let last_count = world.resource::<TelemetryThrottle>().last_dag_node_count;
            if node_count != last_count {
                let ratio = if node_count > 1 && node_count <= 100_000 {
                    world
                        .get_resource::<VoxelWorld>()
                        .map(|vw| {
                            voxel_svo::CompressedSvo::from_voxel_world(vw)
                                .stats
                                .ratio()
                        })
                        .unwrap_or(1.0)
                } else {
                    1.0
                };
                let mut throttle = world.resource_mut::<TelemetryThrottle>();
                throttle.last_dag_node_count = node_count;
                throttle.cached_world_dag_ratio = ratio;
                ratio
            } else {
                world.resource::<TelemetryThrottle>().cached_world_dag_ratio
            }
        };

        let dag_ratio = asset_ratio.unwrap_or(cached_world_ratio);
        if let Some(mut metrics) = world.get_resource_mut::<FrameMetrics>() {
            metrics.dag_dedup_ratio = (dag_ratio * 100.0).round() / 100.0;
        }

        let metrics = *world.resource::<FrameMetrics>();
        let registry = world.resource::<InspectableRegistry>();
        let left_badges: Vec<InspectorField> = registry
            .snapshot_for_slot(world, &LEVEL_EDITOR_EDIT_SCENE, "left_badges")
            .into_iter()
            .flat_map(|s| s.fields)
            .collect();
        let play_hud_fields: Vec<InspectorField> = registry
            .snapshot_for_slot(world, &LEVEL_EDITOR_PLAY_SCENE, "hud_top_left")
            .into_iter()
            .flat_map(|s| s.fields)
            .collect();

        let next_tel = TelemetrySnapshot {
            fps: (metrics.fps * 10.0).round() / 10.0,
            frame_ms: (metrics.frame_ms * 100.0).round() / 100.0,
            svo_nodes: node_count,
            left_badges,
            play_hud_fields,
        };
        let prev_tel = world
            .resource::<UiState<TelemetrySnapshot>>()
            .handle()
            .snapshot();
        if prev_tel != next_tel {
            world
                .resource::<UiState<TelemetrySnapshot>>()
                .set(next_tel);
        }
    }

    // Collect named scene entities for the Left Scene Tree.
    let mut scene_entities = {
        let mut q = world.query::<(Entity, &Name)>();
        q.iter(world)
            .map(|(e, name)| SceneEntityEntry {
                bits: e.to_bits(),
                name: name.as_str().to_string(),
            })
            .collect::<Vec<_>>()
    };
    scene_entities.sort_by(|a, b| a.name.cmp(&b.name));

    let mut inspector_sections = {
        let registry = world.resource::<InspectableRegistry>();
        let mut sections = registry.snapshot_for_slot(
            world,
            &LEVEL_EDITOR_EDIT_SCENE,
            "right_inspector",
        );
        // Append selected entity foreign component sections (Transform / DirectionalLight / VoxelVolumeInstance / PlayerPawn).
        for extra_id in [
            "selected_transform",
            "selected_directional_light",
            "selected_voxel_volume",
            "selected_player_character",
        ] {
            if let Some(sec) = registry
                .snapshot(world)
                .into_iter()
                .find(|s| s.id == extra_id)
            {
                sections.push(sec);
            }
        }
        // Live Sim Entity Selection -> PropertyGrid bridge
        if world
            .get_resource::<sim_core::SimControl>()
            .is_some_and(|c| c.active)
        {
            if let Some(primary) =
                world.resource::<SelectedEntities>().primary()
            {
                if let Some(vis) = world.get::<sim_core::SimEntityVisual>(primary)
                {
                    if let Some(sim_res) =
                        world.get_resource::<sim_core::SimWorldRes>()
                    {
                        sections.extend(
                            sim_core::build_sim_entity_inspector_sections(
                                &sim_res.0,
                                vis.sim_id,
                                sim_core::ThemeId::Medieval,
                            ),
                        );
                    }
                }
            }
        }
        sections
    };

    let prev_snap = world
        .resource::<UiState<LevelEditorSnapshot>>()
        .handle()
        .snapshot();

    // Avoid 60 FPS PropertyGrid churn from FrameMetrics & TlasStats: keep
    // previous values between 200ms telemetry ticks.
    if !telemetry_tick {
        for throttled_id in [
            FrameMetrics::SCHEMA.id,
            voxel_render::TlasStats::SCHEMA.id,
        ] {
            if let Some(prev_sec) = prev_snap
                .inspector_sections
                .iter()
                .find(|s| s.id == throttled_id)
            {
                if let Some(cur_sec) = inspector_sections
                    .iter_mut()
                    .find(|s| s.id == throttled_id)
                {
                    cur_sec.fields = prev_sec.fields.clone();
                }
            }
        }
    }

    let (selected_is_voxel_volume, selected_volume_sockets) = {
        let selected = world.resource::<SelectedEntities>();
        selected
            .primary()
            .and_then(|e| world.get::<voxel_svo::VoxelVolumeInstance>(e))
            .map(|inst| {
                let sockets = world
                    .get_resource::<Assets<voxel_svo::VoxelVolumeAsset>>()
                    .and_then(|a| a.get(&inst.asset))
                    .map(|a| a.sockets.iter().map(|s| s.name.clone()).collect())
                    .unwrap_or_default();
                (true, sockets)
            })
            .unwrap_or((false, Vec::new()))
    };

    let logs = world
        .resource::<LogRingBuffer>()
        .snapshot()
        .into_iter()
        .map(|r| LogEntry {
            level: match r.level {
                CapturedLogLevel::Info => LogLevel::Info,
                CapturedLogLevel::Warn => LogLevel::Warn,
                CapturedLogLevel::Error => LogLevel::Error,
            },
            target: r.target,
            message: r.message,
            timestamp: r.timestamp,
        })
        .collect();

    let sim_active = world
        .get_resource::<sim_core::SimControl>()
        .map_or(false, |c| c.active);
    let sim_paused = world
        .get_resource::<sim_core::SimControl>()
        .map_or(true, |c| c.paused);
    let sim_speed = world
        .get_resource::<sim_core::SimControl>()
        .map_or(1.0, |c| c.speed_multiplier);
    let sim_tick_now = world
        .get_resource::<sim_core::SimTelemetry>()
        .map_or(0, |t| t.tick);
    let terrain_edits_len = world
        .get_resource::<sim_core::SimWorldRes>()
        .map_or(0, |s| s.0.terrain_edits.ops().len());

    let flush_sim_now = {
        let mut throttle = world.resource_mut::<TelemetryThrottle>();
        let edits_changed = terrain_edits_len != throttle.last_terrain_edits_len;
        throttle.last_terrain_edits_len = terrain_edits_len;
        telemetry_tick
            || edits_changed
            || (sim_tick_now == 0 && prev_snap.sim_tick != 0)
            || prev_snap.sim_active != sim_active
            || prev_snap.sim_paused != sim_paused
            || prev_snap.sim_speed != sim_speed
    };

    let (
        sim_tick,
        sim_time_of_day,
        sim_day_of_year,
        sim_year,
        sim_season,
        sim_solar_mult,
        sim_work_mult,
        sim_growth_mult,
        sim_state_hash,
        sim_surface_readout,
        sim_conservation_ok,
        sim_conservation_text,
        sim_open_contracts,
        sim_worn_sectors,
        sim_archetypes,
    ) = if flush_sim_now {
        let tel = world.get_resource::<sim_core::SimTelemetry>();
        let (cons_ok, cons_text, open_contracts, worn_sectors, archetypes) =
            if let Some(sim_res) = world.get_resource::<sim_core::SimWorldRes>()
            {
                let tracked: u64 = sim_res
                    .0
                    .economy
                    .ledger
                    .values()
                    .map(|c| c.total_sources())
                    .sum();
                let (ok, msg) = match sim_res.0.verify_mass_conservation() {
                    Ok(()) => (true, format!("CONSERVED · {tracked} items tracked")),
                    Err(e) => (false, format!("VIOLATION: {e}")),
                };
                let open_c = sim_res
                    .0
                    .contracts
                    .entries
                    .values()
                    .filter(|c| c.claimed_by.is_none())
                    .count();
                let worn = sim_res.0.surface_wear.active_sector_count();
                let archs = if prev_snap.sim_archetypes.is_empty() {
                    build_sim_archetypes(&sim_res.0.registry)
                } else {
                    prev_snap.sim_archetypes.clone()
                };
                (ok, msg, open_c, worn, archs)
            } else {
                (
                    true,
                    "CONSERVED · 0 items tracked".to_string(),
                    0,
                    0,
                    prev_snap.sim_archetypes.clone(),
                )
            };
        (
            tel.map_or(0, |t| t.tick),
            tel.map_or(0.30, |t| (t.time_of_day * 1000.0).round() / 1000.0),
            tel.map_or(0, |t| t.day_of_year),
            tel.map_or(1, |t| t.year),
            tel.and_then(|t| t.season)
                .map_or_else(|| "Spring".to_string(), |s| s.label().to_string()),
            tel.map_or(0.5, |t| {
                (t.multipliers.diurnal_solar_mult * 100.0).round() / 100.0
            }),
            tel.map_or(1.0, |t| {
                (t.multipliers.diurnal_work_mult * 100.0).round() / 100.0
            }),
            tel.map_or(1.0, |t| {
                (t.multipliers.seasonal_growth_mult * 100.0).round() / 100.0
            }),
            tel.map_or(0, |t| t.state_hash),
            compute_surface_readout(world),
            cons_ok,
            cons_text,
            open_contracts,
            worn_sectors,
            archetypes,
        )
    } else {
        (
            prev_snap.sim_tick,
            prev_snap.sim_time_of_day,
            prev_snap.sim_day_of_year,
            prev_snap.sim_year,
            prev_snap.sim_season.clone(),
            prev_snap.sim_solar_mult,
            prev_snap.sim_work_mult,
            prev_snap.sim_growth_mult,
            prev_snap.sim_state_hash,
            prev_snap.sim_surface_readout.clone(),
            prev_snap.sim_conservation_ok,
            prev_snap.sim_conservation_text.clone(),
            prev_snap.sim_open_contracts,
            prev_snap.sim_worn_sectors,
            prev_snap.sim_archetypes.clone(),
        )
    };

    let editor = world.resource::<EditorState>();
    let gizmo = world.resource::<GizmoSettings>();
    let rig = world.resource::<CameraRigSettings>();
    let undo = world.resource::<VoxelUndoStack>();
    let t_undo = world.resource::<TransformUndoStack>();
    let slot = world.resource::<SavedSvoSlot>();
    let selected = world.resource::<SelectedEntities>();

    let next = LevelEditorSnapshot {
        editor_enabled: editor.enabled,
        active_tool: editor.active_tool,
        gizmo_mode: gizmo.mode,
        camera_mode: rig.mode,
        undo_len: undo.undo_len() + t_undo.undo_len(),
        redo_len: undo.redo_len() + t_undo.redo_len(),
        show_test_gizmo: slot.show_test_gizmo,
        palette_open: slot.palette_open,
        status: if slot.status.is_empty() {
            "EDIT mode (Tab: Play · RMB: Look · Ctrl+K: Commands)".to_string()
        } else {
            slot.status.clone()
        },
        scene_entities,
        selected_entity_bits: selected
            .entities
            .iter()
            .copied()
            .map(Entity::to_bits)
            .collect(),
        selected_is_voxel_volume,
        selected_volume_sockets,
        voxel_region: selected.voxel_region,
        voxel_move_delta: world
            .get_resource::<editor_tools::GizmoDragState>()
            .and_then(editor_tools::GizmoDragState::voxel_move_delta),
        clipboard_voxels: world
            .get_resource::<VoxelClipboard>()
            .map_or(0, VoxelClipboard::voxel_count),
        blueprints: world
            .get_resource::<editor_tools::BlueprintLibrary>()
            .map(|lib| {
                lib.items
                    .iter()
                    .map(|bp| BlueprintEntry {
                        id: bp.id.clone(),
                        name: bp.name.clone(),
                        dimensions: bp.dimensions,
                        dag_nodes: bp.svo.nodes.len(),
                        sockets: bp.sockets.len(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        selected_blueprint_id: world
            .get_resource::<editor_tools::BlueprintLibrary>()
            .and_then(|lib| lib.selected_id.clone()),
        blueprint_spawn_as_entity: slot.blueprint_spawn_as_entity,
        inspector_sections,
        logs,
        sim_active,
        sim_paused,
        sim_speed,
        sim_tick,
        sim_time_of_day,
        sim_day_of_year,
        sim_year,
        sim_season,
        sim_solar_mult,
        sim_work_mult,
        sim_growth_mult,
        sim_entity_count: world
            .get_resource::<sim_core::SimTelemetry>()
            .map_or(0, |t| t.entity_count),
        sim_seed: world
            .get_resource::<voxel_svo::WorldGenConfig>()
            .map_or(voxel_svo::world_gen::DEFAULT_SEED, |c| c.seed),
        sim_open_world: world
            .get_resource::<voxel_svo::WorldGenConfig>()
            .map_or(true, |c| {
                matches!(c.mode, voxel_svo::WorldMapMode::OpenWorld { .. })
            }),
        sim_voxel_scale: world
            .get_resource::<voxel_svo::WorldGenConfig>()
            .map_or(0.5, |c| c.voxel_scale),
        sim_state_hash,
        sim_show_sector_grid: slot.sim_show_sector_grid,
        sim_surface_readout,
        sim_conservation_ok,
        sim_conservation_text,
        sim_open_contracts,
        sim_worn_sectors,
        sim_show_trample_wear: slot.sim_show_trample_wear,
        sim_show_haul_routes: slot.sim_show_haul_routes,
        sim_archetypes,
        sim_selected_archetype_id: slot.sim_selected_archetype_id,
        build_fingerprint: option_env!("CTX_BUILD_FINGERPRINT")
            .unwrap_or("level-editor-unfingerprinted")
            .to_string(),
    };

    #[cfg(target_arch = "wasm32")]
    if e2e_query_enabled() {
        ensure_level_editor_e2e_hook();
        let frame = world
            .get_resource::<bevy::diagnostic::FrameCount>()
            .map_or(0, |f| u64::from(f.0));
        let (rig_mode_label, orbit_target, orbit_distance, ortho_scale) = {
            let rig = world.resource::<CameraRigSettings>();
            (
                rig.mode.label(),
                rig.orbit_target.to_array(),
                rig.orbit_distance,
                rig.ortho_scale,
            )
        };
        let live_sim_tick = world
            .get_resource::<sim_core::SimWorldRes>()
            .map_or(next.sim_tick, |s| s.0.clock.tick);
        let live_sim_hash = world
            .get_resource::<sim_core::SimWorldRes>()
            .map_or(next.sim_state_hash, |s| s.0.state_hash());
        let live_conservation_ok = world
            .get_resource::<sim_core::SimWorldRes>()
            .map_or(next.sim_conservation_ok, |s| {
                s.0.verify_mass_conservation().is_ok()
            });
        let live_readout_valid = if next.sim_active && !next.sim_surface_readout.valid {
            compute_surface_readout(world).valid
        } else {
            next.sim_surface_readout.valid
        };
        let json = format_e2e_snapshot_json(
            &next,
            frame,
            node_count,
            rig_mode_label,
            orbit_target,
            orbit_distance,
            ortho_scale,
            live_sim_tick,
            live_sim_hash,
            live_conservation_ok,
            live_readout_valid,
            terrain_edits_len,
        );
        if let Ok(mut guard) = E2E_SNAPSHOT_JSON.lock() {
            *guard = json;
        }
    }

    if prev_snap != next {
        world.resource::<UiState<LevelEditorSnapshot>>().set(next);
    }
}

#[cfg(target_arch = "wasm32")]
static E2E_SNAPSHOT_JSON: std::sync::Mutex<String> =
    std::sync::Mutex::new(String::new());

#[cfg(target_arch = "wasm32")]
fn e2e_query_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        web_sys::window()
            .and_then(|w| w.location().search().ok())
            .is_some_and(|search| {
                search
                    .trim_start_matches('?')
                    .split('&')
                    .any(|kv| kv == "e2e=1" || kv == "e2e=true")
            })
    })
}

#[cfg(target_arch = "wasm32")]
fn ensure_level_editor_e2e_hook() {
    use std::sync::Once;
    use web_sys::js_sys::{
        Object,
        Reflect,
        JSON,
    };
    use web_sys::wasm_bindgen::{
        closure::Closure,
        JsValue,
    };

    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let Some(window) = web_sys::window() else {
            return;
        };
        let read_fn = Closure::<dyn Fn() -> JsValue>::new(|| {
            let raw = E2E_SNAPSHOT_JSON
                .lock()
                .map(|g| g.clone())
                .unwrap_or_else(|e| e.into_inner().clone());
            if raw.is_empty() {
                return JsValue::NULL;
            }
            JSON::parse(&raw).unwrap_or(JsValue::NULL)
        });
        let obj = Object::new();
        let _ = Reflect::set(
            &obj,
            &JsValue::from_str("readSnapshot"),
            read_fn.as_ref(),
        );
        let _ = Reflect::set(
            window.as_ref(),
            &JsValue::from_str("__levelEditorE2E"),
            &obj,
        );
        read_fn.forget();
    });
}

#[cfg(target_arch = "wasm32")]
fn json_escape_e2e(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            },
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(target_arch = "wasm32")]
fn json_f32_e2e(v: f32) -> String {
    if v.is_finite() {
        format!("{v}")
    } else {
        "0".to_string()
    }
}

#[cfg(target_arch = "wasm32")]
#[allow(clippy::too_many_arguments)]
fn format_e2e_snapshot_json(
    snap: &LevelEditorSnapshot,
    frame: u64,
    svo_nodes: usize,
    camera_mode: &str,
    orbit_target: [f32; 3],
    orbit_distance: f32,
    ortho_scale: f32,
    sim_tick: u64,
    sim_state_hash: u64,
    sim_conservation_ok: bool,
    sim_surface_readout_valid: bool,
    sim_terrain_edits_len: usize,
) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(1024);
    let _ = write!(
        s,
        "{{\"build_fingerprint\":{},\"frame\":{},\"svo_nodes\":{},\"camera_mode\":{},\"orbit_target\":[{},{},{}],\"orbit_distance\":{},\"ortho_scale\":{},\"undo_len\":{},\"redo_len\":{},\"selected_count\":{},\"selected_is_voxel_volume\":{},\"blueprint_spawn_as_entity\":{},\"palette_open\":{},\"editor_enabled\":{},\"sim_active\":{},\"sim_paused\":{},\"sim_tick\":{},\"sim_state_hash\":\"0x{:016x}\",\"sim_conservation_ok\":{},\"sim_surface_readout_valid\":{},\"sim_show_sector_grid\":{},\"sim_show_trample_wear\":{},\"sim_show_haul_routes\":{},\"sim_archetypes_len\":{},\"sim_terrain_edits_len\":{},",
        json_escape_e2e(&snap.build_fingerprint),
        frame,
        svo_nodes,
        json_escape_e2e(camera_mode),
        json_f32_e2e(orbit_target[0]),
        json_f32_e2e(orbit_target[1]),
        json_f32_e2e(orbit_target[2]),
        json_f32_e2e(orbit_distance),
        json_f32_e2e(ortho_scale),
        snap.undo_len,
        snap.redo_len,
        snap.selected_entity_bits.len(),
        snap.selected_is_voxel_volume,
        snap.blueprint_spawn_as_entity,
        snap.palette_open,
        snap.editor_enabled,
        snap.sim_active,
        snap.sim_paused,
        sim_tick,
        sim_state_hash,
        sim_conservation_ok,
        sim_surface_readout_valid,
        snap.sim_show_sector_grid,
        snap.sim_show_trample_wear,
        snap.sim_show_haul_routes,
        snap.sim_archetypes.len(),
        sim_terrain_edits_len,
    );
    s.push_str("\"selected_entity_bits\":[");
    for (i, bits) in snap.selected_entity_bits.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "{bits}");
    }
    s.push_str("],\"scene_entities\":[");
    for (i, ent) in snap.scene_entities.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"bits\":{},\"name\":{}}}",
            ent.bits,
            json_escape_e2e(&ent.name)
        );
    }
    s.push_str("]}");
    s
}

pub(super) fn palette_actions(
    profile: &KeymapProfile<LevelEditorAction>
) -> Vec<PaletteAction> {
    let from_action = |id: &str, category: &str, action: LevelEditorAction| {
        let meta = action.meta();
        PaletteAction {
            id: id.into(),
            label: meta.label.into(),
            description: Some(meta.description.into()),
            category: category.into(),
            shortcut: profile.shortcut_label(action),
        }
    };
    vec![
        from_action(
            "toggle-edit",
            "Editor",
            LevelEditorAction::Global(GlobalAction::ToggleMode),
        ),
        from_action(
            "tool-select",
            "Editor",
            LevelEditorAction::Editor(EditorToolAction::ToolSelect),
        ),
        from_action(
            "tool-box-select",
            "Editor",
            LevelEditorAction::Editor(EditorToolAction::ToolBoxSelect),
        ),
        from_action(
            "tool-paint",
            "Editor",
            LevelEditorAction::Editor(EditorToolAction::ToolPaint),
        ),
        from_action(
            "tool-carve",
            "Editor",
            LevelEditorAction::Editor(EditorToolAction::ToolCarve),
        ),
        from_action(
            "gizmo-translate",
            "Gizmo",
            LevelEditorAction::Editor(EditorToolAction::GizmoTranslate),
        ),
        from_action(
            "gizmo-rotate",
            "Gizmo",
            LevelEditorAction::Editor(EditorToolAction::GizmoRotate),
        ),
        from_action(
            "gizmo-scale",
            "Gizmo",
            LevelEditorAction::Editor(EditorToolAction::GizmoScale),
        ),
        from_action(
            "selection-copy",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionCopy),
        ),
        from_action(
            "selection-cut",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionCut),
        ),
        from_action(
            "selection-paste",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionPaste),
        ),
        from_action(
            "selection-fill",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionFill),
        ),
        from_action(
            "selection-rotate-y",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionRotateY),
        ),
        from_action(
            "selection-mirror-x",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionMirrorX),
        ),
        PaletteAction {
            id: "selection-mirror-z".into(),
            label: "Mirror Region Z".into(),
            description: Some(
                "Mirror the active voxel selection region along the Z axis (undoable)".into(),
            ),
            category: "Selection".into(),
            shortcut: None,
        },
        from_action(
            "selection-clear",
            "Selection",
            LevelEditorAction::Editor(EditorToolAction::SelectionClear),
        ),
        PaletteAction {
            id: "detach-selection".into(),
            label: "Detach Selection to Voxel Entity".into(),
            description: Some(
                "Extract active voxel selection into a movable/rotatable dynamic VoxelVolumeInstance entity (undoable)".into(),
            ),
            category: "Selection".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "bake-entity".into(),
            label: "Bake Entity to World SVO".into(),
            description: Some(
                "Inverse-map the selected VoxelVolumeInstance back into the static world SVO (undoable)".into(),
            ),
            category: "Selection".into(),
            shortcut: None,
        },
        from_action(
            "undo",
            "Edit",
            LevelEditorAction::Global(GlobalAction::Undo),
        ),
        from_action(
            "redo",
            "Edit",
            LevelEditorAction::Global(GlobalAction::Redo),
        ),
        PaletteAction {
            id: "cam-freefly".into(),
            label: "Camera: Free-Fly".into(),
            description: Some("Unconstrained 6-DoF fly camera (WASD + Q/E + RMB)".into()),
            category: "Camera".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "cam-fps".into(),
            label: "Camera: FPS Character".into(),
            description: Some("Physics-grounded first-person character controller".into()),
            category: "Camera".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "cam-orbit".into(),
            label: "Camera: Orbit Focus".into(),
            description: Some("Spherical orbit camera around focus target".into()),
            category: "Camera".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "cam-ortho".into(),
            label: "Camera: Orthographic Isometric".into(),
            description: Some("Orthographic projection aligned to ortho_axis".into()),
            category: "Camera".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "scale-050".into(),
            label: "Render Scale: 0.50x".into(),
            description: Some("Half-resolution internal ray-march for high FPS".into()),
            category: "Render".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "scale-100".into(),
            label: "Render Scale: 1.00x".into(),
            description: Some("Native full-resolution internal ray-march".into()),
            category: "Render".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "toggle-gizmo".into(),
            label: "Toggle Test AABB + X-Ray Gizmo".into(),
            description: Some("Draw depth-tested AABB and X-ray 3-axis gizmo".into()),
            category: "Debug".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "extract-blueprint".into(),
            label: "Extract Blueprint (.svob)".into(),
            description: Some("Save the active voxel region as a reusable .svob AssetBlueprint".into()),
            category: "Assets".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "save-svo".into(),
            label: "Save Scene (.ctxscene)".into(),
            description: Some("Serialize the live scene and external .svob refs to .ctxscene v2".into()),
            category: "File".into(),
            shortcut: None,
        },
        PaletteAction {
            id: "load-svo".into(),
            label: "Load Scene (.ctxscene)".into(),
            description: Some("Restore the last saved .ctxscene v2 snapshot".into()),
            category: "File".into(),
            shortcut: None,
        },
    ]
}

pub(super) fn dispatch_palette_action(
    id: &str,
    sender: &UiCommandSender<LevelEditorCommand>,
) {
    match id {
        "toggle-edit" => sender.send(LevelEditorCommand::ToggleEditMode),
        "tool-select" => {
            sender.send(LevelEditorCommand::SetTool(EditorTool::Select))
        },
        "tool-box-select" => {
            sender.send(LevelEditorCommand::SetTool(EditorTool::BoxSelect))
        },
        "tool-paint" => {
            sender.send(LevelEditorCommand::SetTool(EditorTool::Paint))
        },
        "tool-carve" => {
            sender.send(LevelEditorCommand::SetTool(EditorTool::Carve))
        },
        "gizmo-translate" => {
            sender.send(LevelEditorCommand::SetGizmoMode(GizmoMode::Translate))
        },
        "gizmo-rotate" => {
            sender.send(LevelEditorCommand::SetGizmoMode(GizmoMode::Rotate))
        },
        "gizmo-scale" => {
            sender.send(LevelEditorCommand::SetGizmoMode(GizmoMode::Scale))
        },
        "selection-copy" => sender.send(LevelEditorCommand::SelectionCopy),
        "selection-cut" => sender.send(LevelEditorCommand::SelectionCut),
        "selection-paste" => sender.send(LevelEditorCommand::SelectionPaste),
        "selection-fill" => sender.send(LevelEditorCommand::SelectionFill),
        "selection-rotate-y" => {
            sender.send(LevelEditorCommand::SelectionRotateY)
        },
        "selection-mirror-x" => {
            sender.send(LevelEditorCommand::SelectionMirror(MirrorAxis::X))
        },
        "selection-mirror-z" => {
            sender.send(LevelEditorCommand::SelectionMirror(MirrorAxis::Z))
        },
        "selection-clear" => sender.send(LevelEditorCommand::SelectionClear),
        "detach-selection" => {
            sender.send(LevelEditorCommand::DetachSelectionToEntity)
        },
        "bake-entity" => {
            sender.send(LevelEditorCommand::BakeSelectedEntityToWorld)
        },
        "undo" => sender.send(LevelEditorCommand::Undo),
        "redo" => sender.send(LevelEditorCommand::Redo),
        "cam-freefly" => {
            sender.send(LevelEditorCommand::SetCameraMode(CameraModeKind::FreeFly))
        },
        "cam-fps" => sender.send(LevelEditorCommand::SetCameraMode(
            CameraModeKind::FpsCharacter,
        )),
        "cam-orbit" => sender.send(LevelEditorCommand::SetCameraMode(
            CameraModeKind::OrbitFocus,
        )),
        "cam-ortho" => sender.send(LevelEditorCommand::SetCameraMode(
            CameraModeKind::Orthographic,
        )),
        "scale-050" => sender.send(LevelEditorCommand::SetRenderScale(0.5)),
        "scale-100" => sender.send(LevelEditorCommand::SetRenderScale(1.0)),
        "toggle-gizmo" => sender.send(LevelEditorCommand::ToggleTestGizmo),
        "extract-blueprint" => {
            sender.send(LevelEditorCommand::ExtractBlueprint)
        },
        "save-svo" => sender.send(LevelEditorCommand::SaveSvo),
        "load-svo" => sender.send(LevelEditorCommand::LoadSvo),
        _ => {},
    }
}

fn get_or_cache_blueprint_asset(
    world: &mut World,
    bp: &voxel_svo::AssetBlueprint,
) -> Handle<voxel_svo::VoxelVolumeAsset> {
    if let Some(existing) = world
        .resource::<BlueprintAssetCache>()
        .handles
        .get(&bp.id)
        .cloned()
    {
        return existing;
    }
    let uri = slugify_asset_uri("blueprints", &bp.name, "svob");
    if let Some(mut store) = world.get_resource_mut::<AssetStore>() {
        if !store.exists(&uri) {
            let _ = store.write_bytes(&uri, &bp.to_bytes());
        }
    }
    let asset = voxel_svo::VoxelVolumeAsset::from_blueprint(bp)
        .with_source_uri(uri);
    let handle = world
        .resource_mut::<Assets<voxel_svo::VoxelVolumeAsset>>()
        .add(asset);
    world
        .resource_mut::<BlueprintAssetCache>()
        .handles
        .insert(bp.id.clone(), handle.clone());
    handle
}

fn camera_or_cursor_world_pos(
    world: &mut World,
    prefer_cursor_hit: bool,
) -> sim_core::WorldPos {
    let origin = world
        .get_resource::<sim_core::FloatingOrigin>()
        .copied()
        .unwrap_or_default();
    let cfg = world
        .get_resource::<voxel_svo::WorldGenConfig>()
        .copied()
        .unwrap_or_default();

    if prefer_cursor_hit {
        if let Some(hit) = world
            .get_resource::<VoxelHit>()
            .and_then(|h| h.hit.as_ref())
        {
            return sim_core::render_vec3_to_world_pos(
                hit.position,
                &origin,
                &cfg,
            );
        }
    }

    let rig = world
        .get_resource::<CameraRigSettings>()
        .cloned()
        .unwrap_or_default();
    let render_pos = if rig.mode == CameraModeKind::OrbitFocus {
        rig.orbit_target
    } else {
        let mut q = world.query_filtered::<&GlobalTransform, With<Camera3d>>();
        if let Some(tf) = q.iter(world).next() {
            tf.translation() + tf.forward() * 16.0
        } else {
            rig.orbit_target
        }
    };
    sim_core::render_vec3_to_world_pos(render_pos, &origin, &cfg)
}

fn focus_ground_world_pos(world: &mut World) -> sim_core::WorldPos {
    let wp = camera_or_cursor_world_pos(world, false);
    let cfg = world
        .get_resource::<voxel_svo::WorldGenConfig>()
        .copied()
        .unwrap_or_default();
    let geology = cfg.geology();
    let ground_y = world
        .get_resource::<sim_core::SimWorldRes>()
        .and_then(|sim| geology.sample_surface(wp, &sim.0.terrain_edits))
        .map(|s| s.ground_y)
        .unwrap_or(wp.y);
    sim_core::WorldPos::new(wp.x, ground_y, wp.z)
}

fn enqueue_sim_terrain_edit(
    world: &mut World,
    op: sim_core::TerrainEditOp,
    label: &str,
) {
    let mut exec_tick = 0u64;
    if let Some(mut sim) = world.get_resource_mut::<sim_core::SimWorldRes>() {
        exec_tick = sim.0.clock.tick;
        sim.0.enqueue_command(
            exec_tick,
            sim_core::FactionId(1),
            sim_core::SimCommand::ApplyTerrainEdit(op),
        );
    }
    if let Some(mut ctrl) = world.get_resource_mut::<sim_core::SimControl>() {
        ctrl.active = true;
        if ctrl.paused {
            ctrl.step_once_requested = true;
        }
    }
    let [mx, my, mz] = match op {
        sim_core::TerrainEditOp::CraterImpact { center, .. }
        | sim_core::TerrainEditOp::FlattenPad { center, .. }
        | sim_core::TerrainEditOp::SphereCarve { center, .. }
        | sim_core::TerrainEditOp::VoxelDelta { pos: center, .. } => {
            center.to_meters_f64()
        },
    };
    let msg = format!("{label} @ ({mx:.1}, {my:.1}, {mz:.1})m [tick {exec_tick}]");
    if let Some(mut slot) = world.get_resource_mut::<SavedSvoSlot>() {
        slot.status = msg.clone();
    }
    if let Some(logs) = world.get_resource::<LogRingBuffer>() {
        logs.push(CapturedLogLevel::Info, "sim", msg);
    }
}

fn substrate_label(substrate: sim_core::SubstrateKind) -> &'static str {
    match substrate {
        sim_core::SubstrateKind::Topsoil => "Topsoil",
        sim_core::SubstrateKind::AlluvialSilt => "AlluvialSilt",
        sim_core::SubstrateKind::Clay => "Clay",
        sim_core::SubstrateKind::Limestone => "Limestone",
        sim_core::SubstrateKind::Granite => "Granite",
        sim_core::SubstrateKind::IronVein => "IronVein",
        sim_core::SubstrateKind::CopperCoalVein => "CopperCoalVein",
    }
}

fn compute_surface_readout(world: &mut World) -> SurfaceReadoutSnapshot {
    let sim_active = world
        .get_resource::<sim_core::SimControl>()
        .is_some_and(|c| c.active);
    if !sim_active {
        return SurfaceReadoutSnapshot::default();
    }
    let wp = camera_or_cursor_world_pos(world, true);
    let cfg = world
        .get_resource::<voxel_svo::WorldGenConfig>()
        .copied()
        .unwrap_or_default();
    let Some(sim) = world.get_resource::<sim_core::SimWorldRes>() else {
        return SurfaceReadoutSnapshot::default();
    };
    let geology = cfg.geology();
    let Some(sample) = geology.sample_surface(wp, &sim.0.terrain_edits) else {
        return SurfaceReadoutSnapshot::default();
    };
    let sector_size_fp =
        sim_core::DEFAULT_SECTOR_SIZE_M * sim_core::fixed_math::FIXED_SCALE;
    let sector = geology.config.topology.sector_id_of(wp, sector_size_fp);
    let weather = sim_core::world_geo::compute_sector_weather(
        sim.0.seed,
        sim.0.clock.tick,
        sector,
        sim.0.multipliers.diurnal_solar_q15,
        sim.0.multipliers.ambient_temp_c_q8,
    );
    let [wx, wy, wz] = sample.frame.pos.to_meters_f64();
    let scale_f = sim_core::fixed_math::FIXED_SCALE as f32;
    SurfaceReadoutSnapshot {
        valid: true,
        world_pos_m: [wx as f32, wy as f32, wz as f32],
        sector_face: sector.face,
        sector_gx: sector.gx,
        sector_gz: sector.gz,
        substrate: substrate_label(sample.substrate).to_string(),
        water_depth_m: (sample.water_depth() as f32) / scale_f,
        water_table_depth_q8: sample.water_table_depth_q8,
        soil_fertility_q8: sample.soil_fertility_q8,
        wind_dir_deg: weather.wind_dir_bam.to_radians_f32().to_degrees(),
        wind_speed_mps: (weather.wind_speed_q8 as f32) / 256.0,
    }
}

fn build_sim_archetypes(
    registry: &sim_core::ArchetypeRegistry
) -> Vec<SimArchetypeEntry> {
    registry
        .archetypes()
        .iter()
        .map(|(&id, arch)| {
            let summary = if let Some(b) = &arch.build_spec {
                if b.costs.is_empty() {
                    "Free".to_string()
                } else {
                    b.costs
                        .iter()
                        .map(|(k, q)| format!("{q} {k:?}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            } else if let Some(h) = &arch.harvest_spec {
                h.yields
                    .iter()
                    .map(|(k, q)| format!("+{q} {k:?}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            } else if let Some(m) = &arch.mobility_spec {
                let mps =
                    (m.base_speed_fp_s as f32) / (sim_core::fixed_math::FIXED_SCALE as f32);
                format!("{mps:.1} m/s")
            } else {
                "—".to_string()
            };
            SimArchetypeEntry {
                id: id.0 as u16,
                name: arch.labels.label(sim_core::ThemeId::Medieval).to_string(),
                category: format!("{:?}", arch.category),
                summary,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_world_with_sim() -> World {
        let mut world = World::new();
        world.insert_resource(VoxelWorld::new(12));
        world.insert_resource(voxel_svo::RegionPager::default());
        world.insert_resource(CameraRigSettings::default());
        world.insert_resource(VoxelHit::default());
        world.insert_resource(SavedSvoSlot::default());
        world.insert_resource(LogRingBuffer::default());
        let (_ui_cmds, _sender) =
            ui_shell::ui_command_channel::<LevelEditorCommand>();
        crate::presets::paint_r0_rts_sandbox(&mut world);
        world
    }

    #[test]
    fn sim_crater_and_flatten_pad_enqueue_terrain_edits_and_update_hash() {
        let mut world = test_world_with_sim();
        let initial_hash = world.resource::<sim_core::SimWorldRes>().0.state_hash();

        let (cmds, sender) =
            ui_shell::ui_command_channel::<LevelEditorCommand>();
        world.insert_resource(cmds);
        sender.send(LevelEditorCommand::SimToggleSectorGrid);
        sender.send(LevelEditorCommand::SimSpawnCrater);
        process_editor_hud_commands(&mut world);

        assert!(world.resource::<SavedSvoSlot>().sim_show_sector_grid);
        assert!(world.resource::<sim_core::SimControl>().step_once_requested);

        // Step the sim to execute the enqueued CraterImpact.
        let cfg = *world.resource::<voxel_svo::WorldGenConfig>();
        let geology = cfg.geology();
        world.resource_scope(|_w, mut sim: Mut<sim_core::SimWorldRes>| {
            let edits = sim.0.terrain_edits.clone();
            let terrain = sim_core::GeologyTerrainQuery::new(&geology, &edits);
            sim.0.step(&terrain);
        });

        let sim = world.resource::<sim_core::SimWorldRes>();
        assert_eq!(sim.0.terrain_edits.ops().len(), 1);
        assert!(matches!(
            sim.0.terrain_edits.ops()[0],
            sim_core::TerrainEditOp::CraterImpact { .. }
        ));
        let crater_hash = sim.0.state_hash();
        assert_ne!(crater_hash, initial_hash);

        // Now enqueue FlattenPad and step again.
        sender.send(LevelEditorCommand::SimFlattenPad);
        process_editor_hud_commands(&mut world);
        world.resource_scope(|_w, mut sim: Mut<sim_core::SimWorldRes>| {
            let edits = sim.0.terrain_edits.clone();
            let terrain = sim_core::GeologyTerrainQuery::new(&geology, &edits);
            sim.0.step(&terrain);
        });

        let sim = world.resource::<sim_core::SimWorldRes>();
        assert_eq!(sim.0.terrain_edits.ops().len(), 2);
        assert!(matches!(
            sim.0.terrain_edits.ops()[1],
            sim_core::TerrainEditOp::FlattenPad { .. }
        ));
        assert_ne!(sim.0.state_hash(), crater_hash);
    }

    #[test]
    fn compute_surface_readout_populates_sample_and_weather() {
        let mut world = test_world_with_sim();
        let readout = compute_surface_readout(&mut world);
        assert!(readout.valid);
        assert!(!readout.substrate.is_empty());
        assert!(readout.wind_speed_mps >= 1.0);
    }
}

