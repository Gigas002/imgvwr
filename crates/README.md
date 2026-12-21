# The crates

Every crate of imgvwr, what it may depend on and what it owns. **This structure is a
rule**: a change to it needs a reason, the user's agreement, and lands here first. The
template's `scripts/check_crates.py` (the `crates` gate) checks every manifest against the
table and the diagram below. The layers and why they exist are in
[ARCHITECTURE.md](../docs/ARCHITECTURE.md) §1 and §14; how they map onto this repository,
its §0.

The crates sit in `crates/`, each in the folder of its name.

## The graph

Arrows point from a crate to what it may depend on. Dependencies point down only.

```mermaid
flowchart TD
    subgraph l0 [Frontends: binaries]
        imgvwr[imgvwr]
    end
    subgraph l1 [Rasterizers: pixel producers]
        imgvwr_render_sw[imgvwr-render-sw]
        imgvwr_render_vello_cpu[imgvwr-render-vello-cpu]
        imgvwr_render_gpu[imgvwr-render-gpu]
    end
    subgraph l2 [Renderer contract and Platform]
        imgvwr_render[imgvwr-render]
        imgvwr_wayland[imgvwr-wayland]
    end
    subgraph l3 [Domain and use cases]
        imgvwr_core[imgvwr-core]
    end

    imgvwr --> imgvwr_core
    imgvwr --> imgvwr_wayland
    imgvwr --> imgvwr_render
    imgvwr --> imgvwr_render_sw
    imgvwr --> imgvwr_render_vello_cpu
    imgvwr --> imgvwr_render_gpu
    imgvwr_render_sw --> imgvwr_render
    imgvwr_render_vello_cpu --> imgvwr_render
    imgvwr_render_gpu --> imgvwr_render
```

## The rules

<!-- crates:begin -->
| Crate | Depends on | Tests also use | Restricted dependencies |
| ----- | ---------- | -------------- | ----------------------- |
| `imgvwr-core` |  |  | `image` |
| `imgvwr-wayland` |  |  | `raw-window-handle`, `smithay-client-toolkit`, `wayland-client`, `wayland-protocols`, `xkbcommon` |
| `imgvwr-render` |  |  |  |
| `imgvwr-render-sw` | `imgvwr-render` |  |  |
| `imgvwr-render-vello-cpu` | `imgvwr-render` |  | `vello_cpu` |
| `imgvwr-render-gpu` | `imgvwr-render` |  | `vello_gpu`, `wgpu` |
| `imgvwr` | `imgvwr-render`, `imgvwr-render-gpu`, `imgvwr-render-sw`, `imgvwr-render-vello-cpu`, `imgvwr-wayland`, `imgvwr-core` |  | `clap`, `toml`, `tracing-subscriber` |
<!-- crates:end -->

- **Depends on**: the workspace crates a crate may use; **Tests also use**: the workspace
  crates and restricted libraries its tests may add (`[dev-dependencies]`: a live test
  driving a compositor or a bus). Anything else is an error.
- **Restricted dependencies** are the libraries that decide a terminal, a toolkit, a
  display protocol, a command line, a file format or a backend. Each may appear only in the
  crates that list it; every other library is free to use by the rules of ARCHITECTURE.md
  §10. The restricted libraries:
  <!-- restricted:begin -->
  `clap`, `crossterm`, `dirs`, `image`, `ratatui`, `raw-window-handle`, `serde_json`, `smithay-client-toolkit`, `toml`, `tracing-subscriber`, `vello_cpu`, `vello_gpu`, `wayland-client`, `wayland-protocols`, `wgpu`, `xkbcommon`
  <!-- restricted:end -->
- A table lists what is **allowed**, not what is used: an edge can be added here before
  its first use.

## Who owns what

| Crate | Layer | Owns | Never |
| ----- | ----- | ---- | ----- |
| `imgvwr-core` | Domain and use cases | Loading and decoding images and animations (the format features), natural-sorted folder navigator, viewport zoom/pan maths, key bindings, headless viewer session, the `Clock` and `Files` ports | Wayland, drawing |
| `imgvwr-wayland` | Platform (Wayland) | The Wayland connection (on sctk): toplevel window and decorations, outputs and HiDPI scaling, SHM buffers, raw pointers for dmabuf, keyboard/repeat and pointer/cursor input as plain events, key names | decoding, rasterization, the look |
| `imgvwr-render` | Renderer contract | Plain rendering types (`Image`, `View`, `FilterMethod`, `Color`, `Pixels`) and shared mip-level helpers | GPU APIs, Wayland, decoding |
| `imgvwr-render-sw` | Rasterizer (software) | Pure-Rust visible-region CPU pixel resampler with zero external graphics deps | `vello*`, `wgpu`, Wayland, decoding |
| `imgvwr-render-vello-cpu` | Rasterizer (`vello_cpu`) | SIMD/multithreaded CPU rasterizer via `vello_cpu` | `wgpu`, Wayland, decoding |
| `imgvwr-render-gpu` | Rasterizer (GPU) | GPU rasterizer over `wgpu` with separated `vulkan/` and `egl/` modules, SHM readback, and Vulkan `dmabuf` swapchain | Wayland protocol objects, decoding |
| `imgvwr` | Frontend | The binary: cli, config, settings, logger, completions, the event loop + fd poller, the viewer's screen (state, view model, view) | decoding, protocol code, rasterization |

**Headless first**: everything imgvwr does runs without a UI, so every frontend and the
tests share it and behave the same; a frontend only reads input and draws.
