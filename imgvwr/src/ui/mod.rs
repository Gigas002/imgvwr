//! The viewer's loop: [`run`] drives the screen from a [`Window`] (its input, size and frame
//! pacing), a [`Clock`] for animations, [`Files`] for deleting, and a [`Renderer`] that
//! draws the frame, all injected, so the loop is tested without a compositor, a GPU, a
//! disk or waiting.
//!
//! It sleeps until input, the compositor's frame callback or the next animation frame. A
//! change is drawn only when the compositor is ready for a frame; until then it is owed.

use std::io;
use std::os::fd::{AsFd, BorrowedFd};
use std::time::Duration;

use imgvwr_wayland::{InputEvent, WaylandContext};
use libimgvwr::clock::Clock;
use libimgvwr::files::Files;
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
    } = ports;
    window.set_title(&screen.title());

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
            screen.next_frame_in(clock.now())
        };
        window.wait(timeout, &[])?;

        let events = window.take_events();
        let mut dirty = window.take_redraw() || redraw_pending;
        let mut any_navigated = false;

        dirty |= screen.tick(clock.now());

        for event in events {
            let outcome = screen.event(event, window.size(), clock.now(), files);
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
