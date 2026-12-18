//! GPU rasterizer for `imgvwr` built on `wgpu` and `vello_gpu`, with strictly
//! separated Vulkan (`vulkan` feature) and EGL/OpenGL ES (`egl` feature)
//! backends and optional Vulkan swapchain presentation (`dmabuf` feature).

#[cfg(any(feature = "vulkan", feature = "egl"))]
pub mod context;
#[cfg(feature = "egl")]
pub mod egl;
#[cfg(any(feature = "vulkan", feature = "egl"))]
pub mod readback;
#[cfg(any(feature = "vulkan", feature = "egl"))]
pub mod scene;
#[cfg(feature = "dmabuf")]
pub mod swapchain;
#[cfg(feature = "vulkan")]
pub mod vulkan;

#[cfg(any(feature = "vulkan", feature = "egl"))]
pub use context::{GpuContext, GpuError, render, render_into};
#[cfg(feature = "dmabuf")]
pub use swapchain::PresentError;
