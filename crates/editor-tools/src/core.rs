//! Core voxel editor — paint/carve tools driven by mouse input and SVO raycasting.
//!
//! ## Pipeline
//!
//! ```text
//! Mouse input → ray from camera → SVO raycast → paint/carve
//!   → dirty ranges → upload → splat regen → visual update
//! ```

use bevy::{
    prelude::*,
    window::PrimaryWindow,
};
use kernel_input::{
    ActionState,
    GlobalAction,
    InputSet,
    KernelInputCorePlugin,
    PointerCaptureState,
    PointerLockController,
    UiInputGate,
};
use kernel_introspect::{
    InspectEnum,
    Inspectable,
};

use voxel_svo::svo::{
    fork_volume_asset_for_edit,
    raycast_volume_instance,
    InstanceVoxelHit,
    VoxelMaterial,
    VoxelVolumeAsset,
    VoxelVolumeInstance,
    VoxelWorld,
};

use crate::{
    input_actions::{
        EditorToolAction,
        LevelEditorAction,
        CAPTURE_VOXEL_TOOL,
    },
    undo::VoxelUndoStack,
};

/// Introspection adapter for foreign [`VoxelMaterial`] (maps RGB to `[f32; 4]`
/// color swatch while preserving roughness/metallic/sdf_type).
pub mod voxel_material_adapter {
    use kernel_introspect::{
        FieldMeta,
        InspectorFieldKind,
        InspectorValue,
    };
    use voxel_svo::svo::VoxelMaterial;

    pub fn field_kind(_meta: &FieldMeta) -> InspectorFieldKind {
        InspectorFieldKind::ColorSwatch
    }

    pub fn to_inspector_value(mat: &VoxelMaterial) -> InspectorValue {
        InspectorValue::Color([
            f32::from(mat.r) / 255.0,
            f32::from(mat.g) / 255.0,
            f32::from(mat.b) / 255.0,
            1.0,
        ])
    }

    pub fn apply_inspector_value(
        mat: &mut VoxelMaterial,
        value: &InspectorValue,
    ) -> bool {
        if let InspectorValue::Color([r, g, b, _]) = value {
            mat.r = (r.clamp(0.0, 1.0) * 255.0).round() as u8;
            mat.g = (g.clamp(0.0, 1.0) * 255.0).round() as u8;
            mat.b = (b.clamp(0.0, 1.0) * 255.0).round() as u8;
            true
        } else {
            false
        }
    }
}

// ---------------------------------------------------------------------------
// Resources
// ---------------------------------------------------------------------------

/// Which editing tool is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq, InspectEnum)]
pub enum EditorTool {
    /// Select 3D entities or single voxels (Shift+Click to multi-select).
    Select,
    /// Click and drag across voxels to define a 3D selection region.
    BoxSelect,
    /// Add voxels with the active brush material.
    Paint,
    /// Remove voxels inside the active brush radius.
    Carve,
}

/// Per-frame editor state.
#[derive(Resource, Inspectable)]
#[inspect(id = "editor_state", title = "Editor State", default_open = true)]
pub struct EditorState {
    /// Active voxel authoring tool (`Paint` or `Carve`).
    pub active_tool: EditorTool,
    /// Voxel brush radius in cells (`1..=8`).
    #[inspect(range(min = 1, max = 8, step = 1))]
    pub brush_size: u32,
    /// Voxel material color applied when painting.
    #[inspect(with = "voxel_material_adapter")]
    pub current_material: VoxelMaterial,
    /// Whether voxel editing mode is active (`false` while navigating in PLAY mode).
    pub enabled: bool,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            active_tool: EditorTool::Paint,
            brush_size: 2,
            current_material: VoxelMaterial::new(128, 200, 220, 16),
            enabled: false,
        }
    }
}

/// Result of a ray-octree intersection (static world + closest dynamic instance).
#[derive(Resource, Default)]
pub struct VoxelHit {
    pub hit: Option<HitInfo>,
    pub world_t: f32,
    pub instance_hit: Option<InstanceHitInfo>,
}

