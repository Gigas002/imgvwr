//! GPU rendering context owning the `wgpu` device, queue, vello renderer,
//! source cache, render target, and optional Vulkan swapchain.

#[cfg(test)]
mod tests;

use imgvwr_render::{Color, FilterMethod, Image, View};
use vello::peniko::Color as VelloColor;
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene};

fn to_vello_color(c: Color) -> VelloColor {
    VelloColor::from_rgba8(c.r, c.g, c.b, c.a)
}

use crate::readback::ReadbackStaging;
use crate::scene::SourceCache;
#[cfg(feature = "dmabuf")]
use crate::swapchain::{PresentError, SwapchainState};

/// Errors produced during GPU initialisation.
#[derive(Debug)]
pub enum GpuError {
    /// No GPU adapter (or surface) could be had.
    NoAdapter,
    /// The adapter refused a device.
    DeviceError(wgpu::RequestDeviceError),
    /// vello could not set up its renderer.
    Renderer(vello::Error),
}

impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GpuError::NoAdapter => write!(f, "no suitable GPU adapter found"),
            GpuError::DeviceError(e) => write!(f, "GPU device error: {e}"),
            GpuError::Renderer(e) => write!(f, "vello renderer error: {e}"),
        }
    }
}

impl std::error::Error for GpuError {}

impl From<wgpu::RequestDeviceError> for GpuError {
    fn from(e: wgpu::RequestDeviceError) -> Self {
        GpuError::DeviceError(e)
    }
}

impl From<vello::Error> for GpuError {
    fn from(e: vello::Error) -> Self {
        GpuError::Renderer(e)
    }
}

/// Owns the `wgpu` device and queue, the vello renderer, and per-image caches.
pub struct GpuContext {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    scene: Scene,
    source: SourceCache,
    target: Option<wgpu::Texture>,
    readback: ReadbackStaging,
    #[cfg(feature = "dmabuf")]
    swapchain: Option<SwapchainState>,
}

fn create_renderer(device: &wgpu::Device) -> Result<Renderer, GpuError> {
    Ok(Renderer::new(
        device,
        RendererOptions {
            antialiasing_support: AaSupport::area_only(),
            ..Default::default()
        },
    )?)
}

