//! Image loading via `image-rs`.
//!
//! Wraps [`image::open`] with a typed error that distinguishes I/O failures,
//! decode failures, and formats not compiled in via Cargo features.

#[cfg(test)]
mod tests;

use std::path::Path;
#[cfg(any(
    feature = "gif",
    feature = "avif-anim",
    feature = "jxl-anim",
    feature = "webp-anim",
    feature = "apng"
))]
use std::time::Duration;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageError};

/// Errors that can occur when loading an image.
#[derive(Debug)]
pub enum LoadError {
    /// An OS-level I/O error (file not found, permission denied, etc.).
    Io(std::io::Error),
    /// The file was found but could not be decoded.
    Decode(ImageError),
    /// The format is not supported by the currently enabled Cargo features.
    UnsupportedFormat,
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "IO error: {e}"),
            LoadError::Decode(e) => write!(f, "Decode error: {e}"),
            LoadError::UnsupportedFormat => write!(f, "unsupported image format"),
        }
    }
}

impl std::error::Error for LoadError {}

/// A decoded image: RGBA8, row-major, whatever the file held (grey, RGB,
/// 16-bit channels are converted, as drawing them did).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width × height` pixels, four bytes each (R, G, B, A).
    pub pixels: Vec<u8>,
}

impl Bitmap {
    /// The pixel at `(x, y)`, as `[R, G, B, A]`.
    ///
    /// # Panics
    ///
    /// When `(x, y)` is outside the image.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        assert!(
            x < self.width && y < self.height,
            "({x}, {y}) is outside the image"
        );
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.pixels[i..i + 4].try_into().expect("four bytes")
    }

    fn from_image(image: DynamicImage) -> Self {
        let rgba = image.into_rgba8();
        Self {
            width: rgba.width(),
            height: rgba.height(),
            pixels: rgba.into_raw(),
        }
    }
}

/// Load an image from `path`.
///
/// Blocking, single-threaded. Only the first frame is loaded for formats that
/// support animation; subsequent frames are ignored.
pub fn load(path: &Path) -> Result<Bitmap, LoadError> {
    decode(path).map(Bitmap::from_image)
}

fn map_image_err(e: ImageError) -> LoadError {
    match e {
        ImageError::IoError(io_err) => LoadError::Io(io_err),
        ImageError::Unsupported(_) => LoadError::UnsupportedFormat,
        other => LoadError::Decode(other),
    }
}

fn decode(path: &Path) -> Result<DynamicImage, LoadError> {
    #[cfg(feature = "jxl")]
    if path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
        == Some("jxl")
    {
        return load_jxl(path);
    }

    let reader = image::ImageReader::open(path)
        .map_err(LoadError::Io)?
        .with_guessed_format()
        .map_err(LoadError::Io)?;
    let mut decoder = reader.into_decoder().map_err(map_image_err)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder).map_err(map_image_err)?;
    img.apply_orientation(orientation);
    Ok(img)
}

/// A [`jxl::api::JxlParallelRunner`] that spreads work across all available
/// CPU cores using a shared work-stealing counter.
#[cfg(feature = "jxl")]
struct JxlThreadPoolRunner {
    max_threads: usize,
}

#[cfg(feature = "jxl")]
impl Default for JxlThreadPoolRunner {
    fn default() -> Self {
        let max_threads = std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(1);
        Self { max_threads }
    }
}

#[cfg(feature = "jxl")]
impl jxl::api::JxlParallelRunner for JxlThreadPoolRunner {
    fn num_threads(&self) -> usize {
        self.max_threads
    }

