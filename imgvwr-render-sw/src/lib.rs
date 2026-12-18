//! Pure-Rust software pixel rasterizer for `imgvwr`.
//!
//! Computes only the visible region when zoomed in and caches the scaled image
//! when zoomed out, writing little-endian ARGB8888 bytes (`wl_shm::Format::Argb8888`)
//! with zero external graphics dependencies.

pub mod sw;

pub use sw::{SwRenderer, render};