#[derive(Clone, Debug)]
pub struct HitInfo {
    pub position: Vec3,
    pub normal: Vec3,
    pub cell: IVec3,
}

#[derive(Clone, Copy, Debug)]
pub struct InstanceHitInfo {
    pub entity: Entity,
    pub hit: InstanceVoxelHit,
}

// ---------------------------------------------------------------------------
// Plugin
// ---------------------------------------------------------------------------

pub struct EditorPlugin;

impl Plugin for EditorPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.add_plugins(KernelInputCorePlugin);
        app.init_resource::<EditorState>();
        app.init_resource::<VoxelHit>();
        app.init_resource::<VoxelUndoStack>();
        app.add_systems(
            PreUpdate,
            propose_voxel_tool_capture.in_set(InputSet::ProposeCapture),
        );
        app.add_systems(
            Update,
            (
                toggle_editor,
                toggle_tool,
                adjust_brush_size,
                editor_raycast,
                apply_tool,
                undo_redo_shortcuts,
            )
                .chain(),
        );
    }
}

// ---------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------

/// Propose [`CAPTURE_VOXEL_TOOL`] on `LMB` when EDIT mode is enabled over the
/// 3D viewport.
fn propose_voxel_tool_capture(
    state: Res<EditorState>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    ui_gate: Res<UiInputGate>,
    mut capture: ResMut<PointerCaptureState>,
) {
    if !state.enabled || ui_gate.pointer_over_ui || ui_gate.pointer_dragging_ui
    {
        return;
    }
    if mouse_buttons.just_pressed(MouseButton::Left) {
        capture.propose(CAPTURE_VOXEL_TOOL, MouseButton::Left);
    }
}

/// Toggle EDIT / PLAY mode via [`GlobalAction::ToggleMode`] (`Tab`).
fn toggle_editor(
    global_actions: Res<ActionState<GlobalAction>>,
    mut state: ResMut<EditorState>,
) {
    if global_actions.just_pressed(GlobalAction::ToggleMode) {
        state.enabled = !state.enabled;
    }
}

/// Switch between Select (`V`), BoxSelect (`B`), Paint (`1`), and Carve (`2`)
/// via [`LevelEditorAction`].
fn toggle_tool(
    editor_actions: Option<Res<ActionState<LevelEditorAction>>>,
    mut state: ResMut<EditorState>,
) {
    if !state.enabled {
        return;
    }
    let Some(actions) = editor_actions else {
        return;
    };
    if actions
        .just_pressed(LevelEditorAction::Editor(EditorToolAction::ToolSelect))
    {
        state.active_tool = EditorTool::Select;
    }
    if actions.just_pressed(LevelEditorAction::Editor(
        EditorToolAction::ToolBoxSelect,
    )) {
        state.active_tool = EditorTool::BoxSelect;
    }
    if actions.just_pressed(LevelEditorAction::Editor(EditorToolAction::ToolPaint))
    {
        state.active_tool = EditorTool::Paint;
    }
    if actions.just_pressed(LevelEditorAction::Editor(EditorToolAction::ToolCarve))
    {
        state.active_tool = EditorTool::Carve;
    }
}

/// Adjust brush radius (`[` / `]`) via [`LevelEditorAction`].
fn adjust_brush_size(
    editor_actions: Option<Res<ActionState<LevelEditorAction>>>,
    mut state: ResMut<EditorState>,
) {
    if !state.enabled {
        return;
    }
    let Some(actions) = editor_actions else {
        return;
    };
    if actions
        .just_pressed(LevelEditorAction::Editor(EditorToolAction::BrushLarger))
    {
        state.brush_size = (state.brush_size + 1).min(8);
    }
    if actions
        .just_pressed(LevelEditorAction::Editor(EditorToolAction::BrushSmaller))
    {
        state.brush_size = state.brush_size.saturating_sub(1).max(1);
    }
}

