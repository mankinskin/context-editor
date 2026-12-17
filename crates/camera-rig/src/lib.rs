//! `camera-rig` — Shared multi-mode 3D camera rig (`FreeFly`, `FpsCharacter`,
//! `OrbitFocus`, `Orthographic`) with FOV, camera bookmarks, and app-agnostic
//! focus hints.
//!
//! Zero voxel, physics, or UI-framework dependencies: works identically for
//! `apps/level-editor`, `apps/graph-editor`, and `apps/strategy-rpg` on Native
//! and `wasm32`.
//!
//! Reads shared [`kernel_input::ActionState<CameraAction>`],
//! [`kernel_input::AxisState`], and [`kernel_input::PointerCaptureState`]
//! (`CaptureTargetId::CAMERA_RIG`) so UI pointer/keyboard interaction and
//! app-specific tools never collide with camera movement.

use bevy::{
    camera::ScalingMode,
    prelude::*,
};
use kernel_input::{
    ActionState,
    AxisState,
    CameraAction,
    CaptureTargetId,
    InputSet,
    KernelInputCorePlugin,
    PointerCaptureState,
    UiInputGate,
};
use kernel_introspect::{
    InspectEnum,
    Inspectable,
    SelectedEntities,
};

/// Canonical viewing direction for [`CameraModeKind::Orthographic`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, InspectEnum)]
pub enum OrthoAxis {
    /// Top-down orthographic projection looking along -Y.
    Top,
    /// Front orthographic projection looking along -Z.
    Front,
    /// Right-side orthographic projection looking along -X.
    Right,
    /// Isometric 3/4 orthographic projection.
    #[default]
    Isometric,
}

impl OrthoAxis {
    pub fn label(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Front => "Front",
            Self::Right => "Right",
            Self::Isometric => "Isometric",
        }
    }

    /// Canonical `(yaw, pitch)` in radians for this orthographic view.
    pub fn yaw_pitch(self) -> (f32, f32) {
        match self {
            Self::Top => (0.0, -1.52),
            Self::Front => (0.0, 0.0),
            Self::Right => (std::f32::consts::FRAC_PI_2, 0.0),
            Self::Isometric => (std::f32::consts::FRAC_PI_4, -0.615_479_7),
        }
    }
}

/// Active camera control & projection mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, InspectEnum)]
pub enum CameraModeKind {
    /// Unconstrained 6-DoF fly camera (WASD + Q/E + mouse look).
    #[default]
    FreeFly,
    /// Physics-grounded first-person character controller with gravity and jump.
    FpsCharacter,
    /// Over-shoulder / cursor-aimed 3rd-person protagonist follow (+ 1st-person toggle).
    ThirdPersonFollow,
    /// Spherical orbit camera focused on `orbit_target` at `orbit_distance`.
    OrbitFocus,
    /// Orthographic projection aligned to `ortho_axis` at `ortho_scale`.
    Orthographic,
}

impl CameraModeKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::FreeFly => "FreeFly",
            Self::FpsCharacter => "FpsCharacter",
            Self::ThirdPersonFollow => "ThirdPersonFollow",
            Self::OrbitFocus => "OrbitFocus",
            Self::Orthographic => "Orthographic",
        }
    }

    pub fn is_orthographic(self) -> bool {
        matches!(self, Self::Orthographic)
    }
}

/// Unified `(yaw, pitch)` orientation component attached to the active
/// `Camera3d` entity across `FreeFly`, `FpsCharacter`, `OrbitFocus`, and
/// `Orthographic` modes.
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraPose {
    pub yaw: f32,
    pub pitch: f32,
}

/// Optional app-supplied world-space focus hints for [`CameraRigPlugin`].
///
/// Apps populate this resource from their own picking/raycast system (for
/// example, `editor-tools` feeds voxel DDA hits, `graph-editor` feeds hovered
/// DAG vertices, and `strategy-rpg` feeds terrain/unit targets) without
/// coupling `camera-rig` to any domain crate.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraFocusHint {
    /// World-space point under the pointer (used by `FocusSelection` when no
    /// entity/region is selected, and as fallback when entering `Orthographic`).
    pub hover_point: Option<Vec3>,
    /// `(world_point, distance)` along the camera center ray (used for seamless
    /// `FreeFly`/`FpsCharacter` → `OrbitFocus` handoff without teleporting).
    pub center_ray_hit: Option<(Vec3, f32)>,
}

/// Saved camera pose & mode that can be recalled in one click.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraBookmark {
    pub name: String,
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub mode: CameraModeKind,
}

