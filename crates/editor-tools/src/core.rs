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
    VoxelMaterial,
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

/// Result of a ray-octree intersection.
#[derive(Resource, Default)]
pub struct VoxelHit {
    pub hit: Option<HitInfo>,
}

#[derive(Clone, Debug)]
pub struct HitInfo {
    pub position: Vec3,
    pub normal: Vec3,
    pub cell: IVec3,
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
/// SVO using exact parametric octree DDA and store the hit.
fn editor_raycast(
    state: Res<EditorState>,
    ui_gate: Res<UiInputGate>,
    pointer_lock: Option<Res<PointerLockController>>,
    svo: Res<VoxelWorld>,
    camera_q: Query<(&Camera, &Transform, &Projection), With<Camera3d>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut hit: ResMut<VoxelHit>,
) {
    hit.hit = None;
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
        hit.hit = Some(HitInfo {
            position,
            normal: dda.normal,
            cell: dda.cell,
        });
    }
}

/// Apply paint/carve when [`CAPTURE_VOXEL_TOOL`] owns pointer capture (and
/// editor is active), recording each drag as an atomic undo stroke.
fn apply_tool(
    capture: Res<PointerCaptureState>,
    state: Res<EditorState>,
    hit: Res<VoxelHit>,
    mut svo: ResMut<VoxelWorld>,
    mut undo: ResMut<VoxelUndoStack>,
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
/// the voxel undo stack is empty), otherwise undoes voxel strokes.
fn undo_redo_shortcuts(
    global_actions: Res<ActionState<GlobalAction>>,
    selected: Option<Res<kernel_introspect::SelectedEntities>>,
    mut svo: ResMut<VoxelWorld>,
    mut undo: ResMut<VoxelUndoStack>,
    mut transform_undo: Option<ResMut<crate::gizmo::TransformUndoStack>>,
    mut transforms: Query<&mut Transform>,
) {
    let prefer_transform =
        selected.is_some_and(|s| s.primary().is_some());

    if global_actions.just_pressed(GlobalAction::Undo) {
        if let Some(ref mut t_undo) = transform_undo {
            if (prefer_transform || undo.undo_len() == 0)
                && t_undo.undo_query(&mut transforms)
            {
                return;
            }
        }
        undo.undo(&mut svo);
    } else if global_actions.just_pressed(GlobalAction::Redo) {
        if let Some(ref mut t_undo) = transform_undo {
            if (prefer_transform || undo.redo_len() == 0)
                && t_undo.redo_query(&mut transforms)
            {
                return;
            }
        }
        undo.redo(&mut svo);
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
