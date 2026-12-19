//! Slice `IT-3`: `level_editor.dynamic_entities_gizmo` — Worked Flow B,
//! Independent CPU Oracle, Static SVO DDA vs Local-SVO Instance Picking,
//! Gizmo X-Axis Drag (`+60 px`), Bit-Exact `Undo`/`Redo`, `SceneManifest`
//! Round-Trip, Negative `UiInputGate` Capture Guard, `0 / 3` A-B-A Reset
//! Equivalence, and `0 / 5` Seeded Ordering Shuffle (`0` wall-clock sleeps).

use std::{
    collections::BTreeMap,
    time::Duration,
};

use bevy::{
    camera::{
        Camera,
        Camera3d,
        Projection,
    },
    input::{
        keyboard::{
            Key,
            KeyCode,
        },
        ButtonState,
    },
    prelude::*,
};
use editor_tools::{
    camera_rig::{
        CameraPose,
        CameraRigSettings,
    },
    core::{
        EditorState,
        EditorTool,
        VoxelHit,
    },
    debug_overlay::DebugOverlayState,
    gizmo::{
        hit_test_gizmo,
        ray_closest_param_on_axis,
        GizmoAxis,
        GizmoDragState,
        GizmoMode,
        GizmoSettings,
        TransformUndoStack,
    },
    selection::{
        resolve_pick_with_instances,
        BoxSelectState,
        InstancePickCandidate,
        PickResult,
    },
    world_preset_names,
    PresetTransient,
    VoxelUndoStack,
};
use kernel_input::{
    PointerCaptureState,
    UiInputGate,
};
use kernel_introspect::SelectedEntities;
use kernel_test_support::{
    lock_global_state,
    oracle::{
        project_point_to_viewport,
        ray_vs_obb_yaw,
        viewport_ray_from_matrices,
    },
    serde_json,
    verify_aba_equivalence,
    verify_ordering_independence,
    DiagnosticChannel,
    GenerationSafeId,
    HeadlessAppHarness,
    HeadlessCorePlugins,
    InteractionLevel,
    InteractionStep,
    MouseButtonKind,
    ScenarioDescriptor,
    StepDiagnostic,
    TargetRef,
    TraceRecord,
    ViewportSpec,
    WaitPolicy,
    WorldProbeProvider,
};
use level_editor::{
    bootstrap::{
        FLOOR_Y,
        SCENE_X,
        SCENE_Z,
        SVO_GROUND_Y,
    },
    configure_level_editor_core,
    editor_bridge_is_uninitialized,
    world::{
        scene_io::{
            capture_scene_manifest,
            load_volume_asset_from_store,
        },
        state::{
            BlueprintAssetCache,
            SavedSvoSlot,
        },
    },
    LevelEditorChannelHandles,
    LevelEditorChannels,
    LevelEditorCommand,
};
use ui_shell::AssetStore;
use voxel_svo::{
    content_hash_bytes,
    SceneManifest,
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VoxelWorld,
};

const SCENARIO_SEED: u64 = 0x1E7E_1E07;
const VIEWPORT_W: u32 = 960;
const VIEWPORT_H: u32 = 540;
const ORDERING_SEEDS: [u64; 3] = [0xA11CE, 0xB0B0, 0xCAFE];

fn preset_index(name: &str) -> usize {
    world_preset_names()
        .iter()
        .position(|n| n == name)
        .unwrap_or_else(|| panic!("preset '{name}' not registered"))
}