/// Compute the world-space picking ray for the active editor camera.
///
/// - When pointer lock is active (`pointer_locked == true`), casts from the
///   camera centre along `cam_tf.forward()`.
/// - Otherwise casts through the current cursor position via
///   [`Camera::viewport_to_world`] (works for both Perspective and Orthographic
///   projections). Returns `None` if no cursor position is available.
pub fn editor_pick_ray(
    camera: &Camera,
    cam_tf: &GlobalTransform,
    window: Option<&Window>,
    pointer_locked: bool,
) -> Option<Ray3d> {
    if pointer_locked {
        return Some(Ray3d::new(cam_tf.translation(), cam_tf.forward()));
    }
    let cursor_pos = window.and_then(Window::cursor_position)?;
    camera.viewport_to_world(cam_tf, cursor_pos).ok()
}

/// Minimum raycast distance when the SVO is small.
pub const DEFAULT_PICK_MAX_DIST: f32 = 200.0;

/// Compute the maximum raycast distance for a camera [`Projection`] and
/// [`VoxelWorld`].
///
/// With exact octree DDA ([`VoxelWorld::raycast_dda`]), tracing across the full
/// SVO diagonal (`world_size * 1.75`) is `O(depth)` and ensures 1:1 agreement
/// with the GPU ray-marcher at any distance or pitch angle. Orthographic
/// cameras additionally ensure `(far - near)` is covered for negative near
/// planes.
pub fn editor_ray_max_dist(
    projection: &Projection,
    svo: &VoxelWorld,
) -> f32 {
    let svo_diag = (svo.world_size() * 1.75).max(DEFAULT_PICK_MAX_DIST);
    match projection {
        Projection::Orthographic(ortho) => {
            (ortho.far - ortho.near).abs().max(svo_diag)
        },
        _ => svo_diag,
    }
}

/// Cast a ray from the cursor (or camera centre when pointer-locked) into the
/// static SVO and dynamic [`VoxelVolumeInstance`] entities using exact
/// parametric octree DDA and store the closest hit.
#[allow(clippy::too_many_arguments)]
fn editor_raycast(
    state: Res<EditorState>,
    ui_gate: Res<UiInputGate>,
    pointer_lock: Option<Res<PointerLockController>>,
    svo: Res<VoxelWorld>,
    camera_q: Query<(&Camera, &Transform, &Projection), With<Camera3d>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    volume_q: Query<(Entity, &GlobalTransform, &VoxelVolumeInstance)>,
    volume_assets: Option<Res<Assets<VoxelVolumeAsset>>>,
    mut hit: ResMut<VoxelHit>,
) {
    hit.hit = None;
    hit.world_t = f32::INFINITY;
    hit.instance_hit = None;
    if !state.enabled || ui_gate.pointer_over_ui || ui_gate.pointer_dragging_ui
    {
        return;
    }

    let Ok((camera, cam_tf, projection)) = camera_q.single() else {
        return;
    };

    // Derive GlobalTransform directly from Transform so picking is never 1 frame
    // behind camera movement in `Update`.
    let cam_global_tf = GlobalTransform::from(*cam_tf);
    let locked = pointer_lock.is_some_and(|pl| pl.is_locked);
    let window = window_q.single().ok();
    let Some(ray) = editor_pick_ray(camera, &cam_global_tf, window, locked)
    else {
        return;
    };

    let max_dist = editor_ray_max_dist(projection, &svo);
    if let Some(dda) = svo.raycast_dda(ray.origin, *ray.direction, max_dist) {
        let position = ray.origin + *ray.direction * dda.t_enter;
        hit.world_t = dda.t_enter;
        hit.hit = Some(HitInfo {
            position,
            normal: dda.normal,
            cell: dda.cell,
        });
    }

    if let Some(assets) = volume_assets.as_deref() {
        let mut best_inst: Option<InstanceHitInfo> = None;
        for (entity, gtf, inst) in volume_q.iter() {
            let Some(asset) = assets.get(&inst.asset) else {
                continue;
            };
            let (wmin, wmax) = asset.world_aabb(gtf, inst.voxel_scale);
            let Some(t_aabb) = crate::selection::ray_aabb_intersect(
                ray.origin,
                *ray.direction,
                wmin,
                wmax,
                max_dist,
            ) else {
                continue;
            };
            if best_inst.is_some_and(|b| t_aabb > b.hit.t_world) {
                continue;
            }
            if let Some(ihit) = raycast_volume_instance(
                asset,
                gtf,
                inst.voxel_scale,
                ray.origin,
                *ray.direction,
                max_dist,
            ) {
                if best_inst.is_none_or(|b| ihit.t_world < b.hit.t_world) {
                    best_inst = Some(InstanceHitInfo { entity, hit: ihit });
                }
            }
        }
        hit.instance_hit = best_inst;
    }
}

