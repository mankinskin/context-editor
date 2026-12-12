//! First-person character controller with physics-based movement.
//!
//! Uses `bevy_rapier3d`'s kinematic character controller for gravity,
//! grounding, wall sliding, and jumping. Driven by [`kernel_input::AxisState`],
//! [`kernel_input::ActionState<CameraAction>`], and
//! [`kernel_input::PointerLockController`].

use bevy::prelude::*;
use bevy_rapier3d::prelude::*;
use kernel_input::{
    ActionState,
    AxisState,
    CameraAction,
    KernelInputCorePlugin,
    PointerLockController,
    UiInputGate,
};

use crate::{
    camera_rig::{
        CameraModeKind,
        CameraRigSettings,
    },
    debug_overlay::DebugOverlayState,
};

const GRAVITY: f32 = 20.0;
const FLY_THRUST: f32 = 25.0;
const MOVE_SPEED: f32 = 8.0;
const SPRINT_MULT: f32 = 2.0;
const MOUSE_SENSITIVITY: f32 = 0.003;

fn free_fly_displacement(
    ctrl: &mut CharacterController,
    move_2d: Vec2,
    vertical: f32,
    forward: Vec3,
    right: Vec3,
    up: Vec3,
    speed: f32,
    delta_secs: f32,
) -> Vec3 {
    let move_dir = forward * move_2d.y + right * move_2d.x + up * vertical;
    ctrl.vertical_velocity = 0.0;

    if move_dir.length_squared() > 0.0 {
        move_dir.normalize() * speed * delta_secs
    } else {
        Vec3::ZERO
    }
}

fn physics_displacement(
    ctrl: &mut CharacterController,
    move_2d: Vec2,
    jump_pressed: bool,
    forward: Vec3,
    right: Vec3,
    speed: f32,
    delta_secs: f32,
    grounded: bool,
) -> Vec3 {
    let mut move_dir = forward * move_2d.y + right * move_2d.x;
    move_dir.y = 0.0;
    if move_dir.length_squared() > 0.0 {
        move_dir = move_dir.normalize();
    }

    if jump_pressed {
        ctrl.vertical_velocity += FLY_THRUST * delta_secs;
    }
    ctrl.vertical_velocity -= GRAVITY * delta_secs;
    if grounded && ctrl.vertical_velocity < 0.0 {
        ctrl.vertical_velocity = 0.0;
    }

    move_dir * speed * delta_secs
        + Vec3::Y * ctrl.vertical_velocity * delta_secs
}

// ---------------------------------------------------------------------------
// Component
// ---------------------------------------------------------------------------

/// Marks the player camera entity for first-person character control.
#[derive(Component)]
pub struct CharacterController {
    pub yaw: f32,
    pub pitch: f32,
    pub vertical_velocity: f32,
}

// ---------------------------------------------------------------------------
// Plugin
// ---------------------------------------------------------------------------

pub struct CharacterPlugin;

impl Plugin for CharacterPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.add_plugins(KernelInputCorePlugin);
        app.add_systems(
            Update,
            (character_look, character_movement, pointer_lock_system),
        );
    }
}

// ---------------------------------------------------------------------------
// Systems
// ---------------------------------------------------------------------------

/// Mouse-look rotation driven by [`AxisState::look_delta`], which is already
/// gated by `PointerLockController::is_locked || PointerCaptureState(CAMERA_RIG)`.
fn character_look(
    axes: Res<AxisState>,
    rig: Option<Res<CameraRigSettings>>,
    mut query: Query<(&mut Transform, &mut CharacterController)>,
) {
    if rig.as_deref().is_some_and(|r| {
        matches!(
            r.mode,
            CameraModeKind::OrbitFocus | CameraModeKind::Orthographic
        )
    }) {
        return;
    }
    let delta = axes.look_delta;
    if delta == Vec2::ZERO {
        return;
    }

    for (mut transform, mut ctrl) in &mut query {
        ctrl.yaw -= delta.x * MOUSE_SENSITIVITY;
        ctrl.pitch =
            (ctrl.pitch - delta.y * MOUSE_SENSITIVITY).clamp(-1.54, 1.54);
        transform.rotation =
            Quat::from_euler(EulerRot::YXZ, ctrl.yaw, ctrl.pitch, 0.0);
    }
}

/// Physics-based WASD + gravity + jump movement, or unconstrained free-fly
/// when [`DebugOverlayState::free_fly`] or [`CameraModeKind::FreeFly`] is active.
fn character_movement(
    axes: Res<AxisState>,
    cam_actions: Res<ActionState<CameraAction>>,
    time: Res<Time>,
    rig: Option<Res<CameraRigSettings>>,
    debug_state: Option<Res<DebugOverlayState>>,
    mut query: Query<(
        &mut CharacterController,
        &mut KinematicCharacterController,
        &Transform,
        Option<&KinematicCharacterControllerOutput>,
    )>,
) {
    if rig.as_deref().is_some_and(|r| {
        matches!(
            r.mode,
            CameraModeKind::OrbitFocus | CameraModeKind::Orthographic
        )
    }) {
        return;
    }
    let free_fly = rig
        .as_deref()
        .map(|r| matches!(r.mode, CameraModeKind::FreeFly))
        .unwrap_or_else(|| debug_state.as_deref().is_some_and(|s| s.free_fly));
    let base_speed = rig.as_deref().map_or(MOVE_SPEED, |r| r.move_speed);
    let sprint = if cam_actions.pressed(CameraAction::Sprint) {
        SPRINT_MULT
    } else {
        1.0
    };
    let speed = base_speed * sprint;
    let jump_pressed = cam_actions.pressed(CameraAction::Jump);

    for (mut ctrl, mut kcc, transform, output) in &mut query {
        let forward = *transform.forward();
        let right = *transform.right();
        let up = Vec3::Y;
        let delta_secs = time.delta_secs();

        let displacement = if free_fly {
            free_fly_displacement(
                &mut ctrl,
                axes.move_2d,
                axes.vertical,
                forward,
                right,
                up,
                speed,
                delta_secs,
            )
        } else {
            let grounded = output.map_or(false, |o| o.grounded);
            physics_displacement(
                &mut ctrl,
                axes.move_2d,
                jump_pressed,
                forward,
                right,
                speed,
                delta_secs,
                grounded,
            )
        };

        kcc.translation = Some(displacement);
    }
}

/// Request pointer lock ONLY when in `FpsCharacter` (PLAY) mode and
/// [`CameraAction::LookLock`] fires over the 3D viewport. Never locks in EDIT modes.
fn pointer_lock_system(
    cam_actions: Res<ActionState<CameraAction>>,
    ui_gate: Res<UiInputGate>,
    rig: Option<Res<CameraRigSettings>>,
    mut pointer_lock: ResMut<PointerLockController>,
) {
    let in_fps = rig
        .as_deref()
        .is_some_and(|r| matches!(r.mode, CameraModeKind::FpsCharacter));
    if !in_fps {
        if pointer_lock.desired_locked {
            pointer_lock.release_lock();
        }
        return;
    }
    if ui_gate.pointer_over_ui || ui_gate.keyboard_captured {
        return;
    }
    if cam_actions.just_pressed(CameraAction::LookLock) {
        pointer_lock.request_lock();
    }
}
