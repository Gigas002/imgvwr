//! Starting the viewer: the checks before a window opens, the window,
//! the runtime-selected renderer backend, and the viewer run in the loop.

use std::error::Error;
use std::io;

use imgvwr_core::clock::{Clock, SystemClock};
use imgvwr_core::files::RealFiles;
use imgvwr_core::navigator::Navigator;
#[cfg(any(feature = "gpu-vulkan", feature = "gpu-egl"))]
use imgvwr_render_gpu::GpuContext;
use imgvwr_render_sw::SwRenderer;
#[cfg(feature = "cpu-vello")]
use imgvwr_render_vello_cpu::VelloCpuRenderer;
use imgvwr_wayland::WaylandContext;
use tracing::info;
#[cfg(any(feature = "gpu-vulkan", feature = "gpu-egl", feature = "dmabuf"))]
use tracing::warn;

use crate::config::RendererChoice;
use crate::screens::viewer::view_model::FrameVm;
use crate::screens::viewer::{Options, ViewerScreen};
use crate::settings::AppSettings;
use crate::ui::{self, Ports, Renderer, Window};

/// Draws with the pure-Rust software rasterizer and commits to shared memory.
struct SwShm(SwRenderer);

impl Renderer for SwShm {
    fn draw(&mut self, frame: &FrameVm<'_>, window: &mut dyn Window) -> io::Result<()> {
        let (w, h) = frame.size;
        window.present_with(w, h, &mut |dst| {
            self.0.render_into(
                frame.image,
                &frame.view,
                w,
                h,
                frame.filter,
                frame.background,
                dst,
            );
        })
    }
}

/// Draws on the CPU with `vello_cpu` and commits to shared memory.
#[cfg(feature = "cpu-vello")]
struct VelloCpuShm(VelloCpuRenderer);

#[cfg(feature = "cpu-vello")]
impl Renderer for VelloCpuShm {
    fn draw(&mut self, frame: &FrameVm<'_>, window: &mut dyn Window) -> io::Result<()> {
        let (w, h) = frame.size;
        window.present_with(w, h, &mut |dst| {
            self.0.render_into(
                frame.image,
                &frame.view,
                w,
                h,
                frame.filter,
                frame.background,
                dst,
            );
        })
    }
}

/// Draws on the GPU, reads the frame back and commits it to shared memory.
#[cfg(any(feature = "gpu-vulkan", feature = "gpu-egl"))]
struct GpuShm(GpuContext);

#[cfg(any(feature = "gpu-vulkan", feature = "gpu-egl"))]
impl Renderer for GpuShm {
    fn draw(&mut self, frame: &FrameVm<'_>, window: &mut dyn Window) -> io::Result<()> {
        let (w, h) = frame.size;
        window.present_with(w, h, &mut |dst| {
            imgvwr_render_gpu::render_into(
                frame.image,
                &frame.view,
                w,
                h,
                frame.filter,
                frame.background,
                &mut self.0,
                dst,
            );
        })
    }
}

/// Draws on the GPU straight onto the window's Vulkan swapchain.
#[cfg(feature = "dmabuf")]
struct Swapchain {
    gpu: GpuContext,
    /// The size the swapchain was configured for.
    size: (u32, u32),
}

#[cfg(feature = "dmabuf")]
impl Renderer for Swapchain {
    fn draw(&mut self, frame: &FrameVm<'_>, _window: &mut dyn Window) -> io::Result<()> {
        let (w, h) = frame.size;
        if (w, h) != self.size {
            self.gpu.configure_surface(w, h);
            self.size = (w, h);
        }
        self.gpu
            .render_and_present(
                frame.image,
                &frame.view,
                w,
                h,
                frame.filter,
                frame.background,
            )
            .map_err(io::Error::other)
    }
}

