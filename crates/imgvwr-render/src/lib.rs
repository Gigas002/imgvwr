//! Shared rendering contract for `imgvwr`: plain pixel/view types, color
//! parsing, and mip-level helpers shared by all rasterizer crates
//! (`imgvwr-render-sw`, `imgvwr-render-vello-cpu`, `imgvwr-render-gpu`).
//!
//! This crate has no GPU, Wayland, or image-decoder dependencies.

pub mod color;
pub mod mip;

pub use color::{Color, ColorParseError};
pub use mip::Pixels;

/// An RGBA8 image, row-major, straight (un-premultiplied) alpha.
#[derive(Debug, Clone, Copy)]
pub struct Image<'a> {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width × height` pixels, four bytes each (R, G, B, A).
    ///
    /// Rasterizers cache per-image state by this buffer's address and length:
    /// keep an image's buffer in place while it is displayed.
    pub pixels: &'a [u8],
}

/// How the image is placed: scaled, then turned clockwise about its centre,
/// centred in the window and shifted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Scale factor (1.0 = one image pixel per display pixel).
    pub scale: f32,
    /// Shift from the centre, in display pixels.
    pub offset: (f32, f32),
    /// Clockwise rotation in degrees: 0, 90, 180 or 270.
    pub rotation: u16,
}

impl Default for View {
    /// One image pixel per display pixel, centred, upright.
    fn default() -> Self {
        Self {
            scale: 1.0,
            offset: (0.0, 0.0),
            rotation: 0,
        }
    }
}

/// Scaling filter applied when the image is resized.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilterMethod {
    /// Nearest-neighbour — fastest, pixelated at high zoom.
    Nearest,
    /// Bilinear interpolation.
    Triangle,
    /// Catmull-Rom cubic spline.
    CatmullRom,
    /// Gaussian blur kernel.
    Gaussian,
    /// Lanczos with window 3 — best quality, slowest.
    #[default]
    Lanczos3,
}
