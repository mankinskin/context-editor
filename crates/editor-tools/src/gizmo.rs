//! Interactive 3D X-ray Transform Gizmo (`TransformGizmoPlugin`).
//!
//! Renders Translate / Rotate / Scale handles in the `diagram-render` X-ray
//! pass around the centroid of [`SelectedEntities`], captures pointer input
//! via [`CAPTURE_GIZMO_HANDLE`] (higher priority than voxel tools & camera),
//! supports grid/angle/scale snapping, and records undoable transform strokes
//! on [`TransformUndoStack`].

use bevy::{
    camera::ScalingMode,
    prelude::*,
    window::PrimaryWindow,
};
use diagram_render::DiagramDrawBuffer;
use kernel_input::{
    ActionState,
    InputSet,
    PointerCaptureState,
    PointerLockController,
    UiInputGate,
};
use kernel_introspect::{
    InspectEnum,
    Inspectable,
    SelectedEntities,
};

use crate::{
    core::{
        editor_pick_ray,
        EditorState,
    },
    input_actions::{
        EditorToolAction,
        LevelEditorAction,
        CAPTURE_GIZMO_HANDLE,
    },
};

// ---------------------------------------------------------------------------
// Settings, Mode, Axis
// ---------------------------------------------------------------------------

/// Active transform gizmo manipulation mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, InspectEnum)]
pub enum GizmoMode {
    #[default]
    Translate,
    Rotate,
    Scale,
}

impl GizmoMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Translate => "Translate",
            Self::Rotate => "Rotate",
            Self::Scale => "Scale",
        }
    }
}

/// Principal world axis handle on the transform gizmo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GizmoAxis {
    X,
    Y,
    Z,
}

impl GizmoAxis {
    pub const ALL: [Self; 3] = [Self::X, Self::Y, Self::Z];

    pub const fn unit_vec(self) -> Vec3 {
        match self {
            Self::X => Vec3::X,
            Self::Y => Vec3::Y,
            Self::Z => Vec3::Z,
        }
    }

    pub const fn color(self) -> LinearRgba {
        match self {
            Self::X => LinearRgba::new(0.95, 0.25, 0.25, 1.0),
            Self::Y => LinearRgba::new(0.25, 0.92, 0.35, 1.0),
            Self::Z => LinearRgba::new(0.28, 0.55, 1.0, 1.0),
        }
    }
}

/// User-configurable transform gizmo settings exposed in the Inspector.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Inspectable)]
#[inspect(
    id = "transform_gizmo",
    title = "Transform Gizmo",
    default_open = false
)]
pub struct GizmoSettings {
    /// Active manipulation mode (`Translate`, `Rotate`, or `Scale`).
    pub mode: GizmoMode,
    /// Translation snap step in world units (`0.0` = free, e.g. `0.25` or `1.0`).
    #[inspect(range(min = 0.0, max = 4.0, step = 0.25))]
    pub grid_snap: f32,
    /// Rotation snap increment in degrees (`0.0` = free, e.g. `15.0` or `45.0`).
    #[inspect(range(min = 0.0, max = 90.0, step = 15.0))]
    pub angle_snap_deg: f32,
    /// Scale snap increment (`0.0` = free, e.g. `0.1` or `0.25`).
    #[inspect(range(min = 0.0, max = 1.0, step = 0.05))]
    pub scale_snap: f32,
}

impl Default for GizmoSettings {
    fn default() -> Self {
        Self {
            mode: GizmoMode::Translate,
            grid_snap: 0.0,
            angle_snap_deg: 0.0,
            scale_snap: 0.0,
        }
    }
}

// ---------------------------------------------------------------------------
// Transform Undo Stack
// ---------------------------------------------------------------------------

/// A single entity transform diff recorded during a gizmo drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformEdit {
    pub entity: Entity,
    pub before: Transform,
    pub after: Transform,
}

/// Atomic group of entity transform edits from one gizmo drag.
#[derive(Clone, Debug)]
pub struct TransformStroke {
    pub label: String,
    pub edits: Vec<TransformEdit>,
}

