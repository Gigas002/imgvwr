//! xkbcommon keymap, key-event state wrapper, and Wayland key-repeat tracker.
//!
//! [`KeyboardState`] is created from the keymap fd delivered by the
//! `wl_keyboard::keymap` event and updated on every key press/release.
//! [`RepeatTracker`] implements `wl_keyboard.repeat_info` using a caller-owned
//! clock (`Duration`) so repeat scheduling is deterministic and testable.

use std::{io, os::fd::OwnedFd, time::Duration};

use wayland_client::protocol::wl_keyboard;
use xkbcommon::xkb::{
    self, CONTEXT_NO_FLAGS, KEYMAP_COMPILE_NO_FLAGS, KEYMAP_FORMAT_TEXT_V1, KeyDirection, Keycode,
    Keysym,
};

/// Result of feeding one `wl_keyboard::key` event into [`KeyboardState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyTransition {
    /// Key was pressed and resolved to `sym`; `repeats` comes from `xkb_keymap_key_repeats`.
    Pressed {
        /// Resolved XKB keysym.
        sym: Keysym,
        /// Whether this key should auto-repeat while held.
        repeats: bool,
    },
    /// Key was released.
    Released,
}

/// Live xkbcommon context, keymap, and state for the seat keyboard.
pub struct KeyboardState {
    // Kept alive for the lifetime of `keymap` and `state`.
    _context: xkb::Context,
    keymap: xkb::Keymap,
    state: xkb::State,
}

/// Compile a new [`KeyboardState`] from the keymap `fd` and byte `size`
/// received in the `wl_keyboard::keymap` event.
///
/// Takes ownership of `fd`; the caller should not close it separately.
///
/// # Errors
/// Returns an error if reading the keymap or compiling it fails.
pub fn update_keymap(fd: OwnedFd, size: u32) -> io::Result<KeyboardState> {
    let context = xkb::Context::new(CONTEXT_NO_FLAGS);
    let keymap = xkb::Keymap::new_from_string(
        &context,
        read_keymap(fd, size)?,
        KEYMAP_FORMAT_TEXT_V1,
        KEYMAP_COMPILE_NO_FLAGS,
    )
    .ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "xkbcommon keymap compilation failed",
        )
    })?;
    let state = xkb::State::new(&keymap);
    Ok(KeyboardState {
        _context: context,
        keymap,
        state,
    })
}

/// The keymap text the compositor sent: `size` bytes from the start of `fd`. Read at
/// offset 0 (`pread`), so a file offset the compositor shares between clients is neither
/// used nor moved; one copy of a few dozen kilobytes per keymap, where a mapping needed
/// `unsafe`.
pub(crate) fn read_keymap(fd: OwnedFd, size: u32) -> io::Result<String> {
    use std::os::unix::fs::FileExt;

    let mut bytes = vec![0; size as usize];
    std::fs::File::from(fd).read_exact_at(&mut bytes, 0)?;
    // The size counts the text's terminating NUL.
    if let Some(end) = bytes.iter().position(|&b| b == 0) {
        bytes.truncate(end);
    }
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Feed a key event into `keyboard_state` and return its [`KeyTransition`].
///
/// `key` is the raw Linux evdev scancode from the `wl_keyboard::key` event.
/// XKB keycodes are evdev + 8.
pub fn key_event(
    keyboard_state: &mut KeyboardState,
    key: u32,
    key_state: wl_keyboard::KeyState,
) -> Option<KeyTransition> {
    let pressed = match key_state {
        wl_keyboard::KeyState::Pressed => true,
        wl_keyboard::KeyState::Released => false,
        _ => return None,
    };
    let keycode = Keycode::new(key + 8);
    let direction = if pressed {
        KeyDirection::Down
    } else {
        KeyDirection::Up
    };
    keyboard_state.state.update_key(keycode, direction);
    if pressed {
        let sym = keyboard_state.state.key_get_one_sym(keycode);
        if sym != Keysym::NoSymbol {
            let repeats = keyboard_state.keymap.key_repeats(keycode);
            Some(KeyTransition::Pressed { sym, repeats })
        } else {
            None
        }
    } else {
        Some(KeyTransition::Released)
    }
}

/// Compositor key-repeat parameters from `wl_keyboard.repeat_info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepeatInfo {
    /// Repeats per second (`0` disables repeat per the Wayland specification).
    pub rate: i32,
    /// Initial delay before repeating starts, in milliseconds.
    pub delay_ms: i32,
}

impl Default for RepeatInfo {
    fn default() -> Self {
        Self {
            rate: 25,
            delay_ms: 600,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct HeldKey {
    evdev_key: u32,
    sym: u32,
    next_at: Option<Duration>,
}

/// Clock-injected tracker for Wayland client-side key repeat.
#[derive(Debug, Default)]
pub struct RepeatTracker {
    info: RepeatInfo,
    held: Option<HeldKey>,
}

impl RepeatTracker {
    /// Update repeat rate and initial delay from `wl_keyboard.repeat_info`.
    pub fn set_info(&mut self, rate: i32, delay_ms: i32) {
        self.info = RepeatInfo { rate, delay_ms };
        if rate <= 0 {
            self.held = None;
        }
    }

    /// Record a key press; starts tracking repeat if `repeats` is true and
    /// repeat is enabled, otherwise cancels any active repeat.
    pub fn key_pressed(&mut self, evdev_key: u32, sym: u32, repeats: bool) {
        if repeats && self.info.rate > 0 {
            self.held = Some(HeldKey {
                evdev_key,
                sym,
                next_at: None,
            });
        } else {
            self.held = None;
        }
    }

    /// Record a key release; cancels repeat only if it matches the held key.
    pub fn key_released(&mut self, evdev_key: u32) {
        if self.held.is_some_and(|h| h.evdev_key == evdev_key) {
            self.held = None;
        }
    }

    /// Cancel any active repeat (e.g. on `wl_keyboard.leave`).
    pub fn clear(&mut self) {
        self.held = None;
    }

    fn interval(&self) -> Option<Duration> {
        if self.info.rate <= 0 {
            return None;
        }
        let nanos = 1_000_000_000u64 / (self.info.rate as u64);
        Some(Duration::from_nanos(nanos).max(Duration::from_millis(1)))
    }

    fn delay(&self) -> Duration {
        Duration::from_millis(self.info.delay_ms.max(0) as u64)
    }

    /// Duration until the next auto-repeat fires at `now`, or `None` when no
    /// repeating key is held or repeat is disabled.
    pub fn next_repeat_in(&mut self, now: Duration) -> Option<Duration> {
        let _ = self.interval()?;
        let delay = self.delay();
        let held = self.held.as_mut()?;
        let next_at = *held.next_at.get_or_insert(now + delay);
        Some(next_at.saturating_sub(now))
    }

    /// Emit a repeated keysym if one is due at `now`, advancing the schedule.
    pub fn tick(&mut self, now: Duration) -> Option<u32> {
        let interval = self.interval()?;
        let delay = self.delay();
        let held = self.held.as_mut()?;
        let next_at = held.next_at.get_or_insert(now + delay);
        if now >= *next_at {
            *next_at += interval;
            if *next_at <= now {
                *next_at = now + interval;
            }
            Some(held.sym)
        } else {
            None
        }
    }
}
