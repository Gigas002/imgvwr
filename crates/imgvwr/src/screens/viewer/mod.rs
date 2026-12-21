//! The viewer, imgvwr's one screen: wraps `imgvwr_core::session::Session` with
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

use std::path::{Path, PathBuf};
use std::time::Duration;

use imgvwr_core::async_loader::RequestOutcome;
use imgvwr_core::files::Files;
use imgvwr_core::keybinds::{Key, KeybindMap};
use imgvwr_core::navigator::Navigator;
#[cfg(test)]
pub use imgvwr_core::session::ImageHolder;
pub use imgvwr_core::session::{
    Command, KeyAction, Outcome as EventOutcome, Session, SessionConfig,
};
use imgvwr_render::{Color, FilterMethod};
use imgvwr_wayland::InputEvent;
use tracing::{info, warn};

use crate::ui::AsyncDecoder;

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

#[derive(Debug, Clone, Copy)]
struct PendingNav {
    target: usize,
    forward: bool,
    tried: usize,
    request_id: u64,
    quit_on_exhausted: bool,
}

fn step_index(idx: usize, forward: bool, len: usize) -> usize {
    if forward {
        (idx + 1) % len
    } else {
        idx.checked_sub(1).unwrap_or(len - 1)
    }
}

/// The viewer's screen state: a headless [`Session`] plus display options.
pub struct ViewerScreen {
    /// Display options (antialiasing, filter).
    pub options: Options,
    /// Headless session holding the navigator, image/animation, and viewport.
    pub session: Session,
    /// In-flight asynchronous navigation/delete target (never mutates
    /// `session.navigator.current` until the image actually loads).
    pending: Option<PendingNav>,
}

impl ViewerScreen {
    /// A viewer of the images `navigator` lists, showing the first that loads, from the
    /// cursor on; `None` when none does.
    pub fn open(options: Options, navigator: Navigator, now: Duration) -> Option<Self> {
        let session = Session::open(options.session_config(), navigator, now)?;
        Some(Self {
            options,
            session,
            pending: None,
        })
    }

