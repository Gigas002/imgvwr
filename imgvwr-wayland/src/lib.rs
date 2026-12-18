//! imgvwr's window on Wayland: the connection, the toplevel surface and its size, SHM
//! buffers (or, with `dmabuf`, the handles a GPU swapchain is built on), frame pacing, and
//! keyboard and pointer input as plain [`InputEvent`]s. Nothing here decodes or draws.
//!
//! [`WaylandContext`] is the public entry point. It wraps [`WaylandState`]
//! (the dispatch target) together with the [`EventQueue`] and exposes
//! non-blocking primitives ([`WaylandContext::flush`],
//! [`WaylandContext::prepare_read`], [`WaylandContext::dispatch_pending`], and
//! `AsFd`) so the frontend owns the `poll()` loop.
//!
//! Submodules:
//! - [`shm`]: SHM pool backed by a `memfd` (Phase 5.1)
//! - [`keyboard`]: xkbcommon keymap and key-event handling (Phase 5.2)

pub mod keyboard;
pub mod keys;
pub mod shm;
#[cfg(test)]
mod tests;

use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
};

#[cfg(feature = "decorations")]
use tracing::warn;
use tracing::{debug, info};

use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
    protocol::{
        wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat,
        wl_shm, wl_shm_pool, wl_surface,
    },
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

#[cfg(feature = "decorations")]
use wayland_protocols::xdg::decoration::zv1::client::{
    zxdg_decoration_manager_v1, zxdg_toplevel_decoration_v1,
};

use crate::{
    keyboard::{KeyboardState, key_event, update_keymap},
    shm::ShmPool,
};

/// Linux evdev code of the left mouse button, the one that drags the image.
const BTN_LEFT: u32 = 0x110;

// ── Input events ────────────────────────────────────────────────────────────

/// Input events collected during dispatch and consumed by the event loop.
pub enum InputEvent {
    /// A key was pressed; carries its XKB keysym (see [`keys::keysym_from_str`]).
    Key(u32),
    /// Vertical scroll in wheel notches (fractional for high-resolution
    /// wheels and touchpads). Positive = zoom in (scroll up).
    /// Carries the pointer position at the time of the event (surface coords).
    Scroll {
        /// Notches; positive zooms in.
        delta: f32,
        /// Where the pointer was, in surface coordinates.
        cursor: (f32, f32),
    },
    /// Left mouse button pressed (`true`) or released (`false`).
    PointerButton {
        /// Pressed, or released.
        pressed: bool,
    },
    /// Mouse moved while the button was held; delta in surface pixels.
    PointerMotion {
        /// Horizontal move.
        dx: f32,
        /// Vertical move.
        dy: f32,
    },
}

/// Vertical scroll amounts of one `wl_pointer` frame.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct ScrollFrame {
    /// Sum of `axis` values, in surface-local scroll units.
    pub value: f64,
    /// Sum of `axis_value120` values (120 per wheel notch), when sent.
    pub value120: Option<i32>,
}

/// `axis` units per wheel notch when the compositor does not say: libinput
/// reports 15° of rotation per notch and compositors pass that through.
const AXIS_UNITS_PER_NOTCH: f64 = 15.0;

impl ScrollFrame {
    /// Distance scrolled in wheel notches (positive = down), or `None` when
    /// the frame did not scroll vertically.
    pub(crate) fn notches(&self) -> Option<f32> {
        let notches = match self.value120 {
            Some(v120) => f64::from(v120) / 120.0,
            None => self.value / AXIS_UNITS_PER_NOTCH,
        };
        (notches != 0.0).then_some(notches as f32)
    }
}

// ── WaylandState ────────────────────────────────────────────────────────────

/// Wayland protocol objects and collected event state.
///
/// This struct is the dispatch target for [`EventQueue`]; it must not contain
/// the queue itself. See [`WaylandContext`] for the combined public type.
pub struct WaylandState {
    qh: QueueHandle<WaylandState>,

    // Globals bound from the registry
    compositor: Option<wl_compositor::WlCompositor>,
    wl_shm: Option<wl_shm::WlShm>,
    xdg_wm_base: Option<xdg_wm_base::XdgWmBase>,
    seat: Option<wl_seat::WlSeat>,

    #[cfg(feature = "decorations")]
    decoration_manager: Option<zxdg_decoration_manager_v1::ZxdgDecorationManagerV1>,
    #[cfg(feature = "decorations")]
    toplevel_decoration: Option<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1>,

    // Surface objects created after the first roundtrip
    surface: Option<wl_surface::WlSurface>,
    xdg_surface: Option<xdg_surface::XdgSurface>,
    xdg_toplevel: Option<xdg_toplevel::XdgToplevel>,