fn make_target(device: &wgpu::Device, w: u32, h: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vello_target"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

impl GpuContext {
    fn from_device(
        device: wgpu::Device,
        queue: wgpu::Queue,
        #[cfg(feature = "dmabuf")] swapchain: Option<SwapchainState>,
    ) -> Result<Self, GpuError> {
        let renderer = create_renderer(&device)?;
        Ok(Self {
            device,
            queue,
            renderer,
            scene: Scene::new(),
            source: SourceCache::default(),
            target: None,
            readback: ReadbackStaging::default(),
            #[cfg(feature = "dmabuf")]
            swapchain,
        })
    }

    /// Initialise a headless GPU context, preferring Vulkan over EGL when both
    /// are compiled in.
    ///
    /// # Errors
    ///
    /// Returns [`GpuError`] if no adapter is available or setup fails.
    pub fn new() -> Result<Self, GpuError> {
        #[cfg(feature = "vulkan")]
        {
            match Self::new_vulkan() {
                Ok(ctx) => return Ok(ctx),
                Err(e) => {
                    #[cfg(feature = "egl")]
                    tracing::debug!(error = %e, "vulkan init failed, falling back to egl");
                    #[cfg(not(feature = "egl"))]
                    return Err(e);
                }
            }
        }
        #[cfg(feature = "egl")]
        {
            Self::new_egl()
        }
    }

    /// Initialise a headless Vulkan GPU context (SHM readback).
    ///
    /// # Errors
    ///
    /// Returns [`GpuError`] if no Vulkan adapter is found or setup fails.
    #[cfg(feature = "vulkan")]
    pub fn new_vulkan() -> Result<Self, GpuError> {
        let (device, queue) = pollster::block_on(crate::vulkan::init_device())?;
        Self::from_device(
            device,
            queue,
            #[cfg(feature = "dmabuf")]
            None,
        )
    }

    /// Initialise a headless EGL / OpenGL ES GPU context (SHM readback).
    ///
    /// # Errors
    ///
    /// Returns [`GpuError`] if no EGL adapter is found or setup fails.
    #[cfg(feature = "egl")]
    pub fn new_egl() -> Result<Self, GpuError> {
        let (device, queue) = pollster::block_on(crate::egl::init_device())?;
        Self::from_device(
            device,
            queue,
            #[cfg(feature = "dmabuf")]
            None,
        )
    }

    /// Initialise a Vulkan GPU context backed by a Wayland swapchain.
    ///
    /// # Errors
    ///
    /// Returns [`GpuError`] if surface creation, adapter selection, or device
    /// creation fails.
    #[cfg(feature = "dmabuf")]
    pub fn new_with_surface(
        display_ptr: std::ptr::NonNull<std::ffi::c_void>,
        surface_ptr: std::ptr::NonNull<std::ffi::c_void>,
        width: u32,
        height: u32,
        transparent: bool,
    ) -> Result<Self, GpuError> {
        let (device, queue, swapchain) =
            pollster::block_on(crate::vulkan::init_device_with_surface(
                display_ptr,
                surface_ptr,
                width,
                height,
                transparent,
            ))?;
        Self::from_device(device, queue, Some(swapchain))
    }

    /// Reconfigure the swapchain after a window resize.
    #[cfg(feature = "dmabuf")]
    pub fn configure_surface(&mut self, width: u32, height: u32) {
        if let Some(sc) = &mut self.swapchain {
            sc.configure(&self.device, width, height);
        }
    }

    pub(crate) fn render_to_target(
        &mut self,
        src: Image<'_>,
        viewport: &View,
        dst_w: u32,
        dst_h: u32,
        filter: FilterMethod,
        background: VelloColor,
    ) -> Result<(), vello::Error> {
        self.source
            .encode(&mut self.scene, src, viewport, dst_w, dst_h, filter);

        let stale = self
            .target
            .as_ref()
            .is_none_or(|t| t.width() != dst_w || t.height() != dst_h);
        if stale {
            self.target = Some(make_target(&self.device, dst_w, dst_h));
        }
        let target = self.target.as_ref().expect("target was just created");
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());

        self.renderer.render_to_texture(
            &self.device,
            &self.queue,
            &self.scene,
            &view,
            &RenderParams {
                base_color: background,
                width: dst_w,
                height: dst_h,
                antialiasing_method: AaConfig::Area,
            },
        )
    }

    pub(crate) fn read_target_into(&mut self, dst: &mut [u8]) {
        let target = self.target.as_ref().expect("render_to_target ran first");
        self.readback.read_into(
            &self.device,
            &self.queue,
            target,
            target.width(),
            target.height(),
            dst,
        );
    }

    /// Render `src` and present it to the Wayland Vulkan swapchain.
    ///
    /// # Errors
    ///
    /// Returns [`PresentError`] on unrecoverable surface or render errors.
    #[cfg(feature = "dmabuf")]
    #[allow(clippy::too_many_arguments)]
    pub fn render_and_present(
        &mut self,
        src: Image<'_>,
        viewport: &View,
        dst_w: u32,
        dst_h: u32,
        filter: FilterMethod,
        background: Color,
    ) -> Result<(), PresentError> {
        let frame = {
            let (result, dims) = {
                let sc = self.swapchain.as_ref().expect("swapchain not initialised");
                (
                    sc.surface.get_current_texture(),
                    (sc.config.width, sc.config.height),
                )
            };
            match result {
                wgpu::CurrentSurfaceTexture::Success(f)
                | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    self.configure_surface(dims.0, dims.1);
                    return Ok(());
                }
                wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                    return Ok(());
                }
                wgpu::CurrentSurfaceTexture::Validation => {
                    return Err(PresentError::Unavailable("validation error"));
                }
            }
        };

        self.render_to_target(
            src,
            viewport,
            dst_w,
            dst_h,
            filter,
            to_vello_color(background),
        )
        .map_err(PresentError::Render)?;
        let target_view = self
            .target
            .as_ref()
            .expect("target was just rendered")
            .create_view(&wgpu::TextureViewDescriptor::default());
        let frame_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let sc = self.swapchain.as_ref().expect("swapchain not initialised");
        sc.blitter
            .copy(&self.device, &mut encoder, &target_view, &frame_view);

        self.queue.submit(std::iter::once(encoder.finish()));
        self.queue.present(frame);
        Ok(())
    }
}

/// Render `src` over `background` on the GPU and read back directly into `dst`
/// (Wayland premultiplied ARGB8888, `dst_w × dst_h × 4` bytes), reusing the
/// internal staging buffer across same-size frames.
#[allow(clippy::too_many_arguments)]
pub fn render_into(
    src: Image<'_>,
    viewport: &View,
    dst_w: u32,
    dst_h: u32,
    filter: FilterMethod,
    background: Color,
    gpu: &mut GpuContext,
    dst: &mut [u8],
) {
    assert_eq!(
        dst.len(),
        dst_w as usize * dst_h as usize * 4,
        "destination slice length must match dst_w * dst_h * 4"
    );
    let rendered = gpu.render_to_target(
        src,
        viewport,
        dst_w,
        dst_h,
        filter,
        to_vello_color(background),
    );
    match rendered {
        Ok(()) => gpu.read_target_into(dst),
        Err(e) => {
            tracing::error!(error = %e, "vello render failed");
            let bg = background.to_premul_bgra8();
            for px in dst.as_chunks_mut::<4>().0 {
                px.copy_from_slice(&bg);
            }
        }
    }
}

/// Render `src` over `background` on the GPU and read back a newly allocated
/// `dst_w × dst_h` premultiplied ARGB8888 pixel buffer.
pub fn render(
    src: Image<'_>,
    viewport: &View,
    dst_w: u32,
    dst_h: u32,
    filter: FilterMethod,
    background: Color,
    gpu: &mut GpuContext,
) -> Vec<u8> {
    let mut out = vec![0u8; (dst_w * dst_h * 4) as usize];
    render_into(
        src, viewport, dst_w, dst_h, filter, background, gpu, &mut out,
    );
    out
}
