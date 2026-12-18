//! Headless viewer session: owns the displayed image/animation, directory
//! navigation (including skipping unreadable files), viewport placement,
//! file deletion, and action dispatch.
//!
//! Frontends translate platform input into [`Command`]s, hand them to
//! [`Session::handle`], and draw [`Session::current_bitmap`] at
//! [`Session::viewport`].

#[cfg(test)]
mod tests;

use std::path::Path;
use std::time::Duration;

use tracing::{debug, info, warn};

use crate::files::Files;
use crate::keybinds::{Action, Key, KeybindMap};
use crate::loader::{self, Bitmap, Media};
use crate::navigator::Navigator;
use crate::viewport::ViewportState;

/// Configuration for a viewer [`Session`], resolved by the frontend.
#[derive(Debug, Clone)]
pub struct SessionConfig {
    /// Smallest scale zooming reaches.
    pub min_scale: f32,
    /// Largest scale zooming reaches.
    pub max_scale: f32,
    /// Fraction zoomed per wheel notch.
    pub scale_step: f32,
    /// Key-to-action map.
    pub keybind_map: KeybindMap,
    /// Key for navigating to the previous image.
    pub key_left: Key,
    /// Key for navigating to the next image.
    pub key_right: Key,
}

/// Platform-independent viewer input command.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    /// A key event (`repeat` is `true` for auto-repeated presses).
    Key {
        /// Key code.
        key: Key,
        /// Whether this press is an auto-repeat.
        repeat: bool,
    },
    /// Zoom around `cursor` (in window pixels) by `delta` wheel notches.
    Zoom {
        /// Notches; positive zooms in.
        delta: f32,
        /// Anchor point in window coordinates.
        cursor: (f32, f32),
    },
    /// Pan the image by `(dx, dy)` window pixels.
    Pan {
        /// Horizontal shift.
        dx: f32,
        /// Vertical shift.
        dy: f32,
    },
}

/// Either a still image or an animation's frames with its playback clock.
pub enum ImageHolder {
    /// A still image.
    Static(Bitmap),
    /// An animation, on frame `current`, which shows until `next_at`.
    Animated {
        /// Each frame with how long it shows.
        frames: Vec<(Bitmap, Duration)>,
        /// The frame on screen.
        current: usize,
        /// When the next frame is due, on the session's clock.
        next_at: Duration,
    },
}

impl ImageHolder {
    /// Build an [`ImageHolder`] from decoded [`Media`], starting playback at `now`.
    pub fn from_media(media: Media, now: Duration) -> Self {
        match media {
            Media::Static(img) => Self::Static(img),
            Media::Animated(frames) if frames.len() > 1 => {
                let next_at = now + frames[0].1;
                Self::Animated {
                    frames,
                    current: 0,
                    next_at,
                }
            }
            Media::Animated(frames) => {
                let img = frames.into_iter().next().map(|(img, _)| img);
                Self::Static(img.unwrap_or_else(placeholder))
            }
        }
    }

    /// The frame currently on screen.
    pub fn current(&self) -> &Bitmap {
        match self {
            Self::Static(img) => img,
            Self::Animated {
                frames, current, ..
            } => &frames[*current].0,
        }
    }

    /// Step the animation one frame if its time has come; returns whether the
    /// frame changed.
    pub fn tick(&mut self, now: Duration) -> bool {
        if let Self::Animated {
            frames,
            current,
            next_at,
        } = self
            && now >= *next_at
        {
            *current = (*current + 1) % frames.len();
            let delay = frames[*current].1;
            // Keep the animation's own clock; only resync after a stall.
            *next_at += delay;
            if *next_at <= now {
                *next_at = now + delay;
            }
            return true;
        }
        false
    }

    /// Time until the next frame is due at `now`; `None` for a still image.
    pub fn next_frame_in(&self, now: Duration) -> Option<Duration> {
        match self {
            Self::Static(_) => None,
            Self::Animated { next_at, .. } => Some(next_at.saturating_sub(now)),
        }
    }
}

/// What a [`Command`] did to the session.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// The frame must be drawn again.
    pub dirty: bool,
    /// The user quit, or no loadable image remains.
    pub quit: bool,
    /// Another image is now on screen.
    pub navigated: bool,
    /// The user zoomed or panned, leaving auto-fit mode.
    pub unfit: bool,
}