    // Input objects and state
    keyboard: Option<wl_keyboard::WlKeyboard>,
    keyboard_state: Option<KeyboardState>,
    pointer: Option<wl_pointer::WlPointer>,
    pointer_pos: (f64, f64),
    pointer_pressed: bool,
    /// Vertical scrolling received in the current pointer frame.
    scroll: ScrollFrame,
    /// Which of the two SHM buffers the compositor has not released yet.
    shm_busy: [bool; 2],
    /// A frame callback was requested and has not fired yet.
    frame_pending: bool,

    /// Set to `true` when the compositor requests the window be closed.
    pub closed: bool,
    /// Set to `true` when a redraw is needed (configure, input, etc.).
    pub needs_redraw: bool,
    /// Current window size in pixels as reported by the compositor.
    pub window_size: (u32, u32),
    /// Events accumulated since the last drain by the event loop.
    pub pending_events: Vec<InputEvent>,
}

impl WaylandState {
    fn new(qh: QueueHandle<WaylandState>, initial_size: (u32, u32)) -> Self {
        WaylandState {
            qh,
            compositor: None,
            wl_shm: None,
            xdg_wm_base: None,
            seat: None,
            #[cfg(feature = "decorations")]
            decoration_manager: None,
            #[cfg(feature = "decorations")]
            toplevel_decoration: None,
            surface: None,
            xdg_surface: None,
            xdg_toplevel: None,
            keyboard: None,
            keyboard_state: None,
            pointer: None,
            pointer_pos: (0.0, 0.0),
            pointer_pressed: false,
            scroll: ScrollFrame::default(),
            shm_busy: [false; 2],
            frame_pending: false,
            closed: false,
            needs_redraw: false,
            window_size: initial_size,
            pending_events: Vec::new(),
        }
    }

    /// Turn the scrolling collected in this pointer frame into one
    /// [`InputEvent::Scroll`].
    fn finish_scroll(&mut self) {
        let scroll = std::mem::take(&mut self.scroll);
        if let Some(notches) = scroll.notches() {
            let cursor = (self.pointer_pos.0 as f32, self.pointer_pos.1 as f32);
            self.pending_events.push(InputEvent::Scroll {
                delta: -notches,
                cursor,
            });
        }
    }

    /// Expose `wl_shm` for Phase 6 buffer creation.
    pub fn wl_shm(&self) -> Option<&wl_shm::WlShm> {
        self.wl_shm.as_ref()
    }

    /// Expose the `wl_surface` for attaching buffers.
    pub fn surface(&self) -> Option<&wl_surface::WlSurface> {
        self.surface.as_ref()
    }

    /// Expose `QueueHandle` for creating objects in Phase 6.
    pub fn qh(&self) -> &QueueHandle<WaylandState> {
        &self.qh
    }
}

// ── WaylandContext ───────────────────────────────────────────────────────────

/// Owns the Wayland connection, state, and event queue.
///
/// The [`EventQueue`] and [`WaylandState`] are separate fields so that
/// `dispatch` can borrow them disjointly without unsafe code.
pub struct WaylandContext {
    conn: Connection,
    /// Public Wayland state — surfaces, globals, pending events, flags.
    pub state: WaylandState,
    event_queue: EventQueue<WaylandState>,
    /// Two SHM buffers that take turns. Created on the first commit and
    /// recreated when the window size changes.
    shm: Option<ShmBuffers>,
}

/// Two same-sized `wl_buffer`s in one SHM pool. A frame is written into a
/// buffer the compositor has released, never into the one it may still be
/// reading.
struct ShmBuffers {
    pool: ShmPool,
    wl_pool: wl_shm_pool::WlShmPool,
    size: (u32, u32),
    buffers: [wl_buffer::WlBuffer; 2],
}

impl Drop for ShmBuffers {
    fn drop(&mut self) {
        for buffer in &self.buffers {
            buffer.destroy();
        }
        self.wl_pool.destroy();
    }
}

