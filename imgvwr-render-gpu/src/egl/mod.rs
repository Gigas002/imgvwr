//! EGL / OpenGL ES backend initialisation for `wgpu` (SHM readback path).

#[cfg(test)]
mod tests;

use crate::context::GpuError;

/// Request a headless EGL / OpenGL ES `wgpu` device and queue.
///
/// # Errors
///
/// Returns [`GpuError::NoAdapter`] if no GL/EGL adapter is found or
/// [`GpuError::DeviceError`] if the adapter refuses a device.
pub(crate) async fn init_device() -> Result<(wgpu::Device, wgpu::Queue), GpuError> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::GL,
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
        "GPU adapter selected (egl)"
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