/// Shared camera rig configuration resource.
#[derive(Resource, Clone, Debug, PartialEq, Inspectable)]
#[inspect(id = "camera_rig", title = "Camera Rig", default_open = true)]
pub struct CameraRigSettings {
    /// Active camera control and projection mode.
    pub mode: CameraModeKind,
    /// World-space pivot point used when `mode == OrbitFocus`.
    #[inspect(step = 0.25)]
    pub orbit_target: Vec3,
    /// Spherical distance from `orbit_target` in world units when `mode == OrbitFocus`.
    #[inspect(range(min = 1.0, max = 512.0, step = 0.5))]
    pub orbit_distance: f32,
    /// Maximum spherical orbit distance in world units (default `512.0`).
    #[inspect(range(min = 16.0, max = 4096.0, step = 16.0))]
    pub max_orbit_distance: f32,
    /// Allow `MouseButton::Right` to propose `CAMERA_RIG` capture for orbit/look (default `true`;
    /// set `false` in RTS apps where `RMB` issues unit/contextual orders).
    pub orbit_allow_rmb: bool,
    /// Allow `MouseButton::Middle` to propose `CAMERA_RIG` capture for orbit/look (default `true`).
    pub orbit_allow_mmb: bool,
    /// Protagonist world position followed in `CameraModeKind::ThirdPersonFollow`.
    #[inspect(step = 0.25)]
    pub follow_target: Vec3,
    /// Eye/shoulder pivot offset above `follow_target` in world units.
    #[inspect(step = 0.1)]
    pub follow_eye_offset: Vec3,
    /// Boom distance behind `follow_target + follow_eye_offset` in `ThirdPersonFollow`.
    #[inspect(range(min = 1.0, max = 32.0, step = 0.5))]
    pub follow_distance: f32,
    /// When `true` in `ThirdPersonFollow`, camera sits directly at `follow_target + follow_eye_offset` (`V` toggle).
    pub first_person: bool,
    /// Zoom distance threshold for seamless `ThirdPersonFollow <-> OrbitFocus` handoff.
    #[inspect(range(min = 4.0, max = 64.0, step = 1.0))]
    pub possession_zoom_handoff_distance: f32,
    /// When `true` in `OrbitFocus`, zooming below `possession_zoom_handoff_distance` transitions into `ThirdPersonFollow`.
    pub protagonist_anchored: bool,
    /// Canonical viewing axis when `mode == Orthographic`.
    pub ortho_axis: OrthoAxis,
    /// Vertical world-unit height of the orthographic frustum.
    #[inspect(range(min = 1.0, max = 256.0, step = 1.0))]
    pub ortho_scale: f32,
    /// Vertical field of view in degrees (clamped to `[25.0, 120.0]`).
    #[inspect(slider(min = 25.0, max = 120.0, step = 1.0), label = "FOV (deg)")]
    pub fov_degrees: f32,
    /// Base camera movement speed in world units per second.
    #[inspect(range(min = 1.0, max = 64.0, step = 0.5))]
    pub move_speed: f32,
    /// Saved camera bookmarks.
    #[inspect(skip)]
    pub bookmarks: Vec<CameraBookmark>,
}

impl Default for CameraRigSettings {
    fn default() -> Self {
        Self {
            mode: CameraModeKind::FreeFly,
            orbit_target: Vec3::new(2048.0, 1028.0, 2060.0),
            orbit_distance: 48.0,
            max_orbit_distance: 512.0,
            orbit_allow_rmb: true,
            orbit_allow_mmb: true,
            follow_target: Vec3::ZERO,
            follow_eye_offset: Vec3::new(0.0, 1.6, 0.0),
            follow_distance: 5.0,
            first_person: false,
            possession_zoom_handoff_distance: 12.0,
            protagonist_anchored: false,
            ortho_axis: OrthoAxis::Isometric,
            ortho_scale: 32.0,
            fov_degrees: 60.0,
            move_speed: 8.0,
            bookmarks: Vec::new(),
        }
    }
}

impl CameraRigSettings {
    /// Save a named bookmark.
    pub fn save_bookmark(
        &mut self,
        name: impl Into<String>,
        position: Vec3,
        yaw: f32,
        pitch: f32,
    ) {
        self.bookmarks.push(CameraBookmark {
            name: name.into(),
            position,
            yaw,
            pitch,
            mode: self.mode,
        });
    }
}

/// Compute spherical orbit camera `(position, rotation)` looking at `target`
/// from `distance` using `yaw` and `pitch` (in radians), clamped to `[1.0, 512.0]`.
pub fn orbit_pose(
    target: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
) -> (Vec3, Quat) {
    orbit_pose_clamped(target, distance, 512.0, yaw, pitch)
}

/// Compute spherical orbit camera `(position, rotation)` with configurable `max_distance`.
pub fn orbit_pose_clamped(
    target: Vec3,
    distance: f32,
    max_distance: f32,
    yaw: f32,
    pitch: f32,
) -> (Vec3, Quat) {
    let clamped_pitch = pitch.clamp(-1.52, 1.52);
    let clamped_dist = distance.clamp(1.0, max_distance.max(1.0));
    let rotation = Quat::from_euler(EulerRot::YXZ, yaw, clamped_pitch, 0.0);
    let offset = rotation * Vec3::new(0.0, 0.0, clamped_dist);
    (target + offset, rotation)
}

/// Compute `ThirdPersonFollow` camera `(position, rotation)` around `follow_target + eye_offset`.
pub fn third_person_pose(
    follow_target: Vec3,
    eye_offset: Vec3,
    distance: f32,
    max_distance: f32,
    yaw: f32,
    pitch: f32,
    first_person: bool,
) -> (Vec3, Quat) {
    let pivot = follow_target + eye_offset;
    let clamped_pitch = pitch.clamp(-1.52, 1.52);
    let rotation = Quat::from_euler(EulerRot::YXZ, yaw, clamped_pitch, 0.0);
    if first_person {
        (pivot, rotation)
    } else {
        let clamped_dist = distance.clamp(1.0, max_distance.max(1.0));
        let offset = rotation * Vec3::new(0.0, 0.0, clamped_dist);
        (pivot + offset, rotation)
    }
}

