//! Shared multi-mode camera rig (`FreeFly`, `FpsCharacter`, `OrbitFocus`,
//! `Orthographic`) with FOV, `render_scale`, and camera bookmarks.
//!
//! Respects [`ui_shell::UiInputState`] so UI pointer/keyboard interaction never
//! leaks into camera movement.

use bevy::{
    camera::ScalingMode,
    input::mouse::{
        AccumulatedMouseMotion,
        MouseWheel,
    },
    prelude::*,
};
use ui_shell::UiInputState;
use voxel_render::VoxelRenderSettings;

use crate::{
    character::CharacterController,
    debug_overlay::DebugOverlayState,
};

/// Canonical viewing direction for [`CameraRigMode::Orthographic`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OrthoAxis {
    Top,
    Front,
    Right,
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
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CameraRigMode {
    FreeFly,
    FpsCharacter,
    OrbitFocus { target: Vec3, distance: f32 },
    Orthographic { axis: OrthoAxis, scale: f32 },
}

impl Default for CameraRigMode {
    fn default() -> Self {
        Self::FreeFly
    }
}

impl CameraRigMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::FreeFly => "FreeFly",
            Self::FpsCharacter => "FpsCharacter",
            Self::OrbitFocus { .. } => "OrbitFocus",
            Self::Orthographic { .. } => "Orthographic",
        }
    }

    pub fn is_orthographic(self) -> bool {
        matches!(self, Self::Orthographic { .. })
    }
}

/// Saved camera pose & mode that can be recalled in one click.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraBookmark {
    pub name: String,
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub mode: CameraRigMode,
}

/// Shared camera rig configuration resource.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct CameraRigSettings {
    pub mode: CameraRigMode,
    /// Vertical field of view in degrees (clamped to `[25.0, 120.0]`).
    pub fov_degrees: f32,
    /// Internal ray-march resolution multiplier (`0.25 | 0.5 | 0.75 | 1.0`).
    pub render_scale: f32,
    /// Base camera movement speed in world units per second.
    pub move_speed: f32,
    /// Saved camera bookmarks.
    pub bookmarks: Vec<CameraBookmark>,
}

impl Default for CameraRigSettings {
    fn default() -> Self {
        Self {
            mode: CameraRigMode::FreeFly,
            fov_degrees: 60.0,
            render_scale: 1.0,
            move_speed: 8.0,
            bookmarks: Vec::new(),
        }
    }
}

impl CameraRigSettings {
    /// Allowed discrete render-scale presets.
    pub const RENDER_SCALE_PRESETS: [f32; 4] = [0.25, 0.5, 0.75, 1.0];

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
        CameraRigMode::Orthographic { scale, .. } => {
            let clamped_scale = scale.clamp(1.0, 256.0);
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
        app.init_resource::<CameraRigSettings>();
        app.add_systems(
            Update,
            (sync_camera_rig_settings, camera_rig_orbit_and_ortho_system),
        );
    }
}

/// Sync `CameraRigSettings` → `VoxelRenderSettings::render_scale`,
/// `DebugOverlayState::free_fly`, and the primary `Camera3d`'s `Projection`.
fn sync_camera_rig_settings(
    settings: Res<CameraRigSettings>,
    mut render_settings: Option<ResMut<VoxelRenderSettings>>,
    mut debug_state: Option<ResMut<DebugOverlayState>>,
    mut cameras: Query<&mut Projection, With<Camera3d>>,
) {
    if !settings.is_changed() {
        return;
    }
    if let Some(ref mut rs) = render_settings {
        let clamped = settings.render_scale.clamp(0.25, 1.0);
        if (rs.render_scale - clamped).abs() > f32::EPSILON {
            rs.render_scale = clamped;
        }
    }
    if let Some(ref mut dbg) = debug_state {
        dbg.free_fly = !matches!(settings.mode, CameraRigMode::FpsCharacter);
    }
    let next_proj = projection_for_settings(&settings);
    for mut proj in &mut cameras {
        *proj = next_proj.clone();
    }
}

/// Interactive orbit and orthographic camera controls gated by [`UiInputState`].
fn camera_rig_orbit_and_ortho_system(
    mut settings: ResMut<CameraRigSettings>,
    ui_input: Option<Res<UiInputState>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mut wheel_events: MessageReader<MouseWheel>,
    mut query: Query<(&mut Transform, &mut CharacterController), With<Camera3d>>,
) {
    let ui_blocked = ui_input
        .as_deref()
        .is_some_and(|u| u.pointer_over_ui || u.keyboard_captured);
    if ui_blocked {
        wheel_events.clear();
        return;
    }

    let scroll_y: f32 = wheel_events.read().map(|e| e.y).sum();
    let delta = mouse_motion.delta;

    match settings.mode {
        CameraRigMode::OrbitFocus {
            mut target,
            mut distance,
        } => {
            let mut changed = false;
            for (mut tf, mut ctrl) in &mut query {
                if mouse_buttons.pressed(MouseButton::Left) && delta != Vec2::ZERO {
                    ctrl.yaw -= delta.x * 0.005;
                    ctrl.pitch = (ctrl.pitch - delta.y * 0.005).clamp(-1.52, 1.52);
                    changed = true;
                } else if mouse_buttons.pressed(MouseButton::Right)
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
                settings.mode = CameraRigMode::OrbitFocus { target, distance };
            }
        },
        CameraRigMode::Orthographic { axis, mut scale } => {
            let (yaw, pitch) = axis.yaw_pitch();
            let rot = Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0);
            let mut changed = false;
            for (mut tf, mut ctrl) in &mut query {
                ctrl.yaw = yaw;
                ctrl.pitch = pitch;
                tf.rotation = rot;
                if (mouse_buttons.pressed(MouseButton::Left)
                    || mouse_buttons.pressed(MouseButton::Right))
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
                settings.mode = CameraRigMode::Orthographic { axis, scale };
            }
        },
        CameraRigMode::FreeFly | CameraRigMode::FpsCharacter => {},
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
            mode: CameraRigMode::FreeFly,
            fov_degrees: 75.0,
            ..default()
        };
        match projection_for_settings(&settings) {
            Projection::Perspective(p) => {
                assert!((p.fov - 75.0_f32.to_radians()).abs() < 1e-4);
            },
            _ => panic!("expected perspective projection"),
        }

        settings.mode = CameraRigMode::Orthographic {
            axis: OrthoAxis::Top,
            scale: 48.0,
        };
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