    fn run(
        &mut self,
        num: usize,
        fun: &jxl::api::JxlParallelRunnerFun<'_>,
    ) -> jxl::error::Result<()> {
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let num_threads = self.max_threads.min(num);
        if num_threads <= 1 {
            for i in 0..num {
                fun(i)?;
            }
            return Ok(());
        }

        let next_task = AtomicUsize::new(0);
        let error = Mutex::new(None);

        std::thread::scope(|scope| {
            for _ in 0..num_threads {
                scope.spawn(|| {
                    loop {
                        if error.lock().unwrap().is_some() {
                            break;
                        }
                        let task = next_task.fetch_add(1, Ordering::Relaxed);
                        if task >= num {
                            break;
                        }
                        if let Err(e) = fun(task) {
                            error.lock().unwrap().get_or_insert(e);
                            break;
                        }
                    }
                });
            }
        });

        match error.into_inner().unwrap() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

/// Drive `decoder` until it emits an event other than `NeedMoreInput`.
///
/// The whole file is supplied up front, so a `NeedMoreInput` that consumes no
/// further bytes means the file is truncated.
#[cfg(feature = "jxl")]
fn jxl_next_event(
    decoder: &mut jxl::api::JxlDecoder,
    input: &mut &[u8],
    mut buffers: Option<&mut [jxl::api::JxlOutputBuffer<'_>]>,
    runner: &mut JxlThreadPoolRunner,
) -> Result<jxl::api::Event, LoadError> {
    use jxl::api::Event;

    loop {
        let remaining = input.len();
        match decoder
            .process(input, buffers.as_deref_mut(), Some(runner))
            .map_err(jxl_err)?
        {
            Event::NeedMoreInput { .. } if input.is_empty() || input.len() == remaining => {
                return Err(jxl_err(jxl::error::Error::OutOfBounds(0)));
            }
            Event::NeedMoreInput { .. } => {}
            event => return Ok(event),
        }
    }
}

#[cfg(feature = "jxl")]
fn load_jxl(path: &Path) -> Result<DynamicImage, LoadError> {
    use image::{ImageBuffer, Rgba};
    use jxl::api::{Event, JxlDecoder, JxlDecoderOptions, JxlOutputBuffer, JxlPixelFormat};

    let file_bytes = std::fs::read(path).map_err(LoadError::Io)?;
    let mut runner = JxlThreadPoolRunner::default();
    let mut decoder = JxlDecoder::new(JxlDecoderOptions::default());
    let mut input = file_bytes.as_slice();

    // Phase 1 — parse image header → get dimensions
    while !matches!(
        jxl_next_event(&mut decoder, &mut input, None, &mut runner)?,
        Event::BasicInfo
    ) {}

    let basic_info = decoder.basic_info().ok_or(LoadError::UnsupportedFormat)?;
    let (width, height) = basic_info.size;
    let stride = rgba_stride(width, height, MAX_IMAGE_BYTES)?;
    let num_extra = basic_info.extra_channels.len();
    decoder
        .set_pixel_format(JxlPixelFormat::rgba8(num_extra))
        .map_err(jxl_err)?;

    // Phase 2 — parse frame header
    loop {
        match jxl_next_event(&mut decoder, &mut input, None, &mut runner)? {
            Event::FrameHeader => break,
            Event::Complete => return Err(LoadError::UnsupportedFormat),
            _ => {}
        }
    }

    // Phase 3 — decode first frame into an RGBA u8 buffer
    let mut pixel_buf = vec![0u8; height * stride];
    loop {
        let mut out = [JxlOutputBuffer::new(&mut pixel_buf, height, stride)];
        if let Event::FrameComplete { .. } =
            jxl_next_event(&mut decoder, &mut input, Some(&mut out), &mut runner)?
        {
            break;
        }
    }

    ImageBuffer::<Rgba<u8>, _>::from_raw(width as u32, height as u32, pixel_buf)
        .map(DynamicImage::ImageRgba8)
        .ok_or_else(|| {
            use image::error::{DecodingError, ImageFormatHint};
            LoadError::Decode(ImageError::Decoding(DecodingError::new(
                ImageFormatHint::Name("JXL".to_owned()),
                "buffer size mismatch",
            )))
        })
}

/// A decoded animation: one or more frames with per-frame display durations.
#[cfg(any(
    feature = "gif",
    feature = "avif-anim",
    feature = "jxl-anim",
    feature = "webp-anim",
    feature = "apng"
))]
pub struct AnimFrames {
    /// Each frame with how long it shows.
    pub frames: Vec<(Bitmap, Duration)>,
}

#[cfg(any(
    feature = "gif",
    feature = "avif-anim",
    feature = "jxl-anim",
    feature = "webp-anim",
    feature = "apng"
))]
impl AnimFrames {
    fn new(frames: Vec<(DynamicImage, Duration)>) -> Self {
        Self {
            frames: frames
                .into_iter()
                .map(|(image, delay)| (Bitmap::from_image(image), delay))
                .collect(),
        }
    }
}

