# libimgvwr

imgvwr's library: decoding images and animations (the format features), the navigator
over the images given and their folders, the viewport's zoom, pan and rotation, key
bindings, and the ports a frontend drives. The binary (`imgvwr`) runs the window and the
loop.

May depend on: no workspace crate; restricted libraries: `image`
([docs/CRATES.md](../docs/CRATES.md)). Until the refactor moves it out
([docs/PLAN.md](../docs/PLAN.md)), it also holds the renderer.

| Module | What |
| ------ | ---- |
| `loader` | `load`, the animation loaders (`load_gif_frames`, ...): decoding, with memory limits |
| `navigator` | `Navigator`: the images given, in order, with their folders' images |
| `viewport` | `ViewportState`: scale, offset, rotation; zooming at the pointer, panning |
| `keybinds` | `KeybindMap`, `Key`, `Action`: what a key does |
| `clock` | The `Clock` port: `SystemClock`, and `ManualClock` for tests |
| `files` | The `Files` port: deleting an image (`RealFiles`) |
| `renderer` | The CPU and GPU renderers (move to `imgvwr-gui-ui`) |