/// Bounded undo/redo history for entity [`Transform`] gizmo operations.
#[derive(Resource)]
pub struct TransformUndoStack {
    undo: Vec<TransformStroke>,
    redo: Vec<TransformStroke>,
    max_history: usize,
}

impl Default for TransformUndoStack {
    fn default() -> Self {
        Self::new(64)
    }
}

impl TransformUndoStack {
    pub fn new(max_history: usize) -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            max_history: max_history.max(1),
        }
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub fn push(
        &mut self,
        stroke: TransformStroke,
    ) {
        if stroke.edits.is_empty() {
            return;
        }
        self.redo.clear();
        self.undo.push(stroke);
        if self.undo.len() > self.max_history {
            self.undo.remove(0);
        }
    }

    /// Undo the latest transform stroke against a Bevy [`World`].
    pub fn undo_world(
        &mut self,
        world: &mut World,
    ) -> bool {
        let Some(stroke) = self.undo.pop() else {
            return false;
        };
        for edit in &stroke.edits {
            if let Some(mut tf) = world.get_mut::<Transform>(edit.entity) {
                *tf = edit.before;
            }
        }
        self.redo.push(stroke);
        true
    }

    /// Redo the last undone transform stroke against a Bevy [`World`].
    pub fn redo_world(
        &mut self,
        world: &mut World,
    ) -> bool {
        let Some(stroke) = self.redo.pop() else {
            return false;
        };
        for edit in &stroke.edits {
            if let Some(mut tf) = world.get_mut::<Transform>(edit.entity) {
                *tf = edit.after;
            }
        }
        self.undo.push(stroke);
        true
    }

    /// Undo using a `Query<&mut Transform>` inside a regular ECS system.
    pub fn undo_query(
        &mut self,
        transforms: &mut Query<&mut Transform>,
    ) -> bool {
        let Some(stroke) = self.undo.pop() else {
            return false;
        };
        for edit in &stroke.edits {
            if let Ok(mut tf) = transforms.get_mut(edit.entity) {
                *tf = edit.before;
            }
        }
        self.redo.push(stroke);
        true
    }

    /// Redo using a `Query<&mut Transform>` inside a regular ECS system.
    pub fn redo_query(
        &mut self,
        transforms: &mut Query<&mut Transform>,
    ) -> bool {
        let Some(stroke) = self.redo.pop() else {
            return false;
        };
        for edit in &stroke.edits {
            if let Ok(mut tf) = transforms.get_mut(edit.entity) {
                *tf = edit.after;
            }
        }
        self.undo.push(stroke);
        true
    }
}

// ---------------------------------------------------------------------------
// Pure Ray-Axis / Ray-Plane / Snapping Math
// ---------------------------------------------------------------------------

/// Compute a camera-distance-scaled world radius so gizmo handles maintain a
/// consistent screen size in both Perspective and Orthographic projections.
pub fn gizmo_world_radius(
    camera_pos: Vec3,
    pivot: Vec3,
    projection: &Projection,
) -> f32 {
    match projection {
        Projection::Orthographic(ortho) => {
            let view_h = match ortho.scaling_mode {
                ScalingMode::FixedVertical { viewport_height } => {
                    viewport_height
                },
                ScalingMode::FixedHorizontal { viewport_width } => {
                    viewport_width
                },
                _ => 32.0 * ortho.scale.max(0.01),
            };
            (view_h * 0.18).clamp(1.5, 48.0)
        },
        _ => (camera_pos.distance(pivot) * 0.14).clamp(1.5, 48.0),
    }
}

/// Snap `value` to the nearest multiple of `step` when `step > 0`.
pub fn snap_value(
    value: f32,
    step: f32,
) -> f32 {
    if step > 1e-6 {
        (value / step).round() * step
    } else {
        value
    }
}

