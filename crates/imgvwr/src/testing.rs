//! Fakes at the loop's ports and fixtures for the tests: a window that plays a script and
//! records what it was asked, a renderer that records frames, files that record deletions
//! (or refuse them), the default options, and folders of PNGs.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io;
use std::os::fd::BorrowedFd;
use std::path::{Path, PathBuf};
use std::time::Duration;

use imgvwr_core::clock::ManualClock;
use imgvwr_core::files::Files;
use imgvwr_core::keybinds::{Key, KeybindMap};
use imgvwr_render::{Color, FilterMethod, View};
use imgvwr_wayland::InputEvent;
use imgvwr_wayland::keyboard::RepeatTracker;
use imgvwr_wayland::keys::keysym_from_str;

use crate::screens::viewer::Options;
#[cfg(feature = "png")]
use crate::screens::viewer::ViewerScreen;
use crate::screens::viewer::view_model::FrameVm;
use crate::ui::{Renderer, Window};
#[cfg(feature = "png")]
use imgvwr_core::navigator::Navigator;

/// A key by its name, as the window reports it (initial press).
pub fn key(name: &str) -> InputEvent {
    InputEvent::Key {
        sym: keysym_from_str(name).expect("a known key name"),
        repeat: false,
    }
}

/// An auto-repeated key press by its name.
pub fn key_repeat(name: &str) -> InputEvent {
    InputEvent::Key {
        sym: keysym_from_str(name).expect("a known key name"),
        repeat: true,
    }
}

/// The options of the default settings: scale 0.1 to 100, 0.08 a notch, no
/// antialiasing, `q`, `[`, `]`, `Delete`, and the arrows.
pub fn options() -> Options {
    let k = |name| Key(keysym_from_str(name).expect("a known key name"));
    Options {
        min_scale: 0.1,
        max_scale: 100.0,
        scale_step: 0.08,
        antialiasing: false,
        filter: FilterMethod::Lanczos3,
        background: Color::BLACK,
        keybind_map: KeybindMap::new(k("q"), k("bracketleft"), k("bracketright"), k("Delete")),
        key_left: k("Left"),
        key_right: k("Right"),
    }
}

/// A folder of 4 × 4 PNGs; names starting with `bad` hold a truncated file.
#[cfg(feature = "png")]
pub fn folder(names: &[&str]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("temp dir");
    let png = include_bytes!("../../imgvwr-core/tests/fixtures/4x4.png");
    for name in names {
        let bytes = if name.starts_with("bad") {
            &png[..20]
        } else {
            &png[..]
        };
        std::fs::write(dir.path().join(name), bytes).expect("write fixture");
    }
    dir
}

/// A viewer of `dir`, opened on `first`.
#[cfg(feature = "png")]
pub fn open(dir: &Path, first: &str) -> ViewerScreen {
    let navigator = Navigator::from_path(&dir.join(first)).expect("navigator");
    ViewerScreen::open(options(), navigator, Duration::ZERO).expect("an image loads")
}

/// The file name on screen.
#[cfg(feature = "png")]
pub fn name(screen: &ViewerScreen) -> String {
    screen
        .session
        .current_path()
        .file_name()
        .expect("a file name")
        .to_string_lossy()
        .into_owned()
}

/// Files that delete nothing: they record the paths, and fail with `fail` when set.
#[derive(Default)]
pub struct FakeFiles {
    /// The error every removal fails with.
    pub fail: Option<io::ErrorKind>,
    /// The paths removed.
    pub removed: RefCell<Vec<PathBuf>>,
}

impl Files for FakeFiles {
    fn remove(&self, path: &Path) -> io::Result<()> {
        self.removed.borrow_mut().push(path.to_path_buf());
        match self.fail {
            Some(kind) => Err(io::Error::new(kind, "refused by the fake files")),
            None => Ok(()),
        }
    }
}

