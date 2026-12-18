use std::path::PathBuf;
use std::time::Duration;

use imgvwr_wayland::InputEvent;
use libimgvwr::clock::ManualClock;
use libimgvwr::loader::Bitmap;
use libimgvwr::navigator::Navigator;

use super::*;
use crate::screens::viewer::ImageHolder;
use crate::testing::*;

fn bitmap(width: u32) -> Bitmap {
    Bitmap {
        width,
        height: 1,
        pixels: vec![0; width as usize * 4],
    }
}

fn screen(image: ImageHolder) -> ViewerScreen {
    ViewerScreen::from_loaded(
        options(),
        Navigator {
            paths: vec![PathBuf::from("/pics/cat.png")],
            current: 0,
        },
        image,
    )
}

/// Runs `screen` on a fake window playing `steps`; the window, the frames drawn.
fn play<'c>(
    screen: &mut ViewerScreen,
    steps: Vec<Step>,
    clock: &'c ManualClock,
) -> (FakeWindow<'c>, Vec<Drawn>, FakeFiles) {
    let mut window = FakeWindow::new(steps, clock);
    let mut renderer = FakeRenderer::default();
    let files = FakeFiles::default();
    run(
        screen,
        Ports {
            window: &mut window,
            renderer: &mut renderer,
            clock,
            files: &files,
        },
    )
    .unwrap();
    (window, renderer.frames, files)
}

#[test]
fn the_first_frame_is_fitted_and_titled() {
    let clock = ManualClock::new();
    let mut s = screen(ImageHolder::Static(bitmap(400)));
    let (window, frames, _) = play(&mut s, vec![], &clock);
    assert_eq!(window.titles, ["cat.png — imgvwr"]);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].size, (800, 600));
    assert_eq!(frames[0].view.scale, 2.0);
    assert_eq!(window.presented, [(800, 600)]);
}

#[test]
fn a_still_image_sleeps_until_something_happens() {
    let clock = ManualClock::new();
    let mut s = screen(ImageHolder::Static(bitmap(4)));
    let (window, frames, _) = play(&mut s, vec![Step::Input(vec![])], &clock);
    // The first dispatch draws right away; then it waits with no timeout.
    assert_eq!(window.timeouts, [Some(Duration::ZERO), None]);
    assert_eq!(frames.len(), 1);
}

#[test]
fn a_resize_refits_and_redraws() {
    let clock = ManualClock::new();
    let mut s = screen(ImageHolder::Static(bitmap(400)));
    let (_, frames, _) = play(
        &mut s,
        vec![Step::Input(vec![]), Step::Resize(200, 100)],
        &clock,
    );
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[1].size, (200, 100));
    assert_eq!(frames[1].view.scale, 0.5);
}

#[test]
fn a_change_waits_for_the_compositor() {
    let clock = ManualClock::new();
    let mut s = screen(ImageHolder::Static(bitmap(4)));
    let rotate = || Step::Input(vec![key("bracketright")]);
    let (window, frames, _) = play(
        &mut s,
        vec![Step::Input(vec![]), Step::Busy, rotate(), Step::FrameDone],
        &clock,
    );
    // The rotation is owed while the compositor is busy: the loop sleeps
    // (no timeout) until its frame callback, and draws it then, once.
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[1].view.rotation, 90);
    assert_eq!(
        window.timeouts,
        [Some(Duration::ZERO), None, None, None, None]
    );
}

#[test]
fn an_animation_sleeps_until_its_next_frame() {
    let clock = ManualClock::new();
    let ms = Duration::from_millis;
    let mut s = screen(ImageHolder::Animated {
        frames: vec![(bitmap(1), ms(100)), (bitmap(2), ms(40))],
        current: 0,
        next_at: ms(100),
    });
    let (window, frames, _) = play(
        &mut s,
        vec![Step::Input(vec![]), Step::Wait, Step::Wait],
        &clock,
    );
    assert_eq!(
        window.timeouts,
        [
            Some(Duration::ZERO),
            Some(ms(100)),
            Some(ms(40)),
            Some(ms(100))
        ]
    );
    let widths: Vec<u32> = frames.iter().map(|f| f.image.0).collect();
    assert_eq!(widths, [1, 2, 1]);
}

#[test]
fn q_closes_the_window() {
    let clock = ManualClock::new();
    let mut s = screen(ImageHolder::Static(bitmap(4)));
    let (window, _, _) = play(
        &mut s,
        vec![Step::Input(vec![key("q")]), Step::Input(vec![])],
        &clock,
    );
    // It stopped after the q, not when the script ran out.
    assert_eq!(window.timeouts.len(), 1);
}

#[test]
fn a_drag_pans_the_frame() {
    let clock = ManualClock::new();
    let mut s = screen(ImageHolder::Static(bitmap(4)));
    let drag = InputEvent::PointerMotion { dx: 7.0, dy: -2.0 };
    let (_, frames, _) = play(
        &mut s,
        vec![Step::Input(vec![]), Step::Input(vec![drag])],
        &clock,
    );
    assert_eq!(frames.last().unwrap().view.offset, (7.0, -2.0));
}

#[cfg(feature = "png")]
#[test]
fn navigating_retitles_the_window() {
    let clock = ManualClock::new();
    let dir = folder(&["a.png", "b.png"]);
    let mut s = open(dir.path(), "a.png");
    let (window, frames, _) = play(&mut s, vec![Step::Input(vec![key("Right")])], &clock);
    assert_eq!(window.titles, ["a.png — imgvwr", "b.png — imgvwr"]);
    assert_eq!(frames.len(), 1);
}

#[cfg(feature = "png")]
#[test]
fn delete_goes_through_the_files_port() {
    let clock = ManualClock::new();
    let dir = folder(&["a.png", "b.png"]);
    let mut s = open(dir.path(), "a.png");
    let (_, _, files) = play(&mut s, vec![Step::Input(vec![key("Delete")])], &clock);
    assert_eq!(*files.removed.borrow(), [dir.path().join("a.png")]);
    assert!(dir.path().join("a.png").exists());
}

#[test]
fn poll_fds_reports_signalled_and_idle_eventfds() {
    use rustix::event::{EventfdFlags, eventfd};
    use std::os::fd::AsFd;

    let idle = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK).expect("eventfd");
    let ready = eventfd(1, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK).expect("eventfd");

    let status = poll_fds(&[idle.as_fd(), ready.as_fd()], Some(Duration::ZERO)).unwrap();
    assert_eq!(status, vec![false, true]);

    let status_idle = poll_fds(&[idle.as_fd()], Some(Duration::ZERO)).unwrap();
    assert_eq!(status_idle, vec![false]);
}