fn fnv1a_mix(
    mut h: u64,
    bytes: &[u8],
) -> u64 {
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn hash_f32(
    h: u64,
    v: f32,
) -> u64 {
    fnv1a_mix(h, &v.to_bits().to_le_bytes())
}

// ============================================================================
// Independent CPU Oracle (never calls `resolve_pick_with_instances` or reads
// `VoxelHit` / `GizmoDragState.hovered_axis` to pick aim coordinates!)
// ============================================================================
mod cpu_oracle {
    use super::*;

    pub fn clip_from_projection(
        proj: &Projection,
        viewport: ViewportSpec,
    ) -> Mat4 {
        let mut p = proj.clone();
        let (lw, lh) = viewport.logical_size_f32();
        p.update(lw, lh);
        p.get_clip_from_view()
    }

    pub fn project_world_point(
        world_pos: Vec3,
        viewport: ViewportSpec,
        proj: &Projection,
        cam_gtf: &GlobalTransform,
    ) -> Option<Vec2> {
        let (lw, lh) = viewport.logical_size_f32();
        let clip_from_view = clip_from_projection(proj, viewport);
        let view_from_world = cam_gtf.to_matrix().inverse();
        project_point_to_viewport(
            world_pos,
            Vec2::new(lw, lh),
            clip_from_view,
            view_from_world,
        )
    }

    pub fn ray_at_px(
        logical_px: Vec2,
        viewport: ViewportSpec,
        proj: &Projection,
        cam_gtf: &GlobalTransform,
    ) -> Option<Ray3d> {
        let (lw, lh) = viewport.logical_size_f32();
        let clip_from_view = clip_from_projection(proj, viewport);
        let world_from_view = cam_gtf.to_matrix();
        let ray = viewport_ray_from_matrices(
            logical_px,
            Vec2::new(lw, lh),
            clip_from_view,
            world_from_view,
        )?;
        let dir = Dir3::new(ray.dir).ok()?;
        Some(Ray3d::new(ray.origin, dir))
    }

    /// Independent gizmo world radius formula `(cam_pos.distance(pivot) * 0.14).clamp(1.5, 48.0)`.
    pub fn perspective_gizmo_radius(
        cam_pos: Vec3,
        pivot: Vec3,
    ) -> f32 {
        (cam_pos.distance(pivot) * 0.14).clamp(1.5, 48.0)
    }

    /// Project a solid outer-shell voxel center of a `VoxelVolumeInstance`
    /// using raw `GlobalTransform`, `origin_anchor`, `voxel_scale`, and raw
    /// `ray_vs_obb_yaw` verification against the floor plane.
    pub fn project_instance_solid_voxel(
        inst_gtf: &GlobalTransform,
        asset: &VoxelVolumeAsset,
        voxel_scale: f32,
        local_cell: IVec3,
        viewport: ViewportSpec,
        proj: &Projection,
        cam_gtf: &GlobalTransform,
    ) -> Vec2 {
        assert!(
            asset.get_local_voxel(local_cell).is_some(),
            "oracle target local cell {local_cell:?} must be solid"
        );
        let local_center = (local_cell.as_vec3() + Vec3::splat(0.5)
            - asset.origin_anchor)
            * voxel_scale;
        let world_pt = inst_gtf.transform_point(local_center);
        let px = project_world_point(world_pt, viewport, proj, cam_gtf)
            .expect("solid voxel center projects into viewport");

        // Independently verify ray at `px` hits the rotated OBB before floor `FLOOR_Y`.
        let ray = ray_at_px(px, viewport, proj, cam_gtf).expect("valid ray");
        let (lmin, lmax) = asset.entity_local_aabb(voxel_scale);
        let half_x = (lmax.x - lmin.x) * 0.5;
        let height = lmax.y - lmin.y;
        let half_z = (lmax.z - lmin.z) * 0.5;
        let (_, rot, trans) = inst_gtf.to_scale_rotation_translation();
        let (yaw, _, _) = rot.to_euler(EulerRot::YXZ);
        let base_center = Vec3::new(trans.x, trans.y + lmin.y, trans.z);
        let t_obb = ray_vs_obb_yaw(
            ray.origin,
            *ray.direction,
            base_center,
            half_x,
            height,
            half_z,
            yaw,
        )
        .expect("oracle OBB intersection must succeed");
        if ray.direction.y.abs() > 1e-5 {
            let t_floor = (FLOOR_Y - ray.origin.y) / ray.direction.y;
            if t_floor > 0.0 {
                assert!(
                    t_obb < t_floor,
                    "oracle ray hit floor ({t_floor}) before instance ({t_obb})"
                );
            }
        }
        px
    }

    /// Compute a screen pixel inside the rotated instance's world AABB corner
    /// that misses the rotated crate OBB and hits the static SVO floor instead.
    pub fn project_world_aabb_corner_miss(
        inst_gtf: &GlobalTransform,
        asset: &VoxelVolumeAsset,
        voxel_scale: f32,
        viewport: ViewportSpec,
        proj: &Projection,
        cam_gtf: &GlobalTransform,
    ) -> Vec2 {
        let (wmin, wmax) = asset.world_aabb(inst_gtf, voxel_scale);
        let (lmin, lmax) = asset.entity_local_aabb(voxel_scale);
        let (_, rot, trans) = inst_gtf.to_scale_rotation_translation();
        let (yaw, _, _) = rot.to_euler(EulerRot::YXZ);
        let base_center = Vec3::new(trans.x, trans.y + lmin.y, trans.z);
        let half_x = (lmax.x - lmin.x) * 0.5;
        let height = lmax.y - lmin.y;
        let half_z = (lmax.z - lmin.z) * 0.5;

        let eps = 0.15;
        let candidates = [
            Vec3::new(wmax.x - eps, wmax.y - eps, wmax.z - eps),
            Vec3::new(wmin.x + eps, wmax.y - eps, wmax.z - eps),
            Vec3::new(wmax.x - eps, wmax.y - eps, wmin.z + eps),
            Vec3::new(wmin.x + eps, wmax.y - eps, wmin.z + eps),
            Vec3::new(wmax.x - eps, wmin.y + 0.5, wmax.z - eps),
            Vec3::new(wmin.x + eps, wmin.y + 0.5, wmax.z - eps),
        ];
        for probe in candidates {
            let Some(px) = project_world_point(probe, viewport, proj, cam_gtf)
            else {
                continue;
            };
            let Some(ray) = ray_at_px(px, viewport, proj, cam_gtf) else {
                continue;
            };
            let hits_world_aabb = kernel_test_support::oracle::ray_vs_aabb(
                ray.origin,
                *ray.direction,
                wmin,
                wmax,
            )
            .is_some();
            let hits_obb = ray_vs_obb_yaw(
                ray.origin,
                *ray.direction,
                base_center,
                half_x,
                height,
                half_z,
                yaw,
            )
            .is_some();
            if hits_world_aabb && !hits_obb {
                return px;
            }
        }
        panic!("expected at least one world_aabb corner probe outside rotated OBB");
    }

    /// Project the gizmo +X handle midpoint and a `+delta_px` drag destination
    /// strictly from camera matrices and `pivot`, plus compute the independent
    /// analytical `+X` world translation delta.
    pub fn plan_x_gizmo_drag(
        pivot: Vec3,
        delta_px: f32,
        viewport: ViewportSpec,
        proj: &Projection,
        cam_gtf: &GlobalTransform,
    ) -> (Vec2, Vec2, f32) {
        let cam_pos = cam_gtf.translation();
        let radius = perspective_gizmo_radius(cam_pos, pivot);
        let handle_world = pivot + Vec3::X * (0.55 * radius);
        let tip_world = pivot + Vec3::X * (0.55 * radius + 1.0);
        let start_px = project_world_point(handle_world, viewport, proj, cam_gtf)
            .expect("X gizmo handle midpoint projects into viewport");
        let tip_px = project_world_point(tip_world, viewport, proj, cam_gtf)
            .expect("X gizmo tip projects into viewport");
        let screen_x_dir = (tip_px - start_px).normalize();
        let end_px = start_px + screen_x_dir * delta_px;

        let ray_start =
            ray_at_px(start_px, viewport, proj, cam_gtf).expect("start ray");
        let ray_end =
            ray_at_px(end_px, viewport, proj, cam_gtf).expect("end ray");
        let (t0, _) =
            ray_closest_param_on_axis(ray_start, pivot, Vec3::X).expect("t0");
        let (t1, _) =
            ray_closest_param_on_axis(ray_end, pivot, Vec3::X).expect("t1");
        (start_px, end_px, t1 - t0)
    }
}

// ============================================================================
// Probe Provider & Harness Helpers
// ============================================================================
struct LevelEditorProbe;

impl WorldProbeProvider for LevelEditorProbe {
    fn sample_world_diagnostic(
        &self,
        world: &World,
        index: usize,
        op: &str,
        level: Option<InteractionLevel>,
        frame: u64,
    ) -> StepDiagnostic {
        let capture = world.resource::<PointerCaptureState>();
        let selected = world.resource::<SelectedEntities>();
        let voxel_hit = world.resource::<VoxelHit>();
        let t_undo = world.resource::<TransformUndoStack>();
        let editor = world.resource::<EditorState>();
        let ui_gate = world.resource::<UiInputGate>();

        let pointer_capture = capture
            .owner
            .map(|id| id.0.to_string())
            .or_else(|| Some("WORLD_3D".to_string()));

        let raycast_target = if let Some(ih) = voxel_hit.instance_hit {
            Some(format!("Instance({:?})", ih.entity))
        } else if let Some(ref wh) = voxel_hit.hit {
            Some(format!("Voxel({},{},{})", wh.cell.x, wh.cell.y, wh.cell.z))
        } else {
            Some("None".to_string())
        };

        let selected_ids: Vec<GenerationSafeId> = selected
            .entities
            .iter()
            .map(|e| GenerationSafeId::new(e.index_u32(), e.generation().to_bits()))
            .collect();

        let mut extra = BTreeMap::new();
        extra.insert(
            "tool".into(),
            serde_json::Value::String(format!("{:?}", editor.active_tool)),
        );
        extra.insert(
            "undo_len".into(),
            serde_json::Value::from(t_undo.undo_len() as u64),
        );
        extra.insert(
            "redo_len".into(),
            serde_json::Value::from(t_undo.redo_len() as u64),
        );
        extra.insert(
            "ui_gate".into(),
            serde_json::Value::String(format!(
                "over={},drag={}",
                ui_gate.pointer_over_ui, ui_gate.pointer_dragging_ui
            )),
        );
        if let Some((lo, hi)) = selected.voxel_region {
            extra.insert(
                "voxel_region".into(),
                serde_json::Value::String(format!(
                    "({},{},{})..({},{},{})",
                    lo.x, lo.y, lo.z, hi.x, hi.y, hi.z
                )),
            );
        }

        StepDiagnostic {
            index,
            op: op.to_string(),
            level,
            frame,
            tick: frame,
            pointer_capture,
            raycast_target,
            selected: selected_ids,
            command_enqueued: None,
            worker_task: None,
            extra,
        }
    }

    fn sim_tick(
        &self,
        world: &World,
    ) -> u64 {
        world
            .get_resource::<bevy::diagnostic::FrameCount>()
            .map_or(0, |f| f.0 as u64)
    }

    fn state_hash(
        &self,
        world: &World,
    ) -> u64 {
        let mut h = 0xCBF2_9CE4_8422_2325_u64;
        let editor = world.resource::<EditorState>();
        h = fnv1a_mix(h, &[u8::from(editor.enabled), editor.active_tool as u8]);
        let gizmo = world.resource::<GizmoSettings>();
        h = fnv1a_mix(h, &[gizmo.mode as u8]);

        let t_undo = world.resource::<TransformUndoStack>();
        h = fnv1a_mix(h, &(t_undo.undo_len() as u64).to_le_bytes());
        h = fnv1a_mix(h, &(t_undo.redo_len() as u64).to_le_bytes());

        let selected = world.resource::<SelectedEntities>();
        h = fnv1a_mix(h, &(selected.entities.len() as u64).to_le_bytes());
        for &e in &selected.entities {
            if let Some(name) = world.get::<Name>(e) {
                h = fnv1a_mix(h, name.as_str().as_bytes());
            }
        }
        if let Some((lo, hi)) = selected.voxel_region {
            for v in [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z] {
                h = fnv1a_mix(h, &v.to_le_bytes());
            }
        }

        // Canonical sorted VoxelVolumeInstance transforms & metadata.
        let mut insts: Vec<(String, Transform, f32, [f32; 4], u32)> = Vec::new();
        for arch in world.archetypes().iter() {
            for ae in arch.entities() {
                let e = ae.id();
                if let (Some(inst), Some(tf)) = (
                    world.get::<VoxelVolumeInstance>(e),
                    world.get::<Transform>(e),
                ) {
                    let name = world
                        .get::<Name>(e)
                        .map(|n| n.as_str().to_string())
                        .unwrap_or_default();
                    insts.push((name, *tf, inst.voxel_scale, inst.tint, inst.flags));
                }
            }
        }
        insts.sort_by(|a, b| a.0.cmp(&b.0));
        h = fnv1a_mix(h, &(insts.len() as u64).to_le_bytes());
        for (name, tf, vscale, tint, flags) in insts {
            h = fnv1a_mix(h, name.as_bytes());
            for v in tf
                .translation
                .to_array()
                .into_iter()
                .chain(tf.rotation.to_array())
                .chain(tf.scale.to_array())
                .chain([vscale])
                .chain(tint)
            {
                h = hash_f32(h, v);
            }
            h = fnv1a_mix(h, &flags.to_le_bytes());
        }

        // Static SVO node count & camera pose.
        let svo_nodes = world.resource::<VoxelWorld>().nodes.len() as u64;
        h = fnv1a_mix(h, &svo_nodes.to_le_bytes());
        for arch in world.archetypes().iter() {
            for ae in arch.entities() {
                let e = ae.id();
                if world.get::<Camera3d>(e).is_some() {
                    if let Some(tf) = world.get::<Transform>(e) {
                        for v in tf
                            .translation
                            .to_array()
                            .into_iter()
                            .chain(tf.rotation.to_array())
                        {
                            h = hash_f32(h, v);
                        }
                    }
                    if let Some(pose) = world.get::<CameraPose>(e) {
                        h = hash_f32(h, pose.yaw);
                        h = hash_f32(h, pose.pitch);
                    }
                }
            }
        }

        h
    }
}

fn find_named_entity(
    world: &World,
    target_name: &str,
) -> Option<Entity> {
    for arch in world.archetypes().iter() {
        for ae in arch.entities() {
            let e = ae.id();
            if world
                .get::<Name>(e)
                .is_some_and(|n| n.as_str() == target_name)
            {
                return Some(e);
            }
        }
    }
    None
}

fn camera_snapshot(world: &World) -> (Projection, GlobalTransform, Transform, CameraPose) {
    for arch in world.archetypes().iter() {
        for ae in arch.entities() {
            let e = ae.id();
            if world.get::<Camera3d>(e).is_some() {
                let proj = world.get::<Projection>(e).unwrap().clone();
                let gtf = *world.get::<GlobalTransform>(e).unwrap();
                let tf = *world.get::<Transform>(e).unwrap();
                let pose = *world.get::<CameraPose>(e).unwrap();
                return (proj, gtf, tf, pose);
            }
        }
    }
    panic!("missing Camera3d");
}

fn hover_click_viewport(
    harness: &mut HeadlessAppHarness,
    logical_px: Vec2,
    button: MouseButtonKind,
    sim_tick: u64,
) -> kernel_test_support::ActionAck {
    // Advance 1 hover frame first so `editor_raycast` updates `VoxelHit` for
    // `selection_pick_system` (see SPEC_DELTA: `selection_pick_system` lacks
    // explicit `.after(editor_raycast)` ordering in `Update`).
    harness.move_cursor(logical_px).unwrap();
    harness.app.update();
    harness
        .click_viewport(logical_px, button, sim_tick)
        .unwrap()
}

fn tap_ctrl_key(
    harness: &mut HeadlessAppHarness,
    key: KeyCode,
    logical: Key,
) {
    harness
        .key_input(KeyCode::ControlLeft, Key::Control, ButtonState::Pressed)
        .unwrap();
    harness
        .key_input(key, logical.clone(), ButtonState::Pressed)
        .unwrap();
    harness.app.update();
    harness
        .key_input(key, logical, ButtonState::Released)
        .unwrap();
    harness
        .key_input(KeyCode::ControlLeft, Key::Control, ButtonState::Released)
        .unwrap();
    harness.app.update();
}

struct LevelEditorHarnessBundle {
    harness: HeadlessAppHarness,
    handles: LevelEditorChannelHandles,
    viewport: ViewportSpec,
}

fn build_dynamic_entities_harness(id: &str) -> LevelEditorHarnessBundle {
    build_fixture(id, |_| {})
}

fn build_fixture(id: &str, configure: impl FnOnce(&mut App)) -> LevelEditorHarnessBundle {
    assert!(
        editor_bridge_is_uninitialized(),
        "EDITOR_BRIDGE OnceLock must remain uninitialized in headless tests"
    );
    let viewport = ViewportSpec::new(VIEWPORT_W, VIEWPORT_H, 1.0);
    let (channels, handles) = LevelEditorChannels::new_headless();

    let mut app = App::new();
    app.add_plugins(HeadlessCorePlugins {
        viewport,
        fixed_frame_dt: Duration::from_millis(50),
    });
    configure_level_editor_core(&mut app, channels, true);
    configure(&mut app);

    let dyn_idx = preset_index("Dynamic Entities");
    app.world_mut()
        .resource_mut::<DebugOverlayState>()
        .world_preset = dyn_idx as u32;

    let scenario = ScenarioDescriptor {
        id: id.to_string(),
        app: "level-editor".to_string(),
        fixture: "level_editor.dynamic_entities_gizmo".to_string(),
        seed: SCENARIO_SEED,
        viewport,
        required_capabilities: vec!["in_process".to_string()],
        diagnostic_channels: vec![
            DiagnosticChannel::InputCapture,
            DiagnosticChannel::Raycast,
            DiagnosticChannel::Selection,
            DiagnosticChannel::Commands,
        ],
    };

    let probe = LevelEditorProbe;
    let mut harness = HeadlessAppHarness::new(app, scenario, 0);

    // Structured readiness barrier (0 sleeps, zero HUD text scraping).
    harness
        .wait_until(
            WaitPolicy {
                max_frames: 16,
                max_ticks: 16,
                timeout_ms: Some(5000),
            },
            "dynamic_entities_ready",
            &probe,
            |world| {
                let mut instance_count = 0usize;
                let mut crate_a_ready = false;
                let mut cam_ready = false;
                let assets = world.get_resource::<Assets<VoxelVolumeAsset>>();
                for arch in world.archetypes().iter() {
                    for ae in arch.entities() {
                        let e = ae.id();
                        if let (Some(inst), Some(tf), Some(gtf)) = (
                            world.get::<VoxelVolumeInstance>(e),
                            world.get::<Transform>(e),
                            world.get::<GlobalTransform>(e),
                        ) {
                            instance_count += 1;
                            if world
                                .get::<Name>(e)
                                .is_some_and(|n| n.as_str() == "Shared Crate A (1.0x)")
                            {
                                let node_ok = assets
                                    .and_then(|a| a.get(&inst.asset))
                                    .is_some_and(|a| !a.svo.nodes.is_empty());
                                let settled = (gtf.translation() - tf.translation)
                                    .length()
                                    < 1e-4;
                                crate_a_ready = node_ok && settled;
                            }
                        }
                        if world.get::<Camera3d>(e).is_some() {
                            if let (Some(cam), Some(tf), Some(gtf)) = (
                                world.get::<Camera>(e),
                                world.get::<Transform>(e),
                                world.get::<GlobalTransform>(e),
                            ) {
                                cam_ready = cam.computed.target_info.is_some()
                                    && cam.computed.clip_from_view != Mat4::ZERO
                                    && (gtf.translation() - tf.translation).length()
                                        < 1e-4;
                            }
                        }
                    }
                }
                let svo_nodes = world.resource::<VoxelWorld>().nodes.len();
                let editor_ok = world.resource::<EditorState>().enabled;
                instance_count >= 5
                    && crate_a_ready
                    && cam_ready
                    && svo_nodes > 0
                    && editor_ok
                    && editor_bridge_is_uninitialized()
            },
        )
        .expect("Dynamic Entities structured readiness barrier");

    // Rebase initial hash once the readiness barrier has settled.
    let init_hash = probe.state_hash(harness.app.world());
    harness.reset_harness_recording(harness.scenario.clone(), init_hash);

    LevelEditorHarnessBundle {
        harness,
        handles,
        viewport,
    }
}

/// Reset a live `App` cleanly back to the `Dynamic Entities` baseline for A-B-A
/// and ordering-independence verification.
fn reset_to_dynamic_entities(bundle: &mut LevelEditorHarnessBundle) {
    let world = bundle.harness.app.world_mut();
    // Clear transient & manifest-restored VoxelVolumeInstance entities.
    let stale: Vec<Entity> = world
        .query_filtered::<Entity, Or<(With<PresetTransient>, With<VoxelVolumeInstance>)>>()
        .iter(world)
        .collect();
    for e in stale {
        if world.get_entity(e).is_ok() {
            world.despawn(e);
        }
    }
    world.resource_mut::<SelectedEntities>().clear_all();
    world.resource_mut::<TransformUndoStack>().clear();
    world.resource_mut::<VoxelUndoStack>().clear();
    *world.resource_mut::<VoxelHit>() = VoxelHit::default();
    *world.resource_mut::<BoxSelectState>() = BoxSelectState::default();
    *world.resource_mut::<GizmoDragState>() = GizmoDragState::default();
    *world.resource_mut::<GizmoSettings>() = GizmoSettings::default();
    world.resource_mut::<PointerCaptureState>().clear();
    *world.resource_mut::<UiInputGate>() = UiInputGate::default();
    world.resource_mut::<ButtonInput<MouseButton>>().reset_all();
    world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
    world.resource_mut::<kernel_input::AxisState>().reset();
    world.resource_mut::<BlueprintAssetCache>().handles.clear();
    *world.resource_mut::<SavedSvoSlot>() = SavedSvoSlot::default();
    *world.resource_mut::<EditorState>() = EditorState {
        enabled: true,
        ..Default::default()
    };
    *world.resource_mut::<CameraRigSettings>() = CameraRigSettings::default();

    // Reset Main Camera back to exact baseline pose.
    let cam_entities: Vec<Entity> = world
        .query_filtered::<Entity, With<Camera3d>>()
        .iter(world)
        .collect();
    for e in cam_entities {
        if let Some(mut tf) = world.get_mut::<Transform>(e) {
            *tf = Transform::from_xyz(SCENE_X, FLOOR_Y + 20.0, SCENE_Z + 60.0)
                .looking_at(
                    Vec3::new(SCENE_X, FLOOR_Y + 4.0, SCENE_Z),
                    Vec3::Y,
                );
        }
        if let Some(mut pose) = world.get_mut::<CameraPose>(e) {
            *pose = CameraPose {
                yaw: 0.0,
                pitch: -0.3,
            };
        }
    }

    let dyn_idx = preset_index("Dynamic Entities");
    bundle.handles.cmds.send(LevelEditorCommand::ApplyPreset(dyn_idx));
    bundle.harness.app.update();
    bundle.harness.app.update();
    bundle.harness.set_viewport(bundle.viewport).unwrap();

    let probe = LevelEditorProbe;
    let init_hash = probe.state_hash(bundle.harness.app.world());
    bundle
        .harness
        .reset_harness_recording(bundle.harness.scenario.clone(), init_hash);
}

// ============================================================================
// Worked Flow B Full Sequence
// ============================================================================
struct WorkedFlowBResult {
    initial_hash: u64,
    final_hash: u64,
    manifest_digest: [u8; 32],
    trace: TraceRecord,
}

fn run_worked_flow_b(bundle: &mut LevelEditorHarnessBundle) -> WorkedFlowBResult {
    let probe = LevelEditorProbe;
    let viewport = bundle.viewport;
    let harness = &mut bundle.harness;
    let initial_hash = probe.state_hash(harness.app.world());

    // Activate Select tool via real PROFILE_EDIT_FREEFLY key tap (`V`).
    let ack = harness
        .key_tap(KeyCode::KeyV, Key::Character("v".into()), 0)
        .unwrap();
    harness.record_step(
        InteractionStep::KeyTap {
            level: InteractionLevel::PhysicalInput,
            key: "KeyV".into(),
        },
        Some(ack),
        &probe,
    );
    assert_eq!(
        harness.app.world().resource::<EditorState>().active_tool,
        EditorTool::Select
    );

    let crate_a =
        find_named_entity(harness.app.world(), "Shared Crate A (1.0x)")
            .expect("Shared Crate A (1.0x)");
    let crate_b =
        find_named_entity(harness.app.world(), "Shared Crate B (1.0x)")
            .expect("Shared Crate B (1.0x)");

    // ------------------------------------------------------------------------
    // Step 1: Distinct Static SVO DDA vs Local-SVO Instance Pick
    // ------------------------------------------------------------------------
    let (proj, cam_gtf, _, _) = camera_snapshot(harness.app.world());
    let (crate_a_gtf, crate_a_inst, crate_a_asset) = {
        let w = harness.app.world();
        let gtf = *w.get::<GlobalTransform>(crate_a).unwrap();
        let inst = w.get::<VoxelVolumeInstance>(crate_a).unwrap().clone();
        let asset = w
            .resource::<Assets<VoxelVolumeAsset>>()
            .get(&inst.asset)
            .unwrap()
            .clone();
        (gtf, inst, asset)
    };

    // 1a. Click inside Shared Crate A's axis-aligned `world_aabb` corner that
    // lies OUTSIDE its 25°-rotated local SVO -> must miss Crate A and hit
    // the static SVO floor via static DDA!
    let corner_miss_px = cpu_oracle::project_world_aabb_corner_miss(
        &crate_a_gtf,
        &crate_a_asset,
        crate_a_inst.voxel_scale,
        viewport,
        &proj,
        &cam_gtf,
    );
    // Double-check production `resolve_pick_with_instances` distinction:
    {
        let ray = cpu_oracle::ray_at_px(corner_miss_px, viewport, &proj, &cam_gtf)
            .unwrap();
        let svo = harness.app.world().resource::<VoxelWorld>();
        let dda = svo
            .raycast_dda(ray.origin, *ray.direction, 500.0)
            .expect("corner miss ray hits static SVO floor");
        let inst_cands = [InstancePickCandidate {
            entity: crate_a,
            asset: &crate_a_asset,
            global_tf: crate_a_gtf,
            voxel_scale: crate_a_inst.voxel_scale,
        }];
        let res = resolve_pick_with_instances(
            ray,
            500.0,
            &[],
            &inst_cands,
            Some((dda.cell, dda.normal, dda.t_enter)),
        );
        assert!(
            matches!(res, PickResult::Voxel { cell, .. } if cell.y == SVO_GROUND_Y as i32),
            "rotated world_aabb corner must fall through to static SVO DDA floor, got {res:?}"
        );
    }

    let ack = hover_click_viewport(harness, corner_miss_px, MouseButtonKind::Left, 1);
    harness.record_step(
        InteractionStep::Click {
            level: InteractionLevel::PhysicalInput,
            target: TargetRef::ViewportPx([corner_miss_px.x, corner_miss_px.y]),
            button: MouseButtonKind::Left,
            shift: false,
        },
        Some(ack),
        &probe,
    );
    {
        let sel = harness.app.world().resource::<SelectedEntities>();
        assert!(
            sel.entities.is_empty(),
            "static floor click near rotated world_aabb corner must not select Crate A: {:?}",
            sel.entities
        );
        let (lo, hi) = sel.voxel_region.expect("static SVO floor voxel selected");
        assert_eq!(lo, hi);
        assert_eq!(lo.y, SVO_GROUND_Y as i32);
    }

    // Clear voxel selection before picking Crate A (see SPEC_DELTA:
    // `selection_pick_system` calls `select_single` without `clear_voxel_region`).
    harness
        .key_tap(KeyCode::Escape, Key::Escape, 1)
        .unwrap();

    // 1b. Project a visible solid outer voxel of Shared Crate A -> real LMB click.
    let crate_a_px = cpu_oracle::project_instance_solid_voxel(
        &crate_a_gtf,
        &crate_a_asset,
        crate_a_inst.voxel_scale,
        IVec3::new(1, 3, 2),
        viewport,
        &proj,
        &cam_gtf,
    );
    let ack = hover_click_viewport(harness, crate_a_px, MouseButtonKind::Left, 2);
    harness.record_step(
        InteractionStep::Click {
            level: InteractionLevel::SemanticInput,
            target: TargetRef::Alias("crate_a".into()),
            button: MouseButtonKind::Left,
            shift: false,
        },
        Some(ack),
        &probe,
    );
    {
        let sel = harness.app.world().resource::<SelectedEntities>();
        assert_eq!(
            sel.entities,
            vec![crate_a],
            "LMB click on Shared Crate A solid voxel must select exactly [crate_a]"
        );
        assert!(sel.voxel_region.is_none());
    }

    // ------------------------------------------------------------------------
    // Step 2: Gizmo X-Axis Handle Drag (+60 px)
    // ------------------------------------------------------------------------
    let initial_tf = *harness.app.world().get::<Transform>(crate_a).unwrap();
    let (drag_start_px, drag_end_px, expected_dx) = cpu_oracle::plan_x_gizmo_drag(
        initial_tf.translation,
        60.0,
        viewport,
        &proj,
        &cam_gtf,
    );
    assert!(
        expected_dx > 1.0,
        "oracle +60 px drag should yield substantial +X translation, got {expected_dx}"
    );
    // Verify independent gizmo hit-test recognizes X handle at `drag_start_px`.
    {
        let ray =
            cpu_oracle::ray_at_px(drag_start_px, viewport, &proj, &cam_gtf)
                .unwrap();
        let radius = cpu_oracle::perspective_gizmo_radius(
            cam_gtf.translation(),
            initial_tf.translation,
        );
        assert_eq!(
            hit_test_gizmo(
                ray,
                initial_tf.translation,
                radius,
                GizmoMode::Translate
            ),
            Some(GizmoAxis::X)
        );
    }

    let ack = harness
        .drag_viewport(drag_start_px, drag_end_px, MouseButtonKind::Left, 6, 3)
        .unwrap();
    // Advance 1 settled post-release frame as required.
    harness.app.update();
    harness.record_step(
        InteractionStep::Drag {
            level: InteractionLevel::SemanticInput,
            from: TargetRef::ViewportPx([drag_start_px.x, drag_start_px.y]),
            to: TargetRef::ViewportPx([drag_end_px.x, drag_end_px.y]),
            button: MouseButtonKind::Left,
            steps: 6,
            shift: false,
        },
        Some(ack),
        &probe,
    );

    let dragged_tf = *harness.app.world().get::<Transform>(crate_a).unwrap();
    let actual_dx = dragged_tf.translation.x - initial_tf.translation.x;
    assert!(
        actual_dx > 1.0 && (actual_dx - expected_dx).abs() < 1e-3,
        "gizmo X drag delta mismatch: actual={actual_dx}, expected={expected_dx}"
    );
    assert!(
        (dragged_tf.translation.y - initial_tf.translation.y).abs() < 1e-5
            && (dragged_tf.translation.z - initial_tf.translation.z).abs() < 1e-5,
        "X-axis drag must not drift Y/Z: before={:?}, after={:?}",
        initial_tf.translation,
        dragged_tf.translation
    );
    assert_eq!(
        harness.app.world().resource::<TransformUndoStack>().undo_len(),
        1
    );
    assert_eq!(bundle.handles.state.snapshot().undo_len, 1);

    // ------------------------------------------------------------------------
    // Step 3: Bit-Exact Undo / Redo (Ctrl+Z / Ctrl+Y) + SceneManifest Round-Trip
    // ------------------------------------------------------------------------
    tap_ctrl_key(harness, KeyCode::KeyZ, Key::Character("z".into()));
    harness.record_step(
        InteractionStep::KeyChord {
            level: InteractionLevel::PhysicalInput,
            modifiers: vec!["Ctrl".into()],
            key: "KeyZ".into(),
        },
        None,
        &probe,
    );
    let undone_tf = *harness.app.world().get::<Transform>(crate_a).unwrap();
    assert_eq!(
        undone_tf.translation.x.to_bits(),
        initial_tf.translation.x.to_bits(),
        "Undo must restore X bit-identically"
    );
    assert_eq!(
        undone_tf.translation.y.to_bits(),
        initial_tf.translation.y.to_bits()
    );
    assert_eq!(
        undone_tf.translation.z.to_bits(),
        initial_tf.translation.z.to_bits()
    );
    assert_eq!(
        harness.app.world().resource::<TransformUndoStack>().undo_len(),
        0
    );
    assert_eq!(
        harness.app.world().resource::<TransformUndoStack>().redo_len(),
        1
    );

    tap_ctrl_key(harness, KeyCode::KeyY, Key::Character("y".into()));
    harness.record_step(
        InteractionStep::KeyChord {
            level: InteractionLevel::PhysicalInput,
            modifiers: vec!["Ctrl".into()],
            key: "KeyY".into(),
        },
        None,
        &probe,
    );
    let redone_tf = *harness.app.world().get::<Transform>(crate_a).unwrap();
    assert_eq!(
        redone_tf.translation.x.to_bits(),
        dragged_tf.translation.x.to_bits(),
        "Redo must restore dragged X bit-identically"
    );
    assert_eq!(
        redone_tf.translation.y.to_bits(),
        dragged_tf.translation.y.to_bits()
    );
    assert_eq!(
        redone_tf.translation.z.to_bits(),
        dragged_tf.translation.z.to_bits()
    );
    assert_eq!(
        harness.app.world().resource::<TransformUndoStack>().undo_len(),
        1
    );
    assert_eq!(
        harness.app.world().resource::<TransformUndoStack>().redo_len(),
        0
    );

    // SceneManifest v2 capture -> bytes -> reset to Empty -> ImportSceneBytes restore.
    let manifest = capture_scene_manifest(
        harness.app.world_mut(),
        "Dynamic Entities Gizmo",
    );
    let manifest_bytes = manifest.to_bytes();
    let manifest_digest = content_hash_bytes(&manifest_bytes);
    let decoded =
        SceneManifest::from_bytes(&manifest_bytes).expect("decode SceneManifest");
    assert_eq!(decoded.instances.len(), manifest.instances.len());

    let empty_idx = preset_index("Empty");
    bundle.handles.cmds.send(LevelEditorCommand::ApplyPreset(empty_idx));
    harness.app.update();
    assert!(
        find_named_entity(harness.app.world(), "Shared Crate A (1.0x)").is_none(),
        "Empty preset must clear Dynamic Entities before manifest restore"
    );

    bundle.handles.cmds.send(LevelEditorCommand::ImportSceneBytes {
        name: "dynamic_entities_gizmo.ctxscene".into(),
        bytes: manifest_bytes,
    });
    harness.app.update();
    harness.app.update();

    let restored_a =
        find_named_entity(harness.app.world(), "Shared Crate A (1.0x)")
            .expect("restored Shared Crate A (1.0x)");
    let restored_tf = *harness.app.world().get::<Transform>(restored_a).unwrap();
    let restored_inst = harness
        .app
        .world()
        .get::<VoxelVolumeInstance>(restored_a)
        .unwrap()
        .clone();
    let restored_asset = harness
        .app
        .world()
        .resource::<Assets<VoxelVolumeAsset>>()
        .get(&restored_inst.asset)
        .unwrap()
        .clone();

    assert_eq!(
        restored_tf.translation.to_array(),
        dragged_tf.translation.to_array()
    );
    assert!(
        restored_tf.rotation.angle_between(dragged_tf.rotation) < 1e-5,
        "restored rotation drift"
    );
    assert!((restored_inst.voxel_scale - 1.0).abs() < 1e-6);
    assert_eq!(restored_inst.tint, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(restored_asset.dimensions, UVec3::splat(4));
    assert_eq!(restored_asset.sockets.len(), 1);
    assert!(!restored_asset.svo.nodes.is_empty());

    // Re-select restored Crate A and re-establish `crate_b` entity after restore.
    let restored_b =
        find_named_entity(harness.app.world(), "Shared Crate B (1.0x)")
            .expect("restored Shared Crate B (1.0x)");
    assert_ne!(restored_a, crate_b);
    let restored_a_gtf =
        *harness.app.world().get::<GlobalTransform>(restored_a).unwrap();
    let restored_a_px = cpu_oracle::project_instance_solid_voxel(
        &restored_a_gtf,
        &restored_asset,
        restored_inst.voxel_scale,
        IVec3::new(1, 3, 2),
        viewport,
        &proj,
        &cam_gtf,
    );
    harness
        .click_viewport(restored_a_px, MouseButtonKind::Left, 4)
        .unwrap();
    assert_eq!(
        harness.app.world().resource::<SelectedEntities>().entities,
        vec![restored_a]
    );

    // ------------------------------------------------------------------------
    // Step 4: Negative UiInputGate Capture / Drag Guard Check
    // ------------------------------------------------------------------------
    let (crate_b_gtf, crate_b_inst, crate_b_asset) = {
        let w = harness.app.world();
        let gtf = *w.get::<GlobalTransform>(restored_b).unwrap();
        let inst = w.get::<VoxelVolumeInstance>(restored_b).unwrap().clone();
        let asset = w
            .resource::<Assets<VoxelVolumeAsset>>()
            .get(&inst.asset)
            .unwrap()
            .clone();
        (gtf, inst, asset)
    };
    let crate_b_px = cpu_oracle::project_instance_solid_voxel(
        &crate_b_gtf,
        &crate_b_asset,
        crate_b_inst.voxel_scale,
        IVec3::new(1, 3, 2),
        viewport,
        &proj,
        &cam_gtf,
    );
    let (_, _, cam_tf_before, cam_pose_before) =
        camera_snapshot(harness.app.world());

    {
        let mut gate = harness.app.world_mut().resource_mut::<UiInputGate>();
        gate.pointer_over_ui = true;
        gate.pointer_dragging_ui = true;
    }

    // LMB click over Crate B + LMB drag over Crate A's gizmo + RMB drag orbit:
    // none may fire while UI owns input.
    let ack = harness
        .click_viewport(crate_b_px, MouseButtonKind::Left, 5)
        .unwrap();
    harness.record_step(
        InteractionStep::Click {
            level: InteractionLevel::PhysicalInput,
            target: TargetRef::ViewportPx([crate_b_px.x, crate_b_px.y]),
            button: MouseButtonKind::Left,
            shift: false,
        },
        Some(ack),
        &probe,
    );

    let (x_start, x_end, _) = cpu_oracle::plan_x_gizmo_drag(
        restored_tf.translation,
        50.0,
        viewport,
        &proj,
        &cam_gtf,
    );
    harness
        .drag_viewport(x_start, x_end, MouseButtonKind::Left, 3, 6)
        .unwrap();
    harness
        .drag_viewport(
            Vec2::new(480.0, 270.0),
            Vec2::new(560.0, 230.0),
            MouseButtonKind::Right,
            3,
            7,
        )
        .unwrap();

    assert_eq!(
        harness.app.world().resource::<SelectedEntities>().entities,
        vec![restored_a],
        "UI-gated click must not alter selection"
    );
    assert_eq!(
        harness
            .app
            .world()
            .get::<Transform>(restored_a)
            .unwrap()
            .translation,
        restored_tf.translation,
        "UI-gated gizmo drag must not move entity"
    );
    let (_, _, cam_tf_after, cam_pose_after) =
        camera_snapshot(harness.app.world());
    assert_eq!(cam_tf_after, cam_tf_before, "UI-gated RMB must not move camera");
    assert_eq!(
        cam_pose_after, cam_pose_before,
        "UI-gated RMB must not rotate camera"
    );

    // Clear UiInputGate and verify clean recovery: clicking Crate B now selects it.
    *harness.app.world_mut().resource_mut::<UiInputGate>() =
        UiInputGate::default();
    harness.app.update();
    assert!(
        harness.capture_owner().is_none(),
        "capture owner must clear cleanly after UI release"
    );
    harness
        .click_viewport(crate_b_px, MouseButtonKind::Left, 8)
        .unwrap();
    assert_eq!(
        harness.app.world().resource::<SelectedEntities>().entities,
        vec![restored_b],
        "post-UI-release LMB click must select Shared Crate B cleanly"
    );

    assert!(
        editor_bridge_is_uninitialized(),
        "EDITOR_BRIDGE must remain uninitialized throughout headless run"
    );

    let final_hash = probe.state_hash(harness.app.world());
    WorkedFlowBResult {
        initial_hash,
        final_hash,
        manifest_digest,
        trace: harness.trace.clone(),
    }
}

#[test]
fn level_editor_dynamic_entities_gizmo_worked_flow_b() {
    let _global_guard = lock_global_state();

    let mut run1 = build_dynamic_entities_harness(
        "level_editor.dynamic_entities_gizmo.run1",
    );
    let res1 = run_worked_flow_b(&mut run1);

    // Trace JSON round-trip check.
    let json = serde_json::to_string(&res1.trace).expect("serialize TraceRecord");
    let decoded: TraceRecord =
        serde_json::from_str(&json).expect("deserialize TraceRecord");
    assert_eq!(decoded, res1.trace);
    assert!(!decoded.steps.is_empty());

    // Second completely independent fresh App run must match bit-identically.
    let mut run2 = build_dynamic_entities_harness(
        "level_editor.dynamic_entities_gizmo.run2",
    );
    let res2 = run_worked_flow_b(&mut run2);

    assert_eq!(res1.initial_hash, res2.initial_hash);
    assert_eq!(res1.final_hash, res2.final_hash);
    assert_eq!(res1.manifest_digest, res2.manifest_digest);
}

// ============================================================================
// A-B-A Reset Equivalence (`0 / 3`)
// ============================================================================
#[test]
fn level_editor_dynamic_entities_aba_equivalence() {
    let _global_guard = lock_global_state();
    let mut bundle = build_dynamic_entities_harness(
        "level_editor.dynamic_entities_gizmo.aba",
    );
    let probe = LevelEditorProbe;
    let viewport = bundle.viewport;

    let run_a = |b: &mut LevelEditorHarnessBundle| -> Result<(u64, u64, [u32; 3]), String> {
        let init_h = probe.state_hash(b.harness.app.world());
        b.harness
            .key_tap(KeyCode::KeyV, Key::Character("v".into()), 0)
            .map_err(|e| e.to_string())?;
        let crate_a =
            find_named_entity(b.harness.app.world(), "Shared Crate A (1.0x)")
                .ok_or("missing Crate A")?;
        let (proj, cam_gtf, _, _) = camera_snapshot(b.harness.app.world());
        let (gtf, inst, asset) = {
            let w = b.harness.app.world();
            let gtf = *w.get::<GlobalTransform>(crate_a).unwrap();
            let inst = w.get::<VoxelVolumeInstance>(crate_a).unwrap().clone();
            let asset = w
                .resource::<Assets<VoxelVolumeAsset>>()
                .get(&inst.asset)
                .unwrap()
                .clone();
            (gtf, inst, asset)
        };
        let px = cpu_oracle::project_instance_solid_voxel(
            &gtf,
            &asset,
            inst.voxel_scale,
            IVec3::new(1, 3, 2),
            viewport,
            &proj,
            &cam_gtf,
        );
        b.harness
            .click_viewport(px, MouseButtonKind::Left, 1)
            .map_err(|e| e.to_string())?;
        let init_tf = *b.harness.app.world().get::<Transform>(crate_a).unwrap();
        let (s_px, e_px, _) = cpu_oracle::plan_x_gizmo_drag(
            init_tf.translation,
            60.0,
            viewport,
            &proj,
            &cam_gtf,
        );
        b.harness
            .drag_viewport(s_px, e_px, MouseButtonKind::Left, 4, 2)
            .map_err(|e| e.to_string())?;
        b.harness.app.update();
        let dragged_tf = *b.harness.app.world().get::<Transform>(crate_a).unwrap();
        tap_ctrl_key(&mut b.harness, KeyCode::KeyZ, Key::Character("z".into()));
        let undone_tf = *b.harness.app.world().get::<Transform>(crate_a).unwrap();
        tap_ctrl_key(&mut b.harness, KeyCode::KeyY, Key::Character("y".into()));
        let redone_tf = *b.harness.app.world().get::<Transform>(crate_a).unwrap();
        let final_h = probe.state_hash(b.harness.app.world());
        Ok((
            init_h,
            final_h,
            [
                dragged_tf.translation.x.to_bits(),
                undone_tf.translation.x.to_bits(),
                redone_tf.translation.x.to_bits(),
            ],
        ))
    };

    let run_b = |b: &mut LevelEditorHarnessBundle| -> Result<u64, String> {
        b.harness
            .key_tap(KeyCode::KeyV, Key::Character("v".into()), 0)
            .map_err(|e| e.to_string())?;
        let crate_b =
            find_named_entity(b.harness.app.world(), "Shared Crate B (1.0x)")
                .ok_or("missing Crate B")?;
        let (proj, cam_gtf, _, _) = camera_snapshot(b.harness.app.world());
        let (gtf, inst, asset) = {
            let w = b.harness.app.world();
            let gtf = *w.get::<GlobalTransform>(crate_b).unwrap();
            let inst = w.get::<VoxelVolumeInstance>(crate_b).unwrap().clone();
            let asset = w
                .resource::<Assets<VoxelVolumeAsset>>()
                .get(&inst.asset)
                .unwrap()
                .clone();
            (gtf, inst, asset)
        };
        let px = cpu_oracle::project_instance_solid_voxel(
            &gtf,
            &asset,
            inst.voxel_scale,
            IVec3::new(1, 3, 2),
            viewport,
            &proj,
            &cam_gtf,
        );
        b.harness
            .click_viewport(px, MouseButtonKind::Left, 1)
            .map_err(|e| e.to_string())?;
        // Switch to Scale gizmo via `T`, drag -35 px along X, then clear selection.
        b.harness
            .key_tap(KeyCode::KeyT, Key::Character("t".into()), 2)
            .map_err(|e| e.to_string())?;
        let init_tf = *b.harness.app.world().get::<Transform>(crate_b).unwrap();
        let (s_px, e_px, _) = cpu_oracle::plan_x_gizmo_drag(
            init_tf.translation,
            -35.0,
            viewport,
            &proj,
            &cam_gtf,
        );
        b.harness
            .drag_viewport(s_px, e_px, MouseButtonKind::Left, 3, 3)
            .map_err(|e| e.to_string())?;
        b.harness.app.update();
        b.harness
            .key_tap(KeyCode::Escape, Key::Escape, 4)
            .map_err(|e| e.to_string())?;
        Ok(probe.state_hash(b.harness.app.world()))
    };

    let outcome = verify_aba_equivalence(
        &mut bundle,
        run_a,
        run_b,
        reset_to_dynamic_entities,
    )
    .expect("0 / 3 A-B-A reset equivalence");
    assert_eq!(outcome.a_fresh_final_hash, outcome.a_reused_final_hash);
    assert!(editor_bridge_is_uninitialized());
}

// ============================================================================
// 5-Ordering Shuffle Verification (`0 / 5`, retries = 0)
// ============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum GizmoCase {
    InstancePickAndStaticMiss,
    GizmoXDragUndoRedo,
    UiInputGateNegative,
    SceneManifestRoundTrip,
}

#[test]
fn level_editor_dynamic_entities_five_ordering_shuffle() {
    let _global_guard = lock_global_state();
    let cases = [
        GizmoCase::InstancePickAndStaticMiss,
        GizmoCase::GizmoXDragUndoRedo,
        GizmoCase::UiInputGateNegative,
        GizmoCase::SceneManifestRoundTrip,
    ];

    let mut bundle = build_dynamic_entities_harness(
        "level_editor.dynamic_entities_gizmo.ordering",
    );
    let probe = LevelEditorProbe;
    let viewport = bundle.viewport;

    let records = verify_ordering_independence(
        &cases,
        &ORDERING_SEEDS,
        |_ord_name, &case| {
            reset_to_dynamic_entities(&mut bundle);
            let init_h = probe.state_hash(bundle.harness.app.world());

            bundle
                .harness
                .key_tap(KeyCode::KeyV, Key::Character("v".into()), 0)
                .map_err(|e| e.to_string())?;
            let crate_a = find_named_entity(
                bundle.harness.app.world(),
                "Shared Crate A (1.0x)",
            )
            .ok_or("missing Crate A")?;
            let (proj, cam_gtf, _, _) =
                camera_snapshot(bundle.harness.app.world());
            let (gtf, inst, asset) = {
                let w = bundle.harness.app.world();
                let gtf = *w.get::<GlobalTransform>(crate_a).unwrap();
                let inst = w.get::<VoxelVolumeInstance>(crate_a).unwrap().clone();
                let asset = w
                    .resource::<Assets<VoxelVolumeAsset>>()
                    .get(&inst.asset)
                    .unwrap()
                    .clone();
                (gtf, inst, asset)
            };

            match case {
                GizmoCase::InstancePickAndStaticMiss => {
                    let miss_px = cpu_oracle::project_world_aabb_corner_miss(
                        &gtf,
                        &asset,
                        inst.voxel_scale,
                        viewport,
                        &proj,
                        &cam_gtf,
                    );
                    hover_click_viewport(
                        &mut bundle.harness,
                        miss_px,
                        MouseButtonKind::Left,
                        1,
                    );
                    bundle
                        .harness
                        .key_tap(KeyCode::Escape, Key::Escape, 1)
                        .map_err(|e| e.to_string())?;
                    let hit_px = cpu_oracle::project_instance_solid_voxel(
                        &gtf,
                        &asset,
                        inst.voxel_scale,
                        IVec3::new(1, 3, 2),
                        viewport,
                        &proj,
                        &cam_gtf,
                    );
                    hover_click_viewport(
                        &mut bundle.harness,
                        hit_px,
                        MouseButtonKind::Left,
                        2,
                    );
                },
                GizmoCase::GizmoXDragUndoRedo => {
                    let hit_px = cpu_oracle::project_instance_solid_voxel(
                        &gtf,
                        &asset,
                        inst.voxel_scale,
                        IVec3::new(1, 3, 2),
                        viewport,
                        &proj,
                        &cam_gtf,
                    );
                    bundle
                        .harness
                        .click_viewport(hit_px, MouseButtonKind::Left, 1)
                        .map_err(|e| e.to_string())?;
                    let init_tf =
                        *bundle.harness.app.world().get::<Transform>(crate_a).unwrap();
                    let (s_px, e_px, _) = cpu_oracle::plan_x_gizmo_drag(
                        init_tf.translation,
                        60.0,
                        viewport,
                        &proj,
                        &cam_gtf,
                    );
                    bundle
                        .harness
                        .drag_viewport(s_px, e_px, MouseButtonKind::Left, 4, 2)
                        .map_err(|e| e.to_string())?;
                    bundle.harness.app.update();
                    tap_ctrl_key(
                        &mut bundle.harness,
                        KeyCode::KeyZ,
                        Key::Character("z".into()),
                    );
                    tap_ctrl_key(
                        &mut bundle.harness,
                        KeyCode::KeyY,
                        Key::Character("y".into()),
                    );
                },
                GizmoCase::UiInputGateNegative => {
                    let hit_px = cpu_oracle::project_instance_solid_voxel(
                        &gtf,
                        &asset,
                        inst.voxel_scale,
                        IVec3::new(1, 3, 2),
                        viewport,
                        &proj,
                        &cam_gtf,
                    );
                    {
                        let mut gate = bundle
                            .harness
                            .app
                            .world_mut()
                            .resource_mut::<UiInputGate>();
                        gate.pointer_over_ui = true;
                        gate.pointer_dragging_ui = true;
                    }
                    bundle
                        .harness
                        .click_viewport(hit_px, MouseButtonKind::Left, 1)
                        .map_err(|e| e.to_string())?;
                    bundle
                        .harness
                        .drag_viewport(
                            Vec2::new(480.0, 270.0),
                            Vec2::new(540.0, 250.0),
                            MouseButtonKind::Right,
                            2,
                            2,
                        )
                        .map_err(|e| e.to_string())?;
                    *bundle
                        .harness
                        .app
                        .world_mut()
                        .resource_mut::<UiInputGate>() = UiInputGate::default();
                    bundle.harness.app.update();
                },
                GizmoCase::SceneManifestRoundTrip => {
                    let manifest = capture_scene_manifest(
                        bundle.harness.app.world_mut(),
                        "Ordering RoundTrip",
                    );
                    let bytes = manifest.to_bytes();
                    let empty_idx = preset_index("Empty");
                    bundle
                        .handles
                        .cmds
                        .send(LevelEditorCommand::ApplyPreset(empty_idx));
                    bundle.harness.app.update();
                    bundle.handles.cmds.send(LevelEditorCommand::ImportSceneBytes {
                        name: "ordering.ctxscene".into(),
                        bytes,
                    });
                    bundle.harness.app.update();
                    bundle.harness.app.update();
                },
            }

            let final_h = probe.state_hash(bundle.harness.app.world());
            Ok((init_h, final_h))
        },
    )
    .expect("0 / 5 ordering discrepancies");

    assert_eq!(records.len(), 5);
    assert!(editor_bridge_is_uninitialized());

    // Sanity check AssetStore helper remains accessible from tests without leaks.
    let store = AssetStore::new_memory();
    assert!(
        load_volume_asset_from_store(&store, "blueprints/missing.svob").is_err()
    );
}

#[test]
#[cfg(all(debug_assertions, feature = "e2e-brp", not(target_arch = "wasm32")))]
#[ignore = "requires explicit authenticated local controller"]
fn serve() {
    use context_test_native::{
        driver,
        error,
        serde_json::json,
    };
    let _guard = lock_global_state();
    let fixture = "level-editor/dynamic-entities";
    let mut state = build_fixture(fixture, |app| {
        driver::configure(
            app,
            option_env!("CTX_BUILD_FINGERPRINT"),
            fixture,
            json!([
                "select",
                "paint",
                "carve",
                "translate",
                "rotate",
                "scale",
                "undo",
                "redo",
                "copy",
                "paste",
                "bake",
                "step",
                "crater",
                "reset",
                "fly","orbit","ortho","fill","detach","extract","open_palette","close_palette",
                {"region":"two in-bounds xyz corners, max 16 cells per side"},{"preset":"name"},{"stamp":"blueprint ID"},{"spawn":"blueprint ID"},
                "gizmo_undo"
            ]),
            json!([{"op":"domain","command":"gizmo_undo"}]),
            |world, q| {
                if q == "bindings" || q["kind"] == "bindings" {
                    return driver::bindings::<editor_tools::LevelEditorAction>(
                        world, q,
                    );
                }
                if q == "assets" {
                    let library =
                        world.resource::<editor_tools::BlueprintLibrary>();
                    let vox = world.resource::<VoxelWorld>();
                    let instances=world.archetypes().iter().flat_map(|a|a.entities()).filter_map(|e|{
                        let inst=world.get::<VoxelVolumeInstance>(e.id())?;
                        Some(json!({"name":world.get::<Name>(e.id()).map(Name::as_str),"scale":inst.voxel_scale,"flags":inst.flags,"tint":inst.tint}))
                    }).take(64).collect::<Vec<_>>();
                    return Ok(
                        json!({"presets":world_preset_names(),"instances":instances,"nodes":vox.nodes.len(),"depth":vox.max_depth,
                        "cached_assets":world.resource::<BlueprintAssetCache>().handles.len(),
                        "blueprints":library.items.iter().take(64).map(|b|&b.id).collect::<Vec<_>>()}),
                    );
                }
                if let Some(cell) = q.get("voxel") {
                    let vox = world.resource::<VoxelWorld>();
                    let xyz: [i32; 3] =
                        context_test_native::serde_json::from_value(
                            cell.clone(),
                        )
                        .map_err(|_| error(-32602, "expected cell index"))?;
                    if !xyz.iter().all(|i| (0..1 << vox.max_depth).contains(i))
                    {
                        return Err(error(-32602, "outside volume"));
                    }
                    return Ok(
                        json!({"cell":xyz,"material":vox.get_voxel(xyz.into()).map(|m|json!({"rgb":[m.r,m.g,m.b],"metallic":m.metallic,"roughness":m.roughness}))}),
                    );
                }
                if q != "snapshot" {
                    return Err(error(-32602, "expected snapshot"));
                }
                let undo = world.resource::<TransformUndoStack>();
                let vox = world.resource::<VoxelUndoStack>();
                let s = world.resource::<SelectedEntities>();
                Ok(
                    json!({"hash":format!("0x{:016x}",LevelEditorProbe.state_hash(world)),
                "tool":format!("{:?}",world.resource::<EditorState>().active_tool),
                "palette":world.resource::<SavedSvoSlot>().palette_open,
                "status":world.resource::<SavedSvoSlot>().status,
                "transform_undo":undo.undo_len(),"transform_redo":undo.redo_len(),
                "voxel_undo":vox.undo_len(),"voxel_redo":vox.redo_len(),
                "selected":s.entities.len(),"region":s.voxel_region.map(|(a,b)|[a.to_array(),b.to_array()])}),
                )
            },
        )
    });
    // Keep loaded scene assets, then isolate all blueprint writes.
    use ui_shell::StorageBackend;
    let source = state.harness.app.world().resource::<AssetStore>();
    let mut store = AssetStore::new_memory();
    for uri in source.list_with_extension("blueprints/", "svob") {
        store.write_bytes(&uri, &source.read_bytes(&uri).unwrap()).unwrap();
    }
    state.harness.app.insert_resource(store);
    let ready_frame = state.harness.frame_count();
    driver::serve(
        (state, ready_frame),
        |s| &mut s.0.harness,
        |(s, ready_frame), v| {
            use editor_tools::camera_rig::CameraModeKind;
            use LevelEditorCommand as C;
            let command = match v.as_str() {
                Some("gizmo_undo") => {
                    if s.harness.frame_count() != *ready_frame {
                        return Err("reset before scripted gizmo flow".into());
                    }
                    run_worked_flow_b(s);
                    return Ok(());
                },
                Some("reset") => {
                    reset_to_dynamic_entities(s);
                    return Ok(());
                },
                Some("fly") => C::SetCameraMode(CameraModeKind::FreeFly),
                Some("orbit") => C::SetCameraMode(CameraModeKind::OrbitFocus),
                Some("ortho") => C::SetCameraMode(CameraModeKind::Orthographic),
                Some("open_palette") => C::SetPaletteOpen(true),
                Some("close_palette") => C::SetPaletteOpen(false),
                Some("fill") => C::SelectionFill,
                _ if v.get("region").is_some() => {
                    let [lo, hi]: [[i32; 3]; 2] =
                        context_test_native::serde_json::from_value(v["region"].clone())
                            .map_err(|_| "expected two xyz corners")?;
                    let world = s.harness.app.world_mut();
                    let size = 1 << world.resource::<VoxelWorld>().max_depth;
                    if lo.iter().chain(&hi).any(|x| !(0..size).contains(x))
                        || lo.iter().zip(hi).any(|(a,b)| a.abs_diff(b) >= 16) {
                        return Err("outside bounded region".into());
                    }
                    let mut selection = world.resource_mut::<SelectedEntities>();
                    selection.clear_entities();
                    selection.set_voxel_region(lo.into(),hi.into());
                    s.harness.app.update();
                    return Ok(());
                },
                Some("detach") => C::DetachSelectionToEntity,
                Some("extract") => {
                    if s.harness.app.world().resource::<AssetStore>().root_dir().is_some() {
                        return Err("fixture requires an in-memory asset store".into());
                    }
                    C::ExtractBlueprint
                },
                _ if v["preset"].is_string() => C::ApplyPreset(
                    world_preset_names()
                        .iter()
                        .position(|name| v["preset"] == *name)
                        .ok_or("unknown preset")?,
                ),
                _ if v["stamp"].is_string() || v["spawn"].is_string() => {
                    let id = v["stamp"]
                        .as_str()
                        .or_else(|| v["spawn"].as_str())
                        .ok_or("missing blueprint")?;
                    s.harness
                        .app
                        .world()
                        .resource::<editor_tools::BlueprintLibrary>()
                        .get(id)
                        .ok_or("unknown blueprint")?;
                    if v["stamp"].is_string() {
                        C::StampBlueprint(id.into())
                    } else {
                        C::SpawnBlueprintEntity(id.into())
                    }
                },
                Some("select") => C::SetTool(EditorTool::Select),
                Some("paint") => C::SetTool(EditorTool::Paint),
                Some("carve") => C::SetTool(EditorTool::Carve),
                Some("translate") => C::SetGizmoMode(GizmoMode::Translate),
                Some("rotate") => C::SetGizmoMode(GizmoMode::Rotate),
                Some("scale") => C::SetGizmoMode(GizmoMode::Scale),
                Some("undo") => C::Undo,
                Some("redo") => C::Redo,
                Some("copy") => C::SelectionCopy,
                Some("paste") => C::SelectionPaste,
                Some("bake") => C::BakeSelectedEntityToWorld,
                Some("step") => C::SimStepOnce,
                Some("crater") => C::SimSpawnCrater,
                _ => return Err("unknown level editor command".into()),
            };
            s.handles.cmds.send(command);
            s.harness.app.update();
            Ok(())
        },
    );
}