/// Most memory all decoded frames of one animation may take together.
///
/// Every frame is kept as full-canvas RGBA8, so a small file can describe
/// gigabytes: a 2 MB GIF of forty 8000×8000 frames decodes to 9.5 GiB.
/// Beyond this budget only the first frame is shown.
pub const MAX_ANIMATION_BYTES: usize = 1 << 30;

/// Largest single image the decoders may allocate; matches `image`'s
/// default allocation limit.
pub const MAX_IMAGE_BYTES: usize = 512 << 20;

/// Counts decoded frame bytes against [`MAX_ANIMATION_BYTES`].
#[cfg(any(
    feature = "gif",
    feature = "avif-anim",
    feature = "jxl-anim",
    feature = "webp-anim",
    feature = "apng"
))]
struct FrameBudget {
    used: usize,
    limit: usize,
}

#[cfg(any(
    feature = "gif",
    feature = "avif-anim",
    feature = "jxl-anim",
    feature = "webp-anim",
    feature = "apng"
))]
impl Default for FrameBudget {
    fn default() -> Self {
        Self::with_limit(MAX_ANIMATION_BYTES)
    }
}

#[cfg(any(
    feature = "gif",
    feature = "avif-anim",
    feature = "jxl-anim",
    feature = "webp-anim",
    feature = "apng"
))]
impl FrameBudget {
    fn with_limit(limit: usize) -> Self {
        Self { used: 0, limit }
    }

    /// Account for a `w × h` RGBA8 frame; false once over budget.
    fn admit(&mut self, w: u32, h: u32) -> bool {
        self.used = self
            .used
            .saturating_add((w as usize).saturating_mul(h as usize).saturating_mul(4));
        self.used <= self.limit
    }
}

/// Drop all frames but the first once an animation is over budget.
#[cfg(any(
    feature = "gif",
    feature = "avif-anim",
    feature = "jxl-anim",
    feature = "webp-anim",
    feature = "apng"
))]
fn first_frame_only(path: &Path, mut frames: Vec<(DynamicImage, Duration)>) -> AnimFrames {
    tracing::warn!(
        path = %path.display(),
        limit_mib = MAX_ANIMATION_BYTES >> 20,
        "animation too large to keep in memory; showing its first frame"
    );
    frames.truncate(1);
    AnimFrames::new(frames)
}

/// Decode the frames of an `image` animation within the frame budget, applying
/// `orientation` to each frame.
#[cfg(any(feature = "gif", feature = "webp-anim", feature = "apng"))]
fn collect_budgeted(
    path: &Path,
    frames: image::Frames<'_>,
    mut budget: FrameBudget,
    orientation: Orientation,
) -> Result<AnimFrames, LoadError> {
    let mut out = Vec::new();
    for frame in frames {
        let frame = frame.map_err(|e| match e {
            ImageError::IoError(io_err) => LoadError::Io(io_err),
            other => LoadError::Decode(other),
        })?;
        let (numer, denom) = frame.delay().numer_denom_ms();
        let ms = if denom == 0 {
            10
        } else {
            (numer as u64 / denom as u64).max(10)
        };
        let buffer = frame.into_buffer();
        let over = !budget.admit(buffer.width(), buffer.height());
        if over && !out.is_empty() {
            return Ok(first_frame_only(path, out));
        }
        let mut img = DynamicImage::ImageRgba8(buffer);
        img.apply_orientation(orientation);
        out.push((img, Duration::from_millis(ms)));
    }
    Ok(AnimFrames::new(out))
}

/// An error for an image whose decoded pixels would exceed `limit` bytes.
#[cfg(feature = "jxl")]
fn too_large() -> LoadError {
    use image::error::{LimitError, LimitErrorKind};
    LoadError::Decode(ImageError::Limits(LimitError::from_kind(
        LimitErrorKind::InsufficientMemory,
    )))
}

