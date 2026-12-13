//! First-person character controller (`PlayerPawn`) and unconstrained editor
//! camera (`FreeFly`) movement.
//!
//! Decouples the editor camera (`Camera3d` + [`CharacterController`], zero
//! Rapier collider so `FreeFly` is truly unconstrained) from the physical
//! `PLAY`-mode [`PlayerPawn`] (owns the capsule `Collider` and
//! `KinematicCharacterController` for gravity, grounding, wall sliding, and
//! jumping).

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

use crate::camera_rig::{
    CameraModeKind,
    CameraPose,
    CameraRigSettings,
};

const GRAVITY: f32 = 20.0;
const FLY_THRUST: f32 = 25.0;
const MOVE_SPEED: f32 = 8.0;
const SPRINT_MULT: f32 = 2.0;
const MOUSE_SENSITIVITY: f32 = 0.003;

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

fn physics_displacement(
    vertical_velocity: &mut f32,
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
        *vertical_velocity += FLY_THRUST * delta_secs;
    }
    *vertical_velocity -= GRAVITY * delta_secs;
    if grounded && *vertical_velocity < 0.0 {
        *vertical_velocity = 0.0;
    }

    move_dir * speed * delta_secs + Vec3::Y * (*vertical_velocity) * delta_secs
}

// ---------------------------------------------------------------------------
// Components
// ---------------------------------------------------------------------------

/// Marker & vertical-velocity telemetry attached to the editor `Camera3d`.
///
/// Unified `(yaw, pitch)` orientation lives on [`CameraPose`] (required
/// automatically via `#[require(CameraPose)]`).
#[derive(Component, Clone, Copy, Debug, Default)]
#[require(CameraPose)]
pub struct CharacterController {
    pub vertical_velocity: f32,
}

/// Physical `PLAY`-mode pawn entity owning the Rapier capsule `Collider` and
/// `KinematicCharacterController`.
///
/// Kept separate from the `Camera3d` entity so `FreeFly` editing is never
/// blocked by terrain colliders.
#[derive(Component, Clone, Copy, Debug)]
pub struct PlayerPawn {
    /// Camera eye offset above the pawn capsule center in world units.
    pub eye_height: f32,
    /// Current vertical velocity for gravity and jumping.
    pub vertical_velocity: f32,
}

impl Default for PlayerPawn {
    fn default() -> Self {
        Self {
            eye_height: 0.6,
            vertical_velocity: 0.0,
        }
    }
}

#[derive(Resource, Default)]
struct PawnModeTracker {
    was_fps: bool,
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
        app.init_resource::<PawnModeTracker>();
        app.add_systems(
            Update,
            (character_look, character_movement, pointer_lock_system).chain(),
        );
        app.add_systems(
            PostUpdate,
            sync_camera_to_pawn
                .after(PhysicsSet::Writeback)
                .before(bevy::transform::TransformSystems::Propagate),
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
    mut query: Query<(&mut Transform, &mut CameraPose), With<CharacterController>>,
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

    for (mut transform, mut pose) in &mut query {
        pose.yaw -= delta.x * MOUSE_SENSITIVITY;
        pose.pitch =
            (pose.pitch - delta.y * MOUSE_SENSITIVITY).clamp(-1.54, 1.54);
        transform.rotation =
            Quat::from_euler(EulerRot::YXZ, pose.yaw, pose.pitch, 0.0);
    }
}

/// Unconstrained `FreeFly` camera movement on `Camera3d`, or physical
/// gravity/jump/collision movement on [`PlayerPawn`] in `FpsCharacter` mode.
#[allow(clippy::too_many_arguments)]
fn character_movement(
    axes: Res<AxisState>,
    cam_actions: Res<ActionState<CameraAction>>,
    time: Res<Time>,
    rig: Option<Res<CameraRigSettings>>,
    mut tracker: ResMut<PawnModeTracker>,
    mut cam_q: Query<
        (&mut Transform, &mut CharacterController),
        (With<Camera3d>, Without<PlayerPawn>),
    >,
    mut pawn_q: Query<
        (
            &mut Transform,
            &mut PlayerPawn,
            &mut KinematicCharacterController,
            Option<&KinematicCharacterControllerOutput>,
        ),
        Without<Camera3d>,
    >,
) {
    let mode = rig.as_deref().map_or(CameraModeKind::FreeFly, |r| r.mode);
    if matches!(mode, CameraModeKind::OrbitFocus | CameraModeKind::Orthographic)
    {
        tracker.was_fps = false;
        return;
    }

    let base_speed = rig.as_deref().map_or(MOVE_SPEED, |r| r.move_speed);
    let sprint = if cam_actions.pressed(CameraAction::Sprint) {
        SPRINT_MULT
    } else {
        1.0
    };
    let speed = base_speed * sprint;
    let delta_secs = time.delta_secs();

    let Ok((mut cam_tf, mut ctrl)) = cam_q.single_mut() else {
        return;
    };
    let forward = *cam_tf.forward();
    let right = *cam_tf.right();

    if matches!(mode, CameraModeKind::FreeFly) {
        tracker.was_fps = false;
        ctrl.vertical_velocity = 0.0;
        let displacement = free_fly_displacement(
            axes.move_2d,
            axes.vertical,
            forward,
            right,
            Vec3::Y,
            speed,
            delta_secs,
        );
        cam_tf.translation += displacement;
        return;
    }

    // FpsCharacter (PLAY) mode — drive the physical PlayerPawn entity.
    let jump_pressed = cam_actions.pressed(CameraAction::Jump);
    if let Ok((mut pawn_tf, mut pawn, mut kcc, output)) = pawn_q.single_mut() {
        if !tracker.was_fps {
            // Teleport the pawn to the current editor camera position when
            // entering PLAY mode so the transition is seamless.
            pawn_tf.translation =
                cam_tf.translation - Vec3::Y * pawn.eye_height;
            pawn.vertical_velocity = 0.0;
            tracker.was_fps = true;
        }
        let grounded = output.is_some_and(|o| o.grounded);
        let displacement = physics_displacement(
            &mut pawn.vertical_velocity,
            axes.move_2d,
            jump_pressed,
            forward,
            right,
            speed,
            delta_secs,
            grounded,
        );
        ctrl.vertical_velocity = pawn.vertical_velocity;
        kcc.translation = Some(displacement);
    }
}

/// Keep the `Camera3d` positioned at [`PlayerPawn`]'s eye height after Rapier
/// resolves collisions in `FpsCharacter` mode.
fn sync_camera_to_pawn(
    rig: Option<Res<CameraRigSettings>>,
    pawn_q: Query<(&Transform, &PlayerPawn), Without<Camera3d>>,
    mut cam_q: Query<&mut Transform, (With<Camera3d>, Without<PlayerPawn>)>,
) {
    if !rig
        .as_deref()
        .is_some_and(|r| matches!(r.mode, CameraModeKind::FpsCharacter))
    {
        return;
    }
    let (Ok((pawn_tf, pawn)), Ok(mut cam_tf)) =
        (pawn_q.single(), cam_q.single_mut())
    else {
        return;
    };
    cam_tf.translation = pawn_tf.translation + Vec3::Y * pawn.eye_height;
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
