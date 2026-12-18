//! Owned RGBA8 pixel buffer and mip-chain helpers shared across rasterizers.

#[cfg(test)]
mod tests;

use crate::{FilterMethod, Image};

/// An owned RGBA8 buffer, row-major.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width × height × 4` RGBA8 bytes.
    pub data: Vec<u8>,
}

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

/// Pick the pre-scaled level for `scale`: the smallest level that is still at
/// least as large as the on-screen image, so downstream rasterizers only ever
/// minify by less than 2×. Level `n` is the source halved `n` times.
pub fn mip_level_for_scale(scale: f32) -> u32 {
    if scale >= 1.0 || scale <= 0.0 {
        return 0;
    }
    (1.0 / f64::from(scale)).log2().floor() as u32
}

/// Dimensions of level `n` for a `width × height` source: each level halves
/// the previous one, rounding up, matching [`halve`].
pub fn level_size(width: u32, height: u32, level: u32) -> (u32, u32) {
    let shrink = |mut v: u32| {
        for _ in 0..level.min(32) {
            v = v.div_ceil(2).max(1);
        }
        v
    };
    (shrink(width), shrink(height))
}

/// Halve RGBA8 `src` (`width × height`) in both directions, rounding up.
///
/// Each output pixel averages its 2×2 source block (a box filter, the usual
/// mipmap filter), or takes the block's top-left pixel for
/// [`FilterMethod::Nearest`] so pixel art stays crisp. Odd edges reuse their
/// last row or column.
pub fn halve(src: &[u8], width: u32, height: u32, filter: FilterMethod) -> Pixels {
    let (w, h) = (width as usize, height as usize);
    let (nw, nh) = (w.div_ceil(2).max(1), h.div_ceil(2).max(1));
    let stride = w * 4;
    let mut out = vec![0u8; nw * nh * 4];
    for (y, row) in out.chunks_exact_mut(nw * 4).enumerate() {
        let r0 = &src[(2 * y).min(h - 1) * stride..][..stride];
        let r1 = &src[(2 * y + 1).min(h - 1) * stride..][..stride];
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x0, x1) = ((2 * x).min(w - 1) * 4, (2 * x + 1).min(w - 1) * 4);
            if filter == FilterMethod::Nearest {
                px.copy_from_slice(&r0[x0..x0 + 4]);
            } else {
                let a0 = u32::from(r0[x0 + 3]);
                let a1 = u32::from(r0[x1 + 3]);
                let a2 = u32::from(r1[x0 + 3]);
                let a3 = u32::from(r1[x1 + 3]);
                let a_sum = a0 + a1 + a2 + a3;
                if let Some(denom) = std::num::NonZeroU32::new(a_sum) {
                    let half = a_sum / 2;
                    for c in 0..3 {
                        let sum = u32::from(r0[x0 + c]) * a0
                            + u32::from(r0[x1 + c]) * a1
                            + u32::from(r1[x0 + c]) * a2
                            + u32::from(r1[x1 + c]) * a3;
                        px[c] = ((sum + half) / denom).min(255) as u8;
                    }
                    px[3] = ((a_sum + 2) / 4) as u8;
                } else {
                    *px = [0, 0, 0, 0];
                }
            }
        }
    }
    Pixels {
        width: nw as u32,
        height: nh as u32,
        data: out,
    }
}

/// Copy rectangle `(x, y, w, h)` out of RGBA8 `src` (`src_w` pixels wide).
pub fn crop_rgba(src: &[u8], src_w: u32, (x, y, w, h): (u32, u32, u32, u32)) -> Pixels {
    let stride = src_w as usize * 4;
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for row in y..y + h {
        let start = row as usize * stride + x as usize * 4;
        out.extend_from_slice(&src[start..start + w as usize * 4]);
    }
    Pixels {
        width: w,
        height: h,
        data: out,
    }
}
