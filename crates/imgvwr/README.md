# imgvwr

The imgvwr binary: the command line, the config file and the settings resolved from both,
logging, shell completions, and the viewer: its screen, its loop and the window it runs in. Decoding, navigating and
the viewport's maths are `imgvwr-core`'s.

May depend on: `imgvwr-core`, `imgvwr-wayland`, `imgvwr-render`, `imgvwr-render-sw`,
`imgvwr-render-vello-cpu`, `imgvwr-render-gpu`; restricted libraries:
`clap`, `toml`, `tracing-subscriber` ([docs/CRATES.md](../../docs/CRATES.md)).

| Module | What |
| ------ | ---- |
| `cli`, `config`, `settings` | The flags, the config file, and the settings resolved from both |
| `logger`, `completions` | Logging setup; completion scripts (`completions` feature) |
| `ui` | The loop, and its `Window` and `Renderer` ports |
| `screens/viewer` | The viewer's state and what input does; `view_model/`: the frame to draw; `view/` |
| `app` | The window (`imgvwr-wayland`), the renderer for the build (CPU, GPU, swapchain), the screen run in the loop |
| `testing` | The tests' fakes: a scripted window, a recording renderer, files that delete nothing |
