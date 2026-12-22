use std::time::Duration;

use super::keyboard::{RepeatTracker, read_keymap, update_keymap};
use super::{CursorShapeState, ScaleState, ScrollFrame};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape;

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

#[test]
fn key_repeat_fires_after_delay_at_configured_rate() {
    let ms = Duration::from_millis;
    let mut r = RepeatTracker::default();
    r.set_info(20, 400); // 20 Hz = 50 ms interval, 400 ms initial delay
    r.key_pressed(106, 0xff53, true);

    assert_eq!(r.next_repeat_in(ms(100)), Some(ms(400)));
    assert_eq!(r.tick(ms(499)), None);
    assert_eq!(r.tick(ms(500)), Some(0xff53));
    assert_eq!(r.next_repeat_in(ms(500)), Some(ms(50)));
    assert_eq!(r.tick(ms(549)), None);
    assert_eq!(r.tick(ms(550)), Some(0xff53));
}

#[test]
fn key_repeat_cancels_on_matching_release_or_leave_and_ignores_other_keys() {
    let ms = Duration::from_millis;
    let mut r = RepeatTracker::default();
    r.set_info(25, 300);
    r.key_pressed(106, 0xff53, true);
    assert_eq!(r.next_repeat_in(ms(0)), Some(ms(300)));

    // Releasing an unrelated key must not cancel the held key's repeat.
    r.key_released(42);
    assert_eq!(r.next_repeat_in(ms(100)), Some(ms(200)));

    // Releasing the held key cancels repeat.
    r.key_released(106);
    assert_eq!(r.next_repeat_in(ms(100)), None);
    assert_eq!(r.tick(ms(500)), None);

    // Focus loss (wl_keyboard.leave) cancels repeat.
    r.key_pressed(106, 0xff53, true);
    assert_eq!(r.next_repeat_in(ms(500)), Some(ms(300)));
    r.clear();
    assert_eq!(r.next_repeat_in(ms(600)), None);
}

#[test]
fn key_repeat_disabled_when_rate_is_zero_or_key_non_repeating() {
    let ms = Duration::from_millis;
    let mut r = RepeatTracker::default();
    r.set_info(0, 300);
    r.key_pressed(106, 0xff53, true);
    assert_eq!(r.next_repeat_in(ms(0)), None);
    assert_eq!(r.tick(ms(1000)), None);

    r.set_info(25, 300);
    r.key_pressed(42, 0xffe1, false);
    assert_eq!(r.next_repeat_in(ms(0)), None);
}

#[test]
fn key_repeat_resyncs_after_stall_without_burst() {
    let ms = Duration::from_millis;
    let mut r = RepeatTracker::default();
    r.set_info(20, 400); // 50 ms interval
    r.key_pressed(106, 0xff53, true);
    assert_eq!(r.next_repeat_in(ms(0)), Some(ms(400)));
    // Stall past several intervals: emits once and schedules one full interval ahead.
    assert_eq!(r.tick(ms(2000)), Some(0xff53));
    assert_eq!(r.next_repeat_in(ms(2000)), Some(ms(50)));
    assert_eq!(r.tick(ms(2000)), None);
}

#[test]
fn cursor_shape_switches_between_default_and_grabbing_using_enter_serial() {
    let mut cs = CursorShapeState::default();
    // Before pointer enters, button presses produce no protocol request.
    assert_eq!(cs.on_left_button(true), None);
    assert_eq!(cs.on_left_button(false), None);

    // Entering sets Default using the enter serial.
    assert_eq!(cs.on_enter(42), (42, Shape::Default));
    // Left-button drag switches to Grabbing with the same enter serial, and release restores Default.
    assert_eq!(cs.on_left_button(true), Some((42, Shape::Grabbing)));
    assert_eq!(cs.on_left_button(false), Some((42, Shape::Default)));

    // Leaving clears serial and dragging state.
    cs.on_left_button(true);
    cs.on_leave();
    assert_eq!(cs.on_left_button(false), None);
    assert_eq!(cs.on_enter(99), (99, Shape::Default));
}

/// A keymap that compiles without xkeyboard-config's include files.
const KEYMAP: &str = "xkb_keymap {
    xkb_keycodes { <AC01> = 38; };
    xkb_types { };
    xkb_compat { };
    xkb_symbols { key <AC01> { [ a ] }; };
};";

/// An fd over `text` and its terminating NUL, as a compositor sends it, with the file
/// offset left at the end (as after another client read the same open file).
fn keymap_fd(text: &str) -> (std::os::fd::OwnedFd, u32) {
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};

    // Tests run in parallel: each call gets a file of its own.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "imgvwr-keymap-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)
        .expect("create the keymap file");
    std::fs::remove_file(&path).expect("unlink the keymap file");
    file.write_all(text.as_bytes()).expect("write the keymap");
    file.write_all(&[0]).expect("write the NUL");
    (file.into(), text.len() as u32 + 1)
}

#[test]
fn a_keymap_is_read_from_the_start_without_its_nul() {
    let (fd, size) = keymap_fd(KEYMAP);
    assert_eq!(read_keymap(fd, size).expect("read"), KEYMAP);
}

#[test]
fn a_keymap_shorter_than_its_size_is_an_error() {
    let (fd, size) = keymap_fd("xkb_keymap { };");
    assert!(read_keymap(fd, size + 10).is_err());
}

#[test]
fn a_keymap_from_the_compositor_compiles() {
    let (fd, size) = keymap_fd(KEYMAP);
    assert!(update_keymap(fd, size).is_ok());
}
