//! Starting the viewer: the checks before a window opens, the GPU context, the window,
//! the renderer for this build, and the viewer run in the loop.

use std::error::Error;
use std::io;

#[cfg(any(feature = "gpu-vulkan", feature = "gpu-egl"))]
use imgvwr_render_gpu::GpuContext;
#[cfg(not(any(feature = "gpu-vulkan", feature = "gpu-egl", feature = "cpu-vello")))]
use imgvwr_render_sw::SwRenderer;
#[cfg(all(
    feature = "cpu-vello",
    not(any(feature = "gpu-vulkan", feature = "gpu-egl"))
))]
use imgvwr_render_vello_cpu::VelloCpuRenderer;
use imgvwr_wayland::WaylandContext;
use libimgvwr::clock::{Clock, SystemClock};
use libimgvwr::files::RealFiles;
use libimgvwr::navigator::Navigator;
use tracing::info;

use crate::screens::viewer::view_model::FrameVm;
use crate::screens::viewer::{Options, ViewerScreen};
use crate::settings::AppSettings;
use crate::ui::{self, Ports, Renderer, Window};

/// Draws with the pure-Rust software rasterizer and commits to shared memory.
#[cfg(not(any(feature = "gpu-vulkan", feature = "gpu-egl", feature = "cpu-vello")))]
struct SwShm(SwRenderer);

#[cfg(not(any(feature = "gpu-vulkan", feature = "gpu-egl", feature = "cpu-vello")))]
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
#[cfg(all(
    feature = "cpu-vello",
    not(any(feature = "gpu-vulkan", feature = "gpu-egl"))
))]
struct VelloCpuShm(VelloCpuRenderer);

#[cfg(all(
    feature = "cpu-vello",
    not(any(feature = "gpu-vulkan", feature = "gpu-egl"))
))]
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
#[cfg(all(
    any(feature = "gpu-vulkan", feature = "gpu-egl"),
    not(feature = "dmabuf")
))]
struct GpuShm(GpuContext);

#[cfg(all(
    any(feature = "gpu-vulkan", feature = "gpu-egl"),
    not(feature = "dmabuf")
))]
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

/// Draws on the GPU straight onto the window's swapchain.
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
/// When no path is given, none loads, or the window or GPU can't be set up or fails.
pub fn run(settings: AppSettings) -> Result<(), Box<dyn Error>> {
    if settings.paths.is_empty() {
        return Err("no image paths given".into());
    }

    info!(
        decorations = settings.decorations,
        antialiasing = settings.antialiasing,
        filter = ?settings.filter,
        "imgvwr starting"
    );

    #[cfg(all(
        any(feature = "gpu-vulkan", feature = "gpu-egl"),
        not(feature = "dmabuf")
    ))]
    let gpu_ctx = GpuContext::new()?;

    let clock = SystemClock::start();
    let navigator = Navigator::from_paths(&settings.paths)?;
    let Some(mut screen) = ViewerScreen::open(options(&settings), navigator, clock.now()) else {
        return Err("none of the given images could be loaded".into());
    };

    let mut wayland = WaylandContext::connect((800, 600), settings.decorations)?;

    // dmabuf: the GPU context comes after the surface, built on its Wayland handles.
    #[cfg(feature = "dmabuf")]
    let mut renderer = {
        let (w, h) = wayland.state.window_size;
        Swapchain {
            gpu: GpuContext::new_with_surface(
                wayland.display_ptr(),
                wayland.surface_ptr(),
                w,
                h,
                !settings.background.is_opaque(),
            )?,
            size: (w, h),
        }
    };
    #[cfg(all(
        any(feature = "gpu-vulkan", feature = "gpu-egl"),
        not(feature = "dmabuf")
    ))]
    let mut renderer = GpuShm(gpu_ctx);
    #[cfg(all(
        feature = "cpu-vello",
        not(any(feature = "gpu-vulkan", feature = "gpu-egl"))
    ))]
    let mut renderer = VelloCpuShm(VelloCpuRenderer::new());
    #[cfg(not(any(feature = "gpu-vulkan", feature = "gpu-egl", feature = "cpu-vello")))]
    let mut renderer = SwShm(SwRenderer::new());

    ui::run(
        &mut screen,
        Ports {
            window: &mut wayland,
            renderer: &mut renderer,
            clock: &clock,
            files: &RealFiles,
        },
    )?;
    Ok(())
}
