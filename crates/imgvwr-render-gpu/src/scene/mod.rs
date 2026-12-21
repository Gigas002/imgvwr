//! `vello_gpu` scene construction, GPU texture mip cache, transform math, and
//! visible-crop fallback for images exceeding the hardware texture size limit.

#[cfg(test)]
mod tests;

use imgvwr_render::mip::{crop_rgba, halve, level_size, mip_level_for_scale};
use imgvwr_render::{FilterMethod, Image, Pixels, View};
use vello_gpu::kurbo::{Affine, Point, Rect};
use vello_gpu::peniko::{ImageQuality, ImageSampler};
use vello_gpu::{
    Image as VelloImage, ImageSource, Scene, TextureBindings, TextureId, TextureRegion,
};

/// Extra source pixels kept around a visible crop so filter taps at the
/// window edge read real neighbours instead of clamped edge pixels.
const CROP_MARGIN: f64 = 2.0;

/// Map a [`FilterMethod`] onto `vello_gpu`'s image sampling quality.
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

struct UploadedTexture {
    id: TextureId,
    _texture: wgpu::Texture,
}

struct UploadedCrop {
    level: u32,
    rect: CropRect,
    id: TextureId,
    _texture: wgpu::Texture,
}

/// GPU-side mip texture cache for the current source image.
///
/// Level 0 is never copied into persistent CPU RAM: straight pixels are
/// uploaded directly (or premultiplied in a transient buffer when the image
/// has transparency) to a `wgpu::Texture` and bound via [`TextureBindings`].
pub(crate) struct SourceCache {
    key: Option<SourceKey>,
    /// Straight RGBA8 pixels for mip levels 1, 2, ... (index `i` is level `i + 1`).
    mip_raw: Vec<Pixels>,
    /// Uploaded GPU textures for mip levels 0, 1, 2, ... (lazily populated).
    levels: Vec<Option<UploadedTexture>>,
    /// Uploaded visible-crop texture when a level exceeds hardware texture limits.
    crop: Option<UploadedCrop>,
    bindings: TextureBindings,
    next_id: u64,
}

impl Default for SourceCache {
    fn default() -> Self {
        Self {
            key: None,
            mip_raw: Vec::new(),
            levels: Vec::new(),
            crop: None,
            bindings: TextureBindings::new(),
            next_id: 1,
        }
    }
}

impl SourceCache {
    fn alloc_id(&mut self) -> TextureId {
        let id = TextureId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    fn prepare(&mut self, src: Image<'_>, filter: FilterMethod) {
        let key = SourceKey::new(src, filter);
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        self.mip_raw.clear();
        self.levels.clear();
        self.crop = None;
        self.bindings = TextureBindings::new();
    }

    fn ensure_mip_raw(&mut self, src: Image<'_>, level: u32, filter: FilterMethod) {
        let needed = level as usize;
        while self.mip_raw.len() < needed {
            let next = match self.mip_raw.last() {
                Some(prev) => halve(&prev.data, prev.width, prev.height, filter),
                None => halve(src.pixels, src.width, src.height, filter),
            };
            self.mip_raw.push(next);
        }
    }

    fn level_pixels<'a>(&'a self, src: Image<'a>, level: u32) -> (u32, u32, &'a [u8]) {
        if level == 0 {
            (src.width, src.height, src.pixels)
        } else {
            let p = &self.mip_raw[level as usize - 1];
            (p.width, p.height, &p.data)
        }
    }

    fn ensure_uploaded_level(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        src: Image<'_>,
        level: u32,
        filter: FilterMethod,
    ) -> TextureId {
        let idx = level as usize;
        if self.levels.len() <= idx {
            self.levels.resize_with(idx + 1, || None);
        }
        if let Some(uploaded) = &self.levels[idx] {
            return uploaded.id;
        }
        if level > 0 {
            self.ensure_mip_raw(src, level, filter);
        }
        let (w, h, pixels) = self.level_pixels(src, level);
        let tex = upload_premultiplied(device, queue, w, h, pixels);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let id = self.alloc_id();
        self.bindings.insert(id, view);
        self.levels[idx] = Some(UploadedTexture { id, _texture: tex });
        id
    }

