use std::path::PathBuf;

use imgvwr_core::loader::Bitmap;
use imgvwr_core::session::fit_scale;

use super::*;
use crate::testing::*;

fn image(w: u32, h: u32) -> Bitmap {
    Bitmap {
        width: w,
        height: h,
        pixels: vec![0; w as usize * h as usize * 4],
    }
}

#[test]
fn fit_uses_the_tighter_side() {
    assert_eq!(fit_scale(&image(400, 200), 0, (800, 800), 0.01, 100.0), 2.0);
    assert_eq!(fit_scale(&image(400, 200), 0, (200, 800), 0.01, 100.0), 0.5);
}

#[test]
fn fit_accounts_for_rotation() {
    // A 400×200 landscape image in a 200×400 portrait window: upright it
    // must shrink to half, turned on its side it fits exactly.
    let img = image(400, 200);
    assert_eq!(fit_scale(&img, 0, (200, 400), 0.01, 100.0), 0.5);
    assert_eq!(fit_scale(&img, 180, (200, 400), 0.01, 100.0), 0.5);
    assert_eq!(fit_scale(&img, 90, (200, 400), 0.01, 100.0), 1.0);
    assert_eq!(fit_scale(&img, 270, (200, 400), 0.01, 100.0), 1.0);
}

#[test]
fn fit_is_clamped_to_the_scale_limits() {
    assert_eq!(fit_scale(&image(10, 10), 0, (1000, 1000), 0.1, 5.0), 5.0);
    assert_eq!(fit_scale(&image(10_000, 10), 0, (100, 100), 0.1, 5.0), 0.1);
}

fn still(w: u32, h: u32) -> ViewerScreen {
    ViewerScreen::from_loaded(
        options(),
        Navigator {
            paths: vec![PathBuf::from("/pics/a.png")],
            current: 0,
        },
        ImageHolder::Static(image(w, h)),
    )
}

const WINDOW: (u32, u32) = (800, 600);

#[test]
fn zoom_and_pan_leave_the_fit_but_rotation_keeps_it() {
    let files = FakeFiles::default();
    let mut screen = still(400, 200);
    assert!(
        !screen
            .event(key("bracketleft"), WINDOW, Duration::ZERO, &files)
            .unfit
    );
    assert!(screen.session.fitted);
    let drag = InputEvent::PointerMotion { dx: 3.0, dy: 4.0 };
    let outcome = screen.event(drag, WINDOW, Duration::ZERO, &files);
    assert!(outcome.unfit && outcome.dirty);
    assert!(!screen.session.fitted);
    assert_eq!(screen.session.viewport.offset, (3.0, 4.0));
}

#[test]
fn fit_follows_the_window_until_the_user_zooms() {
    let files = FakeFiles::default();
    let mut screen = still(400, 200);
    screen.fit((800, 800));
    assert_eq!(screen.session.viewport.scale, 2.0);
    let wheel = InputEvent::Scroll {
        delta: 1.0,
        cursor: (400.0, 400.0),
    };
    assert!(
        screen
            .event(wheel, (800, 800), Duration::ZERO, &files)
            .unfit
    );
    let zoomed = screen.session.viewport.scale;
    assert!(zoomed > 2.0);
    screen.fit((200, 800));
    assert_eq!(screen.session.viewport.scale, zoomed);
}

#[test]
fn rotation_keys_turn_the_image() {
    let files = FakeFiles::default();
    let mut screen = still(4, 4);
    assert!(
        screen
            .event(key("bracketright"), WINDOW, Duration::ZERO, &files)
            .dirty
    );
    assert_eq!(screen.session.viewport.rotation, 90);
    screen.event(key("bracketleft"), WINDOW, Duration::ZERO, &files);
    screen.event(key("bracketleft"), WINDOW, Duration::ZERO, &files);
    assert_eq!(screen.session.viewport.rotation, 270);
}

#[test]
fn q_quits_and_other_keys_do_nothing() {
    let files = FakeFiles::default();
    let mut screen = still(4, 4);
    assert_eq!(
        screen.event(key("x"), WINDOW, Duration::ZERO, &files),
        EventOutcome::default()
    );
    assert!(screen.event(key("q"), WINDOW, Duration::ZERO, &files).quit);
}

#[test]
fn a_button_alone_does_nothing() {
    let files = FakeFiles::default();
    let mut screen = still(4, 4);
    let press = InputEvent::PointerButton { pressed: true };
    assert_eq!(
        screen.event(press, WINDOW, Duration::ZERO, &files),
        EventOutcome::default()
    );
}

#[test]
fn a_refused_delete_keeps_the_image() {
    let files = FakeFiles {
        fail: Some(std::io::ErrorKind::PermissionDenied),
        ..FakeFiles::default()
    };
    let mut screen = still(4, 4);
    let outcome = screen.event(key("Delete"), WINDOW, Duration::ZERO, &files);
    assert_eq!(outcome, EventOutcome::default());
    assert_eq!(*files.removed.borrow(), [PathBuf::from("/pics/a.png")]);
    assert_eq!(screen.session.navigator.paths.len(), 1);
}

