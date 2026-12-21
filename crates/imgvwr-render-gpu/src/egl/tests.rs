#[test]
fn egl_backend_mask_excludes_vulkan() {
    assert!(wgpu::Backends::GL.contains(wgpu::Backends::GL));
    assert!(!wgpu::Backends::GL.contains(wgpu::Backends::VULKAN));
}
