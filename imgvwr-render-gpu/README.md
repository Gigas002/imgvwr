# imgvwr-render-gpu

GPU rasterizer for `imgvwr` over `wgpu` with strictly separated `vulkan` and `egl`
features/modules, SHM readback, and optional Vulkan `dmabuf` swapchain presentation.

May depend on: `imgvwr-render`; restricted libraries: `vello`, `vello_gpu`, `wgpu` ([docs/CRATES.md](../docs/CRATES.md)).