/// Closest-point projection between a 3D ray (`ray.origin + s * ray.direction`,
/// `s >= 0`) and an infinite axis line (`origin + t * axis_dir`).
///
/// Returns `(t_on_axis, distance_between_lines)` or `None` if parallel or
/// behind the ray origin.
pub fn ray_closest_param_on_axis(
    ray: Ray3d,
    origin: Vec3,
    axis_dir: Vec3,
) -> Option<(f32, f32)> {
    let d1 = *ray.direction;
    let d2 = axis_dir.normalize_or_zero();
    if d2 == Vec3::ZERO {
        return None;
    }
    let r = ray.origin - origin;
    let a = d1.dot(d1); // 1.0
    let b = d1.dot(d2);
    let c = d2.dot(d2); // 1.0
    let d = d1.dot(r);
    let e = d2.dot(r);
    let denom = a * c - b * b;
    if denom.abs() < 1e-6 {
        return None;
    }

    let s = (b * e - c * d) / denom;
    if s < 0.0 {
        return None;
    }
    let t = (a * e - b * d) / denom;
    let p_ray = ray.origin + d1 * s;
    let p_axis = origin + d2 * t;
    Some((t, p_ray.distance(p_axis)))
}

/// Intersect `ray` with the plane passing through `plane_origin` with normal
/// `plane_normal` (for `s >= 0`).
pub fn ray_plane_intersect(
    ray: Ray3d,
    plane_origin: Vec3,
    plane_normal: Vec3,
) -> Option<Vec3> {
    let n = plane_normal.normalize_or_zero();
    if n == Vec3::ZERO {
        return None;
    }
    let denom = (*ray.direction).dot(n);
    if denom.abs() < 1e-5 {
        return None;
    }
    let s = (plane_origin - ray.origin).dot(n) / denom;
    (s >= 0.0).then(|| ray.origin + *ray.direction * s)
}

/// Signed rotation angle (radians) around `axis` from `start_vec` to `cur_vec`.
pub fn compute_rotate_angle(
    axis: Vec3,
    start_vec: Vec3,
    cur_vec: Vec3,
) -> f32 {
    let a = axis.normalize_or_zero();
    let u = (start_vec - a * start_vec.dot(a)).normalize_or_zero();
    let v = (cur_vec - a * cur_vec.dot(a)).normalize_or_zero();
    if u == Vec3::ZERO || v == Vec3::ZERO {
        return 0.0;
    }
    let sin_a = a.dot(u.cross(v));
    let cos_a = u.dot(v);
    sin_a.atan2(cos_a)
}

/// Hit-test the 3 axis handles of the gizmo at `pivot` with radius `radius`.
pub fn hit_test_gizmo(
    ray: Ray3d,
    pivot: Vec3,
    radius: f32,
    mode: GizmoMode,
) -> Option<GizmoAxis> {
    match mode {
        GizmoMode::Translate | GizmoMode::Scale => {
            let threshold = radius * 0.14;
            let mut best: Option<(GizmoAxis, f32)> = None;
            for axis in GizmoAxis::ALL {
                if let Some((t, dist)) =
                    ray_closest_param_on_axis(ray, pivot, axis.unit_vec())
                {
                    if t >= radius * 0.06
                        && t <= radius * 1.15
                        && dist <= threshold
                        && best.is_none_or(|(_, d)| dist < d)
                    {
                        best = Some((axis, dist));
                    }
                }
            }
            best.map(|(a, _)| a)
        },
        GizmoMode::Rotate => {
            let ring_tol = radius * 0.16;
            let mut best: Option<(GizmoAxis, f32)> = None;
            for axis in GizmoAxis::ALL {
                if let Some(hit) =
                    ray_plane_intersect(ray, pivot, axis.unit_vec())
                {
                    let err = (hit.distance(pivot) - radius).abs();
                    if err <= ring_tol && best.is_none_or(|(_, e)| err < e) {
                        best = Some((axis, err));
                    }
                }
            }
            best.map(|(a, _)| a)
        },
    }
}

// ---------------------------------------------------------------------------
// Active Drag State & Plugin
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct ActiveGizmoDrag {
    axis: GizmoAxis,
    mode: GizmoMode,
    pivot: Vec3,
    radius: f32,
    start_param: f32,
    start_vec: Vec3,
    initial_transforms: Vec<(Entity, Transform)>,
}

