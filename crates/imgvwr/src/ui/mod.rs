//! The viewer's loop: [`run`] drives the screen from a [`Window`] (its input, size and frame
//! pacing), a [`Clock`] for animations, [`Files`] for deleting, a [`Renderer`] that
//! draws the frame, and an optional [`AsyncDecoder`] for off-thread decoding and prefetching —
//! all injected, so the loop is tested without a compositor, a GPU, a disk or waiting.
//!
//! It sleeps in `rustix::event::poll` until input, a background decode completion (`eventfd`),
//! the compositor's frame callback, or the next animation frame. A change is drawn only when
//! the compositor is ready for a frame; until then it is owed.

use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use imgvwr_core::async_loader::{AsyncLoader, ReadyLoad, RequestOutcome};
use imgvwr_core::clock::Clock;
use imgvwr_core::files::Files;
use imgvwr_wayland::{InputEvent, WaylandContext};
use rustix::event::{EventfdFlags, eventfd};
use tracing::debug;

use crate::screens::viewer::ViewerScreen;
use crate::screens::viewer::view;
use crate::screens::viewer::view_model::{self, FrameVm};

#[cfg(test)]
mod tests;

/// Poll `fds` for readability (`POLLIN`), waiting up to `timeout` (`None` blocks
/// indefinitely). Returns one `bool` per fd indicating whether any revents fired.
pub(crate) fn poll_fds(fds: &[BorrowedFd<'_>], timeout: Option<Duration>) -> io::Result<Vec<bool>> {
    let mut pfds: Vec<rustix::event::PollFd<'_>> = fds
        .iter()
        .map(|fd| rustix::event::PollFd::new(fd, rustix::event::PollFlags::IN))
        .collect();
    let timespec = timeout.map(|t| rustix::time::Timespec {
        tv_sec: t.as_secs().try_into().unwrap_or(i64::MAX),
        tv_nsec: t.subsec_nanos().into(),
    });
    match rustix::event::poll(&mut pfds, timespec.as_ref()) {
        Ok(_) => Ok(pfds.iter().map(|p| !p.revents().is_empty()).collect()),
        Err(rustix::io::Errno::INTR) => Ok(vec![false; fds.len()]),
        Err(e) => Err(e.into()),
    }
}

/// Frontend-owned Wayland poller: flushes outgoing requests, polls the Wayland
/// socket together with any `extra_fds` (e.g. background decoder wake `eventfd`)
/// up to `timeout`, reads any arrived socket bytes, and dispatches pending
/// events into `wayland.state`.
fn poll_wayland(
    wayland: &mut WaylandContext,
    extra_fds: &[BorrowedFd<'_>],
    timeout: Option<Duration>,
) -> io::Result<()> {
    wayland.flush()?;

    if let Some(guard) = wayland.prepare_read() {
        let mut fds = Vec::with_capacity(1 + extra_fds.len());
        fds.push(wayland.as_fd());
        fds.extend_from_slice(extra_fds);
        let ready = poll_fds(&fds, timeout)?;
        if ready[0] {
            guard.read()?;
        }
        // Dropping `guard` when `ready[0]` is false cancels the prepared read.
    }

    wayland.dispatch_pending()
}

/// Background image decoder port injected into [`run`].
pub trait AsyncDecoder {
    /// Optional file descriptor that becomes readable when a background decode
    /// completes so the frontend poller wakes immediately.
    fn wake_fd(&self) -> Option<BorrowedFd<'_>>;
    /// Drain any pending wake signal after polling.
    fn clear_wake(&self);
    /// Request `path` as the active image (cache hit or background decode).
    fn request_current(&mut self, path: PathBuf) -> RequestOutcome;
    /// Cancel any in-flight active decode request.
    fn cancel_current(&mut self);
    /// Update the adjacent neighbor paths to retain and speculatively decode.
    fn schedule_prefetch(&mut self, neighbors: &[PathBuf]);
    /// Drop `path` from the neighbor cache (e.g. after deletion).
    fn invalidate(&mut self, path: &Path);
    /// Drain completed background decodes without blocking.
    fn poll_ready(&mut self) -> Option<ReadyLoad>;
}

/// Production [`AsyncDecoder`] pairing [`AsyncLoader`] with a Linux `eventfd`
/// so completed decodes wake [`poll_wayland`] with zero polling latency.
pub struct EventFdDecoder {
    loader: AsyncLoader,
    wake_fd: Arc<OwnedFd>,
}

impl EventFdDecoder {
    /// Spawn a background decode worker wired to a non-blocking `eventfd`.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if creating the `eventfd` fails.
    pub fn new(prefetch: bool) -> io::Result<Self> {
        let fd = Arc::new(eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?);
        let wake_fd = Arc::clone(&fd);
        let loader = AsyncLoader::new(prefetch, move || {
            let _ = rustix::io::write(&*wake_fd, &1u64.to_ne_bytes());
        });
        Ok(Self {
            loader,
            wake_fd: fd,
        })
    }
}

impl AsyncDecoder for EventFdDecoder {
    fn wake_fd(&self) -> Option<BorrowedFd<'_>> {
        Some(self.wake_fd.as_fd())
    }

    fn clear_wake(&self) {
        let mut buf = [0u8; 8];
        let _ = rustix::io::read(&*self.wake_fd, &mut buf);
    }

    fn request_current(&mut self, path: PathBuf) -> RequestOutcome {
        self.loader.request_current(path)
    }

    fn cancel_current(&mut self) {
        self.loader.cancel_current();
    }

    fn schedule_prefetch(&mut self, neighbors: &[PathBuf]) {
        self.loader.schedule_prefetch(neighbors);
    }

    fn invalidate(&mut self, path: &Path) {
        self.loader.invalidate(path);
    }

    fn poll_ready(&mut self) -> Option<ReadyLoad> {
        self.loader.poll_ready()
    }
}

/// The window the viewer shows in.
pub trait Window {
    /// Waits for compositor events (or readability on `extra_fds`), at most
    /// `timeout` (`None`: until an event arrives), then dispatches pending
    /// window events.
    ///
    /// # Errors
    ///
    /// When polling or the connection fails.
    fn wait(&mut self, timeout: Option<Duration>, extra_fds: &[BorrowedFd<'_>]) -> io::Result<()>;
    /// The input that came since the last call.
    fn take_events(&mut self) -> Vec<InputEvent>;
    /// Whether the compositor asked for a frame (a configure, an expose).
    fn needs_redraw(&self) -> bool;
    /// [`Self::needs_redraw`], cleared.
    fn take_redraw(&mut self) -> bool;
    /// Whether a frame can be committed now.
    fn ready_for_frame(&self) -> bool;
    /// The window's size in pixels.
    fn size(&self) -> (u32, u32);
    /// Whether the window was closed (by the compositor, or [`Self::close`]).
    fn closed(&self) -> bool;
    /// Closes the window: the loop ends.
    fn close(&mut self);
    /// Sets the title.
    fn set_title(&mut self, title: &str);
    /// Time until the next keyboard auto-repeat fires at `now`, if a key is held.
    fn next_repeat_in(&mut self, now: Duration) -> Option<Duration>;
    /// Emit a repeated key event if one is due at `now`.
    fn tick_repeat(&mut self, now: Duration) -> Option<InputEvent>;
    /// Renders a `width × height` premultiplied ARGB8888 frame directly into a
    /// free shared-memory buffer via `draw` and commits it. (The dmabuf build
    /// presents on its swapchain instead.)
    ///
    /// # Errors
    ///
    /// When the buffer can't be made or committed.
    #[cfg_attr(feature = "dmabuf", allow(dead_code))]
    fn present_with(
        &mut self,
        width: u32,
        height: u32,
        draw: &mut dyn FnMut(&mut [u8]),
    ) -> io::Result<()>;
}

/// Draws frames onto a window.
pub trait Renderer {
    /// Draws `frame` onto `window`.
    ///
    /// # Errors
    ///
    /// When drawing or presenting fails.
    fn draw(&mut self, frame: &FrameVm<'_>, window: &mut dyn Window) -> io::Result<()>;
}

impl Window for WaylandContext {
    fn wait(&mut self, timeout: Option<Duration>, extra_fds: &[BorrowedFd<'_>]) -> io::Result<()> {
        poll_wayland(self, extra_fds, timeout)
    }

    fn take_events(&mut self) -> Vec<InputEvent> {
        std::mem::take(&mut self.state.pending_events)
    }

    fn needs_redraw(&self) -> bool {
        self.state.needs_redraw
    }

    fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.state.needs_redraw)
    }

    fn ready_for_frame(&self) -> bool {
        WaylandContext::ready_for_frame(self)
    }

    fn size(&self) -> (u32, u32) {
        self.state.window_size
    }

    fn closed(&self) -> bool {
        self.state.closed
    }

    fn close(&mut self) {
        self.state.closed = true;
    }

    fn set_title(&mut self, title: &str) {
        WaylandContext::set_title(self, title);
    }

    fn next_repeat_in(&mut self, now: Duration) -> Option<Duration> {
        WaylandContext::next_repeat_in(self, now)
    }

    fn tick_repeat(&mut self, now: Duration) -> Option<InputEvent> {
        WaylandContext::tick_repeat(self, now)
    }

    fn present_with(
        &mut self,
        width: u32,
        height: u32,
        draw: &mut dyn FnMut(&mut [u8]),
    ) -> io::Result<()> {
        self.commit_frame_with(width, height, draw)
    }
}

/// The loop's ports.
pub struct Ports<'a> {
    /// The window.
    pub window: &'a mut dyn Window,
    /// What draws the frames.
    pub renderer: &'a mut dyn Renderer,
    /// The time, for animations.
    pub clock: &'a dyn Clock,
    /// Where images are deleted.
    pub files: &'a dyn Files,
    /// Optional background decoder; when `None`, navigation decodes synchronously.
    pub decoder: Option<&'a mut dyn AsyncDecoder>,
}

/// Runs until the window is closed or the user quits.
///
/// # Errors
///
/// The window's or the renderer's.
pub fn run(screen: &mut ViewerScreen, ports: Ports<'_>) -> io::Result<()> {
    let Ports {
        window,
        renderer,
        clock,
        files,
        mut decoder,
    } = ports;
    window.set_title(&screen.title());
    if let Some(dec) = decoder.as_deref_mut() {
        screen.prime_prefetch(dec);
    }

    // A frame is owed but the compositor has not asked for one yet.
    let mut redraw_pending = false;

    loop {
        let timeout = if window.needs_redraw() || redraw_pending {
            // Draw right away if the compositor wants a frame, else sleep
            // until its frame callback (never, while the window is hidden).
            if window.ready_for_frame() {
                Some(Duration::ZERO)
            } else {
                None
            }
        } else {
            let now = clock.now();
            match (screen.next_frame_in(now), window.next_repeat_in(now)) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
        };
        let extra_fds: Vec<BorrowedFd<'_>> = decoder
            .as_deref()
            .and_then(AsyncDecoder::wake_fd)
            .into_iter()
            .collect();
        window.wait(timeout, &extra_fds)?;

        let mut events = window.take_events();
        if let Some(ev) = window.tick_repeat(clock.now()) {
            events.push(ev);
        }
        let mut dirty = window.take_redraw() || redraw_pending;
        let mut any_navigated = false;

        if let Some(dec) = decoder.as_deref_mut() {
            dec.clear_wake();
            let outcome = screen.poll_async(dec, clock.now());
            dirty |= outcome.dirty;
            any_navigated |= outcome.navigated;
            if outcome.quit {
                window.close();
            }
        }

        dirty |= screen.tick(clock.now());

        for event in events {
            let outcome = match decoder.as_deref_mut() {
                Some(dec) => screen.event_async(event, window.size(), clock.now(), files, dec),
                None => screen.event(event, window.size(), clock.now(), files),
            };
            dirty |= outcome.dirty;
            any_navigated |= outcome.navigated;
            if outcome.quit {
                window.close();
            }
        }

        if any_navigated {
            dirty = true;
            window.set_title(&screen.title());
        }

        redraw_pending = dirty && !window.ready_for_frame();
        if dirty && !redraw_pending {
            let frame_start = clock.now();
            let size = window.size();
            screen.fit(size);
            view::draw(&view_model::build(screen, size), renderer, window)?;
            debug!(
                ms = (clock.now() - frame_start).as_secs_f64() * 1000.0,
                scale = screen.session.viewport.scale,
                offset = ?screen.session.viewport.offset,
                "frame"
            );
        }

        if window.closed() {
            return Ok(());
        }
    }
}
