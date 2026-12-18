//! CPU rasterizer for `imgvwr` powered by `vello_cpu` (SIMD + multithreaded
//! sparse-strips pipeline).

pub mod raster;

pub use raster::VelloCpuRenderer;
