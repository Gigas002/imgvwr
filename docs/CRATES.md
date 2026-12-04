# The crates

Every crate of imgvwr, what it may depend on and what it owns. **This structure is a
rule**: a change to it needs a reason, the user's agreement, and lands here first. The
template's `scripts/check_crates.py` (the `crates` gate) checks every manifest against the
table and the diagram below. The layers and why they exist are in
[ARCHITECTURE.md](ARCHITECTURE.md) §1 and §14; what the code doesn't follow yet is in its
§0, "Migration pending".

The crates sit at the repository root, each in the folder of its name (planned ones
included), not in `crates/`.

## The graph

Arrows point from a crate to what it may depend on. Dependencies point down only.

```mermaid
flowchart TD
    subgraph l0 [Frontends: binaries]
        imgvwr[imgvwr]
    end
    subgraph l1 [Design system: no domain logic]
        imgvwr_gui_ui[imgvwr-gui-ui: planned]
    end
    subgraph l2 [Platform: the Wayland connection]
        imgvwr_wayland[imgvwr-wayland: planned]
    end
    subgraph l3 [Domain and use cases]
        libimgvwr[libimgvwr]
    end

    imgvwr --> libimgvwr
    imgvwr --> imgvwr_wayland
    imgvwr --> imgvwr_gui_ui
```

## The rules

<!-- crates:begin -->
| Crate | Depends on | Tests also use | Restricted dependencies |
| ----- | ---------- | -------------- | ----------------------- |
| `libimgvwr` |  |  | `image` |
| `imgvwr-wayland` |  |  | `raw-window-handle`, `wayland-client`, `wayland-protocols`, `xkbcommon` |
| `imgvwr-gui-ui` |  |  | `vello`, `wgpu` |
| `imgvwr` | `imgvwr-gui-ui`, `imgvwr-wayland`, `libimgvwr` |  | `clap`, `toml`, `tracing-subscriber` |
<!-- crates:end -->

- **Depends on**: the workspace crates a crate may use; **Tests also use**: the workspace
  crates and restricted libraries its tests may add (`[dev-dependencies]`: a live test
  driving a compositor or a bus). Anything else is an error.
- **Restricted dependencies** are the libraries that decide a terminal, a toolkit, a
  display protocol, a command line, a file format or a backend. Each may appear only in the
  crates that list it; every other library is free to use by the rules of ARCHITECTURE.md
  §10. The restricted libraries:
  <!-- restricted:begin -->
  `clap`, `crossterm`, `dirs`, `image`, `ratatui`, `raw-window-handle`, `serde_json`, `toml`, `tracing-subscriber`, `vello`, `wayland-client`, `wayland-protocols`, `wgpu`, `xkbcommon`
  <!-- restricted:end -->
- A table lists what is **allowed**, not what is used: an edge can be added here before
  its first use.

## Who owns what

| Crate | Layer | Owns | Never |
| ----- | ----- | ---- | ----- |
| `libimgvwr` | Domain and use cases | Loading and decoding images and animations (the format features), the navigator over a folder, the viewport's zoom and pan maths, key bindings; headless | Wayland, drawing |
| `imgvwr-wayland` (planned) | Platform (Wayland) | The Wayland connection: the window surface, outputs and scaling, dmabuf, keyboard and pointer input as plain events (today `libimgvwr/src/wayland`) | decoding, the look |
| `imgvwr-gui-ui` (planned) | Design system | The look and the renderer: the image and overlays drawn on the GPU surface it is given (today `libimgvwr/src/renderer`) | domain types, the Wayland connection |
| `imgvwr` | Frontend | The binary: cli, config, settings, logger, completions, the loop, the viewer's screen (state, view model, view) | decoding, protocol code |

**Headless first**: everything imgvwr does runs without a UI, so every frontend and the
tests share it and behave the same; a frontend only reads input and draws.