/// Apply a Paint/Carve brush to a [`VoxelVolumeInstance`] using CoW
/// fork-on-edit and record an atomic `EntityVoxelEdit` on [`VoxelUndoStack`].
pub fn apply_brush_to_volume_instance(
    entity: Entity,
    inst: &mut VoxelVolumeInstance,
    shared_count: usize,
    assets: &mut Assets<VoxelVolumeAsset>,
    undo: &mut VoxelUndoStack,
    tool: EditorTool,
    brush_size: u32,
    material: VoxelMaterial,
    local_voxel: IVec3,
    local_normal: IVec3,
) -> usize {
    let prev_handle = inst.asset.clone();
    let Some(asset) =
        fork_volume_asset_for_edit(inst, assets, shared_count > 1)
    else {
        return 0;
    };
    let new_handle = inst.asset.clone();

    let local_r = (brush_size as f32 / inst.voxel_scale.max(1e-4)).clamp(0.5, 32.0);
    let local_ri = local_r.ceil() as i32;
    let center = match tool {
        EditorTool::Paint => local_voxel + local_normal,
        EditorTool::Carve => local_voxel,
        _ => return 0,
    };
    let after_mat = match tool {
        EditorTool::Paint => Some(material),
        EditorTool::Carve => None,
        _ => return 0,
    };

    let side = 1i32 << asset.svo.max_depth;
    let mut batch: Vec<(IVec3, Option<VoxelMaterial>)> = Vec::new();
    let mut recorded: Vec<crate::undo::VoxelEdit> = Vec::new();
    apply_brush(center, local_ri, local_r, |cell| {
        if cell.x < 0
            || cell.y < 0
            || cell.z < 0
            || cell.x >= side
            || cell.y >= side
            || cell.z >= side
        {
            return;
        }
        let before = asset.get_local_voxel(cell);
        if before != after_mat {
            batch.push((cell, after_mat));
            recorded.push(crate::undo::VoxelEdit {
                pos: cell,
                before,
                after: after_mat,
            });
        }
    });

    if batch.is_empty() {
        return 0;
    }
    let changed = asset.apply_local_edits(batch);
    if changed > 0 {
        let label = match tool {
            EditorTool::Paint => "Paint Entity",
            EditorTool::Carve => "Carve Entity",
            _ => "Edit Entity",
        };
        undo.push_entity_voxel_edit(
            label,
            entity,
            prev_handle,
            new_handle,
            recorded,
        );
    }
    changed
}

