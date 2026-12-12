//! Shared multi-mode camera rig (`FreeFly`, `FpsCharacter`, `OrbitFocus`,
//! `Orthographic`) with FOV and camera bookmarks.
//!
//! Reads shared [`kernel_input::ActionState<CameraAction>`], [`kernel_input::AxisState`],
//! and [`kernel_input::PointerCaptureState`] (`CaptureTargetId::CAMERA_RIG`) so UI
//! pointer/keyboard interaction and app-specific tools never collide with camera movement.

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
};

use crate::{
    character::CharacterController,
    debug_overlay::DebugOverlayState,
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
            Self::OrbitFocus => "OrbitFocus",
            Self::Orthographic => "Orthographic",
        }
    }

    pub fn is_orthographic(self) -> bool {
        matches!(self, Self::Orthographic)
    }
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
/// from `distance` using `yaw` and `pitch` (in radians).
pub fn orbit_pose(
    target: Vec3,
    distance: f32,
    yaw: f32,
    pitch: f32,
) -> (Vec3, Quat) {
    let clamped_pitch = pitch.clamp(-1.52, 1.52);
    let clamped_dist = distance.clamp(1.0, 512.0);
    let rotation =
        Quat::from_euler(EulerRot::YXZ, yaw, clamped_pitch, 0.0);
    let offset = rotation * Vec3::new(0.0, 0.0, clamped_dist);
    (target + offset, rotation)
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

/// Propose [`CaptureTargetId::CAMERA_RIG`] on `RMB` (or `MMB` in Orbit/Ortho)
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
            if mouse_buttons.just_pressed(MouseButton::Right) {
                capture.propose(CaptureTargetId::CAMERA_RIG, MouseButton::Right);
            }
        },
        CameraModeKind::OrbitFocus | CameraModeKind::Orthographic => {
            if mouse_buttons.just_pressed(MouseButton::Right) {
                capture.propose(CaptureTargetId::CAMERA_RIG, MouseButton::Right);
            } else if mouse_buttons.just_pressed(MouseButton::Middle) {
                capture.propose(
                    CaptureTargetId::CAMERA_RIG,
                    MouseButton::Middle,
                );
            }
        },
        CameraModeKind::FpsCharacter => {},
    }
}

/// Sync `CameraRigSettings` → `DebugOverlayState::free_fly` and the primary
/// `Camera3d`'s `Projection`.
fn sync_camera_rig_settings(
    settings: Res<CameraRigSettings>,
    mut debug_state: Option<ResMut<DebugOverlayState>>,
    mut cameras: Query<&mut Projection, With<Camera3d>>,
) {
    if !settings.is_changed() {
        return;
    }
    if let Some(ref mut dbg) = debug_state {
        dbg.free_fly = !matches!(settings.mode, CameraModeKind::FpsCharacter);
    }
    let next_proj = projection_for_settings(&settings);
    for mut proj in &mut cameras {
        *proj = next_proj.clone();
    }
}

/// Interactive orbit and orthographic camera controls driven by `kernel-input`.
fn camera_rig_orbit_and_ortho_system(
    mut settings: ResMut<CameraRigSettings>,
    axes: Res<AxisState>,
    cam_actions: Res<ActionState<CameraAction>>,
    capture: Res<PointerCaptureState>,
    mut query: Query<(&mut Transform, &mut CharacterController), With<Camera3d>>,
) {
    let camera_captured = capture.is_owned_by(CaptureTargetId::CAMERA_RIG);
    let delta = if camera_captured {
        axes.look_delta
    } else {
        Vec2::ZERO
    };
    let scroll_y = axes.zoom_delta;

    match settings.mode {
        CameraModeKind::OrbitFocus => {
            let mut target = settings.orbit_target;
            let mut distance = settings.orbit_distance;
            let mut changed = false;
            for (mut tf, mut ctrl) in &mut query {
                if camera_captured
                    && cam_actions.pressed(CameraAction::OrbitHold)
                    && delta != Vec2::ZERO
                {
                    ctrl.yaw -= delta.x * 0.005;
                    ctrl.pitch = (ctrl.pitch - delta.y * 0.005).clamp(-1.52, 1.52);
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
                if scroll_y.abs() > f32::EPSILON {
                    distance = (distance * (1.0 - scroll_y * 0.1)).clamp(1.0, 512.0);
                    changed = true;
                }
                let (pos, rot) = orbit_pose(target, distance, ctrl.yaw, ctrl.pitch);
                tf.translation = pos;
                tf.rotation = rot;
            }
            if changed {
                settings.orbit_target = target;
                settings.orbit_distance = distance;
            }
        },
        CameraModeKind::Orthographic => {
            let axis = settings.ortho_axis;
            let mut scale = settings.ortho_scale;
            let (yaw, pitch) = axis.yaw_pitch();
            let rot = Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0);
            let mut changed = false;
            for (mut tf, mut ctrl) in &mut query {
                ctrl.yaw = yaw;
                ctrl.pitch = pitch;
                tf.rotation = rot;
                if camera_captured
                    && (cam_actions.pressed(CameraAction::OrbitHold)
                        || cam_actions.pressed(CameraAction::PanHold))
                    && delta != Vec2::ZERO
                {
                    let right = *tf.right();
                    let up = *tf.up();
                    let pan = scale * 0.002;
                    tf.translation -= right * delta.x * pan;
                    tf.translation += up * delta.y * pan;
                }
                if scroll_y.abs() > f32::EPSILON {
                    scale = (scale * (1.0 - scroll_y * 0.1)).clamp(1.0, 256.0);
                    changed = true;
                }
            }
            if changed {
                settings.ortho_scale = scale;
            }
        },
        CameraModeKind::FreeFly | CameraModeKind::FpsCharacter => {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