/// Transient hover and active drag state for the transform gizmo.
#[derive(Resource, Default, Clone, Debug)]
pub struct GizmoDragState {
    pub hovered_axis: Option<GizmoAxis>,
    active: Option<ActiveGizmoDrag>,
}

impl GizmoDragState {
    pub fn is_dragging(&self) -> bool {
        self.active.is_some()
    }
}

/// Registers interactive X-ray Translate / Rotate / Scale gizmo systems and
/// [`TransformUndoStack`].
pub struct TransformGizmoPlugin;

impl Plugin for TransformGizmoPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.init_resource::<GizmoSettings>();
        app.init_resource::<GizmoDragState>();
        app.init_resource::<TransformUndoStack>();
        app.add_systems(
            PreUpdate,
            propose_gizmo_capture.in_set(InputSet::ProposeCapture),
        );
        app.add_systems(
            Update,
            (
                gizmo_mode_shortcuts,
                gizmo_drag_system,
                draw_transform_gizmo,
            )
                .chain(),
        );
    }
}

// ---------------------------------------------------------------------------
// Helpers & Systems
// ---------------------------------------------------------------------------

fn compute_selection_pivot(
    selected: &SelectedEntities,
    transforms: &Query<&Transform>,
) -> Option<Vec3> {
    let mut sum = Vec3::ZERO;
    let mut count = 0u32;
    for &entity in &selected.entities {
        if let Ok(tf) = transforms.get(entity) {
            sum += tf.translation;
            count += 1;
        }
    }
    (count > 0).then(|| sum / (count as f32))
}

fn compute_selection_pivot_mut(
    selected: &SelectedEntities,
    transforms: &Query<&mut Transform>,
) -> Option<Vec3> {
    let mut sum = Vec3::ZERO;
    let mut count = 0u32;
    for &entity in &selected.entities {
        if let Ok(tf) = transforms.get(entity) {
            sum += tf.translation;
            count += 1;
        }
    }
    (count > 0).then(|| sum / (count as f32))
}

/// Hit-test gizmo handles on hover and propose [`CAPTURE_GIZMO_HANDLE`] on
/// `LMB` press before voxel tools or camera controls can claim it.
#[allow(clippy::too_many_arguments)]
fn propose_gizmo_capture(
    editor: Res<EditorState>,
    settings: Res<GizmoSettings>,
    selected: Res<SelectedEntities>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    ui_gate: Res<UiInputGate>,
    pointer_lock: Option<Res<PointerLockController>>,
    camera_q: Query<(&Camera, &Transform, &Projection), With<Camera3d>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    transforms: Query<&Transform>,
    mut capture: ResMut<PointerCaptureState>,
    mut drag_state: ResMut<GizmoDragState>,
) {
    if !editor.enabled || ui_gate.pointer_over_ui || ui_gate.pointer_dragging_ui
    {
        drag_state.hovered_axis = None;
        return;
    }
    let Some(pivot) = compute_selection_pivot(&selected, &transforms) else {
        drag_state.hovered_axis = None;
        return;
    };
    let Ok((camera, cam_tf, projection)) = camera_q.single() else {
        drag_state.hovered_axis = None;
        return;
    };
    let cam_global_tf = GlobalTransform::from(*cam_tf);
    let locked = pointer_lock.is_some_and(|pl| pl.is_locked);
    let window = window_q.single().ok();
    let Some(ray) = editor_pick_ray(camera, &cam_global_tf, window, locked)
    else {
        drag_state.hovered_axis = None;
        return;
    };

    let radius = gizmo_world_radius(cam_tf.translation, pivot, projection);
    let hovered = hit_test_gizmo(ray, pivot, radius, settings.mode);
    drag_state.hovered_axis = hovered;

    if hovered.is_some() && mouse_buttons.just_pressed(MouseButton::Left) {
        capture.propose(CAPTURE_GIZMO_HANDLE, MouseButton::Left);
    }
}

