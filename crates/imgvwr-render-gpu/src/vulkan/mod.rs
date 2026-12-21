//! Vulkan backend initialisation for `wgpu` (and optional Wayland WSI
//! swapchain creation when `dmabuf` is enabled).

#[cfg(test)]
mod tests;

use crate::context::GpuError;
#[cfg(feature = "dmabuf")]
use crate::swapchain::SwapchainState;

/// Request a headless Vulkan `wgpu` device and queue (used for SHM readback).
///
/// # Errors
///
/// Returns [`GpuError::NoAdapter`] if no Vulkan adapter is found or
/// [`GpuError::DeviceError`] if the adapter refuses a device.
pub(crate) async fn init_device() -> Result<(wgpu::Device, wgpu::Queue), GpuError> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });

    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|_| GpuError::NoAdapter)?;

    let info = adapter.get_info();
    tracing::info!(
        backend = ?info.backend,
        adapter = %info.name,
        "GPU adapter selected (vulkan)"
    );

    let limits = adapter.limits();
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            required_limits: limits,
            ..Default::default()
        })
        .await?;
    Ok((device, queue))
}

/// Initialise a Vulkan device, queue, and Wayland WSI swapchain.
///
/// # Errors
///
/// Returns [`GpuError`] if surface creation, adapter lookup, or device creation
/// fails.
#[cfg(feature = "dmabuf")]
pub(crate) async fn init_device_with_surface(
    display_ptr: std::ptr::NonNull<std::ffi::c_void>,
    surface_ptr: std::ptr::NonNull<std::ffi::c_void>,
    width: u32,
    height: u32,
    transparent: bool,
) -> Result<(wgpu::Device, wgpu::Queue, SwapchainState), GpuError> {
    use wgpu::rwh::{RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle};

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });

    let display_handle = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(display_ptr));
    let window_handle = RawWindowHandle::Wayland(WaylandWindowHandle::new(surface_ptr));

    // SAFETY: caller guarantees the Wayland display and surface handles remain
    // valid for the lifetime of the returned swapchain.
    #[allow(unsafe_code)]
    let surface = unsafe {
        instance
            .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(display_handle),
                raw_window_handle: window_handle,
            })
            .map_err(|_| GpuError::NoAdapter)?
    };

    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|_| GpuError::NoAdapter)?;

    let info = adapter.get_info();
    tracing::info!(
        backend = ?info.backend,
        adapter = %info.name,
        "GPU adapter selected (vulkan/dmabuf swapchain)"
    );

    let limits = adapter.limits();
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            required_limits: limits,
            ..Default::default()
        })
        .await?;

    let swapchain = SwapchainState::new(&adapter, &device, surface, width, height, transparent);
    Ok((device, queue, swapchain))
}