/// Apply paint/carve when [`CAPTURE_VOXEL_TOOL`] owns pointer capture (and
/// editor is active), routing to whichever of static [`VoxelWorld`] or a
/// dynamic [`VoxelVolumeInstance`] was hit closest.
#[allow(clippy::too_many_arguments)]
fn apply_tool(
    capture: Res<PointerCaptureState>,
    state: Res<EditorState>,
    hit: Res<VoxelHit>,
    mut svo: ResMut<VoxelWorld>,
    mut undo: ResMut<VoxelUndoStack>,
    mut volume_assets: Option<ResMut<Assets<VoxelVolumeAsset>>>,
    mut volumes: Query<(Entity, &mut VoxelVolumeInstance)>,
) {
    if !state.enabled
        || !capture.is_owned_by(CAPTURE_VOXEL_TOOL)
        || !matches!(state.active_tool, EditorTool::Paint | EditorTool::Carve)
    {
        if undo.has_active_stroke() {
            undo.commit_stroke();
        }
        return;
    }

    // Route to dynamic VoxelVolumeInstance if it was hit closer than static world.
    if let Some(inst_hit) = hit.instance_hit {
        if inst_hit.hit.t_world <= hit.world_t {
            if let Some(assets) = volume_assets.as_deref_mut() {
                let target_asset_id = volumes
                    .get(inst_hit.entity)
                    .ok()
                    .map(|(_, i)| i.asset.id());
                if let Some(asset_id) = target_asset_id {
                    let shared_count = volumes
                        .iter()
                        .filter(|(_, i)| i.asset.id() == asset_id)
                        .count();
                    if let Ok((_, mut inst)) = volumes.get_mut(inst_hit.entity)
                    {
                        apply_brush_to_volume_instance(
                            inst_hit.entity,
                            &mut inst,
                            shared_count,
                            assets,
                            &mut undo,
                            state.active_tool,
                            state.brush_size,
                            state.current_material,
                            inst_hit.hit.local_voxel,
                            inst_hit.hit.local_normal,
                        );
                        return;
                    }
                }
            }
        }
    }

    let Some(ref info) = hit.hit else { return };

    if !undo.has_active_stroke() {
        let label = match state.active_tool {
            EditorTool::Paint => "Paint",
            EditorTool::Carve => "Carve",
            EditorTool::Select | EditorTool::BoxSelect => return,
        };
        undo.begin_stroke(label);
    }

    let brush_r = state.brush_size as f32;
    let brush_ri = state.brush_size as i32;

    match state.active_tool {
        EditorTool::Paint => {
            let center = info.cell + info.normal.round().as_ivec3();
            apply_brush(center, brush_ri, brush_r, |cell| {
                undo.apply_and_record(&mut svo, cell, Some(state.current_material));
            });
        },
        EditorTool::Carve => {
            apply_brush(info.cell, brush_ri, brush_r, |cell| {
                undo.apply_and_record(&mut svo, cell, None);
            });
        },
        EditorTool::Select | EditorTool::BoxSelect => {},
    }
}

/// Undo (`Ctrl+Z`) and Redo (`Ctrl+Y`) via [`GlobalAction`].
///
/// Undoes entity transform strokes first when an entity is selected (or when
/// the voxel undo stack is empty), otherwise undoes voxel/entity/detach/bake
/// strokes.
#[allow(clippy::too_many_arguments)]
fn undo_redo_shortcuts(
    mut commands: Commands,
    global_actions: Res<ActionState<GlobalAction>>,
    mut selected: Option<ResMut<kernel_introspect::SelectedEntities>>,
    mut svo: ResMut<VoxelWorld>,
    mut undo: ResMut<VoxelUndoStack>,
    mut volume_assets: Option<ResMut<Assets<VoxelVolumeAsset>>>,
    mut instances: Query<&mut VoxelVolumeInstance>,
    mut transform_undo: Option<ResMut<crate::gizmo::TransformUndoStack>>,
    mut transforms: Query<&mut Transform>,
) {
    let prefer_transform =
        selected.as_deref().is_some_and(|s| s.primary().is_some());

    if global_actions.just_pressed(GlobalAction::Undo) {
        if let Some(ref mut t_undo) = transform_undo {
            if (prefer_transform || undo.undo_len() == 0)
                && t_undo.undo_query(&mut transforms)
            {
                return;
            }
        }
        undo.undo_full(
            &mut svo,
            volume_assets.as_deref_mut(),
            &mut commands,
            &mut instances,
            selected.as_deref_mut(),
        );
    } else if global_actions.just_pressed(GlobalAction::Redo) {
        if let Some(ref mut t_undo) = transform_undo {
            if (prefer_transform || undo.redo_len() == 0)
                && t_undo.redo_query(&mut transforms)
            {
                return;
            }
        }
        undo.redo_full(
            &mut svo,
            volume_assets.as_deref_mut(),
            &mut commands,
            &mut instances,
            selected.as_deref_mut(),
        );
    }
}

