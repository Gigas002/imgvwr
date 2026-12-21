use std::path::PathBuf;
use std::time::Duration;

use imgvwr_core::clock::ManualClock;
use imgvwr_core::loader::Bitmap;
use imgvwr_core::navigator::Navigator;
use imgvwr_wayland::InputEvent;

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
            decoder: None,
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

#[derive(Default)]
struct FakeDecoder {
    next_id: u64,
    /// Immediate cache hits by path.
    cached: std::collections::HashMap<PathBuf, imgvwr_core::loader::Media>,
    /// Queue of outcomes to deliver on subsequent `poll_ready` calls.
    deliveries: std::collections::VecDeque<ReadyLoad>,
    /// Paths requested via `request_current`.
    requested: Vec<PathBuf>,
    /// Neighbor prefetch sets requested.
    prefetches: Vec<Vec<PathBuf>>,
    /// Paths invalidated (on delete).
    invalidated: Vec<PathBuf>,
    /// Number of cancellations.
    cancellations: usize,
}

impl FakeDecoder {
    fn deliver_ok(&mut self, request_id: u64, path: PathBuf, width: u32) {
        self.deliveries.push_back(ReadyLoad {
            request_id,
            path,
            outcome: Ok(imgvwr_core::loader::Media::Static(bitmap(width))),
        });
    }

    fn deliver_err(&mut self, request_id: u64, path: PathBuf) {
        self.deliveries.push_back(ReadyLoad {
            request_id,
            path,
            outcome: Err(imgvwr_core::loader::LoadError::UnsupportedFormat),
        });
    }
}

impl AsyncDecoder for FakeDecoder {
    fn wake_fd(&self) -> Option<BorrowedFd<'_>> {
        None
    }

    fn clear_wake(&self) {}

    fn request_current(&mut self, path: PathBuf) -> RequestOutcome {
        self.requested.push(path.clone());
        if let Some(media) = self.cached.remove(&path) {
            return RequestOutcome::Ready(media);
        }
        self.next_id += 1;
        RequestOutcome::Pending(self.next_id)
    }

    fn cancel_current(&mut self) {
        self.cancellations += 1;
    }

    fn schedule_prefetch(&mut self, neighbors: &[PathBuf]) {
        self.prefetches.push(neighbors.to_vec());
    }

    fn invalidate(&mut self, path: &Path) {
        self.invalidated.push(path.to_path_buf());
    }

    fn poll_ready(&mut self) -> Option<ReadyLoad> {
        self.deliveries.pop_front()
    }
}

#[test]
fn async_navigation_skips_broken_files_and_keeps_delete_target_safe() {
    let clock = ManualClock::new();
    let files = FakeFiles::default();
    let paths = vec![
        PathBuf::from("/pics/a.png"),
        PathBuf::from("/pics/bad.png"),
        PathBuf::from("/pics/c.png"),
    ];
    let mut s = ViewerScreen::from_loaded(
        options(),
        Navigator {
            paths: paths.clone(),
            current: 0,
        },
        ImageHolder::Static(bitmap(1)),
    );
    let mut dec = FakeDecoder::default();

    // Pressing Right requests bad.png asynchronously; a.png stays on screen!
    let o = s.event_async(key("Right"), (800, 600), clock.now(), &files, &mut dec);
    assert!(!o.navigated);
    assert_eq!(s.session.current_path(), Path::new("/pics/a.png"));
    assert_eq!(dec.requested, [paths[1].clone()]);

    // Worker reports bad.png failed -> screen automatically requests c.png!
    dec.deliver_err(1, paths[1].clone());
    let o = s.poll_async(&mut dec, clock.now());
    assert!(!o.navigated);
    assert_eq!(s.session.current_path(), Path::new("/pics/a.png"));
    assert_eq!(dec.requested, [paths[1].clone(), paths[2].clone()]);

    // Worker finishes c.png -> screen switches to c.png and schedules prefetch!
    dec.deliver_ok(2, paths[2].clone(), 3);
    let o = s.poll_async(&mut dec, clock.now());
    assert!(o.navigated && o.dirty);
    assert_eq!(s.session.current_path(), Path::new("/pics/c.png"));
    assert_eq!(s.session.current_bitmap().width, 3);
    assert_eq!(
        dec.prefetches.last().unwrap(),
        &[paths[0].clone(), paths[1].clone()]
    );
}

