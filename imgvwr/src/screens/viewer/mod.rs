//! The viewer, imgvwr's one screen: the image on screen (a still, or an animation's
//! frames), where it is in the list being browsed, and how it is placed. This module holds
//! the state and what input does to it; [`view_model`] turns it into the frame to draw and
//! the window's title, and [`view`] draws that.
//!
//! Nothing here waits, reads the clock or draws: the time comes in with each call, and
//! deleting goes through the [`Files`] port it is handed. Loading an image is libimgvwr's
//! loader.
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

use imgvwr_gui_ui::FilterMethod;
use imgvwr_wayland::InputEvent;
use libimgvwr::files::Files;
use libimgvwr::keybinds::{Action, Key, KeybindMap};
use libimgvwr::loader::{self, Bitmap};
use libimgvwr::navigator::Navigator;
use libimgvwr::viewport::ViewportState;
use tracing::{debug, info, warn};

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
    /// What the configured keys do.
    pub keybind_map: KeybindMap,
    /// The previous image.
    pub key_left: Key,
    /// The next image.
    pub key_right: Key,
}

/// Either a still image or an animation's frames.
pub enum ImageHolder {
    /// A still image.
    Static(Bitmap),
    /// An animation, on frame `current`, which shows until `next_at`.
    #[cfg_attr(
        not(any(
            feature = "gif",
            feature = "avif-anim",
            feature = "jxl-anim",
            feature = "webp-anim",
            feature = "apng"
        )),
        allow(dead_code)
    )]
    Animated {
        /// Each frame with how long it shows.
        frames: Vec<(Bitmap, Duration)>,
        /// The frame on screen.
        current: usize,
        /// When the next frame is due, on the clock the screen is given.
        next_at: Duration,
    },
}

impl ImageHolder {
    /// The frame on screen.
    pub fn current(&self) -> &Bitmap {
        match self {
            Self::Static(img) => img,
            Self::Animated {
                frames, current, ..
            } => &frames[*current].0,
        }
    }

    /// Steps the animation one frame if its time has come; whether the frame changed.
    fn tick(&mut self, now: Duration) -> bool {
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
    fn next_frame_in(&self, now: Duration) -> Option<Duration> {
        match self {
            Self::Static(_) => None,
            Self::Animated { next_at, .. } => Some(next_at.saturating_sub(now)),
        }
    }
}

/// What an input did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct EventOutcome {
    /// The frame must be drawn again.
    pub dirty: bool,
    /// The user quit, or nothing is left to show.
    pub quit: bool,
    /// Another image is on screen.
    pub navigated: bool,
    /// The user zoomed or panned, so the view no longer follows the window.
    pub unfit: bool,
}

/// The viewer's state.
pub struct ViewerScreen {
    /// What it is set to.
    pub options: Options,
    /// The images being browsed, and which is on screen.
    pub navigator: Navigator,
    /// The image on screen.
    pub image: ImageHolder,
    /// How it is placed.
    pub viewport: ViewportState,
    /// The image follows the window's size until the user zooms or pans.
    pub fitted: bool,
}

/// A transparent pixel, shown until an image is loaded.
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

/// The image at `path`, its animation starting at `now`.
fn load_image(
    path: &Path,
    #[allow(unused_variables)] now: Duration,
) -> Result<ImageHolder, loader::LoadError> {
    let _ext = path
        .extension()
        .and_then(|e: &std::ffi::OsStr| e.to_str())
        .map(str::to_ascii_lowercase);

    #[cfg(feature = "gif")]
    if _ext.as_deref() == Some("gif") {
        let anim = loader::load_gif_frames(path)?;
        return Ok(anim_frames_to_holder(anim, now));
    }

    #[cfg(feature = "jxl-anim")]
    if _ext.as_deref() == Some("jxl")
        && let Ok(anim) = loader::load_jxl_anim_frames(path)
    {
        return Ok(anim_frames_to_holder(anim, now));
    }

    #[cfg(feature = "avif-anim")]
    if _ext.as_deref() == Some("avif")
        && let Ok(anim) = loader::load_avif_anim_frames(path)
    {
        return Ok(anim_frames_to_holder(anim, now));
    }

    #[cfg(feature = "webp-anim")]
    if _ext.as_deref() == Some("webp")
        && let Ok(anim) = loader::load_webp_anim_frames(path)
    {
        return Ok(anim_frames_to_holder(anim, now));
    }

    #[cfg(feature = "apng")]
    if _ext.as_deref() == Some("png")
        && let Ok(anim) = loader::load_apng_frames(path)
    {
        return Ok(anim_frames_to_holder(anim, now));
    }

    loader::load(path).map(ImageHolder::Static)
}

#[cfg(any(
    feature = "gif",
    feature = "avif-anim",
    feature = "jxl-anim",
    feature = "webp-anim",
    feature = "apng"
))]
fn anim_frames_to_holder(anim: loader::AnimFrames, now: Duration) -> ImageHolder {
    if anim.frames.len() > 1 {
        let next_at = now + anim.frames[0].1;
        ImageHolder::Animated {
            frames: anim.frames,
            current: 0,
            next_at,
        }
    } else {
        let img = anim.frames.into_iter().next().map(|(img, _)| img);
        ImageHolder::Static(img.unwrap_or_else(placeholder))
    }
}

