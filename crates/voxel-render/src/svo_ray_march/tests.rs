use super::*;

#[test]
fn ray_march_uniform_size() {
    assert_eq!(std::mem::size_of::<RayMarchUniformData>(), 224);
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