/// Switch between Translate (`G`), Rotate (`R`), and Scale (`T`) gizmo modes.
fn gizmo_mode_shortcuts(
    editor: Res<EditorState>,
    actions: Option<Res<ActionState<LevelEditorAction>>>,
    mut settings: ResMut<GizmoSettings>,
) {
    if !editor.enabled {
        return;
    }
    let Some(actions) = actions else {
        return;
    };
    if actions.just_pressed(LevelEditorAction::Editor(
        EditorToolAction::GizmoTranslate,
    )) {
        settings.mode = GizmoMode::Translate;
    }
    if actions.just_pressed(LevelEditorAction::Editor(
        EditorToolAction::GizmoRotate,
    )) {
        settings.mode = GizmoMode::Rotate;
    }
    if actions
        .just_pressed(LevelEditorAction::Editor(EditorToolAction::GizmoScale))
    {
        settings.mode = GizmoMode::Scale;
    }
}

/// Apply live Translate / Rotate / Scale deltas while [`CAPTURE_GIZMO_HANDLE`]
/// owns pointer capture, and push a [`TransformStroke`] onto
/// [`TransformUndoStack`] when the drag finishes.
#[allow(clippy::too_many_arguments)]
fn gizmo_drag_system(
    editor: Res<EditorState>,
    settings: Res<GizmoSettings>,
    capture: Res<PointerCaptureState>,
    selected: Res<SelectedEntities>,
    pointer_lock: Option<Res<PointerLockController>>,
    camera_q: Query<(&Camera, &Transform, &Projection), With<Camera3d>>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut transforms: Query<&mut Transform, Without<Camera3d>>,
    mut drag_state: ResMut<GizmoDragState>,
    mut transform_undo: ResMut<TransformUndoStack>,
) {
    let owned = editor.enabled && capture.is_owned_by(CAPTURE_GIZMO_HANDLE);

    if !owned {
        if let Some(done) = drag_state.active.take() {
            let mut edits = Vec::new();
            for (entity, before) in done.initial_transforms {
                if let Ok(tf) = transforms.get(entity) {
                    if *tf != before {
                        edits.push(TransformEdit {
                            entity,
                            before,
                            after: *tf,
                        });
                    }
                }
            }
            if !edits.is_empty() {
                transform_undo.push(TransformStroke {
                    label: format!("Gizmo {}", done.mode.label()),
                    edits,
                });
            }
        }
        return;
    }

    let Ok((camera, cam_tf, projection)) = camera_q.single() else {
        return;
    };
    let cam_global_tf = GlobalTransform::from(*cam_tf);
    let locked = pointer_lock.is_some_and(|pl| pl.is_locked);
    let window = window_q.single().ok();
    let Some(ray) = editor_pick_ray(camera, &cam_global_tf, window, locked)
    else {
        return;
    };

    // Initialize drag on the first captured frame.
    if drag_state.active.is_none() {
        let Some(axis) = drag_state.hovered_axis else {
            return;
        };
        let Some(pivot) = compute_selection_pivot_mut(
            &selected,
            // Compute centroid over non-camera entities.
            &transforms.transmute_lens::<&mut Transform>().query(),
        ) else {
            return;
        };
        let radius = gizmo_world_radius(cam_tf.translation, pivot, projection);
        let axis_dir = axis.unit_vec();

        let start_param = ray_closest_param_on_axis(ray, pivot, axis_dir)
            .map_or(0.0, |(t, _)| t);
        let start_vec = ray_plane_intersect(ray, pivot, axis_dir)
            .map_or(Vec3::ZERO, |p| p - pivot);

        let initial_transforms: Vec<(Entity, Transform)> = selected
            .entities
            .iter()
            .filter_map(|&e| transforms.get(e).ok().map(|tf| (e, *tf)))
            .collect();
        if initial_transforms.is_empty() {
            return;
        }

        drag_state.active = Some(ActiveGizmoDrag {
            axis,
            mode: settings.mode,
            pivot,
            radius,
            start_param,
            start_vec,
            initial_transforms,
        });
        return;
    }

    let Some(ref active) = drag_state.active else {
        return;
    };
    let axis_dir = active.axis.unit_vec();

    match active.mode {
        GizmoMode::Translate => {
            let Some((cur_param, _)) =
                ray_closest_param_on_axis(ray, active.pivot, axis_dir)
            else {
                return;
            };
            let delta =
                snap_value(cur_param - active.start_param, settings.grid_snap);
            let offset = axis_dir * delta;
            for &(entity, init_tf) in &active.initial_transforms {
                if let Ok(mut tf) = transforms.get_mut(entity) {
                    tf.translation = init_tf.translation + offset;
                }
            }
        },
        GizmoMode::Rotate => {
            let Some(hit) = ray_plane_intersect(ray, active.pivot, axis_dir)
            else {
                return;
            };
            let raw_angle = compute_rotate_angle(
                axis_dir,
                active.start_vec,
                hit - active.pivot,
            );
            let angle = if settings.angle_snap_deg > 1e-4 {
                let step = settings.angle_snap_deg.to_radians();
                snap_value(raw_angle, step)
            } else {
                raw_angle
            };
            let rot = Quat::from_axis_angle(axis_dir, angle);
            for &(entity, init_tf) in &active.initial_transforms {
                if let Ok(mut tf) = transforms.get_mut(entity) {
                    let rel = init_tf.translation - active.pivot;
                    tf.translation = active.pivot + rot * rel;
                    tf.rotation = (rot * init_tf.rotation).normalize();
                }
            }
        },
        GizmoMode::Scale => {
            let Some((cur_param, _)) =
                ray_closest_param_on_axis(ray, active.pivot, axis_dir)
            else {
                return;
            };
            let delta = (cur_param - active.start_param) / active.radius.max(0.5);
            let snapped_delta = snap_value(delta, settings.scale_snap);
            let factor = (1.0 + snapped_delta).max(0.05);
            for &(entity, init_tf) in &active.initial_transforms {
                if let Ok(mut tf) = transforms.get_mut(entity) {
                    let mut s = init_tf.scale;
                    match active.axis {
                        GizmoAxis::X => s.x = (s.x * factor).max(0.05),
                        GizmoAxis::Y => s.y = (s.y * factor).max(0.05),
                        GizmoAxis::Z => s.z = (s.z * factor).max(0.05),
                    }
                    tf.scale = s;
                }
            }
        },
    }
}

