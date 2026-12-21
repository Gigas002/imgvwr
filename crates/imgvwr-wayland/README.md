# imgvwr-wayland

imgvwr's platform crate: the Wayland connection, the toplevel window and its size, shared
memory buffers (or, with `dmabuf`, the display and surface handles a GPU swapchain is
built on), frame pacing on the compositor's frame callbacks, and keyboard and pointer
input as plain `InputEvent`s. Nothing here decodes an image or decides how it looks.

May depend on: no workspace crate; restricted libraries: `wayland-client`,
`wayland-protocols`, `xkbcommon` ([docs/CRATES.md](../../docs/CRATES.md)).

| Module | What |
| ------ | ---- |
| (root) | `WaylandContext`: connect, non-blocking `AsFd`/`prepare_read`/`dispatch_pending`/`flush`, HiDPI scaling (`wp_fractional_scale_v1`/`wp_viewporter` + integer fallback), cursor shape (`wp_cursor_shape_v1`), commit a frame, set the title; `InputEvent` |
| `keys` | Key names (`"bracketleft"`, `"["`) to the keysyms `InputEvent::Key` carries |
| `keyboard` | The compositor's keymap, key presses/releases, and `wl_keyboard.repeat_info` repeat tracking |
| `shm` | A shared-memory pool on a `memfd` |

Features: `decorations` (ask for server-side decorations), `dmabuf` (hand out the handles
for a GPU swapchain).