/// Load an animated GIF from `path`, returning all frames with their display durations.
///
/// Frames with a zero delay are clamped to 10 ms (browser convention).
/// Static GIFs (single frame) are returned as a one-element `AnimFrames`.
#[cfg(feature = "gif")]
pub fn load_gif_frames(path: &Path) -> Result<AnimFrames, LoadError> {
    use std::io::BufReader;

    use image::AnimationDecoder;
    use image::codecs::gif::GifDecoder;

    let file = std::fs::File::open(path).map_err(LoadError::Io)?;
    let mut decoder = GifDecoder::new(BufReader::new(file)).map_err(|e| match e {
        ImageError::IoError(io_err) => LoadError::Io(io_err),
        other => LoadError::Decode(other),
    })?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);

    collect_budgeted(
        path,
        decoder.into_frames(),
        FrameBudget::default(),
        orientation,
    )
}

/// Load an animated WebP from `path`, returning all frames with their display durations.
///
/// Frames with a zero delay are clamped to 10 ms (browser convention).
/// Static WebPs (single frame) are returned as a one-element `AnimFrames`.
#[cfg(feature = "webp-anim")]
pub fn load_webp_anim_frames(path: &Path) -> Result<AnimFrames, LoadError> {
    use std::io::BufReader;

    use image::AnimationDecoder;
    use image::codecs::webp::WebPDecoder;

    let file = std::fs::File::open(path).map_err(LoadError::Io)?;
    let mut decoder = WebPDecoder::new(BufReader::new(file)).map_err(|e| match e {
        ImageError::IoError(io_err) => LoadError::Io(io_err),
        other => LoadError::Decode(other),
    })?;

    if !decoder.has_animation() {
        return Err(LoadError::UnsupportedFormat);
    }

    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);

    collect_budgeted(
        path,
        decoder.into_frames(),
        FrameBudget::default(),
        orientation,
    )
}

/// Load an animated PNG (APNG) from `path`, returning all frames with their display durations.
///
/// Returns `Err(LoadError::UnsupportedFormat)` for plain (non-animated) PNGs so
/// callers can fall back to `load()`.
#[cfg(feature = "apng")]
pub fn load_apng_frames(path: &Path) -> Result<AnimFrames, LoadError> {
    use std::io::BufReader;

    use image::AnimationDecoder;
    use image::codecs::png::PngDecoder;

    let file = std::fs::File::open(path).map_err(LoadError::Io)?;
    let mut decoder = PngDecoder::new(BufReader::new(file)).map_err(|e| match e {
        ImageError::IoError(io_err) => LoadError::Io(io_err),
        other => LoadError::Decode(other),
    })?;

    let is_apng = decoder.is_apng().map_err(|e| match e {
        ImageError::IoError(io_err) => LoadError::Io(io_err),
        other => LoadError::Decode(other),
    })?;

    if !is_apng {
        return Err(LoadError::UnsupportedFormat);
    }

    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);

    let apng = decoder.apng().map_err(|e| match e {
        ImageError::IoError(io_err) => LoadError::Io(io_err),
        other => LoadError::Decode(other),
    })?;

    collect_budgeted(
        path,
        apng.into_frames(),
        FrameBudget::default(),
        orientation,
    )
}