/// Draw the X-ray Translate / Rotate / Scale gizmo handles at the active
/// [`SelectedEntities`] pivot via [`DiagramDrawBuffer`].
fn draw_transform_gizmo(
    editor: Res<EditorState>,
    settings: Res<GizmoSettings>,
    selected: Res<SelectedEntities>,
    drag_state: Res<GizmoDragState>,
    camera_q: Query<(&Transform, &Projection), With<Camera3d>>,
    transforms: Query<&Transform>,
    diagram: Option<ResMut<DiagramDrawBuffer>>,
) {
    let Some(mut diagram) = diagram else {
        return;
    };
    if !editor.enabled {
        return;
    }
    let Some(pivot) = compute_selection_pivot(&selected, &transforms) else {
        return;
    };
    let Ok((cam_tf, projection)) = camera_q.single() else {
        return;
    };

    let radius = gizmo_world_radius(cam_tf.translation, pivot, projection);
    let highlighted = drag_state
        .active
        .as_ref()
        .map(|a| a.axis)
        .or(drag_state.hovered_axis);
    let highlight_color = LinearRgba::new(1.0, 0.95, 0.25, 1.0);

    for axis in GizmoAxis::ALL {
        let dir = axis.unit_vec();
        let color = if highlighted == Some(axis) {
            highlight_color
        } else {
            axis.color()
        };

        match settings.mode {
            GizmoMode::Translate => {
                diagram.arrow(
                    pivot,
                    pivot + dir * radius,
                    radius * 0.22,
                    color,
                    true,
                );
            },
            GizmoMode::Rotate => {
                diagram.circle(pivot, dir, radius, 36, color, true);
            },
            GizmoMode::Scale => {
                let end = pivot + dir * radius;
                diagram.line(pivot, end, color, true);
                let cap = Vec3::splat(radius * 0.08);
                diagram.aabb(end - cap, end + cap, color, true);
            },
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
    fn ray_closest_param_on_axis_projects_accurately() {
        let ray = Ray3d::new(Vec3::new(5.0, 0.0, 10.0), Dir3::NEG_Z);
        let (t, dist) =
            ray_closest_param_on_axis(ray, Vec3::ZERO, Vec3::X).unwrap();
        assert!((t - 5.0).abs() < 1e-4);
        assert!(dist < 1e-4);

        // Offset 0.5 above the X axis -> distance 0.5, t still 5.0.
        let ray_offset = Ray3d::new(Vec3::new(5.0, 0.5, 10.0), Dir3::NEG_Z);
        let (t2, dist2) =
            ray_closest_param_on_axis(ray_offset, Vec3::ZERO, Vec3::X).unwrap();
        assert!((t2 - 5.0).abs() < 1e-4);
        assert!((dist2 - 0.5).abs() < 1e-4);
    }

    #[test]
    fn hit_test_gizmo_selects_translate_and_rotate_axes() {
        let pivot = Vec3::new(100.0, 50.0, 100.0);
        let radius = 10.0;

        // Ray aiming directly at +X arrow midpoint (105, 50, 100) from +Z.
        let ray_x = Ray3d::new(Vec3::new(105.0, 50.0, 120.0), Dir3::NEG_Z);
        assert_eq!(
            hit_test_gizmo(ray_x, pivot, radius, GizmoMode::Translate),
            Some(GizmoAxis::X)
        );

        // Ray aiming directly at +Y arrow midpoint (100, 56, 100) from +Z.
        let ray_y = Ray3d::new(Vec3::new(100.0, 56.0, 120.0), Dir3::NEG_Z);
        assert_eq!(
            hit_test_gizmo(ray_y, pivot, radius, GizmoMode::Scale),
            Some(GizmoAxis::Y)
        );

        // Ray aiming at the Z-rotation ring (XY plane, radius 10) at (110, 50, 100).
        let ray_ring_z =
            Ray3d::new(Vec3::new(110.0, 50.0, 120.0), Dir3::NEG_Z);
        assert_eq!(
            hit_test_gizmo(ray_ring_z, pivot, radius, GizmoMode::Rotate),
            Some(GizmoAxis::Z)
        );

        // Far-off ray misses all handles.
        let ray_miss = Ray3d::new(Vec3::new(140.0, 90.0, 120.0), Dir3::NEG_Z);
        assert_eq!(
            hit_test_gizmo(ray_miss, pivot, radius, GizmoMode::Translate),
            None
        );
    }

    #[test]
    fn snap_value_and_rotate_angle_work_accurately() {
        assert!((snap_value(1.37, 0.25) - 1.25).abs() < 1e-5);
        assert!((snap_value(1.38, 0.25) - 1.50).abs() < 1e-5);
        assert!((snap_value(1.37, 0.0) - 1.37).abs() < 1e-5);

        // 90 degrees CCW around +Y from +Z to +X is +PI/2.
        let angle = compute_rotate_angle(Vec3::Y, Vec3::Z, Vec3::X);
        assert!((angle - std::f32::consts::FRAC_PI_2).abs() < 1e-4);

        let snapped = snap_value(angle, 45.0_f32.to_radians());
        assert!((snapped - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
    }

    #[test]
    fn transform_undo_stack_undoes_and_redoes_entity_transforms() {
        let mut world = World::new();
        let before = Transform::from_xyz(1.0, 2.0, 3.0);
        let after = Transform::from_xyz(10.0, 2.0, 3.0);
        let e = world.spawn(after).id();

        let mut stack = TransformUndoStack::default();
        stack.push(TransformStroke {
            label: "Gizmo Translate".into(),
            edits: vec![TransformEdit {
                entity: e,
                before,
                after,
            }],
        });

        assert!(stack.undo_world(&mut world));
        assert_eq!(world.get::<Transform>(e).unwrap().translation, before.translation);

        assert!(stack.redo_world(&mut world));
        assert_eq!(world.get::<Transform>(e).unwrap().translation, after.translation);
    }
}
