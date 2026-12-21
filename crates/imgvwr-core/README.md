# imgvwr-core

imgvwr's library: decoding images and animations (the format features), the navigator
over the images given and their folders, the viewport's zoom, pan and rotation, key
bindings, and the ports a frontend drives. The binary (`imgvwr`) runs the window and the
loop.

May depend on: no workspace crate; restricted libraries: `image`
([docs/CRATES.md](../../docs/CRATES.md)).

| Module | What |
| ------ | ---- |
| `loader` | `load`, `load_media`, and the animation loaders (`load_gif_frames`, ...): decoding into RGBA `Bitmap`s, with EXIF orientation and memory limits |
| `async_loader` | `AsyncLoader`: background decode worker with stale-request cancellation and a bounded neighbor prefetch cache |
| `navigator` | `Navigator`: natural-sorted images given, in order, with their folders' images |
| `session` | `Session`: headless viewer session owning media dispatch, broken-file skipping, animation ticking, deletion, and repeat-safe action handling |
| `viewport` | `ViewportState`: scale, offset, rotation; zooming at the pointer, panning |
| `keybinds` | `KeybindMap`, `Key`, `Action`: what a key does |
| `clock` | The `Clock` port: `SystemClock`, and `ManualClock` for tests |
| `files` | The `Files` port: deleting an image (`RealFiles`) |
