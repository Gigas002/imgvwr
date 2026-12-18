//! Wayland Vulkan swapchain (`dmabuf`) presentation state.

#[cfg(test)]
mod tests;

/// Errors produced when presenting to the swapchain.
#[derive(Debug)]
pub enum PresentError {
    /// wgpu surface creation failed during init.
    CreateSurface(wgpu::CreateSurfaceError),
    /// Swapchain texture acquisition failed with a non-recoverable status.
    Unavailable(&'static str),
    /// vello failed to render the scene.
    Render(vello::Error),
}

impl std::fmt::Display for PresentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PresentError::CreateSurface(e) => write!(f, "surface creation error: {e}"),
            PresentError::Unavailable(reason) => write!(f, "swapchain unavailable: {reason}"),
            PresentError::Render(e) => write!(f, "render error: {e}"),
        }
    }
}

impl std::error::Error for PresentError {}

/// Per-frame swapchain state owned by [`crate::GpuContext`] when `dmabuf` is active.
pub(crate) struct SwapchainState {
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    /// Copies the vello storage target onto the swapchain texture.
    pub blitter: wgpu::util::TextureBlitter,
}

impl SwapchainState {
    pub(crate) fn new(
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        surface: wgpu::Surface<'static>,
        width: u32,
        height: u32,
        transparent: bool,
    ) -> Self {
        let caps = surface.get_capabilities(adapter);
        let surface_format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(
                    f,
                    wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Bgra8Unorm
                )
            })
            .unwrap_or(caps.formats[0]);

        let alpha_mode = if transparent {
            if caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PostMultiplied)
            {
                wgpu::CompositeAlphaMode::PostMultiplied
            } else if caps
                .alpha_modes
                .contains(&wgpu::CompositeAlphaMode::PreMultiplied)
            {
                wgpu::CompositeAlphaMode::PreMultiplied
            } else {
                tracing::warn!(
                    modes = ?caps.alpha_modes,
                    "swapchain lacks transparent alpha mode; falling back to default"
                );
                caps.alpha_modes[0]
            }
        } else if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
            wgpu::CompositeAlphaMode::Opaque
        } else {
            caps.alpha_modes[0]
        };

        tracing::info!(format = ?surface_format, alpha_mode = ?alpha_mode, "swapchain configured");

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width,
            height,
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats: vec![],
        };
        surface.configure(device, &config);

        let blitter = wgpu::util::TextureBlitter::new(device, surface_format);
        Self {
            surface,
            config,
            blitter,
        }
    }

    pub(crate) fn configure(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(device, &self.config);
    }
}
