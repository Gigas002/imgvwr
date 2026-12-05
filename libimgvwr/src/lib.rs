//! Core engine for the `imgvwr` image viewer.
//!
//! Provides image loading, viewport state management, directory navigation, key bindings,
//! and the ports a frontend is tested through (`clock`, `files`). Decoded images come out
//! as RGBA [`loader::Bitmap`]s. The window is `imgvwr-wayland`'s, drawing is
//! `imgvwr-gui-ui`'s, config is the `imgvwr` binary's.

pub mod clock;
pub mod files;
pub mod keybinds;
pub mod loader;
pub mod navigator;
pub mod viewport;
