//! Core engine for the `imgvwr` image viewer.
//!
//! Provides image loading, viewport state management, directory navigation, key bindings,
//! and the ports a frontend is tested through (`clock`, `files`). It also holds the renderer
//! until it moves to `imgvwr-gui-ui` (docs/PLAN.md). The window is `imgvwr-wayland`'s;
//! config is the `imgvwr` binary's.

pub mod clock;
pub mod files;
pub mod keybinds;
pub mod loader;
pub mod navigator;
pub mod renderer;
pub mod viewport;