/// Load an animated AVIF sequence from `path`.
///
/// Parses the ISOBMFF container with `mp4parse`, extracts per-frame AV1 OBU
/// data, decodes each frame with `dav1d`, and converts YUV → RGBA.
/// Returns `Err(LoadError::UnsupportedFormat)` when no AV1 video track is found
/// (e.g. a static AVIF stored as an image item rather than a video sequence).
#[cfg(feature = "avif-anim")]
pub fn load_avif_anim_frames(path: &Path) -> Result<AnimFrames, LoadError> {
    use std::io::Cursor;

    use mp4parse::unstable::{CheckedInteger, create_sample_table};
    use mp4parse::{SampleEntry, TrackType, VideoCodecSpecific, read_mp4};

    let file_bytes = std::fs::read(path).map_err(LoadError::Io)?;

    let mut cursor = Cursor::new(&file_bytes);
    let ctx = read_mp4(&mut cursor).map_err(|e| avif_anim_container_err(format!("{e:?}")))?;

    // Find the first AV1 video track.
    let track = ctx
        .tracks
        .iter()
        .find(|t| {
            matches!(t.track_type, TrackType::Video | TrackType::Picture)
                && t.stsd.as_ref().is_some_and(|stsd| {
                    stsd.descriptions.iter().any(|d| {
                        matches!(
                            d,
                            SampleEntry::Video(v)
                                if matches!(v.codec_specific, VideoCodecSpecific::AV1Config(_))
                        )
                    })
                })
        })
        .ok_or(LoadError::UnsupportedFormat)?;

    // Extract the AV1 Sequence Header OBU from the av1C box.
    let config_obus: Vec<u8> = track
        .stsd
        .as_ref()
        .and_then(|stsd| {
            stsd.descriptions.iter().find_map(|d| {
                if let SampleEntry::Video(v) = d
                    && let VideoCodecSpecific::AV1Config(av1c) = &v.codec_specific
                {
                    return Some(av1c.config_obus().to_vec());
                }
                None
            })
        })
        .unwrap_or_default();

    let timescale = track.timescale.as_ref().map(|ts| ts.0).unwrap_or(90_000);

    let sample_table =
        create_sample_table(track, CheckedInteger(0)).ok_or(LoadError::UnsupportedFormat)?;

    if sample_table.is_empty() {
        return Err(LoadError::UnsupportedFormat);
    }

    let mut settings = dav1d::Settings::new();
    // Single-threaded ensures each send_data immediately produces a picture.
    settings.set_n_threads(1);
    let mut decoder = dav1d::Decoder::with_settings(&settings)
        .map_err(|e| avif_anim_decode_err(format!("decoder init: {e:?}")))?;

    let mut frames = Vec::with_capacity(sample_table.len());
    let mut budget = FrameBudget::default();

    for indice in sample_table.iter() {
        let start = indice.start_offset.0 as usize;
        let end = indice.end_offset.0 as usize;
        if start >= file_bytes.len() || end > file_bytes.len() || start >= end {
            continue;
        }

        // Prepend the Sequence Header OBU so each frame is self-contained.
        let mut obu = config_obus.clone();
        obu.extend_from_slice(&file_bytes[start..end]);

        decoder
            .send_data(obu, None, None, None)
            .map_err(|e| avif_anim_decode_err(format!("send_data: {e:?}")))?;

        let picture = decoder
            .get_picture()
            .map_err(|e| avif_anim_decode_err(format!("get_picture: {e:?}")))?;

        if !budget.admit(picture.width(), picture.height()) && !frames.is_empty() {
            return Ok(first_frame_only(path, frames));
        }
        let img = yuv_to_rgba(&picture)?;

        let ticks = (indice.end_composition.0 - indice.start_composition.0).max(0) as u64;
        let ms = (ticks * 1000).checked_div(timescale).unwrap_or(100).max(10);

        frames.push((img, Duration::from_millis(ms)));
    }

    if frames.is_empty() {
        return Err(LoadError::UnsupportedFormat);
    }

    Ok(AnimFrames::new(frames))
}

