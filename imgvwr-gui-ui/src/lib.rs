//! imgvwr's design system: how an image looks in the window. It takes plain values (an
//! RGBA [`Image`], a [`View`] of it, a [`FilterMethod`]) and draws the frame, on the CPU or,
//! with `gpu-vulkan` or `gpu-gles`, on the GPU with vello. It knows nothing of decoding,
//! the folder being browsed, or the Wayland connection.
//!
//! The viewer draws only the image, so there are no atoms or molecules yet: the renderer
//! is the one piece (docs/ARCHITECTURE.md §4.1).

pub mod renderer;

/// An RGBA8 image, row-major, borrowed: what is drawn.
#[derive(Debug, Clone, Copy)]
pub struct Image<'a> {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width × height` pixels, four bytes each (R, G, B, A).
    ///
    /// The renderers cache work per image, recognising it by this buffer's address and
    /// length: keep an image's buffer in place while it is shown.
    pub pixels: &'a [u8],
}

/// How the image is placed: scaled, then turned clockwise about its centre, centred in
/// the window and shifted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Scale factor (1.0 = one image pixel per window pixel).
    pub scale: f32,
    /// Shift from the centre, in window pixels.
    pub offset: (f32, f32),
    /// Clockwise rotation in degrees: 0, 90, 180 or 270.
    pub rotation: u16,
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

impl Default for View {
    /// One image pixel per window pixel, centred, upright.
    fn default() -> Self {
        Self {
            scale: 1.0,
            offset: (0.0, 0.0),
            rotation: 0,
        }
    }
}