/// Seamlessly transition `ThirdPersonFollow -> OrbitFocus` with zero camera pose discontinuity.
pub fn handoff_third_person_to_orbit(settings: &mut CameraRigSettings) {
    settings.mode = CameraModeKind::OrbitFocus;
    settings.orbit_target = settings.follow_target + settings.follow_eye_offset;
    settings.orbit_distance = settings
        .follow_distance
        .clamp(1.0, settings.max_orbit_distance.max(1.0));
    settings.first_person = false;
}

/// Seamlessly transition `OrbitFocus -> ThirdPersonFollow` with zero camera pose discontinuity.
pub fn handoff_orbit_to_third_person(settings: &mut CameraRigSettings) {
    settings.mode = CameraModeKind::ThirdPersonFollow;
    settings.follow_target = settings.orbit_target - settings.follow_eye_offset;
    settings.follow_distance = settings
        .orbit_distance
        .clamp(1.0, settings.max_orbit_distance.max(1.0));
    settings.first_person = false;
}

/// Build the Bevy [`Projection`] corresponding to a [`CameraRigSettings`].
pub fn projection_for_settings(settings: &CameraRigSettings) -> Projection {
    match settings.mode {
        CameraModeKind::Orthographic => {
            let clamped_scale = settings.ortho_scale.clamp(1.0, 256.0);
            Projection::Orthographic(OrthographicProjection {
                near: -512.0,
                far: 512.0,
                scaling_mode: ScalingMode::FixedVertical {
                    viewport_height: clamped_scale,
                },
                ..OrthographicProjection::default_3d()
            })
        },
        _ => Projection::Perspective(PerspectiveProjection {
            fov: settings.fov_degrees.clamp(25.0, 120.0).to_radians(),
            ..default()
        }),
    }
}

/// Registers the shared multi-mode camera rig systems.
pub struct CameraRigPlugin;

impl Plugin for CameraRigPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.add_plugins(KernelInputCorePlugin);
        app.init_resource::<CameraRigSettings>();
        app.init_resource::<CameraFocusHint>();
        app.add_systems(
            PreUpdate,
            propose_camera_rig_capture.in_set(InputSet::ProposeCapture),
        );
        app.add_systems(
            Update,
            (sync_camera_rig_settings, camera_rig_orbit_and_ortho_system),
        );
    }
}

/// Propose [`CaptureTargetId::CAMERA_RIG`] on configured orbit buttons (`RMB` / `MMB`)
/// when the pointer is over the 3D viewport (not UI).
fn propose_camera_rig_capture(
    settings: Res<CameraRigSettings>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    ui_gate: Res<UiInputGate>,
    mut capture: ResMut<PointerCaptureState>,
) {
    if ui_gate.pointer_over_ui || ui_gate.pointer_dragging_ui {
        return;
    }
    match settings.mode {
        CameraModeKind::FreeFly => {
            if settings.orbit_allow_rmb
                && mouse_buttons.just_pressed(MouseButton::Right)
            {
                capture.propose(CaptureTargetId::CAMERA_RIG, MouseButton::Right);
            }
        },
        CameraModeKind::OrbitFocus | CameraModeKind::Orthographic => {
            if settings.orbit_allow_rmb
                && mouse_buttons.just_pressed(MouseButton::Right)
            {
                capture.propose(CaptureTargetId::CAMERA_RIG, MouseButton::Right);
            } else if settings.orbit_allow_mmb
                && mouse_buttons.just_pressed(MouseButton::Middle)
            {
                capture.propose(
                    CaptureTargetId::CAMERA_RIG,
                    MouseButton::Middle,
                );
            }
        },
        CameraModeKind::ThirdPersonFollow => {
            if settings.orbit_allow_mmb
                && mouse_buttons.just_pressed(MouseButton::Middle)
            {
                capture.propose(
                    CaptureTargetId::CAMERA_RIG,
                    MouseButton::Middle,
                );
            }
        },
        CameraModeKind::FpsCharacter => {},
    }
}

/// Sync `CameraRigSettings` → primary `Camera3d`'s `Projection`.
fn sync_camera_rig_settings(
    settings: Res<CameraRigSettings>,
    mut cameras: Query<&mut Projection, With<Camera3d>>,
) {
    if !settings.is_changed() {
        return;
    }
    let next_proj = projection_for_settings(&settings);
    for mut proj in &mut cameras {
        *proj = next_proj.clone();
    }
}

