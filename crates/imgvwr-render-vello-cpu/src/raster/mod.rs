//! `vello_cpu` image rasterizer with mip-level caching and zero-copy rendering
//! into a premultiplied ARGB8888 destination slice.

#[cfg(test)]
mod tests;

use std::sync::Arc;

use imgvwr_render::mip::{halve, level_size, mip_level_for_scale};
use imgvwr_render::{Color, FilterMethod, Image, Pixels, View};
use vello_cpu::color::AlphaColor;
use vello_cpu::kurbo::{Affine, Rect};
use vello_cpu::peniko::{ImageAlphaType, ImageQuality};
use vello_cpu::{
    Image as VelloImage, ImageSource, PixelMetadata, Pixmap, PixmapMut, RenderContext,
    RenderSettings, Resources,
};

fn image_quality(filter: FilterMethod) -> ImageQuality {
    match filter {
        FilterMethod::Nearest => ImageQuality::Low,
        FilterMethod::Triangle | FilterMethod::Gaussian => ImageQuality::Medium,
        FilterMethod::CatmullRom | FilterMethod::Lanczos3 => ImageQuality::High,
    }
}

fn image_transform(src_w: u32, src_h: u32, viewport: &View, dst_w: u32, dst_h: u32) -> Affine {
    let scale = f64::from(viewport.scale);
    let (w, h) = (f64::from(src_w) * scale, f64::from(src_h) * scale);
    let (rot_w, rot_h) = match viewport.rotation % 360 {
        90 | 270 => (h, w),
        _ => (w, h),
    };
    let left = (f64::from(dst_w) / 2.0 + f64::from(viewport.offset.0) - rot_w / 2.0).round();
    let top = (f64::from(dst_h) / 2.0 + f64::from(viewport.offset.1) - rot_h / 2.0).round();

    Affine::translate((left + rot_w / 2.0, top + rot_h / 2.0))
        * Affine::rotate(f64::from(viewport.rotation).to_radians())
        * Affine::scale(scale)
        * Affine::translate((-f64::from(src_w) / 2.0, -f64::from(src_h) / 2.0))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SourceKey {
    ptr: usize,
    len: usize,
    width: u32,
    height: u32,
    filter: FilterMethod,
}

impl SourceKey {
    fn new(src: Image<'_>, filter: FilterMethod) -> Self {
        Self {
            ptr: src.pixels.as_ptr() as usize,
            len: src.pixels.len(),
            width: src.width,
            height: src.height,
            filter,
        }
    }
}

#[derive(Default)]
struct SourceCache {
    key: Option<SourceKey>,
    /// Lazily built level-0 pixmap; omitted entirely when rendering zoomed-out
    /// mip levels so a 96 MP image never copies level 0 into RAM unless zoomed in.
    level0: Option<Arc<Pixmap>>,
    /// Mip levels 1, 2, 3, ... (index `i` corresponds to mip level `i + 1`).
    mips: Vec<Arc<Pixmap>>,
    /// Straight RGBA8 pixels of the deepest computed mip level (`mips.len()`),
    /// retained only to halve the next deeper level without un-premultiplying.
    deepest_raw: Option<Pixels>,
}

impl SourceCache {
    fn prepare(&mut self, src: Image<'_>, filter: FilterMethod) -> bool {
        if src.width == 0
            || src.height == 0
            || src.width > u32::from(u16::MAX)
            || src.height > u32::from(u16::MAX)
        {
            return false;
        }
        let key = SourceKey::new(src, filter);
        if self.key != Some(key) {
            self.key = Some(key);
            self.level0 = None;
            self.mips.clear();
            self.deepest_raw = None;
        }
        true
    }

    fn level(&mut self, src: Image<'_>, level: u32, filter: FilterMethod) -> Arc<Pixmap> {
        if level == 0 {
            if let Some(p) = &self.level0 {
                return Arc::clone(p);
            }
            let p = make_pixmap(src.width, src.height, src.pixels.to_vec());
            self.level0 = Some(Arc::clone(&p));
            return p;
        }
        let target = level as usize;
        while self.mips.len() < target {
            let next = match &self.deepest_raw {
                Some(prev) => halve(&prev.data, prev.width, prev.height, filter),
                None => halve(src.pixels, src.width, src.height, filter),
            };
            let pixmap = make_pixmap(next.width, next.height, next.data.clone());
            self.mips.push(pixmap);
            self.deepest_raw = Some(next);
        }
        Arc::clone(&self.mips[target - 1])
    }
}

fn make_pixmap(width: u32, height: u32, data: Vec<u8>) -> Arc<Pixmap> {
    let w = u16::try_from(width).expect("checked <= u16::MAX");
    let h = u16::try_from(height).expect("checked <= u16::MAX");
    Arc::new(Pixmap::from_parts(
        data,
        w,
        h,
        PixelMetadata::new(ImageAlphaType::Alpha, true),
    ))
}

/// Stateful `vello_cpu` rasterizer reusing its [`RenderContext`] and mip cache
/// across frames.
pub struct VelloCpuRenderer {
    ctx: Option<RenderContext>,
    resources: Resources,
    source: SourceCache,
}

impl Default for VelloCpuRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl VelloCpuRenderer {
    /// Create a new `vello_cpu` rasterizer.
    pub fn new() -> Self {
        Self {
            ctx: None,
            resources: Resources::new(),
            source: SourceCache::default(),
        }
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
        if dst_w == 0 || dst_h == 0 {
            return;
        }
        let (Ok(w16), Ok(h16)) = (u16::try_from(dst_w), u16::try_from(dst_h)) else {
            let bg = background.to_premul_bgra8();
            for px in dst.as_chunks_mut::<4>().0 {
                px.copy_from_slice(&bg);
            }
            return;
        };

        let needs_new = self
            .ctx
            .as_ref()
            .is_none_or(|c| c.width() != w16 || c.height() != h16);
        if needs_new {
            let threads = std::thread::available_parallelism()
                .map(|n| n.get().saturating_sub(1).min(u16::MAX as usize) as u16)
                .unwrap_or(0);
            let settings = RenderSettings {
                num_threads: threads,
                ..Default::default()
            };
            self.ctx = Some(RenderContext::new_with(w16, h16, settings));
        }

        let ctx = self.ctx.as_mut().expect("context was just created");
        ctx.reset();

        if background.a > 0 {
            ctx.set_transform(Affine::IDENTITY);
            ctx.set_paint(AlphaColor::from_rgba8(
                background.r,
                background.g,
                background.b,
                background.a,
            ));
            ctx.fill_rect(&Rect::new(0.0, 0.0, f64::from(dst_w), f64::from(dst_h)));
        }

        if self.source.prepare(src, filter) {
            let level = mip_level_for_scale(viewport.scale);
            let (lw, lh) = level_size(src.width, src.height, level);
            let pixmap = self.source.level(src, level, filter);

            let to_window = image_transform(src.width, src.height, viewport, dst_w, dst_h)
                * Affine::scale_non_uniform(
                    f64::from(src.width) / f64::from(lw),
                    f64::from(src.height) / f64::from(lh),
                );

            let paint = VelloImage {
                image: ImageSource::Pixmap(pixmap),
                sampler: vello_cpu::peniko::ImageSampler {
                    quality: image_quality(filter),
                    ..Default::default()
                },
            };
            ctx.set_transform(to_window);
            ctx.set_paint(paint);
            ctx.fill_rect(&Rect::new(0.0, 0.0, f64::from(lw), f64::from(lh)));
        }

        ctx.flush();
        let target = PixmapMut::new(w16, h16, dst).expect("dst size verified above");
        ctx.render(target, &mut self.resources);

        // Convert premultiplied RGBA8 in-place to Wayland little-endian ARGB8888 ([B, G, R, A]).
        for px in dst.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
    }

    /// Convenience wrapper allocating a `Vec<u8>` buffer and calling [`Self::render_into`].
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
