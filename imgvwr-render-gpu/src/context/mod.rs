//! GPU rendering context owning the `wgpu` device, queue, `vello_gpu` renderer,
//! source texture cache, offscreen readback target, and optional Vulkan swapchain.

#[cfg(test)]
mod tests;

use imgvwr_render::{Color, FilterMethod, Image, View};
use vello_gpu::color::AlphaColor;
use vello_gpu::{
    ClearSettings, RenderError, RenderOptions, RenderTarget, RenderTargetConfig, Renderer,
    Resources, Scene, TargetInit,
};

use crate::readback::ReadbackStaging;
use crate::scene::SourceCache;
#[cfg(feature = "dmabuf")]
use crate::swapchain::{PresentError, SwapchainState};

fn to_clear_color(c: Color) -> AlphaColor<vello_gpu::color::Srgb> {
    AlphaColor::from_rgba8(c.r, c.g, c.b, c.a)
}

/// Errors produced during GPU initialisation.
#[derive(Debug)]
pub enum GpuError {
    /// No GPU adapter (or surface) could be had.
    NoAdapter,
    /// The adapter refused a device.
    DeviceError(wgpu::RequestDeviceError),
    /// `vello_gpu` could not render the scene.
    Renderer(RenderError),
}

impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GpuError::NoAdapter => write!(f, "no suitable GPU adapter found"),
            GpuError::DeviceError(e) => write!(f, "GPU device error: {e}"),
            GpuError::Renderer(e) => write!(f, "vello_gpu renderer error: {e}"),
        }
    }
}

impl std::error::Error for GpuError {}

impl From<wgpu::RequestDeviceError> for GpuError {
    fn from(e: wgpu::RequestDeviceError) -> Self {
        GpuError::DeviceError(e)
    }
}

impl From<RenderError> for GpuError {
    fn from(e: RenderError) -> Self {
        GpuError::Renderer(e)
    }
}

/// Owns the `wgpu` device and queue, the `vello_gpu` renderer, and per-image caches.
pub struct GpuContext {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    resources: Resources,
    scene: Scene,
    source: SourceCache,
    target: Option<wgpu::Texture>,
    readback: ReadbackStaging,
    #[cfg(feature = "dmabuf")]
    swapchain: Option<SwapchainState>,
}

fn make_target(device: &wgpu::Device, w: u32, h: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vello_gpu_target"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

impl GpuContext {
    fn from_device(
        device: wgpu::Device,
        queue: wgpu::Queue,
        #[cfg(feature = "dmabuf")] swapchain: Option<SwapchainState>,
    ) -> Self {
        #[cfg(feature = "dmabuf")]
        let (format, init_w, init_h) = match &swapchain {
            Some(sc) => (
                sc.config.format,
                u16::try_from(sc.config.width).unwrap_or(u16::MAX).max(1),
                u16::try_from(sc.config.height).unwrap_or(u16::MAX).max(1),
            ),
            None => (wgpu::TextureFormat::Rgba8Unorm, 1, 1),
        };
        #[cfg(not(feature = "dmabuf"))]
        let (format, init_w, init_h) = (wgpu::TextureFormat::Rgba8Unorm, 1, 1);

        let (renderer, resources) = Renderer::new(
            &device,
            &queue,
            &RenderTargetConfig {
                format,
                width: init_w,
                height: init_h,
            },
        );
        Self {
            device,
            queue,
            renderer,
            resources,
            scene: Scene::new(init_w, init_h),
            source: SourceCache::default(),
            target: None,
            readback: ReadbackStaging::default(),
            #[cfg(feature = "dmabuf")]
            swapchain,
        }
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
        Ok(Self::from_device(
            device,
            queue,
            #[cfg(feature = "dmabuf")]
            None,
        ))
    }

    /// Initialise a headless EGL / OpenGL ES GPU context (SHM readback).
    ///
    /// # Errors
    ///
    /// Returns [`GpuError`] if no EGL adapter is found or setup fails.
    #[cfg(feature = "egl")]
    pub fn new_egl() -> Result<Self, GpuError> {
        let (device, queue) = pollster::block_on(crate::egl::init_device())?;
        Ok(Self::from_device(
            device,
            queue,
            #[cfg(feature = "dmabuf")]
            None,
        ))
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
        Ok(Self::from_device(device, queue, Some(swapchain)))
    }

    /// Hardware maximum 2D texture side supported by this device.
    pub fn max_texture_dimension(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    /// Reconfigure the swapchain after a window resize.
    #[cfg(feature = "dmabuf")]
    pub fn configure_surface(&mut self, width: u32, height: u32) {
        if let Some(sc) = &mut self.swapchain {
            sc.configure(&self.device, width, height);
        }
    }

    fn ensure_scene_size(&mut self, dst_w: u16, dst_h: u16) {
        if self.scene.width() != dst_w || self.scene.height() != dst_h {
            self.scene = Scene::new(dst_w, dst_h);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_into_view(
        &mut self,
        src: Image<'_>,
        viewport: &View,
        dst_w: u32,
        dst_h: u32,
        filter: FilterMethod,
        background: Color,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
    ) -> Result<(), RenderError> {
        let w16 = u16::try_from(dst_w).unwrap_or(u16::MAX).max(1);
        let h16 = u16::try_from(dst_h).unwrap_or(u16::MAX).max(1);
        self.ensure_scene_size(w16, h16);
        self.source.encode(
            &self.device,
            &self.queue,
            &mut self.scene,
            src,
            viewport,
            dst_w,
            dst_h,
            filter,
        );
        let mut opts = RenderOptions::default();
        opts.target_init = TargetInit::Clear(ClearSettings::Viewport {
            color: to_clear_color(background),
        });
        self.renderer.render(
            &self.scene,
            &mut self.resources,
            encoder,
            RenderTarget {
                view: target_view,
                depth_view: None,
            },
            self.source.bindings(),
            opts,
        )
    }

    pub(crate) fn render_to_target(
        &mut self,
        src: Image<'_>,
        viewport: &View,
        dst_w: u32,
        dst_h: u32,
        filter: FilterMethod,
        background: Color,
    ) -> Result<(), RenderError> {
        let stale = self
            .target
            .as_ref()
            .is_none_or(|t| t.width() != dst_w || t.height() != dst_h);
        if stale {
            self.target = Some(make_target(&self.device, dst_w, dst_h));
        }
        let target_view = self
            .target
            .as_ref()
            .expect("target was just created")
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.render_into_view(
            src,
            viewport,
            dst_w,
            dst_h,
            filter,
            background,
            &mut encoder,
            &target_view,
        )?;
        self.queue.submit(std::iter::once(encoder.finish()));
        Ok(())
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

    /// Render `src` directly onto the Wayland Vulkan swapchain and present it.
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

        let frame_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.render_into_view(
            src,
            viewport,
            dst_w,
            dst_h,
            filter,
            background,
            &mut encoder,
            &frame_view,
        )
        .map_err(PresentError::Render)?;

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
    if dst_w == 0 || dst_h == 0 {
        return;
    }
    let rendered = gpu.render_to_target(src, viewport, dst_w, dst_h, filter, background);
    match rendered {
        Ok(()) => gpu.read_target_into(dst),
        Err(e) => {
            tracing::error!(error = %e, "vello_gpu render failed");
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