/// Interactive orbit and orthographic camera controls driven by `kernel-input`.
#[allow(clippy::too_many_arguments)]
pub fn camera_rig_orbit_and_ortho_system(
    mut settings: ResMut<CameraRigSettings>,
    axes: Res<AxisState>,
    cam_actions: Res<ActionState<CameraAction>>,
    time: Option<Res<Time>>,
    capture: Res<PointerCaptureState>,
    selected: Option<Res<SelectedEntities>>,
    focus_hint: Option<Res<CameraFocusHint>>,
    transforms: Query<&Transform, Without<Camera3d>>,
    mut query: Query<(&mut Transform, &mut CameraPose), With<Camera3d>>,
    mut last_ortho_snap: Local<Option<OrthoAxis>>,
    mut last_mode: Local<Option<CameraModeKind>>,
) {
    let camera_captured = capture.is_owned_by(CaptureTargetId::CAMERA_RIG);
    let delta = if camera_captured {
        axes.look_delta
    } else {
        Vec2::ZERO
    };
    let scroll_y = axes.zoom_delta;
    let sprint = if cam_actions.pressed(CameraAction::Sprint) {
        ORBIT_SPRINT_MULT
    } else {
        1.0
    };
    let move_speed = settings.move_speed * sprint;
    let delta_secs = time.as_deref().map_or(0.0, Time::delta_secs);
    let prev_mode = *last_mode;
    *last_mode = Some(settings.mode);

    let entered_orbit_from_free = matches!(
        prev_mode,
        Some(CameraModeKind::FreeFly | CameraModeKind::FpsCharacter)
    );

    // Helper: resolve focus point from selected entity, voxel region, or app hover hint.
    let resolve_focus_target = || -> Option<Vec3> {
        if let Some(entity) =
            selected.as_deref().and_then(SelectedEntities::primary)
        {
            if let Ok(tf) = transforms.get(entity) {
                return Some(tf.translation);
            }
        }
        if let Some((min, max)) =
            selected.as_deref().and_then(|s| s.voxel_region)
        {
            return Some((min.as_vec3() + (max + IVec3::ONE).as_vec3()) * 0.5);
        }
        focus_hint.as_deref().and_then(|h| h.hover_point)
    };

    let max_dist = settings.max_orbit_distance.max(1.0);
    let handoff_dist = settings.possession_zoom_handoff_distance.clamp(2.0, max_dist);

    match settings.mode {
        CameraModeKind::ThirdPersonFollow => {
            *last_ortho_snap = None;
            let mut follow_dist = settings.follow_distance;
            let mut first_person = settings.first_person;
            let mut transition_to_orbit = false;

            for (mut tf, mut pose) in &mut query {
                if camera_captured
                    && (cam_actions.pressed(CameraAction::LookHold)
                        || cam_actions.pressed(CameraAction::OrbitHold))
                    && delta != Vec2::ZERO
                {
                    pose.yaw -= delta.x * 0.005;
                    pose.pitch = (pose.pitch - delta.y * 0.005).clamp(-1.52, 1.52);
                }

                if scroll_y.abs() > f32::EPSILON {
                    if first_person && scroll_y < 0.0 {
                        first_person = false;
                        follow_dist = 1.5;
                    }
                    follow_dist = apply_zoom_scroll(
                        follow_dist,
                        scroll_y,
                        1.0,
                        max_dist,
                    );
                    if !first_person && follow_dist > handoff_dist {
                        transition_to_orbit = true;
                    }
                }

                let (pos, rot) = third_person_pose(
                    settings.follow_target,
                    settings.follow_eye_offset,
                    follow_dist,
                    max_dist,
                    pose.yaw,
                    pose.pitch,
                    first_person,
                );
                tf.translation = pos;
                tf.rotation = rot;
                if transition_to_orbit && pose.pitch > -0.35 {
                    pose.pitch = -0.35;
                }
            }

            settings.follow_distance = follow_dist;
            settings.first_person = first_person;
            if transition_to_orbit {
                handoff_third_person_to_orbit(&mut settings);
            }
        },
        CameraModeKind::OrbitFocus => {
            *last_ortho_snap = None;
            let mut target = settings.orbit_target;
            let mut distance = settings.orbit_distance;
            let mut changed = false;
            let mut transition_to_third_person = false;
            for (mut tf, mut pose) in &mut query {
                // Seamless FreeFly -> Orbit handoff: pivot around what the camera
                // is currently looking at instead of teleporting to a stale target.
                if entered_orbit_from_free {
                    let forward = *tf.forward();
                    let handoff = focus_hint
                        .as_deref()
                        .and_then(|h| h.center_ray_hit)
                        .map(|(pt, dist)| (pt, dist.clamp(4.0, max_dist)))
                        .unwrap_or_else(|| {
                            let d = distance.clamp(4.0, max_dist);
                            (tf.translation + forward * d, d)
                        });
                    target = handoff.0;
                    distance = handoff.1;
                    changed = true;
                }

                if cam_actions.just_pressed(CameraAction::FocusSelection) {
                    if let Some(focus_pos) = resolve_focus_target() {
                        target = focus_pos;
                        distance = distance.clamp(8.0, 64.0);
                        changed = true;
                    }
                }

                if camera_captured
                    && cam_actions.pressed(CameraAction::OrbitHold)
                    && delta != Vec2::ZERO
                {
                    pose.yaw -= delta.x * 0.005;
                    pose.pitch = (pose.pitch - delta.y * 0.005).clamp(-1.52, 1.52);
                    changed = true;
                } else if camera_captured
                    && cam_actions.pressed(CameraAction::PanHold)
                    && delta != Vec2::ZERO
                {
                    let right = *tf.right();
                    let up = *tf.up();
                    let pan_scale = distance * 0.002;
                    target -= right * delta.x * pan_scale;
                    target += up * delta.y * pan_scale;
                    changed = true;
                }
                let move_disp = orbit_target_displacement(
                    axes.move_2d,
                    axes.vertical,
                    *tf.forward(),
                    *tf.right(),
                    *tf.up(),
                    move_speed,
                    delta_secs,
                );
                if move_disp != Vec3::ZERO {
                    target += move_disp;
                    changed = true;
                }
                if scroll_y.abs() > f32::EPSILON {
                    distance = apply_zoom_scroll(distance, scroll_y, 1.0, max_dist);
                    changed = true;
                    if settings.protagonist_anchored
                        && scroll_y > 0.0
                        && distance < handoff_dist
                    {
                        transition_to_third_person = true;
                    }
                }
                let (pos, rot) = orbit_pose_clamped(
                    target,
                    distance,
                    max_dist,
                    pose.yaw,
                    pose.pitch,
                );
                tf.translation = pos;
                tf.rotation = rot;
            }
            if changed {
                settings.orbit_target = target;
                settings.orbit_distance = distance;
            }
            if transition_to_third_person {
                handoff_orbit_to_third_person(&mut settings);
            }
        },
        CameraModeKind::Orthographic => {
            let axis = settings.ortho_axis;
            let should_snap = *last_ortho_snap != Some(axis);
            if should_snap {
                *last_ortho_snap = Some(axis);
            }
            let mut target = settings.orbit_target;
            let distance = settings.orbit_distance;
            let mut scale = settings.ortho_scale;
            let mut changed = false;
            for (mut tf, mut pose) in &mut query {
                if entered_orbit_from_free {
                    if let Some(focus_pos) = resolve_focus_target() {
                        target = focus_pos;
                        changed = true;
                    }
                }
                if cam_actions.just_pressed(CameraAction::FocusSelection) {
                    if let Some(focus_pos) = resolve_focus_target() {
                        target = focus_pos;
                        changed = true;
                    }
                }
                if should_snap {
                    let (yaw, pitch) = axis.yaw_pitch();
                    pose.yaw = yaw;
                    pose.pitch = pitch;
                }
                if camera_captured
                    && cam_actions.pressed(CameraAction::OrbitHold)
                    && delta != Vec2::ZERO
                {
                    pose.yaw -= delta.x * 0.005;
                    pose.pitch =
                        (pose.pitch - delta.y * 0.005).clamp(-1.52, 1.52);
                } else if camera_captured
                    && cam_actions.pressed(CameraAction::PanHold)
                    && delta != Vec2::ZERO
                {
                    let right = *tf.right();
                    let up = *tf.up();
                    let pan = scale * 0.002;
                    target -= right * delta.x * pan;
                    target += up * delta.y * pan;
                    changed = true;
                }
                let move_disp = orbit_target_displacement(
                    axes.move_2d,
                    axes.vertical,
                    *tf.forward(),
                    *tf.right(),
                    *tf.up(),
                    move_speed,
                    delta_secs,
                );
                if move_disp != Vec3::ZERO {
                    target += move_disp;
                    changed = true;
                }
                if scroll_y.abs() > f32::EPSILON {
                    scale = apply_zoom_scroll(scale, scroll_y, 1.0, 256.0);
                    changed = true;
                }
                let (pos, rot) =
                    orbit_pose(target, distance, pose.yaw, pose.pitch);
                tf.translation = pos;
                tf.rotation = rot;
            }
            if changed {
                settings.orbit_target = target;
                settings.ortho_scale = scale;
            }
        },
        CameraModeKind::FreeFly => {
            *last_ortho_snap = None;
            for (mut tf, mut pose) in &mut query {
                if camera_captured && delta != Vec2::ZERO {
                    pose.yaw -= delta.x * FREE_FLY_MOUSE_SENSITIVITY;
                    pose.pitch = (pose.pitch - delta.y * FREE_FLY_MOUSE_SENSITIVITY)
                        .clamp(-1.54, 1.54);
                    tf.rotation =
                        Quat::from_euler(EulerRot::YXZ, pose.yaw, pose.pitch, 0.0);
                }
                let disp = free_fly_displacement(
                    axes.move_2d,
                    axes.vertical,
                    *tf.forward(),
                    *tf.right(),
                    Vec3::Y,
                    move_speed,
                    delta_secs,
                );
                if disp != Vec3::ZERO {
                    tf.translation += disp;
                }
            }
        },
        CameraModeKind::FpsCharacter => {
            *last_ortho_snap = None;
        },
    }
}

