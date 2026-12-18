//! The viewer, imgvwr's one screen: wraps `libimgvwr::session::Session` with
//! display options (`antialiasing`, `filter`), translating Wayland input into
//! headless [`Command`]s; [`view_model`] builds the frame to draw and [`view`]
//! draws it.
//!
//! ```text
//! ┌─ cat.png — imgvwr ─────────────────────┐
//! │                                         │
//! │        ┌───────────────────┐            │  the image, fitted to the window
//! │        │                   │            │  until the user zooms or pans;
//! │        │      cat.png      │            │  ←/→ browse, [ ] rotate,
//! │        │                   │            │  wheel zooms at the pointer,
//! │        └───────────────────┘            │  drag pans, Delete deletes, q quits
//! │                                         │
//! └─────────────────────────────────────────┘
//! ```

use std::path::Path;
use std::time::Duration;

use imgvwr_render::{Color, FilterMethod};
use imgvwr_wayland::InputEvent;
use libimgvwr::files::Files;
use libimgvwr::keybinds::{Key, KeybindMap};
use libimgvwr::navigator::Navigator;
#[cfg(test)]
pub use libimgvwr::session::ImageHolder;
pub use libimgvwr::session::{Command, Outcome as EventOutcome, Session, SessionConfig};

pub mod view;
pub mod view_model;

#[cfg(test)]
mod tests;

/// What the viewer is set to, resolved from the flags and the config.
pub struct Options {
    /// The smallest scale zooming reaches.
    pub min_scale: f32,
    /// The largest scale zooming reaches.
    pub max_scale: f32,
    /// How much one wheel notch zooms.
    pub scale_step: f32,
    /// Whether the image is drawn with `filter`; else with the nearest pixel.
    pub antialiasing: bool,
    /// The filter for antialiased drawing.
    pub filter: FilterMethod,
    /// Window background color shown around and behind transparent images.
    pub background: Color,
    /// What the configured keys do.
    pub keybind_map: KeybindMap,
    /// The previous image.
    pub key_left: Key,
    /// The next image.
    pub key_right: Key,
}

impl Options {
    /// Extract the headless [`SessionConfig`].
    pub fn session_config(&self) -> SessionConfig {
        SessionConfig {
            min_scale: self.min_scale,
            max_scale: self.max_scale,
            scale_step: self.scale_step,
            keybind_map: self.keybind_map.clone(),
            key_left: self.key_left,
            key_right: self.key_right,
        }
    }
}

/// The viewer's screen state: a headless [`Session`] plus display options.
pub struct ViewerScreen {
    /// Display options (antialiasing, filter).
    pub options: Options,
    /// Headless session holding the navigator, image/animation, and viewport.
    pub session: Session,
}

impl ViewerScreen {
    /// A viewer of the images `navigator` lists, showing the first that loads, from the
    /// cursor on; `None` when none does.
    pub fn open(options: Options, navigator: Navigator, now: Duration) -> Option<Self> {
        let session = Session::open(options.session_config(), navigator, now)?;
        Some(Self { options, session })
    }

    /// Build a viewer screen from a pre-loaded [`ImageHolder`].
    #[cfg(test)]
    pub fn from_loaded(options: Options, navigator: Navigator, image: ImageHolder) -> Self {
        let session = Session::from_loaded(options.session_config(), navigator, image);
        Self { options, session }
    }

    /// The window's title: the file on screen.
    pub fn title(&self) -> String {
        make_title(self.session.current_path())
    }

    /// Steps an animation whose next frame is due at `now`; whether the frame changed.
    pub fn tick(&mut self, now: Duration) -> bool {
        self.session.tick(now)
    }

    /// Time until the next animation frame is due at `now`; `None` for a still image.
    pub fn next_frame_in(&self, now: Duration) -> Option<Duration> {
        self.session.next_frame_in(now)
    }

    /// Places the image for a window of `window` before drawing: fitted, unless the user
    /// zoomed or panned.
    pub fn fit(&mut self, window: (u32, u32)) {
        self.session.fit(window);
    }

    /// Handles `event` in a window of `window` at `now`, deleting through `files`.
    pub fn event(
        &mut self,
        event: InputEvent,
        window: (u32, u32),
        now: Duration,
        files: &dyn Files,
    ) -> EventOutcome {
        let cmd = match event {
            InputEvent::Key(sym) => Command::Key {
                key: Key(sym),
                repeat: false,
            },
            InputEvent::Scroll { delta, cursor } => Command::Zoom { delta, cursor },
            InputEvent::PointerMotion { dx, dy } => Command::Pan { dx, dy },
            InputEvent::PointerButton { .. } => return EventOutcome::default(),
        };
        self.session.handle(cmd, window, now, files)
    }
}

/// `"<file name> — imgvwr"`.
pub fn make_title(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("imgvwr");
    format!("{name} — imgvwr")
}
