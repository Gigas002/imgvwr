//! Software rendering pipeline: resamples only the visible region when zoomed
//! in, and caches the full scaled copy when zoomed out.

#[cfg(test)]
mod tests;

use imgvwr_render::{Color, FilterMethod, Image, Pixels, View};

/// Premultiply straight RGBA8 `[r, g, b, a]` into premultiplied RGBA8.
#[inline]
fn premultiply(px: [u8; 4]) -> [u8; 4] {
    let a = u16::from(px[3]);
    if a == 255 {
        px
    } else if a == 0 {
        [0, 0, 0, 0]
    } else {
        [
            ((u16::from(px[0]) * a + 127) / 255) as u8,
            ((u16::from(px[1]) * a + 127) / 255) as u8,
            ((u16::from(px[2]) * a + 127) / 255) as u8,
            px[3],
        ]
    }
}

/// Premultiplied RGBA8 `src` composited over premultiplied BGRA8 `bg`, written
/// as little-endian Wayland ARGB8888 (`[B, G, R, A]`).
#[inline]
fn composite_over_bgra(src_premul_rgba: [u8; 4], bg_premul_bgra: [u8; 4]) -> [u8; 4] {
    let [sr, sg, sb, sa] = src_premul_rgba;
    if sa == 255 {
        return [sb, sg, sr, 255];
    }
    if sa == 0 {
        return bg_premul_bgra;
    }
    let inv = u16::from(255 - sa);
    let b = sb.saturating_add(((u16::from(bg_premul_bgra[0]) * inv + 127) / 255) as u8);
    let g = sg.saturating_add(((u16::from(bg_premul_bgra[1]) * inv + 127) / 255) as u8);
    let r = sr.saturating_add(((u16::from(bg_premul_bgra[2]) * inv + 127) / 255) as u8);
    let a = sa.saturating_add(((u16::from(bg_premul_bgra[3]) * inv + 127) / 255) as u8);
    [b, g, r, a]
}

/// The pixel at `(x, y)` of `src`.
fn pixel(src: Image<'_>, x: u32, y: u32) -> [u8; 4] {
    let i = (y as usize * src.width as usize + x as usize) * 4;
    src.pixels[i..i + 4].try_into().expect("four bytes")
}

/// `region` of straight-alpha `src`, copied and premultiplied.
fn crop_premul(src: Image<'_>, region: Region) -> Pixels {
    let stride = src.width as usize * 4;
    let mut data = Vec::with_capacity(region.width() as usize * region.height() as usize * 4);
    for y in region.y0..region.y1 {
        let start = y as usize * stride + region.x0 as usize * 4;
        for px in src.pixels[start..start + region.width() as usize * 4]
            .as_chunks::<4>()
            .0
        {
            data.extend_from_slice(&premultiply(*px));
        }
    }
    Pixels {
        width: region.width(),
        height: region.height(),
        data,
    }
}

/// `region` of already-premultiplied `src`, copied verbatim.
fn crop(src: Image<'_>, region: Region) -> Pixels {
    let stride = src.width as usize * 4;
    let mut data = Vec::with_capacity(region.width() as usize * region.height() as usize * 4);
    for y in region.y0..region.y1 {
        let start = y as usize * stride + region.x0 as usize * 4;
        data.extend_from_slice(&src.pixels[start..start + region.width() as usize * 4]);
    }
    Pixels {
        width: region.width(),
        height: region.height(),
        data,
    }
}

/// `src` turned clockwise by `rotation` (90, 180 or 270).
pub(crate) fn rotate(src: Pixels, rotation: u16) -> Pixels {
    let (w, h) = (src.width, src.height);
    let mut out = match rotation {
        90 | 270 => Pixels::new(h, w),
        180 => Pixels::new(w, h),
        _ => return src,
    };
    for y in 0..h {
        for x in 0..w {
            let p = pixel(src.as_image(), x, y);
            match rotation {
                90 => out.put(h - 1 - y, x, p),
                180 => out.put(w - 1 - x, h - 1 - y, p),
                _ => out.put(y, w - 1 - x, p),
            }
        }
    }
    out
}