    fn ensure_uploaded_crop(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        src: Image<'_>,
        level: u32,
        rect: CropRect,
        filter: FilterMethod,
    ) -> TextureId {
        if let Some(existing) = &self.crop
            && existing.level == level
            && existing.rect == rect
        {
            return existing.id;
        }
        if let Some(old) = self.crop.take() {
            self.bindings.remove(old.id);
        }
        if level > 0 {
            self.ensure_mip_raw(src, level, filter);
        }
        let (lw, _lh, pixels) = self.level_pixels(src, level);
        let cropped = crop_rgba(pixels, lw, rect);
        let tex = upload_premultiplied(device, queue, cropped.width, cropped.height, &cropped.data);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let id = self.alloc_id();
        self.bindings.insert(id, view);
        self.crop = Some(UploadedCrop {
            level,
            rect,
            id,
            _texture: tex,
        });
        id
    }

    pub(crate) fn bindings(&self) -> &TextureBindings {
        &self.bindings
    }

    /// Encode the image draw for this frame into `scene` and ensure its texture
    /// is uploaded and bound in [`Self::bindings`].
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn encode(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scene: &mut Scene,
        src: Image<'_>,
        viewport: &View,
        dst_w: u32,
        dst_h: u32,
        filter: FilterMethod,
    ) {
        scene.reset();
        if src.width == 0 || src.height == 0 {
            return;
        }
        self.prepare(src, filter);

        let max_dim = device.limits().max_texture_dimension_2d;
        let to_window = image_transform(src.width, src.height, viewport, dst_w, dst_h);
        let mut level = mip_level_for_scale(viewport.scale);

        loop {
            let (lw, lh) = level_size(src.width, src.height, level);
            let to_window = to_window
                * Affine::scale_non_uniform(
                    f64::from(src.width) / f64::from(lw),
                    f64::from(src.height) / f64::from(lh),
                );

            let fits_texture = lw <= max_dim && lh <= max_dim;
            let (tex_id, draw_w, draw_h, transform) = if fits_texture {
                let id = self.ensure_uploaded_level(device, queue, src, level, filter);
                (id, lw, lh, to_window)
            } else {
                let Some(rect) = visible_crop(to_window, lw, lh, dst_w, dst_h) else {
                    return;
                };
                if rect.2 > max_dim || rect.3 > max_dim {
                    if lw <= 1 && lh <= 1 {
                        return;
                    }
                    level += 1;
                    continue;
                }
                let id = self.ensure_uploaded_crop(device, queue, src, level, rect, filter);
                (
                    id,
                    rect.2,
                    rect.3,
                    to_window * Affine::translate((f64::from(rect.0), f64::from(rect.1))),
                )
            };

            scene.set_transform(transform);
            scene.set_paint(VelloImage {
                image: ImageSource::external_texture(tex_id, TextureRegion::Full, false),
                sampler: ImageSampler {
                    quality: image_quality(filter),
                    ..Default::default()
                },
            });
            scene.fill_rect(&Rect::new(0.0, 0.0, f64::from(draw_w), f64::from(draw_h)));
            return;
        }
    }
}

/// Upload straight RGBA8 pixels to a `wgpu::Texture` in premultiplied RGBA8
/// format as required by `vello_gpu::TextureBindings`.
fn upload_premultiplied(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    straight_rgba: &[u8],
) -> wgpu::Texture {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("imgvwr_source_texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });

    let has_alpha = straight_rgba
        .as_chunks::<4>()
        .0
        .iter()
        .any(|px| px[3] < 255);
    let owned_premul: Option<Vec<u8>> = if has_alpha {
        let mut buf = straight_rgba.to_vec();
        for px in buf.as_chunks_mut::<4>().0 {
            let a = px[3];
            if a == 0 {
                *px = [0, 0, 0, 0];
            } else if a < 255 {
                let af = u16::from(a);
                px[0] = ((u16::from(px[0]) * af + 127) / 255) as u8;
                px[1] = ((u16::from(px[1]) * af + 127) / 255) as u8;
                px[2] = ((u16::from(px[2]) * af + 127) / 255) as u8;
            }
        }
        Some(buf)
    } else {
        None
    };

    let upload = owned_premul.as_deref().unwrap_or(straight_rgba);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        upload,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    tex
}