impl WaylandContext {
    /// Connect to the Wayland compositor and initialise surfaces.
    ///
    /// Performs two roundtrips: one to enumerate globals, one to receive the
    /// initial `xdg_toplevel::configure`.
    pub fn connect(initial_size: (u32, u32), use_decorations: bool) -> io::Result<Self> {
        // Suppress unused-variable lint when the `decorations` feature is off.
        #[cfg(not(feature = "decorations"))]
        let _ = use_decorations;

        let conn = Connection::connect_to_env()
            .map_err(|e| io::Error::new(io::ErrorKind::ConnectionRefused, e))?;
        let mut event_queue = conn.new_event_queue::<WaylandState>();
        let qh = event_queue.handle();

        let mut state = WaylandState::new(qh.clone(), initial_size);

        conn.display().get_registry(&qh, ());
        event_queue
            .roundtrip(&mut state)
            .map_err(io::Error::other)?;

        if state.compositor.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "wl_compositor not found",
            ));
        }
        if state.xdg_wm_base.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "xdg_wm_base not found",
            ));
        }

        let surface = state.compositor.as_ref().unwrap().create_surface(&qh, ());
        let xdg_surf = state
            .xdg_wm_base
            .as_ref()
            .unwrap()
            .get_xdg_surface(&surface, &qh, ());
        let toplevel = xdg_surf.get_toplevel(&qh, ());
        toplevel.set_app_id("imgvwr".to_string());

        #[cfg(feature = "decorations")]
        if use_decorations {
            if let Some(mgr) = &state.decoration_manager {
                debug!("requesting server-side decorations");
                state.toplevel_decoration = Some(mgr.get_toplevel_decoration(&toplevel, &qh, ()));
            } else {
                warn!(
                    "compositor does not support zxdg_decoration_manager_v1; no server-side decorations"
                );
            }
        }

        surface.commit();

        state.surface = Some(surface);
        state.xdg_surface = Some(xdg_surf);
        state.xdg_toplevel = Some(toplevel);

        event_queue
            .roundtrip(&mut state)
            .map_err(io::Error::other)?;

        let (w, h) = state.window_size;
        info!(width = w, height = h, "connected to Wayland compositor");

        Ok(WaylandContext {
            conn,
            state,
            event_queue,
            shm: None,
        })
    }

    /// Render directly into a free SHM buffer (`w × h × 4` bytes, premultiplied
    /// little-endian ARGB8888), commit it, and request a frame callback.
    ///
    /// Avoids allocating an intermediate pixel `Vec` and copying it into the
    /// shared-memory pool on every frame.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if the pool cannot be created, `wl_surface` is
    /// unavailable, or flushing the Wayland socket fails.
    pub fn commit_frame_with<F>(&mut self, w: u32, h: u32, draw: F) -> io::Result<()>
    where
        F: FnOnce(&mut [u8]),
    {
        let frame_len = w as usize * h as usize * 4;
        if self.shm.as_ref().is_none_or(|b| b.size != (w, h)) {
            // Free the old buffers before mapping the new ones.
            self.shm = None;
            self.shm = Some(self.create_shm_buffers(w, h)?);
            self.state.shm_busy = [false; 2];
        }

        // Normally the other buffer was released long ago; if the compositor
        // still holds both, wait for a wl_buffer.release event.
        let slot = loop {
            if let Some(slot) = self.state.shm_busy.iter().position(|busy| !busy) {
                break slot;
            }
            self.event_queue
                .blocking_dispatch(&mut self.state)
                .map_err(io::Error::other)?;
        };

        let shm = self.shm.as_mut().expect("buffers were just created");
        draw(&mut shm.pool.as_mut_slice()[slot * frame_len..][..frame_len]);

        let surface = self
            .state
            .surface()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "surface not available"))?;
        surface.attach(Some(&shm.buffers[slot]), 0, 0);
        surface.damage_buffer(0, 0, w as i32, h as i32);
        surface.frame(self.state.qh(), ());
        surface.commit();
        self.state.shm_busy[slot] = true;
        self.state.frame_pending = true;
        self.flush()
    }

    /// Write `pixels` (ARGB8888, `w × h × 4` bytes) into a free SHM buffer,
    /// commit it, and ask for a frame callback.
    ///
    /// Call it only when [`WaylandContext::ready_for_frame`] is true: until
    /// the compositor signals the callback, another frame would never be
    /// shown (for example while the window is on a hidden workspace).
    pub fn commit_frame(&mut self, pixels: &[u8], w: u32, h: u32) -> io::Result<()> {
        let frame_len = w as usize * h as usize * 4;
        if pixels.len() != frame_len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "pixel buffer does not match the frame size",
            ));
        }
        self.commit_frame_with(w, h, |dst| dst.copy_from_slice(pixels))
    }

    fn create_shm_buffers(&self, w: u32, h: u32) -> io::Result<ShmBuffers> {
        let frame_len = w as usize * h as usize * 4;
        let pool_len = i32::try_from(frame_len * 2)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "window too large"))?;
        let pool = ShmPool::create(pool_len as usize)?;
        let wl_shm = self
            .state
            .wl_shm()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "wl_shm not bound"))?;
        let wl_pool = wl_shm.create_pool(pool.fd(), pool_len, self.state.qh(), ());
        let buffer = |slot: usize| {
            wl_pool.create_buffer(
                (slot * frame_len) as i32,
                w as i32,
                h as i32,
                w as i32 * 4,
                wl_shm::Format::Argb8888,
                self.state.qh(),
                slot,
            )
        };
        let buffers = [buffer(0), buffer(1)];
        Ok(ShmBuffers {
            pool,
            wl_pool,
            size: (w, h),
            buffers,
        })
    }

    /// Whether the compositor wants a new frame: false between a
    /// [`WaylandContext::commit_frame`] and its frame callback.
    pub fn ready_for_frame(&self) -> bool {
        !self.state.frame_pending
    }

    /// Flush the outgoing Wayland socket buffer.
    pub fn flush(&self) -> io::Result<()> {
        self.conn
            .flush()
            .map_err(|e| io::Error::new(io::ErrorKind::BrokenPipe, e))
    }

    /// Prepare to read events from the Wayland socket.
    ///
    /// Returns `None` if events are already queued and ready to dispatch via
    /// [`Self::dispatch_pending`]; returns `Some(ReadGuard)` when the caller
    /// should poll [`Self::as_fd`] for readability and then call
    /// [`ReadGuard::read`] (or drop the guard to cancel).
    pub fn prepare_read(&self) -> Option<ReadGuard> {
        self.event_queue.prepare_read().map(ReadGuard)
    }

    /// Dispatch all already-buffered Wayland events into [`Self::state`]
    /// without blocking on the socket.
    pub fn dispatch_pending(&mut self) -> io::Result<()> {
        self.event_queue
            .dispatch_pending(&mut self.state)
            .map(|_| ())
            .map_err(io::Error::other)
    }

    /// Raw `wl_display *` pointer for wgpu surface creation.
    ///
    /// SAFETY: The returned pointer is valid for the lifetime of this
    /// `WaylandContext`. Must not be used after `WaylandContext` is dropped.
    #[cfg(feature = "dmabuf")]
    pub fn display_ptr(&self) -> std::ptr::NonNull<std::ffi::c_void> {
        let ptr = self.conn.backend().display_ptr().cast::<std::ffi::c_void>();
        std::ptr::NonNull::new(ptr).expect("wl_display must not be null")
    }

    /// Raw `wl_surface *` pointer for wgpu surface creation.
    ///
    /// SAFETY: The returned pointer is valid for the lifetime of this
    /// `WaylandContext`. Must not be used after `WaylandContext` is dropped.
    #[cfg(feature = "dmabuf")]
    pub fn surface_ptr(&self) -> std::ptr::NonNull<std::ffi::c_void> {
        let ptr = self
            .state
            .surface
            .as_ref()
            .expect("wl_surface not yet created")
            .id()
            .as_ptr()
            .cast::<std::ffi::c_void>();
        std::ptr::NonNull::new(ptr).expect("wl_surface must not be null")
    }

    /// Set the XDG toplevel window title, shown by task switchers and bars
    /// (and by server-side decorations, when used).
    ///
    /// The title is buffered and sent on the next Wayland socket flush (i.e.
    /// the next `flush` call or `commit_frame`).
    pub fn set_title(&mut self, title: &str) {
        if let Some(toplevel) = &self.state.xdg_toplevel {
            debug!(title, "setting window title");
            toplevel.set_title(title.to_string());
        }
    }
}