#[test]
fn async_cache_hit_switches_immediately_without_pending_decode() {
    let clock = ManualClock::new();
    let files = FakeFiles::default();
    let paths = vec![PathBuf::from("/pics/a.png"), PathBuf::from("/pics/b.png")];
    let mut s = ViewerScreen::from_loaded(
        options(),
        Navigator {
            paths: paths.clone(),
            current: 0,
        },
        ImageHolder::Static(bitmap(1)),
    );
    let mut dec = FakeDecoder::default();
    dec.cached.insert(
        paths[1].clone(),
        imgvwr_core::loader::Media::Static(bitmap(9)),
    );

    let o = s.event_async(key("Right"), (800, 600), clock.now(), &files, &mut dec);
    assert!(o.navigated && o.dirty);
    assert_eq!(s.session.current_path(), Path::new("/pics/b.png"));
    assert_eq!(s.session.current_bitmap().width, 9);
}

#[test]
fn async_delete_while_loading_deletes_displayed_image_and_invalidates_cache() {
    let clock = ManualClock::new();
    let files = FakeFiles::default();
    let paths = vec![PathBuf::from("/pics/a.png"), PathBuf::from("/pics/b.png")];
    let mut s = ViewerScreen::from_loaded(
        options(),
        Navigator {
            paths: paths.clone(),
            current: 0,
        },
        ImageHolder::Static(bitmap(1)),
    );
    let mut dec = FakeDecoder::default();

    // Start loading b.png, then press Delete before b.png finishes.
    s.event_async(key("Right"), (800, 600), clock.now(), &files, &mut dec);
    s.event_async(key("Delete"), (800, 600), clock.now(), &files, &mut dec);

    // Must have deleted a.png (the image on screen), NOT b.png!
    assert_eq!(*files.removed.borrow(), [paths[0].clone()]);
    assert_eq!(dec.invalidated, [paths[0].clone()]);
    assert!(dec.cancellations >= 1);

    // Delivering the post-delete load of b.png switches to b.png.
    dec.deliver_ok(2, paths[1].clone(), 5);
    let o = s.poll_async(&mut dec, clock.now());
    assert!(o.navigated && !o.quit);
    assert_eq!(s.session.current_path(), Path::new("/pics/b.png"));
}

#[cfg(feature = "png")]
#[test]
fn eventfd_decoder_wakes_poll_fds_on_completion() {
    let dir = folder(&["a.png"]);
    let mut dec = EventFdDecoder::new(false).expect("eventfd decoder");
    let RequestOutcome::Pending(id) = dec.request_current(dir.path().join("a.png")) else {
        panic!("expected pending");
    };
    let wake = dec.wake_fd().expect("wake fd");
    let ready = poll_fds(&[wake], Some(Duration::from_secs(5))).unwrap();
    assert_eq!(ready, vec![true]);
    dec.clear_wake();
    let loaded = dec.poll_ready().expect("decoded image ready");
    assert_eq!(loaded.request_id, id);
    assert!(loaded.outcome.is_ok());
}

#[test]
fn holding_rotation_key_repeats_through_event_loop_until_released() {
    let clock = ManualClock::new();
    let ms = Duration::from_millis;
    let mut s = screen(ImageHolder::Static(bitmap(4)));
    // Initial frame -> hold `]` (90°) -> wait delay 400 ms (180°) -> wait 50 ms (270°) -> release.
    let (window, frames, _) = play(
        &mut s,
        vec![
            Step::Input(vec![]),
            Step::HoldKey("bracketright"),
            Step::Wait,
            Step::Wait,
            Step::ReleaseKey,
        ],
        &clock,
    );
    let rotations: Vec<u16> = frames.iter().map(|f| f.view.rotation).collect();
    assert_eq!(rotations, [0, 90, 180, 270]);
    assert_eq!(
        window.timeouts,
        [
            Some(Duration::ZERO),
            None,
            Some(ms(400)),
            Some(ms(50)),
            Some(ms(50)),
            None,
        ]
    );
}

#[test]
fn repeated_delete_and_quit_keys_are_ignored() {
    let clock = ManualClock::new();
    let mut s = screen(ImageHolder::Static(bitmap(4)));
    let (_, _, files) = play(
        &mut s,
        vec![Step::Input(vec![key_repeat("Delete"), key_repeat("q")])],
        &clock,
    );
    assert!(files.removed.borrow().is_empty());
}