#[cfg(feature = "avif-anim")]
fn yuv_to_rgba(picture: &dav1d::Picture) -> Result<DynamicImage, LoadError> {
    use dav1d::pixel::YUVRange;
    use dav1d::{PixelLayout, PlanarImageComponent};

    let width = picture.width() as usize;
    let height = picture.height() as usize;
    let full_range = picture.color_range() == YUVRange::Full;

    let y_plane = picture.plane(PlanarImageComponent::Y);
    let stride_y = picture.stride(PlanarImageComponent::Y) as usize;

    let mut pixels = vec![0u8; width * height * 4];

    match picture.pixel_layout() {
        PixelLayout::I400 => {
            for row in 0..height {
                for col in 0..width {
                    let y = scale_y(y_plane[row * stride_y + col], full_range);
                    let v = y.clamp(0.0, 255.0) as u8;
                    let idx = (row * width + col) * 4;
                    pixels[idx] = v;
                    pixels[idx + 1] = v;
                    pixels[idx + 2] = v;
                    pixels[idx + 3] = 255;
                }
            }
        }
        PixelLayout::I420 => {
            let u_plane = picture.plane(PlanarImageComponent::U);
            let v_plane = picture.plane(PlanarImageComponent::V);
            let stride_uv = picture.stride(PlanarImageComponent::U) as usize;
            for row in 0..height {
                for col in 0..width {
                    let y = scale_y(y_plane[row * stride_y + col], full_range);
                    let u = scale_uv(u_plane[(row / 2) * stride_uv + col / 2], full_range);
                    let v = scale_uv(v_plane[(row / 2) * stride_uv + col / 2], full_range);
                    write_rgb(&mut pixels, row, col, width, bt709(y, u, v));
                }
            }
        }
        PixelLayout::I422 => {
            let u_plane = picture.plane(PlanarImageComponent::U);
            let v_plane = picture.plane(PlanarImageComponent::V);
            let stride_uv = picture.stride(PlanarImageComponent::U) as usize;
            for row in 0..height {
                for col in 0..width {
                    let y = scale_y(y_plane[row * stride_y + col], full_range);
                    let u = scale_uv(u_plane[row * stride_uv + col / 2], full_range);
                    let v = scale_uv(v_plane[row * stride_uv + col / 2], full_range);
                    write_rgb(&mut pixels, row, col, width, bt709(y, u, v));
                }
            }
        }
        PixelLayout::I444 => {
            let u_plane = picture.plane(PlanarImageComponent::U);
            let v_plane = picture.plane(PlanarImageComponent::V);
            let stride_uv = picture.stride(PlanarImageComponent::U) as usize;
            for row in 0..height {
                for col in 0..width {
                    let y = scale_y(y_plane[row * stride_y + col], full_range);
                    let u = scale_uv(u_plane[row * stride_uv + col], full_range);
                    let v = scale_uv(v_plane[row * stride_uv + col], full_range);
                    write_rgb(&mut pixels, row, col, width, bt709(y, u, v));
                }
            }
        }
    }

    image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(width as u32, height as u32, pixels)
        .map(DynamicImage::ImageRgba8)
        .ok_or_else(|| avif_anim_decode_err("buffer size mismatch".into()))
}

#[cfg(feature = "avif-anim")]
#[inline]
fn scale_y(raw: u8, full_range: bool) -> f32 {
    if full_range {
        raw as f32
    } else {
        (raw as f32 - 16.0) * (255.0 / 219.0)
    }
}

#[cfg(feature = "avif-anim")]
#[inline]
fn scale_uv(raw: u8, full_range: bool) -> f32 {
    if full_range {
        raw as f32 - 128.0
    } else {
        (raw as f32 - 128.0) * (255.0 / 224.0)
    }
}

// BT.709 YCbCr → RGB
#[cfg(feature = "avif-anim")]
#[inline]
fn bt709(y: f32, u: f32, v: f32) -> (u8, u8, u8) {
    (
        (y + 1.5748 * v).clamp(0.0, 255.0) as u8,
        (y - 0.1873 * u - 0.4681 * v).clamp(0.0, 255.0) as u8,
        (y + 1.8556 * u).clamp(0.0, 255.0) as u8,
    )
}

#[cfg(feature = "avif-anim")]
#[inline]
fn write_rgb(pixels: &mut [u8], row: usize, col: usize, width: usize, rgb: (u8, u8, u8)) {
    let idx = (row * width + col) * 4;
    pixels[idx] = rgb.0;
    pixels[idx + 1] = rgb.1;
    pixels[idx + 2] = rgb.2;
    pixels[idx + 3] = 255;
}

#[cfg(feature = "avif-anim")]
fn avif_anim_container_err(msg: String) -> LoadError {
    use image::error::{DecodingError, ImageFormatHint};
    LoadError::Decode(ImageError::Decoding(DecodingError::new(
        ImageFormatHint::Name("AVIF-anim".to_owned()),
        msg,
    )))
}

#[cfg(feature = "avif-anim")]
fn avif_anim_decode_err(msg: String) -> LoadError {
    use image::error::{DecodingError, ImageFormatHint};
    LoadError::Decode(ImageError::Decoding(DecodingError::new(
        ImageFormatHint::Name("AVIF-anim".to_owned()),
        msg,
    )))
}