/// Pixel rectangle `[x0, x1) × [y0, y1)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Region {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl Region {
    fn width(&self) -> u32 {
        self.x1 - self.x0
    }

    fn height(&self) -> u32 {
        self.y1 - self.y0
    }
}

/// Size of `src` scaled by `scale`.
pub(crate) fn scaled_size(src_w: u32, src_h: u32, scale: f32) -> (u32, u32) {
    let side = |v: u32| ((v as f32) * scale).max(1.0) as u32;
    (side(src_w), side(src_h))
}

/// The region of the unrotated `sw × sh` scaled image that ends up at
/// `visible`, a region of the image after clockwise rotation by `rotation`.
pub(crate) fn unrotated_region(rotation: u16, sw: u32, sh: u32, visible: Region) -> Region {
    let Region { x0, y0, x1, y1 } = visible;
    match rotation {
        90 => Region {
            x0: y0,
            y0: sh - x1,
            x1: y1,
            y1: sh - x0,
        },
        180 => Region {
            x0: sw - x1,
            y0: sh - y1,
            x1: sw - x0,
            y1: sh - y0,
        },
        270 => Region {
            x0: sw - y1,
            y0: x0,
            x1: sw - y0,
            y1: x1,
        },
        _ => visible,
    }
}

/// Kernel and support of `filter`.
fn kernel(filter: FilterMethod) -> (fn(f32) -> f32, f32) {
    fn sinc(t: f32) -> f32 {
        let a = t * std::f32::consts::PI;
        if t == 0.0 { 1.0 } else { a.sin() / a }
    }
    fn nearest(_: f32) -> f32 {
        1.0
    }
    fn triangle(x: f32) -> f32 {
        if x.abs() < 1.0 { 1.0 - x.abs() } else { 0.0 }
    }
    fn catmull_rom(x: f32) -> f32 {
        let (b, c) = (0.0f32, 0.5f32);
        let a = x.abs();
        let k = if a < 1.0 {
            (12.0 - 9.0 * b - 6.0 * c) * a.powi(3)
                + (-18.0 + 12.0 * b + 6.0 * c) * a.powi(2)
                + (6.0 - 2.0 * b)
        } else if a < 2.0 {
            (-b - 6.0 * c) * a.powi(3)
                + (6.0 * b + 30.0 * c) * a.powi(2)
                + (-12.0 * b - 48.0 * c) * a
                + (8.0 * b + 24.0 * c)
        } else {
            0.0
        };
        k / 6.0
    }
    fn gaussian(x: f32) -> f32 {
        let r = 0.5f32;
        ((2.0 * std::f32::consts::PI).sqrt() * r).recip() * (-x.powi(2) / (2.0 * r.powi(2))).exp()
    }
    fn lanczos3(x: f32) -> f32 {
        if x.abs() < 3.0 {
            sinc(x) * sinc(x / 3.0)
        } else {
            0.0
        }
    }
    match filter {
        FilterMethod::Nearest => (nearest, 0.0),
        FilterMethod::Triangle => (triangle, 1.0),
        FilterMethod::CatmullRom => (catmull_rom, 2.0),
        FilterMethod::Gaussian => (gaussian, 3.0),
        FilterMethod::Lanczos3 => (lanczos3, 3.0),
    }
}

struct Taps {
    first: u32,
    weights: Vec<f32>,
}

fn taps(src_len: u32, dst_len: u32, out: std::ops::Range<u32>, filter: FilterMethod) -> Vec<Taps> {
    let (kernel, support) = kernel(filter);
    let ratio = src_len as f32 / dst_len as f32;
    let sratio = if ratio < 1.0 { 1.0 } else { ratio };
    let src_support = support * sratio;
    out.map(|o| {
        let input = (o as f32 + 0.5) * ratio;
        let left = ((input - src_support).floor() as i64).clamp(0, src_len as i64 - 1) as u32;
        let right =
            ((input + src_support).ceil() as i64).clamp(left as i64 + 1, src_len as i64) as u32;
        let input = input - 0.5;
        let mut weights: Vec<f32> = (left..right)
            .map(|i| kernel((i as f32 - input) / sratio))
            .collect();
        let sum: f32 = weights.iter().sum();
        for w in &mut weights {
            *w /= sum;
        }
        Taps {
            first: left,
            weights,
        }
    })
    .collect()
}