fn animation(delays_ms: &[u64]) -> ViewerScreen {
    let frames = delays_ms
        .iter()
        .enumerate()
        .map(|(i, &ms)| (image(i as u32 + 1, 1), Duration::from_millis(ms)))
        .collect::<Vec<_>>();
    let next_at = frames[0].1;
    ViewerScreen::from_loaded(
        options(),
        Navigator {
            paths: vec![PathBuf::from("/pics/a.png")],
            current: 0,
        },
        ImageHolder::Animated {
            frames,
            current: 0,
            next_at,
        },
    )
}

#[test]
fn an_animation_steps_when_its_frame_is_due() {
    let ms = Duration::from_millis;
    let mut screen = animation(&[100, 50, 70]);
    assert_eq!(screen.next_frame_in(ms(30)), Some(ms(70)));
    assert!(!screen.tick(ms(99)));
    assert!(screen.tick(ms(100)));
    assert_eq!(screen.session.current_bitmap().width, 2);
    // Frame 1 shows 50 ms from when it was due, not from when it was drawn.
    assert_eq!(screen.next_frame_in(ms(110)), Some(ms(40)));
    assert!(screen.tick(ms(150)));
    assert!(screen.tick(ms(220)));
    assert_eq!(screen.session.current_bitmap().width, 1);
}

#[test]
fn an_animation_resyncs_after_a_stall() {
    let ms = Duration::from_millis;
    let mut screen = animation(&[100, 50]);
    assert!(screen.tick(ms(1000)));
    // One frame, not ten; the next is due a full delay after the stall.
    assert_eq!(screen.session.current_bitmap().width, 2);
    assert_eq!(screen.next_frame_in(ms(1000)), Some(ms(50)));
}

#[test]
fn a_still_image_has_no_next_frame() {
    let mut screen = still(4, 4);
    assert_eq!(screen.next_frame_in(Duration::ZERO), None);
    assert!(!screen.tick(Duration::from_secs(9)));
}

#[cfg(feature = "png")]
mod navigation {
    use super::*;

    fn press(screen: &mut ViewerScreen, name: &str, files: &FakeFiles) -> EventOutcome {
        screen.event(key(name), WINDOW, Duration::ZERO, files)
    }

    #[test]
    fn navigation_skips_images_that_fail_to_load() {
        let files = FakeFiles::default();
        let dir = folder(&["a.png", "bad_b.png", "c.png"]);
        let mut screen = open(dir.path(), "a.png");
        assert!(press(&mut screen, "Right", &files).navigated);
        assert_eq!(name(&screen), "c.png");
        assert!(press(&mut screen, "Left", &files).navigated);
        assert_eq!(name(&screen), "a.png");
    }

    #[test]
    fn navigating_resets_the_view_and_the_fit() {
        let files = FakeFiles::default();
        let dir = folder(&["a.png", "b.png"]);
        let mut screen = open(dir.path(), "a.png");
        press(&mut screen, "bracketright", &files);
        screen.event(
            InputEvent::PointerMotion { dx: 5.0, dy: 0.0 },
            WINDOW,
            Duration::ZERO,
            &files,
        );
        assert!(press(&mut screen, "Right", &files).navigated);
        assert!(screen.session.fitted);
        assert_eq!(screen.session.viewport.rotation, 0);
        assert_eq!(screen.session.viewport.offset, (0.0, 0.0));
    }

    #[test]
    fn the_cursor_stays_on_screen_when_nothing_else_loads() {
        let files = FakeFiles::default();
        let dir = folder(&["a.png", "bad_b.png", "bad_c.png"]);
        let mut screen = open(dir.path(), "a.png");
        assert!(!press(&mut screen, "Right", &files).dirty);
        assert_eq!(name(&screen), "a.png");
    }

    #[test]
    fn delete_removes_the_image_on_screen() {
        let files = FakeFiles::default();
        let dir = folder(&["a.png", "bad_b.png", "c.png"]);
        let mut screen = open(dir.path(), "a.png");
        // Right skips the broken b.png; a.png must not be what Delete hits.
        press(&mut screen, "Right", &files);
        let outcome = press(&mut screen, "Delete", &files);
        assert_eq!(*files.removed.borrow(), [dir.path().join("c.png")]);
        // The next loadable image after c.png wraps around to a.png.
        assert!(outcome.navigated);
        assert_eq!(name(&screen), "a.png");
        assert_eq!(screen.session.navigator.paths.len(), 2);
    }

    #[test]
    fn deleting_the_last_loadable_image_quits() {
        let files = FakeFiles::default();
        let dir = folder(&["a.png", "bad_b.png"]);
        let mut screen = open(dir.path(), "a.png");
        assert!(press(&mut screen, "Delete", &files).quit);
        assert_eq!(*files.removed.borrow(), [dir.path().join("a.png")]);
    }

    #[test]
    fn startup_skips_a_broken_first_image() {
        let dir = folder(&["bad_a.png", "b.png"]);
        assert_eq!(name(&open(dir.path(), "bad_a.png")), "b.png");
    }

    #[test]
    fn nothing_opens_when_no_image_loads() {
        let dir = folder(&["bad_a.png", "bad_b.png"]);
        let navigator = Navigator::from_path(&dir.path().join("bad_a.png")).unwrap();
        assert!(ViewerScreen::open(options(), navigator, Duration::ZERO).is_none());
    }
}

#[test]
fn title_names_the_file() {
    assert_eq!(make_title(Path::new("/pics/cat.png")), "cat.png — imgvwr");
}
