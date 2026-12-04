//! Core engine for the `imgvwr` image viewer.
//!
//! Provides image loading, viewport state management, directory navigation, key bindings,
//! and the ports a frontend is tested through (`clock`, `files`). It also holds the Wayland
//! connection and the renderer until they move to `imgvwr-wayland` and `imgvwr-gui-ui`
//! (docs/PLAN.md). Config is the `imgvwr` binary's.

pub mod clock;
pub mod files;
pub mod keybinds;
pub mod loader;
pub mod navigator;
pub mod renderer;
pub mod viewport;
pub mod wayland;