fn apply_brush(
    center: IVec3,
    brush_ri: i32,
    brush_r: f32,
    mut apply: impl FnMut(IVec3),
) {
    for dx in -brush_ri..=brush_ri {
        for dy in -brush_ri..=brush_ri {
            for dz in -brush_ri..=brush_ri {
                let offset = IVec3::new(dx, dy, dz);
                if offset.as_vec3().length() <= brush_r {
                    apply(center + offset);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_state_defaults() {
        let state = EditorState::default();
        assert_eq!(state.active_tool, EditorTool::Paint);
        assert_eq!(state.brush_size, 2);
        assert!(!state.enabled);
    }

    #[test]
    fn brush_sphere_coverage() {
        // Brush size 1 should cover a 3x3x3 area, filtering by distance
        let brush_r = 1.0f32;
        let brush_ri = 1i32;
        let mut count = 0u32;
        for dx in -brush_ri..=brush_ri {
            for dy in -brush_ri..=brush_ri {
                for dz in -brush_ri..=brush_ri {
                    let off = IVec3::new(dx, dy, dz);
                    if off.as_vec3().length() <= brush_r {
                        count += 1;
                    }
                }
            }
        }
        // Centre + 6 face neighbours = 7
        assert_eq!(count, 7);
    }

    #[test]
    fn hit_test_raycast() {
        let mut world = VoxelWorld::new(8);
        let mat = VoxelMaterial::new(255, 0, 0, 16);
        // Place a block at (128,128,128)
        world.set_voxel(IVec3::new(128, 128, 128), mat);

        // Cast towards it
        let origin = Vec3::new(128.5, 128.5, 140.0);
        let dir = Vec3::new(0.0, 0.0, -1.0);
        let result = world.raycast(origin, dir, 50.0);
        assert!(result.is_some());
    }

    #[test]
    fn editor_pick_ray_uses_cursor_when_unlocked_and_center_when_locked() {
        use bevy::camera::CameraProjection;

        let mut camera = Camera::default();
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: UVec2::new(800, 600),
            scale_factor: 1.0,
        });
        camera.computed.clip_from_view =
            PerspectiveProjection::default().get_clip_from_view();
        let cam_tf = GlobalTransform::from(Transform::from_xyz(0.0, 0.0, 10.0));

        // Pointer locked → casts straight along camera forward even without a window.
        let locked_ray = editor_pick_ray(&camera, &cam_tf, None, true)
            .expect("locked ray");
        assert!((locked_ray.origin - Vec3::new(0.0, 0.0, 10.0)).length() < 1e-4);
        assert!((*locked_ray.direction - Vec3::NEG_Z).length() < 1e-4);

        // Pointer unlocked with no cursor → None.
        assert!(editor_pick_ray(&camera, &cam_tf, None, false).is_none());

        // Pointer unlocked with cursor on right half of viewport → ray angles +X.
        let mut window = Window {
            resolution: (800, 600).into(),
            ..default()
        };
        window.set_cursor_position(Some(Vec2::new(700.0, 300.0)));
        let cursor_ray = editor_pick_ray(&camera, &cam_tf, Some(&window), false)
            .expect("cursor ray");
        assert!(cursor_ray.direction.x > 0.1);
        assert!(cursor_ray.direction.z < 0.0);
    }

    #[test]
    fn ortho_pick_ray_reaches_voxel_across_negative_near_plane() {
        use bevy::camera::{
            CameraProjection,
            ScalingMode,
        };

        let ortho = OrthographicProjection {
            near: -512.0,
            far: 512.0,
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 64.0,
            },
            ..OrthographicProjection::default_3d()
        };
        let mut proj = ortho.clone();
        proj.update(800.0, 600.0);

        let mut camera = Camera::default();
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: UVec2::new(800, 600),
            scale_factor: 1.0,
        });
        camera.computed.clip_from_view = proj.get_clip_from_view();

        let cam_tf =
            GlobalTransform::from(Transform::from_xyz(128.5, 128.5, 160.0));
        let mut window = Window {
            resolution: (800, 600).into(),
            ..default()
        };
        window.set_cursor_position(Some(Vec2::new(400.0, 300.0)));

        let ray = editor_pick_ray(&camera, &cam_tf, Some(&window), false)
            .expect("ortho ray");
        // Ray origin starts on the negative near plane behind the camera.
        assert!(ray.origin.z > 600.0);

        let mut world = VoxelWorld::new(8);
        world.set_voxel(
            IVec3::new(128, 128, 128),
            VoxelMaterial::new(255, 0, 0, 16),
        );

        let max_dist =
            editor_ray_max_dist(&Projection::Orthographic(ortho), &world);
        assert!(max_dist >= 1024.0);
        let dda = world
            .raycast_dda(ray.origin, *ray.direction, max_dist)
            .expect("ortho DDA hit");
        assert_eq!(dda.cell, IVec3::new(128, 128, 128));
    }

    #[test]
    fn carving_shared_instance_forks_cow_and_undoes_cleanly() {
        let mut world = World::new();
        let mut vw = VoxelWorld::new(4);
        let red = VoxelMaterial::new(220, 40, 40, 12);
        for x in 0..4 {
            for y in 0..4 {
                for z in 0..4 {
                    vw.set_voxel(IVec3::new(x, y, z), red);
                }
            }
        }
        let asset = VoxelVolumeAsset::from_world_region(
            &vw,
            IVec3::ZERO,
            IVec3::splat(3),
        )
        .unwrap();

        let mut assets = Assets::<VoxelVolumeAsset>::default();
        let shared = assets.add(asset);
        world.insert_resource(vw);
        world.insert_resource(assets);
        world.init_resource::<VoxelUndoStack>();

        let e_a = world
            .spawn(VoxelVolumeInstance::new(shared.clone()))
            .id();
        let e_b = world
            .spawn(VoxelVolumeInstance::new(shared.clone()))
            .id();

        let changed = {
            let mut inst_a =
                world.get::<VoxelVolumeInstance>(e_a).unwrap().clone();
            let n = world.resource_scope(
                |world, mut assets: Mut<Assets<VoxelVolumeAsset>>| {
                    let mut undo = world.resource_mut::<VoxelUndoStack>();
                    apply_brush_to_volume_instance(
                        e_a,
                        &mut inst_a,
                        2,
                        &mut assets,
                        &mut undo,
                        EditorTool::Carve,
                        1,
                        red,
                        IVec3::new(1, 1, 1),
                        IVec3::Y,
                    )
                },
            );
            *world.get_mut::<VoxelVolumeInstance>(e_a).unwrap() = inst_a;
            n
        };
        assert!(changed > 0);

        // CoW forked e_a while e_b keeps the untouched shared handle.
        let h_a = world.get::<VoxelVolumeInstance>(e_a).unwrap().asset.clone();
        let h_b = world.get::<VoxelVolumeInstance>(e_b).unwrap().asset.clone();
        assert_ne!(h_a.id(), h_b.id());
        assert_eq!(
            world
                .resource::<Assets<VoxelVolumeAsset>>()
                .get(&h_a)
                .unwrap()
                .get_local_voxel(IVec3::new(1, 1, 1)),
            None
        );
        assert_eq!(
            world
                .resource::<Assets<VoxelVolumeAsset>>()
                .get(&h_b)
                .unwrap()
                .get_local_voxel(IVec3::new(1, 1, 1)),
            Some(red)
        );

        // Undo restores the original shared handle on e_a.
        assert!(VoxelUndoStack::undo_exclusive(&mut world));
        let h_a_after =
            world.get::<VoxelVolumeInstance>(e_a).unwrap().asset.clone();
        assert_eq!(h_a_after.id(), h_b.id());
    }

    #[test]
    fn perspective_dda_pick_reaches_voxels_beyond_200_units() {
        let mut world = VoxelWorld::new(10); // 1024³
        world.set_voxel(
            IVec3::new(500, 500, 200),
            VoxelMaterial::new(100, 200, 255, 16),
        );
        let max_dist = editor_ray_max_dist(
            &Projection::Perspective(PerspectiveProjection::default()),
            &world,
        );
        assert!(max_dist > 1000.0);
        // 350 units away — previously missed by the 200-unit linear raycast cutoff.
        let hit = world
            .raycast_dda(Vec3::new(500.5, 500.5, 550.0), Vec3::NEG_Z, max_dist)
            .expect("long-range DDA hit");
        assert_eq!(hit.cell, IVec3::new(500, 500, 200));
        assert_eq!(hit.normal, Vec3::Z);
    }
}
