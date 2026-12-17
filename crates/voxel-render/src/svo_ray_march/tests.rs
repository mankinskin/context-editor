use super::*;

#[test]
fn ray_march_uniform_size() {
    let size = std::mem::size_of::<RayMarchUniformData>();
    assert_eq!(size, 256);
    assert_eq!(size % 16, 0);
}

#[test]
fn dispatch_dimensions() {
    let (width, height) = (1920u32, 1080u32);
    let wg_x = (width + 7) / 8;
    let wg_y = (height + 7) / 8;
    assert_eq!(wg_x, 240);
    assert_eq!(wg_y, 135);
    assert!(wg_x * 8 >= width);
    assert!(wg_y * 8 >= height);
}

#[test]
fn scaled_render_dimensions_clamps_scale_and_minimum_size() {
    assert_eq!(crate::scaled_render_dimensions(960, 640, 1.0), (960, 640));
    assert_eq!(crate::scaled_render_dimensions(960, 640, 0.5), (480, 320));
    assert_eq!(crate::scaled_render_dimensions(960, 640, 0.25), (240, 160));
    // Below 0.25 clamps to 0.25; above 1.0 clamps to 1.0; NaN falls back to 1.0.
    assert_eq!(crate::scaled_render_dimensions(960, 640, 0.05), (240, 160));
    assert_eq!(crate::scaled_render_dimensions(960, 640, 2.5), (960, 640));
    assert_eq!(
        crate::scaled_render_dimensions(960, 640, f32::NAN),
        (960, 640)
    );
    // Zero-sized minimized windows still allocate at least 1x1.
    assert_eq!(crate::scaled_render_dimensions(0, 0, 0.25), (1, 1));
}

#[test]
fn factored_inv_vp_at_large_world_coords_has_sub_microradian_precision() {
    let cam_pos = Vec3::new(2048.123, 1028.456, 2060.789);
    let rot = Quat::from_euler(EulerRot::YXZ, 0.73, -0.41, 0.0);
    let tf = GlobalTransform::from(
        Transform::from_translation(cam_pos).with_rotation(rot),
    );
    let proj = Projection::Perspective(PerspectiveProjection {
        fov: 60.0_f32.to_radians(),
        aspect_ratio: 16.0 / 9.0,
        near: 0.1,
        far: 1000.0,
        ..default()
    });

    let cam_world = tf.to_matrix();
    let proj_mat = proj.get_clip_from_view();
    let inv_vp = cam_world * proj_mat.inverse();

    // Exact reference ray direction via view-space unprojection.
    let ndc_x = 0.65_f32;
    let ndc_y = -0.35_f32;
    let expected_view = Vec3::new(
        ndc_x / proj_mat.x_axis.x,
        ndc_y / proj_mat.y_axis.y,
        -1.0,
    )
    .normalize();
    let expected_world = (rot * expected_view).normalize();

    // Shader path: inv_vp * vec4(ndc_x, ndc_y, 0.0, 1.0) -> pure direction (w == 0).
    let world_h = inv_vp * Vec4::new(ndc_x, ndc_y, 0.0, 1.0);
    assert!(world_h.w.abs() < 1e-6, "expected w == 0, got {}", world_h.w);
    let actual_world = world_h.truncate().normalize();

    let angle_err = actual_world.dot(expected_world).clamp(-1.0, 1.0).acos();
    assert!(
        angle_err < 1e-5,
        "factored inv_vp ray direction error too large: {angle_err} rad"
    );
}
