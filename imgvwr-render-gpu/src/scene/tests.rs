use super::*;

fn viewport(scale: f32, rotation: u16, offset: (f32, f32)) -> View {
    View {
        scale,
        offset,
        rotation,
    }
}

fn assert_point(actual: Point, expected: (f64, f64)) {
    assert!(
        (actual.x - expected.0).abs() < 1e-9 && (actual.y - expected.1).abs() < 1e-9,
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn identity_transform_centres_image() {
    let t = image_transform(4, 4, &viewport(1.0, 0, (0.0, 0.0)), 8, 8);
    assert_point(t * Point::new(0.0, 0.0), (2.0, 2.0));
    assert_point(t * Point::new(4.0, 4.0), (6.0, 6.0));
}

#[test]
fn transform_applies_scale_and_offset() {
    let t = image_transform(4, 4, &viewport(2.0, 0, (3.0, -1.0)), 16, 16);
    assert_point(t * Point::new(0.0, 0.0), (7.0, 3.0));
    assert_point(t * Point::new(4.0, 4.0), (15.0, 11.0));
}

#[test]
fn transform_rotates_clockwise() {
    let t = image_transform(4, 2, &viewport(1.0, 90, (0.0, 0.0)), 8, 8);
    assert_point(t * Point::new(0.0, 0.0), (5.0, 2.0));
    assert_point(t * Point::new(0.0, 2.0), (3.0, 2.0));

    let t = image_transform(4, 2, &viewport(1.0, 270, (0.0, 0.0)), 8, 8);
    assert_point(t * Point::new(0.0, 0.0), (3.0, 6.0));
}

#[test]
fn transform_snaps_to_pixel_grid() {
    let t = image_transform(3, 3, &viewport(1.0, 0, (0.0, 0.0)), 8, 8);
    let p = t * Point::new(0.0, 0.0);
    assert_eq!(p.x.fract(), 0.0);
    assert_eq!(p.y.fract(), 0.0);
}

#[test]
fn visible_crop_covers_whole_image_when_it_fits() {
    let t = image_transform(4, 4, &viewport(1.0, 0, (0.0, 0.0)), 8, 8);
    assert_eq!(visible_crop(t, 4, 4, 8, 8), Some((0, 0, 4, 4)));
}

#[test]
fn visible_crop_limits_zoomed_in_region() {
    let t = image_transform(1000, 1000, &viewport(10.0, 0, (0.0, 0.0)), 100, 100);
    assert_eq!(
        visible_crop(t, 1000, 1000, 100, 100),
        Some((493, 493, 14, 14))
    );
}

#[test]
fn visible_crop_follows_rotation() {
    let t = image_transform(100, 100, &viewport(1.0, 180, (50.0, 0.0)), 100, 100);
    let (x, _, w, _) = visible_crop(t, 100, 100, 100, 100).unwrap();
    assert!(x >= 48, "x = {x}");
    assert_eq!(x + w, 100);
}

#[test]
fn visible_crop_none_when_off_screen() {
    let t = image_transform(4, 4, &viewport(1.0, 0, (100.0, 0.0)), 8, 8);
    assert_eq!(visible_crop(t, 4, 4, 8, 8), None);
}

#[test]
fn filter_maps_to_vello_quality() {
    assert_eq!(image_quality(FilterMethod::Nearest), ImageQuality::Low);
    assert_eq!(image_quality(FilterMethod::Triangle), ImageQuality::Medium);
    assert_eq!(image_quality(FilterMethod::Lanczos3), ImageQuality::High);
}
