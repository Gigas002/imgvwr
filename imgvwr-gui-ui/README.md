# imgvwr-gui-ui

imgvwr's design system: how an image looks in the window. It takes plain values, an RGBA
`Image`, a `View` (scale, offset, rotation) and a `FilterMethod`, and draws the ARGB8888
frame, on the CPU or, with `gpu-vulkan` or `gpu-gles`, on the GPU with vello (read back,
or presented on a swapchain with `dmabuf`). It knows nothing of decoding, the images being
browsed, or the Wayland connection.

May depend on: no workspace crate; restricted libraries: `vello`, `wgpu`
([docs/CRATES.md](../docs/CRATES.md)).

| Module | What |
| ------ | ---- |
| (root) | `Image`, `View`, `FilterMethod` |
| `renderer` | `render`: the frame; the CPU path computes only the visible part |
| `renderer::gpu` | `GpuContext`: vello on wgpu, the half-size levels, the swapchain |

The viewer draws only the image, so there are no atoms or molecules yet
(docs/ARCHITECTURE.md §4.1).