/// Pixels `region` of straight-alpha `src` resized to `sw × sh` in
/// premultiplied RGBA8, touching only the source pixels the region needs.
pub(crate) fn resample_region(
    src: Image<'_>,
    sw: u32,
    sh: u32,
    region: Region,
    filter: FilterMethod,
) -> Pixels {
    let (w, h) = (src.width, src.height);
    if (sw, sh) == (w, h) {
        return crop_premul(src, region);
    }

    let rows = taps(h, sh, region.y0..region.y1, filter);
    let cols = taps(w, sw, region.x0..region.x1, filter);
    let cx0 = cols.first().map_or(0, |t| t.first);
    let cx1 = cols
        .iter()
        .map(|t| t.first + t.weights.len() as u32)
        .max()
        .unwrap_or(cx0);
    let ncols = (cx1 - cx0) as usize;

    let mut tmp = vec![[0f32; 4]; rows.len() * ncols];
    for (r, t) in rows.iter().enumerate() {
        let line = &mut tmp[r * ncols..(r + 1) * ncols];
        for (c, acc) in line.iter_mut().enumerate() {
            let x = cx0 + c as u32;
            for (i, wt) in t.weights.iter().enumerate() {
                let p = pixel(src, x, t.first + i as u32);
                let alpha = p[3] as f32 / 255.0;
                let w_rgb = wt * alpha;
                acc[0] += p[0] as f32 * w_rgb;
                acc[1] += p[1] as f32 * w_rgb;
                acc[2] += p[2] as f32 * w_rgb;
                acc[3] += p[3] as f32 * wt;
            }
        }
    }

    let mut out = Pixels::new(region.width(), region.height());
    for (r, line) in tmp.chunks_exact(ncols).enumerate() {
        for (c, t) in cols.iter().enumerate() {
            let mut acc = [0f32; 4];
            let start = (t.first - cx0) as usize;
            for (i, wt) in t.weights.iter().enumerate() {
                let p = line[start + i];
                for k in 0..4 {
                    acc[k] += p[k] * wt;
                }
            }
            let a = acc[3].clamp(0.0, 255.0).round() as u8;
            // Ringing filters (CatmullRom/Lanczos3) can overshoot RGB slightly
            // past alpha; clamp premultiplied RGB to [0, a] so Wayland
            // premultiplied invariants always hold.
            let max_rgb = f32::from(a);
            let px = [
                acc[0].clamp(0.0, max_rgb).round() as u8,
                acc[1].clamp(0.0, max_rgb).round() as u8,
                acc[2].clamp(0.0, max_rgb).round() as u8,
                a,
            ];
            out.put(c as u32, r as u32, px);
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ScaledKey {
    ptr: usize,
    len: usize,
    size: (u32, u32),
    filter: FilterMethod,
}

/// Stateful software rasterizer caching the last zoomed-out image across pans.
#[derive(Default)]
pub struct SwRenderer {
    scaled: Option<(ScaledKey, Pixels)>,
}

impl SwRenderer {
    /// Create a new software rasterizer with an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    fn scaled_region(
        &mut self,
        src: Image<'_>,
        sw: u32,
        sh: u32,
        region: Region,
        filter: FilterMethod,
        zoomed_out: bool,
    ) -> Pixels {
        if !zoomed_out {
            return resample_region(src, sw, sh, region, filter);
        }
        let key = ScaledKey {
            ptr: src.pixels.as_ptr() as usize,
            len: src.pixels.len(),
            size: (sw, sh),
            filter,
        };
        let fresh = matches!(&self.scaled, Some((k, _)) if *k == key);
        if !fresh {
            self.scaled = None;
            let whole = Region {
                x0: 0,
                y0: 0,
                x1: sw,
                y1: sh,
            };
            self.scaled = Some((key, resample_region(src, sw, sh, whole, filter)));
        }
        let (_, scaled) = self.scaled.as_ref().expect("cache was just filled");
        crop(scaled.as_image(), region)
    }

    /// Render `src` over `background` directly into `dst` (Wayland premultiplied
    /// ARGB8888, `dst_w × dst_h × 4` bytes).
    ///
    /// # Panics
    ///
    /// Panics if `dst.len() != dst_w as usize * dst_h as usize * 4`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_into(
        &mut self,
        src: Image<'_>,
        viewport: &View,
        dst_w: u32,
        dst_h: u32,
        filter: FilterMethod,
        background: Color,
        dst: &mut [u8],
    ) {
        assert_eq!(
            dst.len(),
            dst_w as usize * dst_h as usize * 4,
            "destination slice length must match dst_w * dst_h * 4"
        );
        let bg = background.to_premul_bgra8();
        for px in dst.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&bg);
        }
        if src.width == 0 || src.height == 0 || dst_w == 0 || dst_h == 0 {
            return;
        }

        let (sw, sh) = scaled_size(src.width, src.height, viewport.scale);
        let (rot_w, rot_h) = match viewport.rotation {
            90 | 270 => (sh, sw),
            _ => (sw, sh),
        };
        let blit_x = (dst_w as i64 / 2) - (rot_w as i64 / 2) + viewport.offset.0 as i64;
        let blit_y = (dst_h as i64 / 2) - (rot_h as i64 / 2) + viewport.offset.1 as i64;

        let clip = |blit: i64, len: u32, dst_len: u32| {
            let start = (-blit).clamp(0, len as i64) as u32;
            let end = (dst_len as i64 - blit).clamp(0, len as i64) as u32;
            (start, end)
        };
        let (rx0, rx1) = clip(blit_x, rot_w, dst_w);
        let (ry0, ry1) = clip(blit_y, rot_h, dst_h);
        if rx1 <= rx0 || ry1 <= ry0 {
            return;
        }
        let visible = Region {
            x0: rx0,
            y0: ry0,
            x1: rx1,
            y1: ry1,
        };

        let region = unrotated_region(viewport.rotation, sw, sh, visible);
        let pixels = self.scaled_region(src, sw, sh, region, filter, viewport.scale < 1.0);
        let pixels = rotate(pixels, viewport.rotation);
        debug_assert_eq!((pixels.width, pixels.height), (rx1 - rx0, ry1 - ry0));

        let left = (blit_x + rx0 as i64) as usize;
        let top = (blit_y + ry0 as i64) as usize;
        for (row, line) in pixels
            .data
            .chunks_exact(pixels.width as usize * 4)
            .enumerate()
        {
            let start = ((top + row) * dst_w as usize + left) * 4;
            let dst_row = &mut dst[start..start + line.len()];
            for (out, src_px) in dst_row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(line.as_chunks::<4>().0)
            {
                out.copy_from_slice(&composite_over_bgra(*src_px, bg));
            }
        }
    }

    /// Render `src` over `background` into a newly allocated `dst_w × dst_h`
    /// premultiplied ARGB8888 buffer.
    pub fn render(
        &mut self,
        src: Image<'_>,
        viewport: &View,
        dst_w: u32,
        dst_h: u32,
        filter: FilterMethod,
        background: Color,
    ) -> Vec<u8> {
        let mut buf = vec![0u8; dst_w as usize * dst_h as usize * 4];
        self.render_into(src, viewport, dst_w, dst_h, filter, background, &mut buf);
        buf
    }
}

/// Stateless convenience wrapper around [`SwRenderer::render`].
pub fn render(
    src: Image<'_>,
    viewport: &View,
    dst_w: u32,
    dst_h: u32,
    filter: FilterMethod,
    background: Color,
) -> Vec<u8> {
    SwRenderer::new().render(src, viewport, dst_w, dst_h, filter, background)
}