impl AsFd for WaylandContext {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.conn.as_fd()
    }
}

/// Guard returned by [`WaylandContext::prepare_read`] for non-blocking socket
/// reads coordinated by the frontend's `poll()` loop.
pub struct ReadGuard(wayland_client::backend::ReadEventsGuard);

impl ReadGuard {
    /// Read available bytes from the Wayland socket into the queue, treating
    /// `WouldBlock` as a benign wakeup with no new data.
    ///
    /// # Errors
    ///
    /// Returns an I/O error if the Wayland connection failed.
    pub fn read(self) -> io::Result<()> {
        match self.0.read() {
            Ok(_) => Ok(()),
            Err(wayland_client::backend::WaylandError::Io(e))
                if e.kind() == io::ErrorKind::WouldBlock =>
            {
                Ok(())
            }
            Err(e) => Err(io::Error::other(e)),
        }
    }
}

// ── Dispatch implementations ─────────────────────────────────────────────────

impl Dispatch<wl_registry::WlRegistry, ()> for WaylandState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        match interface.as_str() {
            "wl_compositor" => {
                state.compositor = Some(registry.bind(name, version.min(6), qh, ()));
            }
            "wl_shm" => {
                state.wl_shm = Some(registry.bind(name, version.min(1), qh, ()));
            }
            "xdg_wm_base" => {
                state.xdg_wm_base = Some(registry.bind(name, version.min(5), qh, ()));
            }
            "wl_seat" => {
                state.seat = Some(registry.bind(name, version.min(9), qh, ()));
            }
            #[cfg(feature = "decorations")]
            "zxdg_decoration_manager_v1" => {
                info!("compositor supports server-side decorations");
                state.decoration_manager = Some(registry.bind(name, version.min(1), qh, ()));
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_compositor::WlCompositor, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &wl_compositor::WlCompositor,
        _: wl_compositor::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_shm::WlShm, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &wl_shm::WlShm,
        _: wl_shm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &wl_surface::WlSurface,
        _: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for WaylandState {
    fn event(
        _: &mut Self,
        wm_base: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm_base.pong(serial);
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for WaylandState {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if caps.contains(wl_seat::Capability::Keyboard) && state.keyboard.is_none() {
                state.keyboard = Some(seat.get_keyboard(qh, ()));
            }
            if caps.contains(wl_seat::Capability::Pointer) && state.pointer.is_none() {
                state.pointer = Some(seat.get_pointer(qh, ()));
            }
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } => {
                if let Ok(ks) = update_keymap(fd, size) {
                    state.keyboard_state = Some(ks);
                }
            }
            wl_keyboard::Event::Key {
                key,
                state: key_state,
                ..
            } => {
                let sym = if let Some(ks) = state.keyboard_state.as_mut() {
                    if let WEnum::Value(ks_val) = key_state {
                        key_event(ks, key, ks_val)
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(sym) = sym {
                    state.pending_events.push(InputEvent::Key(sym.raw()));
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for WaylandState {
    fn event(
        state: &mut Self,
        pointer: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter {
                surface_x,
                surface_y,
                ..
            } => {
                // Zooming before the first motion anchors on this position.
                state.pointer_pos = (surface_x, surface_y);
            }
            wl_pointer::Event::Leave { .. } => {
                // No release arrives for a press the compositor took away.
                state.pointer_pressed = false;
            }
            wl_pointer::Event::Button {
                button: BTN_LEFT,
                state: WEnum::Value(btn),
                ..
            } => {
                let pressed = btn == wl_pointer::ButtonState::Pressed;
                state.pointer_pressed = pressed;
                state
                    .pending_events
                    .push(InputEvent::PointerButton { pressed });
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                if state.pointer_pressed {
                    let dx = (surface_x - state.pointer_pos.0) as f32;
                    let dy = (surface_y - state.pointer_pos.1) as f32;
                    state
                        .pending_events
                        .push(InputEvent::PointerMotion { dx, dy });
                }
                state.pointer_pos = (surface_x, surface_y);
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
                ..
            } => {
                state.scroll.value += value;
                if pointer.version() < 5 {
                    // No frame events before v5: every axis event stands alone.
                    state.finish_scroll();
                }
            }
            wl_pointer::Event::AxisValue120 {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value120,
            } => {
                *state.scroll.value120.get_or_insert(0) += value120;
            }
            wl_pointer::Event::Frame => state.finish_scroll(),
            _ => {}
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for WaylandState {
    fn event(
        state: &mut Self,
        xdg_surf: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg_surf.ack_configure(serial);
            if let Some(surface) = &state.surface {
                surface.commit();
            }
            state.needs_redraw = true;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } => {
                let w = if width == 0 {
                    state.window_size.0 as i32
                } else {
                    width
                };
                let h = if height == 0 {
                    state.window_size.1 as i32
                } else {
                    height
                };
                let new_size = (w as u32, h as u32);
                if new_size != state.window_size {
                    debug!(width = new_size.0, height = new_size.1, "window resized");
                    state.window_size = new_size;
                }
                state.needs_redraw = true;
            }
            xdg_toplevel::Event::Close => {
                info!("compositor requested window close");
                state.closed = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_shm_pool::WlShmPool, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &wl_shm_pool::WlShmPool,
        _: wl_shm_pool::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_buffer::WlBuffer, usize> for WaylandState {
    fn event(
        state: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        slot: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            state.shm_busy[*slot] = false;
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            state.frame_pending = false;
        }
    }
}

#[cfg(feature = "decorations")]
impl Dispatch<zxdg_decoration_manager_v1::ZxdgDecorationManagerV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
        _: zxdg_decoration_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[cfg(feature = "decorations")]
impl Dispatch<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1,
        _: zxdg_toplevel_decoration_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