impl ViewerScreen {
    /// A viewer of the images `navigator` lists, showing the first that loads, from the
    /// cursor on; `None` when none does.
    pub fn open(options: Options, navigator: Navigator, now: Duration) -> Option<Self> {
        let mut screen = Self {
            options,
            navigator,
            image: ImageHolder::Static(placeholder()),
            viewport: ViewportState::default(),
            fitted: true,
        };
        screen.show_loadable(true, true, now).then_some(screen)
    }

    /// The window's title: the file on screen.
    pub fn title(&self) -> String {
        make_title(self.navigator.current())
    }

    /// Steps an animation whose next frame is due at `now`; whether the frame changed.
    pub fn tick(&mut self, now: Duration) -> bool {
        self.image.tick(now)
    }

    /// Time until the next animation frame is due at `now`; `None` for a still image.
    pub fn next_frame_in(&self, now: Duration) -> Option<Duration> {
        self.image.next_frame_in(now)
    }

    /// Places the image for a window of `window` before drawing: fitted, unless the user
    /// zoomed or panned.
    pub fn fit(&mut self, window: (u32, u32)) {
        if self.fitted {
            self.viewport.scale = fit_scale(
                self.image.current(),
                self.viewport.rotation,
                window,
                self.options.min_scale,
                self.options.max_scale,
            );
            self.viewport.offset = (0.0, 0.0);
        }
    }

    /// Handles `event` in a window of `window` at `now`, deleting through `files`.
    pub fn event(
        &mut self,
        event: InputEvent,
        window: (u32, u32),
        now: Duration,
        files: &dyn Files,
    ) -> EventOutcome {
        let outcome = match event {
            InputEvent::Key(sym) => self.on_key(Key(sym), now, files),
            InputEvent::Scroll { delta, cursor } => {
                self.viewport.zoom_by_at(
                    delta * self.options.scale_step,
                    self.options.min_scale,
                    self.options.max_scale,
                    cursor,
                    window,
                );
                EventOutcome {
                    dirty: true,
                    unfit: true,
                    ..Default::default()
                }
            }
            InputEvent::PointerMotion { dx, dy } => {
                self.viewport.pan(dx, dy);
                EventOutcome {
                    dirty: true,
                    unfit: true,
                    ..Default::default()
                }
            }
            InputEvent::PointerButton { .. } => EventOutcome::default(),
        };
        if outcome.navigated {
            self.fitted = true;
        } else if outcome.unfit {
            self.fitted = false;
        }
        outcome
    }

    fn on_key(&mut self, key: Key, now: Duration, files: &dyn Files) -> EventOutcome {
        if key == self.options.key_left {
            self.on_navigate(false, now)
        } else if key == self.options.key_right {
            self.on_navigate(true, now)
        } else if let Some(action) = self.options.keybind_map.lookup(key) {
            match action {
                Action::Quit => EventOutcome {
                    quit: true,
                    ..Default::default()
                },
                Action::RotateLeft => {
                    self.viewport.rotate_left();
                    debug!(rotation = self.viewport.rotation, "rotated left");
                    EventOutcome {
                        dirty: true,
                        ..Default::default()
                    }
                }
                Action::RotateRight => {
                    self.viewport.rotate_right();
                    debug!(rotation = self.viewport.rotation, "rotated right");
                    EventOutcome {
                        dirty: true,
                        ..Default::default()
                    }
                }
                Action::DeleteFile => self.on_delete_file(now, files),
            }
        } else {
            EventOutcome::default()
        }
    }

    fn on_navigate(&mut self, forward: bool, now: Duration) -> EventOutcome {
        let success = self.show_loadable(forward, false, now);
        EventOutcome {
            dirty: success,
            navigated: success,
            ..Default::default()
        }
    }

    fn on_delete_file(&mut self, now: Duration, files: &dyn Files) -> EventOutcome {
        let path = self.navigator.current().to_path_buf();
        match files.remove(&path) {
            Ok(()) => {
                info!(path = %path.display(), "deleted file");
                if self.navigator.remove_current().is_some() && self.show_loadable(true, true, now)
                {
                    EventOutcome {
                        dirty: true,
                        navigated: true,
                        ..Default::default()
                    }
                } else {
                    // Nothing left that can be shown.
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

    fn navigate_to(&mut self, path: &Path, now: Duration) -> bool {
        match load_image(path, now) {
            Ok(img) => {
                self.image = img;
                self.viewport.reset();
                info!(path = %path.display(), "navigated to image");
                true
            }
            Err(e) => {
                warn!(path = %path.display(), error = %e, "failed to load image");
                false
            }
        }
    }

    /// Show the first entry that loads, walking the list `forward` or back from
    /// the cursor: from the cursor itself when `try_current`, else from the next
    /// entry. Every entry is tried at most once, and the one on screen is not
    /// reloaded. When nothing loads, the cursor goes back to where it was, so it
    /// always names the image on screen (the one Delete removes).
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

/// `"<file name> — imgvwr"`.
pub fn make_title(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("imgvwr");
    format!("{name} — imgvwr")
}