/// Load all frames from an animated JXL file.
///
/// Returns `Err(LoadError::UnsupportedFormat)` when the file has no animation header
/// (i.e. it is a still image), allowing callers to fall back to `load()`.
#[cfg(feature = "jxl-anim")]
pub fn load_jxl_anim_frames(path: &Path) -> Result<AnimFrames, LoadError> {
    use image::{ImageBuffer, Rgba};
    use jxl::api::{Event, JxlDecoder, JxlDecoderOptions, JxlOutputBuffer, JxlPixelFormat};

    let file_bytes = std::fs::read(path).map_err(LoadError::Io)?;
    let mut runner = JxlThreadPoolRunner::default();
    let mut decoder = JxlDecoder::new(JxlDecoderOptions::default());
    let mut input = file_bytes.as_slice();

    while !matches!(
        jxl_next_event(&mut decoder, &mut input, None, &mut runner)?,
        Event::BasicInfo
    ) {}

    let basic_info = decoder.basic_info().ok_or(LoadError::UnsupportedFormat)?;
    if basic_info.animation.is_none() {
        return Err(LoadError::UnsupportedFormat);
    }

    let (width, height) = basic_info.size;
    let stride = rgba_stride(width, height, MAX_IMAGE_BYTES)?;
    // Fold all extra channels (e.g. separate alpha) into the RGBA output by
    // marking them as None (no separate buffer).
    let num_extra = basic_info.extra_channels.len();
    decoder
        .set_pixel_format(JxlPixelFormat::rgba8(num_extra))
        .map_err(jxl_err)?;
    let mut frames = Vec::new();
    let mut budget = FrameBudget::default();

    loop {
        // Parse frame header
        match jxl_next_event(&mut decoder, &mut input, None, &mut runner)? {
            Event::FrameHeader => {}
            Event::Complete => break,
            _ => continue,
        }

        let duration_ms = decoder
            .frame_header()
            .and_then(|h| h.duration)
            .unwrap_or(100.0);
        let duration = Duration::from_millis((duration_ms.max(10.0)) as u64);

        if !budget.admit(width as u32, height as u32) && !frames.is_empty() {
            return Ok(first_frame_only(path, frames));
        }

        // Decode pixels
        let mut pixel_buf = vec![0u8; height * stride];
        let has_more_frames = loop {
            let mut out = [JxlOutputBuffer::new(&mut pixel_buf, height, stride)];
            if let Event::FrameComplete { has_more_frames } =
                jxl_next_event(&mut decoder, &mut input, Some(&mut out), &mut runner)?
            {
                break has_more_frames;
            }
        };

        let img = ImageBuffer::<Rgba<u8>, _>::from_raw(width as u32, height as u32, pixel_buf)
            .map(DynamicImage::ImageRgba8)
            .ok_or_else(|| jxl_anim_err("buffer size mismatch"))?;

        frames.push((img, duration));

        if !has_more_frames {
            break;
        }
    }

    if frames.is_empty() {
        return Err(LoadError::UnsupportedFormat);
    }

    Ok(AnimFrames::new(frames))
}

#[cfg(feature = "jxl-anim")]
fn jxl_anim_err(msg: &str) -> LoadError {
    use image::error::{DecodingError, ImageFormatHint};
    LoadError::Decode(ImageError::Decoding(DecodingError::new(
        ImageFormatHint::Name("JXL-anim".to_owned()),
        msg.to_owned(),
    )))
}

/// Row length of a `width × height` RGBA8 buffer, refusing sizes over
/// `limit` bytes before anything is allocated (dimensions come straight
/// from the file header).
#[cfg(feature = "jxl")]
fn rgba_stride(width: usize, height: usize, limit: usize) -> Result<usize, LoadError> {
    let stride = width.checked_mul(4).ok_or_else(too_large)?;
    match stride.checked_mul(height) {
        Some(total) if total <= limit => Ok(stride),
        _ => Err(too_large()),
    }
}

#[cfg(feature = "jxl")]
fn jxl_err(e: jxl::error::Error) -> LoadError {
    use image::error::{DecodingError, ImageFormatHint};
    LoadError::Decode(ImageError::Decoding(DecodingError::new(
        ImageFormatHint::Name("JXL".to_owned()),
        e.to_string(),
    )))
}