/// A 1×1 transparent placeholder pixel.
pub fn placeholder() -> Bitmap {
    Bitmap {
        width: 1,
        height: 1,
        pixels: vec![0; 4],
    }
}

/// Scale at which `img`, rotated by `rotation`, fits inside `window`.
pub fn fit_scale(
    img: &Bitmap,
    rotation: u16,
    window: (u32, u32),
    min_scale: f32,
    max_scale: f32,
) -> f32 {
    let (w, h) = match rotation {
        90 | 270 => (img.height, img.width),
        _ => (img.width, img.height),
    };
    let sw = window.0 as f32 / w.max(1) as f32;
    let sh = window.1 as f32 / h.max(1) as f32;
    sw.min(sh).clamp(min_scale, max_scale)
}

/// Headless viewer session state.
pub struct Session {
    /// Resolved session configuration.
    pub config: SessionConfig,
    /// Images being browsed and cursor position.
    pub navigator: Navigator,
    /// Image or animation currently shown.
    pub image: ImageHolder,
    /// Current scale, offset, and rotation.
    pub viewport: ViewportState,
    /// Whether the image follows the window's size until the user zooms or pans.
    pub fitted: bool,
}

impl Session {
    /// Open a session over `navigator`, loading the first loadable image from
    /// the cursor onward. Returns `None` when nothing in `navigator` can load.
    pub fn open(config: SessionConfig, navigator: Navigator, now: Duration) -> Option<Self> {
        let mut session = Self {
            config,
            navigator,
            image: ImageHolder::Static(placeholder()),
            viewport: ViewportState::default(),
            fitted: true,
        };
        session.show_loadable(true, true, now).then_some(session)
    }

    /// Construct a session directly with a pre-loaded [`ImageHolder`].
    pub fn from_loaded(config: SessionConfig, navigator: Navigator, image: ImageHolder) -> Self {
        Self {
            config,
            navigator,
            image,
            viewport: ViewportState::default(),
            fitted: true,
        }
    }

    /// Path of the currently displayed image.
    pub fn current_path(&self) -> &Path {
        self.navigator.current()
    }

    /// Bitmap of the currently displayed frame.
    pub fn current_bitmap(&self) -> &Bitmap {
        self.image.current()
    }

    /// Step an animation whose next frame is due at `now`.
    pub fn tick(&mut self, now: Duration) -> bool {
        self.image.tick(now)
    }

    /// Time until the next animation frame is due at `now`; `None` for stills.
    pub fn next_frame_in(&self, now: Duration) -> Option<Duration> {
        self.image.next_frame_in(now)
    }

    /// Update viewport placement for `window` if auto-fit is active.
    pub fn fit(&mut self, window: (u32, u32)) {
        if self.fitted {
            self.viewport.scale = fit_scale(
                self.image.current(),
                self.viewport.rotation,
                window,
                self.config.min_scale,
                self.config.max_scale,
            );
            self.viewport.offset = (0.0, 0.0);
        }
    }

    /// Replace the displayed image with already-decoded `media` (used by
    /// asynchronous loaders), resetting the viewport to fitted mode.
    pub fn apply_media(&mut self, media: Media, now: Duration) {
        self.image = ImageHolder::from_media(media, now);
        self.viewport.reset();
        self.fitted = true;
    }

    /// Handle one platform-independent [`Command`].
    pub fn handle(
        &mut self,
        cmd: Command,
        window: (u32, u32),
        now: Duration,
        files: &dyn Files,
    ) -> Outcome {
        let outcome = match cmd {
            Command::Key { key, repeat } => self.on_key(key, repeat, now, files),
            Command::Zoom { delta, cursor } => {
                self.viewport.zoom_by_at(
                    delta * self.config.scale_step,
                    self.config.min_scale,
                    self.config.max_scale,
                    cursor,
                    window,
                );
                Outcome {
                    dirty: true,
                    unfit: true,
                    ..Default::default()
                }
            }
            Command::Pan { dx, dy } => {
                self.viewport.pan(dx, dy);
                Outcome {
                    dirty: true,
                    unfit: true,
                    ..Default::default()
                }
            }
        };
        if outcome.navigated {
            self.fitted = true;
        } else if outcome.unfit {
            self.fitted = false;
        }
        outcome
    }