    /// Build a viewer screen from a pre-loaded [`ImageHolder`].
    #[cfg(test)]
    pub fn from_loaded(options: Options, navigator: Navigator, image: ImageHolder) -> Self {
        let session = Session::from_loaded(options.session_config(), navigator, image);
        Self {
            options,
            session,
            pending: None,
        }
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

    /// Adjacent neighbor paths (`next`, `prev`) around the currently displayed
    /// image, deduplicated and excluding the current image itself.
    pub fn neighbor_paths(&self) -> Vec<PathBuf> {
        let paths = &self.session.navigator.paths;
        let len = paths.len();
        if len <= 1 {
            return Vec::new();
        }
        let cur = self.session.navigator.current;
        let next = step_index(cur, true, len);
        let prev = step_index(cur, false, len);
        let mut out = vec![paths[next].clone()];
        if prev != next {
            out.push(paths[prev].clone());
        }
        out
    }

    /// Schedule speculative prefetching for the current image's neighbors.
    pub fn prime_prefetch(&self, decoder: &mut dyn AsyncDecoder) {
        decoder.schedule_prefetch(&self.neighbor_paths());
    }

    /// Handles `event` synchronously in a window of `window` at `now`, deleting
    /// through `files`.
    pub fn event(
        &mut self,
        event: InputEvent,
        window: (u32, u32),
        now: Duration,
        files: &dyn Files,
    ) -> EventOutcome {
        let cmd = match event {
            InputEvent::Key { sym, repeat } => Command::Key {
                key: Key(sym),
                repeat,
            },
            InputEvent::Scroll { delta, cursor } => Command::Zoom { delta, cursor },
            InputEvent::PointerMotion { dx, dy } => Command::Pan { dx, dy },
            InputEvent::PointerButton { .. } => return EventOutcome::default(),
        };
        self.session.handle(cmd, window, now, files)
    }

    /// Handles `event` with off-thread decoding via `decoder`: navigation and
    /// post-delete loads never block the UI thread, while `Delete` always
    /// targets the image currently on screen.
    pub fn event_async(
        &mut self,
        event: InputEvent,
        window: (u32, u32),
        now: Duration,
        files: &dyn Files,
        decoder: &mut dyn AsyncDecoder,
    ) -> EventOutcome {
        if let InputEvent::Key { sym, repeat } = event {
            let Some(action) = self.session.classify_key(Key(sym), repeat) else {
                return EventOutcome::default();
            };
            match action {
                KeyAction::Prev => return self.begin_async_navigate(false, now, decoder),
                KeyAction::Next => return self.begin_async_navigate(true, now, decoder),
                KeyAction::DeleteFile => return self.begin_async_delete(now, files, decoder),
                KeyAction::Quit | KeyAction::RotateLeft | KeyAction::RotateRight => {}
            }
        }
        self.event(event, window, now, files)
    }

    /// Poll `decoder` for a completed background load and apply it (or advance
    /// past a broken file) without blocking.
    pub fn poll_async(&mut self, decoder: &mut dyn AsyncDecoder, now: Duration) -> EventOutcome {
        let Some(ready) = decoder.poll_ready() else {
            return EventOutcome::default();
        };
        let Some(pending) = self.pending else {
            return EventOutcome::default();
        };
        if ready.request_id != pending.request_id {
            return EventOutcome::default();
        }
        self.pending = None;

        match ready.outcome {
            Ok(media) => {
                self.session.navigator.current = pending.target;
                self.session.apply_media(media, now);
                info!(path = %ready.path.display(), "navigated to image");
                decoder.schedule_prefetch(&self.neighbor_paths());
                EventOutcome {
                    dirty: true,
                    navigated: true,
                    ..Default::default()
                }
            }
            Err(e) => {
                warn!(path = %ready.path.display(), error = %e, "failed to load image");
                let len = self.session.navigator.paths.len();
                let next_tried = pending.tried + 1;
                let next_target = step_index(pending.target, pending.forward, len);
                if next_tried > len
                    || (!pending.quit_on_exhausted && next_target == self.session.navigator.current)
                {
                    return EventOutcome {
                        quit: pending.quit_on_exhausted,
                        ..Default::default()
                    };
                }
                self.try_start_candidate(
                    next_target,
                    pending.forward,
                    next_tried,
                    pending.quit_on_exhausted,
                    now,
                    decoder,
                )
            }
        }
    }

    fn begin_async_navigate(
        &mut self,
        forward: bool,
        now: Duration,
        decoder: &mut dyn AsyncDecoder,
    ) -> EventOutcome {
        let len = self.session.navigator.paths.len();
        if len <= 1 {
            return EventOutcome::default();
        }
        let base = self
            .pending
            .map_or(self.session.navigator.current, |p| p.target);
        let target = step_index(base, forward, len);
        if target == self.session.navigator.current {
            // Wrapped back onto the currently shown image: cancel any pending
            // navigation so the user stays right here.
            self.pending = None;
            decoder.cancel_current();
            return EventOutcome::default();
        }
        self.try_start_candidate(target, forward, 1, false, now, decoder)
    }

    fn begin_async_delete(
        &mut self,
        now: Duration,
        files: &dyn Files,
        decoder: &mut dyn AsyncDecoder,
    ) -> EventOutcome {
        let path = self.session.current_path().to_path_buf();
        match files.remove(&path) {
            Ok(()) => {
                info!(path = %path.display(), "deleted file");
                self.pending = None;
                decoder.cancel_current();
                decoder.invalidate(&path);
                if self.session.navigator.remove_current().is_some() {
                    let target = self.session.navigator.current;
                    self.try_start_candidate(target, true, 1, true, now, decoder)
                } else {
                    EventOutcome {
                        quit: true,
                        ..Default::default()
                    }
                }
            }
            Err(e) => {
                warn!(path = %path.display(), error = %e, "failed to delete file");
                EventOutcome::default()
            }
        }
    }

    fn try_start_candidate(
        &mut self,
        target: usize,
        forward: bool,
        tried: usize,
        quit_on_exhausted: bool,
        now: Duration,
        decoder: &mut dyn AsyncDecoder,
    ) -> EventOutcome {
        let path = self.session.navigator.paths[target].clone();
        match decoder.request_current(path.clone()) {
            RequestOutcome::Ready(media) => {
                self.session.navigator.current = target;
                self.session.apply_media(media, now);
                self.pending = None;
                info!(path = %path.display(), "navigated to image (cached)");
                decoder.schedule_prefetch(&self.neighbor_paths());
                EventOutcome {
                    dirty: true,
                    navigated: true,
                    ..Default::default()
                }
            }
            RequestOutcome::Pending(request_id) => {
                self.pending = Some(PendingNav {
                    target,
                    forward,
                    tried,
                    request_id,
                    quit_on_exhausted,
                });
                EventOutcome::default()
            }
        }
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
