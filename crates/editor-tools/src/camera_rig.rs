//! Re-export of the standalone [`camera_rig`] crate plus the voxel-specific
//! [`VoxelCameraFocusPlugin`] that feeds [`VoxelHit`] hover points and
//! [`VoxelWorld`] center-ray DDA hits into [`CameraFocusHint`].

pub use ::camera_rig::*;

use bevy::prelude::*;
use voxel_svo::svo::VoxelWorld;

use crate::core::VoxelHit;

/// Feeds voxel hover hits and center-ray DDA hits into [`CameraFocusHint`]
/// so [`CameraRigPlugin`] remains zero-voxel while preserving seamless
/// `FreeFly` → `OrbitFocus` handoff in voxel scenes.
pub struct VoxelCameraFocusPlugin;

impl Plugin for VoxelCameraFocusPlugin {
    fn build(
        &self,
        app: &mut App,
    ) {
        app.init_resource::<CameraFocusHint>();
        app.add_systems(
            Update,
            sync_voxel_camera_focus_hint
                .before(camera_rig_orbit_and_ortho_system),
        );
    }
}

fn sync_voxel_camera_focus_hint(
    svo: Option<Res<VoxelWorld>>,
    voxel_hit: Option<Res<VoxelHit>>,
    cameras: Query<&Transform, With<Camera3d>>,
    mut focus_hint: ResMut<CameraFocusHint>,
) {
    focus_hint.hover_point = voxel_hit
        .as_deref()
        .and_then(|h| h.hit.as_ref().map(|info| info.position));

    focus_hint.center_ray_hit =
        svo.as_deref().zip(cameras.iter().next()).and_then(|(w, tf)| {
            let forward = *tf.forward();
            w.raycast_dda(tf.translation, forward, w.world_size() * 1.75)
                .map(|hit| (tf.translation + forward * hit.t_enter, hit.t_enter))
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel_input::{
        ActionState,
        AxisState,
        CameraAction,
        PointerCaptureState,
    };
    use kernel_introspect::SelectedEntities;

    #[test]
    fn voxel_focus_hint_enables_seamless_freefly_to_orbit_handoff() {
        let mut world = VoxelWorld::new(8);
        world.set_voxel(
            IVec3::new(128, 128, 128),
            voxel_svo::svo::VoxelMaterial::new(255, 128, 0, 16),
        );

        let mut app = App::new();
        app.insert_resource(world);
        app.insert_resource(CameraRigSettings {
            mode: CameraModeKind::FreeFly,
            orbit_target: Vec3::ZERO,
            orbit_distance: 48.0,
            ..default()
        });
        app.init_resource::<CameraFocusHint>();
        app.init_resource::<AxisState>();
        app.init_resource::<ActionState<CameraAction>>();
        app.init_resource::<PointerCaptureState>();
        app.init_resource::<SelectedEntities>();
        app.add_systems(
            Update,
            (
                sync_voxel_camera_focus_hint,
                camera_rig_orbit_and_ortho_system,
            )
                .chain(),
        );

        let cam_start = Vec3::new(128.5, 128.5, 160.0);
        let cam = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Transform::from_translation(cam_start),
                CameraPose::default(),
            ))
            .id();

        app.update();
        app.world_mut().resource_mut::<CameraRigSettings>().mode =
            CameraModeKind::OrbitFocus;
        app.update();

        let tf = app.world().get::<Transform>(cam).unwrap();
        assert!((tf.translation - cam_start).length() < 1e-3);
        let rig = app.world().resource::<CameraRigSettings>();
        assert!((rig.orbit_target.z - 129.0).abs() < 0.1);
    }
}
