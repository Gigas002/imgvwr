use super::{ScaleState, ScrollFrame};

#[test]
fn a_wheel_notch_is_one_step() {
    // wlroots and Hyprland send value 15 and value120 120 per notch.
    let down = ScrollFrame {
        value: 15.0,
        value120: Some(120),
    };
    assert_eq!(down.notches(), Some(1.0));
    let up_two = ScrollFrame {
        value: -30.0,
        value120: Some(-240),
    };
    assert_eq!(up_two.notches(), Some(-2.0));
}

#[test]
fn value120_wins_over_a_scaled_axis_value() {
    // A compositor with a scroll factor scales `value` but not value120.
    let frame = ScrollFrame {
        value: 45.0,
        value120: Some(120),
    };
    assert_eq!(frame.notches(), Some(1.0));
}

#[test]
fn high_resolution_wheels_scroll_fractions_of_a_notch() {
    let frame = ScrollFrame {
        value: 3.75,
        value120: Some(30),
    };
    assert_eq!(frame.notches(), Some(0.25));
}

#[test]
fn touchpads_use_fifteen_units_per_notch() {
    let frame = ScrollFrame {
        value: 7.5,
        value120: None,
    };
    assert_eq!(frame.notches(), Some(0.5));
}

#[test]
fn frames_without_vertical_scroll_produce_nothing() {
    assert_eq!(ScrollFrame::default().notches(), None);
}

#[test]
fn fractional_scale_computes_physical_size_with_half_up_rounding() {
    let mut s = ScaleState::new((800, 600));
    s.has_viewport = true;
    s.fractional_scale_120 = Some(150); // 1.25x
    assert_eq!(s.effective_scale_120(), 150);
    assert_eq!(s.physical_size(), (1000, 750));

    // Odd logical dimensions round half-up: (801 * 150 + 60) / 120 = 1001.
    s.logical_size = (801, 601);
    assert_eq!(s.physical_size(), (1001, 751));

    // 1.5x (180/120): (801 * 180 + 60) / 120 = 1202.
    s.fractional_scale_120 = Some(180);
    assert_eq!(s.physical_size(), (1202, 902));
}

#[test]
fn integer_scale_fallback_used_without_viewport_or_fractional_scale() {
    let mut s = ScaleState::new((800, 600));
    s.integer_scale = 2;
    assert_eq!(s.effective_scale_120(), 240);
    assert_eq!(s.physical_size(), (1600, 1200));

    // Even if a fractional scale were recorded, without wp_viewport we fall back to integer scale.
    s.fractional_scale_120 = Some(150);
    assert_eq!(s.effective_scale_120(), 240);
    assert_eq!(s.physical_size(), (1600, 1200));
}

#[test]
fn pointer_coordinates_and_deltas_scale_to_physical_pixels() {
    let mut s = ScaleState::new((800, 600));
    s.has_viewport = true;
    s.fractional_scale_120 = Some(180); // 1.5x
    assert_eq!(s.logical_to_physical(100.0, 200.0), (150.0, 300.0));
    assert_eq!(s.logical_to_physical(-4.0, 6.0), (-6.0, 9.0));
}