    /// Classify a key press without executing navigation or deletion, so an
    /// asynchronous frontend can intercept navigation/delete while sharing all
    /// keybinding and repeat-safety rules.
    pub fn classify_key(&self, key: Key, repeat: bool) -> Option<KeyAction> {
        if key == self.config.key_left {
            return Some(KeyAction::Prev);
        }
        if key == self.config.key_right {
            return Some(KeyAction::Next);
        }
        let action = self.config.keybind_map.lookup(key)?;
        match action {
            // Destructive and exit actions never fire on key repeat.
            Action::Quit if !repeat => Some(KeyAction::Quit),
            Action::DeleteFile if !repeat => Some(KeyAction::DeleteFile),
            Action::RotateLeft => Some(KeyAction::RotateLeft),
            Action::RotateRight => Some(KeyAction::RotateRight),
            Action::Quit | Action::DeleteFile => None,
        }
    }

    fn on_key(&mut self, key: Key, repeat: bool, now: Duration, files: &dyn Files) -> Outcome {
        let Some(action) = self.classify_key(key, repeat) else {
            return Outcome::default();
        };
        match action {
            KeyAction::Prev => self.on_navigate(false, now),
            KeyAction::Next => self.on_navigate(true, now),
            KeyAction::Quit => Outcome {
                quit: true,
                ..Default::default()
            },
            KeyAction::RotateLeft => {
                self.viewport.rotate_left();
                debug!(rotation = self.viewport.rotation, "rotated left");
                Outcome {
                    dirty: true,
                    ..Default::default()
                }
            }
            KeyAction::RotateRight => {
                self.viewport.rotate_right();
                debug!(rotation = self.viewport.rotation, "rotated right");
                Outcome {
                    dirty: true,
                    ..Default::default()
                }
            }
            KeyAction::DeleteFile => self.on_delete_file(now, files),
        }
    }

    fn on_navigate(&mut self, forward: bool, now: Duration) -> Outcome {
        let success = self.show_loadable(forward, false, now);
        Outcome {
            dirty: success,
            navigated: success,
            ..Default::default()
        }
    }

    fn on_delete_file(&mut self, now: Duration, files: &dyn Files) -> Outcome {
        let path = self.navigator.current().to_path_buf();
        match files.remove(&path) {
            Ok(()) => {
                info!(path = %path.display(), "deleted file");
                if self.navigator.remove_current().is_some() && self.show_loadable(true, true, now)
                {
                    Outcome {
                        dirty: true,
                        navigated: true,
                        ..Default::default()
                    }
                } else {
                    Outcome {
                        quit: true,
                        ..Default::default()
                    }
                }
            }
            Err(e) => {
                warn!(path = %path.display(), error = %e, "failed to delete file");
                Outcome::default()
            }
        }
    }

    fn navigate_to(&mut self, path: &Path, now: Duration) -> bool {
        match loader::load_media(path) {
            Ok(media) => {
                self.apply_media(media, now);
                info!(path = %path.display(), "navigated to image");
                true
            }
            Err(e) => {
                warn!(path = %path.display(), error = %e, "failed to load image");
                false
            }
        }
    }

    /// Show the first entry that loads, walking `forward` or back from the
    /// cursor. If nothing loads, restore the cursor so it always names the
    /// image on screen.
    fn show_loadable(&mut self, forward: bool, try_current: bool, now: Duration) -> bool {
        let start = self.navigator.current;
        for attempt in 0..self.navigator.paths.len() {
            if attempt > 0 || !try_current {
                if forward {
                    self.navigator.next();
                } else {
                    self.navigator.prev();
                }
                if !try_current && self.navigator.current == start {
                    break;
                }
            }
            let path = self.navigator.current().to_path_buf();
            if self.navigate_to(&path, now) {
                return true;
            }
        }
        self.navigator.current = start;
        false
    }
}

/// Resolved high-level key action after repeat-safety filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    /// Navigate to the previous image.
    Prev,
    /// Navigate to the next image.
    Next,
    /// Close the viewer.
    Quit,
    /// Rotate 90° counter-clockwise.
    RotateLeft,
    /// Rotate 90° clockwise.
    RotateRight,
    /// Permanently delete the current file.
    DeleteFile,
}
