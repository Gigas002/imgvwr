//! Core engine for the `imgvwr` image viewer.
//!
//! Provides image loading, viewport state management, directory navigation, key bindings,
//! headless viewer sessions, and the ports a frontend is tested through (`clock`, `files`).
//! Decoded images come out as RGBA [`loader::Bitmap`]s.

pub mod async_loader;
pub mod clock;
pub mod files;
pub mod keybinds;
pub mod loader;
pub mod navigator;
pub mod session;
pub mod viewport;
