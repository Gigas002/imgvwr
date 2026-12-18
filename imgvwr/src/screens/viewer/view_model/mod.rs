//! What the viewer draws, built from its state: the frame on screen, how it is placed,
//! the filter, and the window's size. The screen must be fitted to the window first
//! ([`super::ViewerScreen::fit`]).

use imgvwr_gui_ui::{FilterMethod, Image, View};

use super::ViewerScreen;

#[cfg(test)]
mod tests;

/// One frame to draw.
#[derive(Debug, Clone, Copy)]
pub struct FrameVm<'a> {
    /// The image, as the design system draws it.
    pub image: Image<'a>,
    /// How it is placed.
    pub view: View,
    /// The filter: the configured one when antialiasing, else the nearest pixel.
    pub filter: FilterMethod,
    /// The window's size.
    pub size: (u32, u32),
}

/// The frame `screen` shows in a window of `size`.
pub fn build(screen: &ViewerScreen, size: (u32, u32)) -> FrameVm<'_> {
    let bitmap = screen.session.current_bitmap();
    let viewport = &screen.session.viewport;
    FrameVm {
        image: Image {
            width: bitmap.width,
            height: bitmap.height,
            pixels: &bitmap.pixels,
        },
        view: View {
            scale: viewport.scale,
            offset: viewport.offset,
            rotation: viewport.rotation,
        },
        filter: if screen.options.antialiasing {
            screen.options.filter
        } else {
            FilterMethod::Nearest
        },
        size,
    }
}