/// Construct the requested renderer backend, falling through compiled backends
/// when `choice` is [`RendererChoice::Auto`].
#[allow(unused_variables)]
fn build_renderer(
    choice: RendererChoice,
    wayland: &WaylandContext,
    transparent: bool,
) -> Result<Box<dyn Renderer>, Box<dyn Error>> {
    match choice {
        RendererChoice::Auto => {
            #[cfg(feature = "dmabuf")]
            {
                let (w, h) = wayland.state.window_size;
                match GpuContext::new_with_surface(
                    wayland.display_ptr(),
                    wayland.surface_ptr(),
                    w,
                    h,
                    transparent,
                ) {
                    Ok(gpu) => {
                        info!("renderer selected: vulkan (dmabuf swapchain)");
                        return Ok(Box::new(Swapchain { gpu, size: (w, h) }));
                    }
                    Err(e) => warn!(error = %e, "dmabuf swapchain init failed; falling back"),
                }
            }
            #[cfg(feature = "gpu-vulkan")]
            match GpuContext::new_vulkan() {
                Ok(gpu) => {
                    info!("renderer selected: vulkan (shm)");
                    return Ok(Box::new(GpuShm(gpu)));
                }
                Err(e) => warn!(error = %e, "vulkan init failed; falling back"),
            }
            #[cfg(feature = "gpu-egl")]
            match GpuContext::new_egl() {
                Ok(gpu) => {
                    info!("renderer selected: egl (shm)");
                    return Ok(Box::new(GpuShm(gpu)));
                }
                Err(e) => warn!(error = %e, "egl init failed; falling back"),
            }
            #[cfg(feature = "cpu-vello")]
            {
                info!("renderer selected: vello-cpu");
                Ok(Box::new(VelloCpuShm(VelloCpuRenderer::new())))
            }
            #[cfg(not(feature = "cpu-vello"))]
            {
                info!("renderer selected: sw");
                Ok(Box::new(SwShm(SwRenderer::new())))
            }
        }
        RendererChoice::Vulkan => {
            #[cfg(feature = "dmabuf")]
            {
                let (w, h) = wayland.state.window_size;
                match GpuContext::new_with_surface(
                    wayland.display_ptr(),
                    wayland.surface_ptr(),
                    w,
                    h,
                    transparent,
                ) {
                    Ok(gpu) => {
                        info!("renderer selected: vulkan (dmabuf swapchain)");
                        return Ok(Box::new(Swapchain { gpu, size: (w, h) }));
                    }
                    Err(e) => {
                        warn!(error = %e, "dmabuf swapchain init failed; trying vulkan shm");
                    }
                }
            }
            #[cfg(feature = "gpu-vulkan")]
            {
                let gpu = GpuContext::new_vulkan()?;
                info!("renderer selected: vulkan (shm)");
                Ok(Box::new(GpuShm(gpu)))
            }
            #[cfg(not(feature = "gpu-vulkan"))]
            Err("renderer `vulkan` requires compiling imgvwr with `--features gpu-vulkan`".into())
        }
        RendererChoice::Egl => {
            #[cfg(feature = "gpu-egl")]
            {
                let gpu = GpuContext::new_egl()?;
                info!("renderer selected: egl (shm)");
                Ok(Box::new(GpuShm(gpu)))
            }
            #[cfg(not(feature = "gpu-egl"))]
            Err("renderer `egl` requires compiling imgvwr with `--features gpu-egl`".into())
        }
        RendererChoice::VelloCpu => {
            #[cfg(feature = "cpu-vello")]
            {
                info!("renderer selected: vello-cpu");
                Ok(Box::new(VelloCpuShm(VelloCpuRenderer::new())))
            }
            #[cfg(not(feature = "cpu-vello"))]
            Err("renderer `vello-cpu` requires compiling imgvwr with `--features cpu-vello`".into())
        }
        RendererChoice::Sw => {
            info!("renderer selected: sw");
            Ok(Box::new(SwShm(SwRenderer::new())))
        }
    }
}

/// What the viewer is set to, from the settings.
fn options(settings: &AppSettings) -> Options {
    Options {
        min_scale: settings.min_scale,
        max_scale: settings.max_scale,
        scale_step: settings.scale_step,
        antialiasing: settings.antialiasing,
        filter: settings.filter,
        background: settings.background,
        keybind_map: settings.keybind_map.clone(),
        key_left: settings.key_left,
        key_right: settings.key_right,
    }
}

/// Opens the images `settings` names and shows them until the window is closed.
///
/// # Errors
///
/// When no path is given, none loads, or the window or renderer can't be set up or fails.
pub fn run(settings: AppSettings) -> Result<(), Box<dyn Error>> {
    if settings.paths.is_empty() {
        return Err("no image paths given".into());
    }

    info!(
        decorations = settings.decorations,
        antialiasing = settings.antialiasing,
        filter = ?settings.filter,
        renderer = ?settings.renderer,
        "imgvwr starting"
    );

    let clock = SystemClock::start();
    let navigator = Navigator::from_paths(&settings.paths)?;
    let Some(mut screen) = ViewerScreen::open(options(&settings), navigator, clock.now()) else {
        return Err("none of the given images could be loaded".into());
    };

    let mut wayland = WaylandContext::connect((800, 600), settings.decorations)?;
    let mut renderer = build_renderer(
        settings.renderer,
        &wayland,
        !settings.background.is_opaque(),
    )?;

    let mut decoder = ui::EventFdDecoder::new(settings.prefetch)?;

    ui::run(
        &mut screen,
        Ports {
            window: &mut wayland,
            renderer: &mut *renderer,
            clock: &clock,
            files: &RealFiles,
            decoder: Some(&mut decoder),
        },
    )?;
    Ok(())
}