/// Exponential zoom factor per normalized scroll notch (`e^∓0.08` ≈ 8%).
const ZOOM_SCROLL_SENSITIVITY: f32 = 0.08;
const ORBIT_SPRINT_MULT: f32 = 2.0;
const FREE_FLY_MOUSE_SENSITIVITY: f32 = 0.003;

fn free_fly_displacement(
    move_2d: Vec2,
    vertical: f32,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
    speed: f32,
    delta_secs: f32,
) -> Vec3 {
    let move_dir = forward * move_2d.y + right * move_2d.x + up * vertical;
    if move_dir.length_squared() > 0.0 {
        move_dir.normalize() * speed * delta_secs
    } else {
        Vec3::ZERO
    }
}

fn apply_zoom_scroll(value: f32, scroll_y: f32, min: f32, max: f32) -> f32 {
    (value * (-scroll_y * ZOOM_SCROLL_SENSITIVITY).exp()).clamp(min, max)
}

/// Compute world-space displacement for `orbit_target` from FreeFly WASD/QE axes.
/// Projects camera forward/right onto the horizontal XZ plane (falling back to
/// camera-up in top-down views) so W/S never sinks the target into the ground,
/// while Q/E moves strictly along world Y.
fn orbit_target_displacement(
    move_2d: Vec2,
    vertical: f32,
    cam_forward: Vec3,
    cam_right: Vec3,
    cam_up: Vec3,
    speed: f32,
    delta_secs: f32,
) -> Vec3 {
    let mut horiz_fwd = Vec3::new(cam_forward.x, 0.0, cam_forward.z);
    if horiz_fwd.length_squared() < 1e-4 {
        horiz_fwd = Vec3::new(cam_up.x, 0.0, cam_up.z);
    }
    horiz_fwd = horiz_fwd.normalize_or_zero();
    let horiz_right =
        Vec3::new(cam_right.x, 0.0, cam_right.z).normalize_or_zero();
    let move_dir =
        horiz_fwd * move_2d.y + horiz_right * move_2d.x + Vec3::Y * vertical;
    if move_dir.length_squared() > 0.0 {
        move_dir.normalize() * speed * delta_secs
    } else {
        Vec3::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_scroll_is_gentle_and_symmetric() {
        let zoomed_in = apply_zoom_scroll(32.0, 1.0, 1.0, 256.0);
        assert!(zoomed_in < 32.0 && zoomed_in > 28.0);
        let round_trip = apply_zoom_scroll(zoomed_in, -1.0, 1.0, 256.0);
        assert!((round_trip - 32.0).abs() < 1e-4);
    }

    #[test]
    fn orbit_target_wasd_moves_horizontally_and_qe_moves_vertically() {
        let (_, rot) = orbit_pose(Vec3::ZERO, 20.0, 0.785, -0.615);
        let fwd = rot * Vec3::NEG_Z;
        let right = rot * Vec3::X;
        let up = rot * Vec3::Y;

        let disp_w =
            orbit_target_displacement(Vec2::Y, 0.0, fwd, right, up, 8.0, 1.0);
        assert!(disp_w.y.abs() < 1e-5);
        assert!((disp_w.length() - 8.0).abs() < 1e-4);

        let disp_e =
            orbit_target_displacement(Vec2::ZERO, 1.0, fwd, right, up, 8.0, 0.5);
        assert!((disp_e - Vec3::new(0.0, 4.0, 0.0)).length() < 1e-4);

        // Top-down fallback: forward is -Y, so W uses camera screen-up on XZ.
        let disp_top = orbit_target_displacement(
            Vec2::Y,
            0.0,
            Vec3::NEG_Y,
            Vec3::X,
            Vec3::NEG_Z,
            8.0,
            1.0,
        );
        assert!((disp_top - Vec3::new(0.0, 0.0, -8.0)).length() < 1e-4);
    }

    #[test]
    fn orbit_pose_preserves_distance_and_looks_at_target() {
        let target = Vec3::new(10.0, 4.0, -6.0);
        let distance = 20.0;
        let (pos, rot) = orbit_pose(target, distance, 0.7, -0.4);

        let actual_dist = (pos - target).length();
        assert!((actual_dist - distance).abs() < 1e-4);

        let forward = (rot * Vec3::NEG_Z).normalize();
        let to_target = (target - pos).normalize();
        assert!(forward.dot(to_target) > 0.9999);
    }

    #[test]
    fn projection_switches_between_perspective_and_orthographic() {
        let mut settings = CameraRigSettings {
            mode: CameraModeKind::FreeFly,
            fov_degrees: 75.0,
            ..default()
        };
        match projection_for_settings(&settings) {
            Projection::Perspective(p) => {
                assert!((p.fov - 75.0_f32.to_radians()).abs() < 1e-4);
            },
            _ => panic!("expected perspective projection"),
        }

        settings.mode = CameraModeKind::Orthographic;
        settings.ortho_axis = OrthoAxis::Top;
        settings.ortho_scale = 48.0;
        match projection_for_settings(&settings) {
            Projection::Orthographic(o) => match o.scaling_mode {
                ScalingMode::FixedVertical { viewport_height } => {
                    assert!((viewport_height - 48.0).abs() < 1e-4);
                },
                other => panic!("unexpected scaling mode: {other:?}"),
            },
            _ => panic!("expected orthographic projection"),
        }
    }

    #[test]
    fn orthographic_mode_snaps_orbits_and_resnaps_on_axis_change() {
        let mut app = App::new();
        app.insert_resource(CameraRigSettings {
            mode: CameraModeKind::Orthographic,
            ortho_axis: OrthoAxis::Isometric,
            orbit_target: Vec3::ZERO,
            orbit_distance: 40.0,
            ..default()
        });
        app.init_resource::<AxisState>();
        app.init_resource::<ActionState<CameraAction>>();
        app.init_resource::<PointerCaptureState>();
        app.add_systems(Update, camera_rig_orbit_and_ortho_system);

        let cam = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Transform::default(),
                CameraPose::default(),
            ))
            .id();

        // First frame snaps to Isometric yaw/pitch.
        app.update();
        let (iso_yaw, iso_pitch) = OrthoAxis::Isometric.yaw_pitch();
        let pose = app.world().get::<CameraPose>(cam).unwrap();
        assert!((pose.yaw - iso_yaw).abs() < 1e-4);
        assert!((pose.pitch - iso_pitch).abs() < 1e-4);

        // RMB drag orbits away from the snapped preset without snapping back.
        let mut mouse = ButtonInput::<MouseButton>::default();
        mouse.press(MouseButton::Right);
        let chain = kernel_input::CaptureChain(&[CaptureTargetId::CAMERA_RIG]);
        app.world_mut()
            .resource_mut::<PointerCaptureState>()
            .propose(CaptureTargetId::CAMERA_RIG, MouseButton::Right);
        app.world_mut()
            .resource_mut::<PointerCaptureState>()
            .resolve(&chain, &mouse, &UiInputGate::default());
        app.world_mut()
            .resource_mut::<ActionState<CameraAction>>()
            .update_from_active(
                std::collections::HashSet::from([CameraAction::OrbitHold]),
                std::collections::HashSet::new(),
            );
        app.world_mut().resource_mut::<AxisState>().look_delta =
            Vec2::new(100.0, -40.0);
        app.update();

        let pose = app.world().get::<CameraPose>(cam).unwrap();
        assert!((pose.yaw - (iso_yaw - 0.5)).abs() < 1e-4);
        assert!((pose.pitch - (iso_pitch + 0.2)).abs() < 1e-4);

        // Changing `ortho_axis` in settings re-snaps to the new preset.
        app.world_mut().resource_mut::<AxisState>().look_delta = Vec2::ZERO;
        app.world_mut()
            .resource_mut::<CameraRigSettings>()
            .ortho_axis = OrthoAxis::Top;
        app.update();

        let (top_yaw, top_pitch) = OrthoAxis::Top.yaw_pitch();
        let pose = app.world().get::<CameraPose>(cam).unwrap();
        assert!((pose.yaw - top_yaw).abs() < 1e-4);
        assert!((pose.pitch - top_pitch).abs() < 1e-4);
    }

    #[test]
    fn freefly_to_orbit_handoff_uses_focus_hint_and_focus_key_frames_selection()
    {
        let mut app = App::new();
        app.insert_resource(CameraFocusHint {
            hover_point: None,
            center_ray_hit: Some((Vec3::new(128.5, 128.5, 129.0), 31.0)),
        });
        app.insert_resource(CameraRigSettings {
            mode: CameraModeKind::FreeFly,
            orbit_target: Vec3::ZERO,
            orbit_distance: 48.0,
            ..default()
        });
        app.init_resource::<AxisState>();
        app.init_resource::<ActionState<CameraAction>>();
        app.init_resource::<PointerCaptureState>();
        app.init_resource::<SelectedEntities>();
        app.add_systems(Update, camera_rig_orbit_and_ortho_system);

        let cam_start = Vec3::new(128.5, 128.5, 160.0);
        let cam = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Transform::from_translation(cam_start),
                CameraPose::default(),
            ))
            .id();

        // Run one frame in FreeFly so `last_mode` records FreeFly.
        app.update();

        // Switch to OrbitFocus — camera stays at `cam_start` and pivots on center_ray_hit.
        app.world_mut().resource_mut::<CameraRigSettings>().mode =
            CameraModeKind::OrbitFocus;
        app.update();

        let tf = app.world().get::<Transform>(cam).unwrap();
        assert!((tf.translation - cam_start).length() < 1e-3);
        let rig = app.world().resource::<CameraRigSettings>();
        assert!((rig.orbit_target.z - 129.0).abs() < 0.1);

        // Press FocusSelection (`F`) with a selected entity at (200, 100, 50).
        let target_ent = app
            .world_mut()
            .spawn(Transform::from_xyz(200.0, 100.0, 50.0))
            .id();
        app.world_mut()
            .resource_mut::<SelectedEntities>()
            .select_single(target_ent);
        app.world_mut()
            .resource_mut::<ActionState<CameraAction>>()
            .update_from_active(
                std::collections::HashSet::new(),
                std::collections::HashSet::from([CameraAction::FocusSelection]),
            );
        app.update();

        let rig = app.world().resource::<CameraRigSettings>();
        assert!((rig.orbit_target - Vec3::new(200.0, 100.0, 50.0)).length() < 1e-3);
    }

    #[test]
    fn freefly_moves_with_wasd_and_rotates_on_rmb_capture() {
        let mut app = App::new();
        app.insert_resource(CameraRigSettings {
            mode: CameraModeKind::FreeFly,
            move_speed: 10.0,
            ..default()
        });
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_secs_f32(0.5));
        app.insert_resource(time);
        app.init_resource::<AxisState>();
        app.init_resource::<ActionState<CameraAction>>();
        app.init_resource::<PointerCaptureState>();
        app.add_systems(Update, camera_rig_orbit_and_ortho_system);

        let cam = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Transform::from_xyz(0.0, 5.0, 0.0),
                CameraPose::default(),
            ))
            .id();

        // Capture pointer with RMB and move forward (W) + fly up (E) + mouse look.
        let mut mouse = ButtonInput::<MouseButton>::default();
        mouse.press(MouseButton::Right);
        let chain = kernel_input::CaptureChain(&[CaptureTargetId::CAMERA_RIG]);
        app.world_mut()
            .resource_mut::<PointerCaptureState>()
            .propose(CaptureTargetId::CAMERA_RIG, MouseButton::Right);
        app.world_mut()
            .resource_mut::<PointerCaptureState>()
            .resolve(&chain, &mouse, &UiInputGate::default());
        {
            let mut axes = app.world_mut().resource_mut::<AxisState>();
            axes.move_2d = Vec2::new(0.0, 1.0);
            axes.vertical = 0.0;
            axes.look_delta = Vec2::new(100.0, -50.0);
        }
        app.update();

        let tf = app.world().get::<Transform>(cam).unwrap();
        let pose = app.world().get::<CameraPose>(cam).unwrap();
        assert!((pose.yaw - (-0.3)).abs() < 1e-4);
        assert!((pose.pitch - 0.15).abs() < 1e-4);
        assert!((tf.translation - Vec3::new(0.0, 5.0, 0.0)).length() > 4.0);
    }

    #[test]
    fn orbit_allow_rmb_false_never_claims_rmb_but_captures_mmb() {
        let mut app = App::new();
        app.insert_resource(CameraRigSettings {
            mode: CameraModeKind::OrbitFocus,
            orbit_allow_rmb: false,
            orbit_allow_mmb: true,
            ..default()
        });
        app.init_resource::<ButtonInput<MouseButton>>();
        app.init_resource::<UiInputGate>();
        app.init_resource::<PointerCaptureState>();
        app.add_systems(Update, propose_camera_rig_capture);

        // Press RMB: must NOT propose CAMERA_RIG capture.
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Right);
        app.update();
        let chain = kernel_input::CaptureChain(&[CaptureTargetId::CAMERA_RIG]);
        let mouse_rmb = app.world().resource::<ButtonInput<MouseButton>>().clone();
        let gate = *app.world().resource::<UiInputGate>();
        app.world_mut()
            .resource_mut::<PointerCaptureState>()
            .resolve(&chain, &mouse_rmb, &gate);
        assert!(!app
            .world()
            .resource::<PointerCaptureState>()
            .is_owned_by(CaptureTargetId::CAMERA_RIG));

        // Clear RMB and press MMB: MUST propose CAMERA_RIG capture.
        {
            let mut mb = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            mb.clear();
            mb.press(MouseButton::Middle);
        }
        app.update();
        let mouse_mmb = app.world().resource::<ButtonInput<MouseButton>>().clone();
        app.world_mut()
            .resource_mut::<PointerCaptureState>()
            .resolve(&chain, &mouse_mmb, &gate);
        assert!(app
            .world()
            .resource::<PointerCaptureState>()
            .is_owned_by(CaptureTargetId::CAMERA_RIG));
    }

    #[test]
    fn third_person_follow_and_orbit_focus_zoom_handoff_has_zero_pose_discontinuity() {
        let mut app = App::new();
        app.insert_resource(CameraRigSettings {
            mode: CameraModeKind::ThirdPersonFollow,
            follow_target: Vec3::new(10.0, 2.0, -5.0),
            follow_eye_offset: Vec3::new(0.0, 1.6, 0.0),
            follow_distance: 11.8,
            possession_zoom_handoff_distance: 12.0,
            protagonist_anchored: true,
            orbit_allow_rmb: false,
            orbit_allow_mmb: true,
            ..default()
        });
        app.init_resource::<AxisState>();
        app.init_resource::<ActionState<CameraAction>>();
        app.init_resource::<PointerCaptureState>();
        app.add_systems(Update, camera_rig_orbit_and_ortho_system);

        let cam = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Transform::default(),
                CameraPose {
                    yaw: 0.65,
                    pitch: -0.35,
                },
            ))
            .id();

        // Initial ThirdPersonFollow pose.
        app.update();
        let tf_before = *app.world().get::<Transform>(cam).unwrap();

        // Scroll out past 12.0m handoff threshold -> transitions to OrbitFocus with zero snap.
        app.world_mut().resource_mut::<AxisState>().zoom_delta = -1.0;
        app.update();
        let rig = app.world().resource::<CameraRigSettings>();
        assert_eq!(rig.mode, CameraModeKind::OrbitFocus);
        assert!((rig.orbit_target - Vec3::new(10.0, 3.6, -5.0)).length() < 1e-4);

        let tf_after_out = *app.world().get::<Transform>(cam).unwrap();
        let expected_dist = apply_zoom_scroll(11.8, -1.0, 1.0, 512.0);
        let (expected_pos, expected_rot) = orbit_pose(
            Vec3::new(10.0, 3.6, -5.0),
            expected_dist,
            0.65,
            -0.35,
        );
        assert!((tf_after_out.translation - expected_pos).length() < 1e-4);
        assert!(tf_after_out.rotation.angle_between(expected_rot) < 1e-4);
        // Continuous zoom delta (no teleport jump).
        assert!((tf_after_out.translation - tf_before.translation).length() < 2.0);

        // Scroll back in below 12.0m -> transitions back to ThirdPersonFollow with zero snap.
        app.world_mut().resource_mut::<AxisState>().zoom_delta = 2.0;
        app.update();
        let rig = app.world().resource::<CameraRigSettings>();
        assert_eq!(rig.mode, CameraModeKind::ThirdPersonFollow);
        assert!((rig.follow_target - Vec3::new(10.0, 2.0, -5.0)).length() < 1e-4);
    }
}
