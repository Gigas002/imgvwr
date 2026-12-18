//! Vello scene construction, source mip cache, transform math, and visible-crop
//! computation for the GPU rasterizer.

#[cfg(test)]
mod tests;

use std::sync::Arc;

use imgvwr_render::mip::{crop_rgba, halve, level_size, mip_level_for_scale};
use imgvwr_render::{FilterMethod, Image, Pixels, View};
use vello::Scene;
use vello::kurbo::{Affine, Point, Rect};
use vello::peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat, ImageQuality};

/// Largest image side vello can place in its image atlas.
pub const MAX_ATLAS_SIDE: u32 = 8192;

/// Extra source pixels kept around a visible crop so filter taps at the
/// window edge read real neighbours instead of clamped edge pixels.
const CROP_MARGIN: f64 = 2.0;

/// Map a [`FilterMethod`] onto vello's image sampling quality.
pub fn image_quality(filter: FilterMethod) -> ImageQuality {
    match filter {
        FilterMethod::Nearest => ImageQuality::Low,
        FilterMethod::Triangle | FilterMethod::Gaussian => ImageQuality::Medium,
        FilterMethod::CatmullRom | FilterMethod::Lanczos3 => ImageQuality::High,
    }
}

/// Transform from source-image pixel space to window pixel space.
pub fn image_transform(src_w: u32, src_h: u32, viewport: &View, dst_w: u32, dst_h: u32) -> Affine {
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

/// Integer pixel rectangle `(x, y, w, h)` inside an image.
pub type CropRect = (u32, u32, u32, u32);

/// Region of an `img_w × img_h` image that lands inside the `dst_w × dst_h`
/// window under `transform`, padded by a small filter margin.
pub fn visible_crop(
    transform: Affine,
    img_w: u32,
    img_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Option<CropRect> {
    let inv = transform.inverse();
    let corners = [
        Point::new(0.0, 0.0),
        Point::new(f64::from(dst_w), 0.0),
        Point::new(0.0, f64::from(dst_h)),
        Point::new(f64::from(dst_w), f64::from(dst_h)),
    ]
    .map(|p| inv * p);
    let bounds = corners
        .iter()
        .skip(1)
        .fold(Rect::from_points(corners[0], corners[0]), |r, &p| {
            r.union_pt(p)
        })
        .inflate(CROP_MARGIN, CROP_MARGIN)
        .intersect(Rect::new(0.0, 0.0, f64::from(img_w), f64::from(img_h)));

    let x0 = bounds.x0.floor().max(0.0) as u32;
    let y0 = bounds.y0.floor().max(0.0) as u32;
    let x1 = (bounds.x1.ceil() as u32).min(img_w);
    let y1 = (bounds.y1.ceil() as u32).min(img_h);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some((x0, y0, x1 - x0, y1 - y0))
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

/// Pre-scaled RGBA8 copies of the current source image, cached as vello
/// [`ImageData`] so unchanged levels are uploaded to the atlas once.
#[derive(Default)]
pub(crate) struct SourceCache {
    key: Option<SourceKey>,
    levels: Vec<ImageData>,
    crop: Option<(u32, CropRect, ImageData)>,
}

impl SourceCache {
    fn prepare(&mut self, src: Image<'_>, filter: FilterMethod) {
        let key = SourceKey::new(src, filter);
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.levels = vec![rgba_image_data(Pixels {
            width: src.width,
            height: src.height,
            data: src.pixels.to_vec(),
        })];
        self.crop = None;
    }

    fn level(&mut self, level: u32, filter: FilterMethod) -> &ImageData {
        while self.levels.len() <= level as usize {
            let prev = self.levels.last().expect("level 0 is always present");
            let next = halve(prev.data.data(), prev.width, prev.height, filter);
            self.levels.push(rgba_image_data(next));
        }
        &self.levels[level as usize]
    }

    fn crop(&mut self, level: u32, rect: CropRect) -> &ImageData {
        let fresh = matches!(&self.crop, Some((l, r, _)) if *l == level && *r == rect);
        if !fresh {
            let src = &self.levels[level as usize];
            let cropped = crop_rgba(src.data.data(), src.width, rect);
            self.crop = Some((level, rect, rgba_image_data(cropped)));
        }
        &self.crop.as_ref().expect("crop was just set").2
    }

    /// Encode the image draw for this frame into `scene`.
    pub(crate) fn encode(
        &mut self,
        scene: &mut Scene,
        src: Image<'_>,
        viewport: &View,
        dst_w: u32,
        dst_h: u32,
        filter: FilterMethod,
    ) {
        scene.reset();
        self.prepare(src, filter);

        let to_window = image_transform(src.width, src.height, viewport, dst_w, dst_h);
        let mut level = mip_level_for_scale(viewport.scale);

        loop {
            let (lw, lh) = level_size(src.width, src.height, level);
            let to_window = to_window
                * Affine::scale_non_uniform(
                    f64::from(src.width) / f64::from(lw),
                    f64::from(src.height) / f64::from(lh),
                );

            let fits_atlas = lw <= MAX_ATLAS_SIDE && lh <= MAX_ATLAS_SIDE;
            let image = self.level(level, filter);
            debug_assert_eq!((image.width, image.height), (lw, lh));

            let (image, transform) = if fits_atlas {
                (image, to_window)
            } else {
                let Some(rect) = visible_crop(to_window, lw, lh, dst_w, dst_h) else {
                    return;
                };
                if rect.2 > MAX_ATLAS_SIDE || rect.3 > MAX_ATLAS_SIDE {
                    level += 1;
                    continue;
                }
                let crop = self.crop(level, rect);
                (
                    crop,
                    to_window * Affine::translate((f64::from(rect.0), f64::from(rect.1))),
                )
            };

            let brush = ImageBrush::new(image.clone()).with_quality(image_quality(filter));
            scene.draw_image(&brush, transform);
            return;
        }
    }
}

fn rgba_image_data(img: Pixels) -> ImageData {
    let (width, height) = (img.width, img.height);
    ImageData {
        data: Blob::new(Arc::new(img.data)),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width,
        height,
    }
}
