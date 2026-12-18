#[test]
fn vulkan_backend_mask_excludes_gl() {
    assert!(wgpu::Backends::VULKAN.contains(wgpu::Backends::VULKAN));
    assert!(!wgpu::Backends::VULKAN.contains(wgpu::Backends::GL));
}