/// What happens at one dispatch of a [`FakeWindow`].
pub enum Step {
    /// This input arrives.
    Input(Vec<InputEvent>),
    /// The compositor resizes the window and asks for a frame.
    Resize(u32, u32),
    /// The compositor is not ready for a frame until a later [`Step::FrameDone`].
    Busy,
    /// The compositor's frame callback.
    FrameDone,
    /// Nothing comes before the timeout: the clock moves on by it.
    Wait,
    /// Hold a repeating key down (emits the initial press and arms repeat).
    HoldKey(&'static str),
    /// Release the currently held key.
    ReleaseKey,
}

/// A window that plays a script, one step per dispatch, and records what it was asked.
/// When the script runs out, the compositor closes the window.
pub struct FakeWindow<'a> {
    steps: VecDeque<Step>,
    clock: &'a ManualClock,
    events: Vec<InputEvent>,
    repeat: RepeatTracker,
    redraw: bool,
    ready: bool,
    size: (u32, u32),
    closed: bool,
    /// Every timeout the loop dispatched with.
    pub timeouts: Vec<Option<Duration>>,
    /// Every title set.
    pub titles: Vec<String>,
    /// Every frame committed, by size.
    pub presented: Vec<(u32, u32)>,
}

impl<'a> FakeWindow<'a> {
    /// An 800 × 600 window that asks for a first frame and plays `steps`.
    pub fn new(steps: impl IntoIterator<Item = Step>, clock: &'a ManualClock) -> Self {
        let mut repeat = RepeatTracker::default();
        repeat.set_info(20, 400); // 50 ms interval, 400 ms delay
        Self {
            steps: steps.into_iter().collect(),
            clock,
            events: vec![],
            repeat,
            redraw: true,
            ready: true,
            size: (800, 600),
            closed: false,
            timeouts: vec![],
            titles: vec![],
            presented: vec![],
        }
    }
}

impl Window for FakeWindow<'_> {
    fn wait(&mut self, timeout: Option<Duration>, _extra_fds: &[BorrowedFd<'_>]) -> io::Result<()> {
        self.timeouts.push(timeout);
        match self.steps.pop_front() {
            Some(Step::Input(events)) => self.events.extend(events),
            Some(Step::Resize(w, h)) => {
                self.size = (w, h);
                self.redraw = true;
            }
            Some(Step::Busy) => self.ready = false,
            Some(Step::FrameDone) => self.ready = true,
            Some(Step::Wait) => self.clock.advance(timeout.unwrap_or_default()),
            Some(Step::HoldKey(name)) => {
                let sym = keysym_from_str(name).expect("a known key name");
                self.repeat.key_pressed(1, sym, true);
                self.events.push(InputEvent::Key { sym, repeat: false });
            }
            Some(Step::ReleaseKey) => self.repeat.key_released(1),
            None => self.closed = true,
        }
        Ok(())
    }

    fn take_events(&mut self) -> Vec<InputEvent> {
        std::mem::take(&mut self.events)
    }

    fn needs_redraw(&self) -> bool {
        self.redraw
    }

    fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.redraw)
    }

    fn ready_for_frame(&self) -> bool {
        self.ready
    }

    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn closed(&self) -> bool {
        self.closed
    }

    fn close(&mut self) {
        self.closed = true;
    }

    fn set_title(&mut self, title: &str) {
        self.titles.push(title.to_owned());
    }

    fn next_repeat_in(&mut self, now: Duration) -> Option<Duration> {
        self.repeat.next_repeat_in(now)
    }

    fn tick_repeat(&mut self, now: Duration) -> Option<InputEvent> {
        self.repeat
            .tick(now)
            .map(|sym| InputEvent::Key { sym, repeat: true })
    }

    fn present_with(
        &mut self,
        width: u32,
        height: u32,
        draw: &mut dyn FnMut(&mut [u8]),
    ) -> io::Result<()> {
        let mut buf = vec![0u8; width as usize * height as usize * 4];
        draw(&mut buf);
        self.presented.push((width, height));
        Ok(())
    }
}

/// What a [`FakeRenderer`] was asked to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    /// The image's size.
    pub image: (u32, u32),
    /// How it was placed.
    pub view: View,
    /// The filter.
    pub filter: FilterMethod,
    /// The window's size.
    pub size: (u32, u32),
}

/// A renderer that records each frame and commits a blank one.
#[derive(Default)]
pub struct FakeRenderer {
    /// Every frame, in order.
    pub frames: Vec<Drawn>,
}

impl Renderer for FakeRenderer {
    fn draw(&mut self, frame: &FrameVm<'_>, window: &mut dyn Window) -> io::Result<()> {
        self.frames.push(Drawn {
            image: (frame.image.width, frame.image.height),
            view: frame.view,
            filter: frame.filter,
            size: frame.size,
        });
        let (w, h) = frame.size;
        window.present_with(w, h, &mut |dst| dst.fill(0))
    }
}
