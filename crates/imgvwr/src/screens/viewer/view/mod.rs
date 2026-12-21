//! Draws the viewer's frame through the renderer the loop was given: it reads nothing but
//! the view model.

use std::io;

use super::view_model::FrameVm;
use crate::ui::{Renderer, Window};

#[cfg(test)]
mod tests;

/// Draws `vm` on `window` with `renderer`.
///
/// # Errors
///
/// The renderer's or the window's.
pub fn draw(
    vm: &FrameVm<'_>,
    renderer: &mut dyn Renderer,
    window: &mut dyn Window,
) -> io::Result<()> {
    renderer.draw(vm, window)
}
