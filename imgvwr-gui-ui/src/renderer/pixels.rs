//! An owned RGBA8 buffer, for what the renderers compute: scaled copies, crops, levels.

use crate::Image;

/// An owned RGBA8 buffer, row-major.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

#[cfg_attr(any(feature = "gpu-vulkan", feature = "gpu-gles"), allow(dead_code))]
impl Pixels {
    /// Transparent black, `width × height`.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0; width as usize * height as usize * 4],
        }
    }

    /// Sets the pixel at `(x, y)`.
    pub fn put(&mut self, x: u32, y: u32, px: [u8; 4]) {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.data[i..i + 4].copy_from_slice(&px);
    }

    /// The buffer, borrowed as an [`Image`].
    pub fn as_image(&self) -> Image<'_> {
        Image {
            width: self.width,
            height: self.height,
            pixels: &self.data,
        }
    }
}
