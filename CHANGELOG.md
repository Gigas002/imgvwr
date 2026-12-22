# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

## [1.4.0] - 2026-12-22

### Changed

- The crates moved into `crates/`, each in the folder of its name.
- **Breaking**: `libimgvwr` is now `imgvwr-core` (Rust path `imgvwr_core`);
  depend on `imgvwr-core` instead.
- Tags no longer publish to crates.io for now: a release is on GitHub only.
- The keymap the compositor sends is read instead of mapped: one `unsafe` block fewer.
- The Wayland window is built on smithay-client-toolkit, at its protocol versions
  (`xdg_wm_base` 6, `wl_seat` 10, `wp_cursor_shape_manager_v1` 2). Performance: no
  change expected, by reading the code (not measured): the same two buffers alternate
  on release as before.
- **Breaking** for code using `imgvwr-wayland` directly: its `shm` module is removed.

### Fixed

- On compositors without `wl_surface.preferred_buffer_scale`, the window renders at the
  integer scale of the outputs it is on instead of 1.

## [1.3.0] - 2026-12-18

Breaking build/internal API changes: Cargo feature `gpu-gles` is renamed to `gpu-egl`, `imgvwr-gui-ui` is replaced by dedicated `imgvwr-render*` crates, `WaylandContext::dispatch` is replaced by non-blocking `AsFd`/`prepare_read`/`dispatch_pending`, and `InputEvent::Key` is now `InputEvent::Key { sym, repeat }`.

### libimgvwr

#### Added

- automatic EXIF orientation handling when decoding still and animated images
- `libimgvwr::loader::load_media` and `libimgvwr::session::Session` owning media format dispatch, broken-file skipping, animation playback, deletion, and key-repeat-safe action handling headlessly
- `libimgvwr::async_loader::AsyncLoader` background decode worker with stale-request cancellation and bounded neighbor prefetch cache

#### Changed

- replaced `dav1d` and `mp4parse` with pure-Rust `zenavif` 0.2 for both static (`avif`) and animated (`avif-anim`) AVIF decoding, dropping the system `libdav1d` dependency
- directory image lists are now sorted naturally (case-insensitive ASCII, numeric runs compared numerically without overflow, deterministic byte-order tiebreaker)

### imgvwr

#### Added

- configurable `window.background` / `--background` color (`#RRGGBB`, `#RRGGBBAA`, or `transparent`; default `#000000`) unified across software, `vello_cpu`, GPU SHM readback, and Vulkan `dmabuf` swapchain paths
- runtime renderer selection via `window.renderer` / `--renderer` (`auto`, `sw`, `vello-cpu`, `vulkan`, `egl`; default `auto`)
- off-thread image decoding woken via `eventfd` and configurable bounded neighbor prefetch (`viewer.prefetch` / `--prefetch`, default `true`)
- HiDPI fractional and integer scaling (`wp_fractional_scale_v1` + `wp_viewporter`, falling back to `wl_surface.preferred_buffer_scale`) rendering at native physical pixels with scaled pointer coordinates
- Wayland key repeat (`wl_keyboard.repeat_info` + `xkb_keymap_key_repeats`) for navigation and rotation keys, while preventing `Delete` and `Quit` from firing on repeat
- Wayland cursor shape support via `wp_cursor_shape_v1` (`Default` normally, `Grabbing` while panning)

#### Changed

- split `imgvwr-gui-ui` into dedicated renderer crates (`imgvwr-render`, `imgvwr-render-sw`, `imgvwr-render-vello-cpu`, `imgvwr-render-gpu`)
- renamed Cargo feature `gpu-gles` to `gpu-egl` and strictly separated `wgpu/vulkan` and `wgpu/gles` backends into `vulkan/` and `egl/` modules; added `cpu-vello` (`vello_cpu 0.5`, enabled by default) and migrated `imgvwr-render-gpu` from `vello 0.12` to `vello_gpu 0.5` (direct swapchain rendering without `TextureBlitter`, GLES 3.0 compatible)
- SHM render paths (`sw`, `vello_cpu`, GPU readback) now write directly into the free `wl_shm` buffer without per-frame `Vec` allocations or extra copies, and GPU readback reuses its `wgpu` staging buffer across same-size frames
- moved `poll()` out of `imgvwr-wayland` into the `imgvwr::ui` frontend event loop; `WaylandContext` now exposes non-blocking `AsFd`, `prepare_read`, `dispatch_pending`, and `flush` primitives for multi-fd multiplexing

#### Fixed

- semi-transparent images now use premultiplied alpha in software resampling, mip-level halving, and Wayland `wl_shm` output (both CPU and GPU readback)

## [1.2.0] - 2026-12-08

libimgvwr API changes: `WaylandContext::dispatch` takes an `Option<Duration>` timeout, and `InputEvent::Scroll` carries wheel notches instead of raw axis units.

### libimgvwr

#### Changed

- migrated GPU renderer from hand-written wgpu shaders to [vello](https://github.com/linebender/vello) ([@Gigas002](https://github.com/Gigas002))
- `WaylandContext::dispatch` takes a timeout ([`d5b8967`](https://github.com/Gigas002/imgvwr/commit/d5b8967), [@Gigas002](https://github.com/Gigas002))
- `InputEvent::Scroll` reports wheel notches, summed per pointer frame ([`c86796f`](https://github.com/Gigas002/imgvwr/commit/c86796f), [@Gigas002](https://github.com/Gigas002))
- added `Navigator::from_paths` for several files and directories ([`846525d`](https://github.com/Gigas002/imgvwr/commit/846525d), [@Gigas002](https://github.com/Gigas002))
- CPU renderer computes only the visible part of the zoomed image ([`a6ad41f`](https://github.com/Gigas002/imgvwr/commit/a6ad41f), [@Gigas002](https://github.com/Gigas002))
- GPU half-size levels are built 7–11× faster ([`bcaa5de`](https://github.com/Gigas002/imgvwr/commit/bcaa5de), [@Gigas002](https://github.com/Gigas002))
- SHM frames are double-buffered and drawn on the compositor's frame callback ([`84c67ed`](https://github.com/Gigas002/imgvwr/commit/84c67ed), [@Gigas002](https://github.com/Gigas002))
- `set_title` no longer needs the `decorations` feature ([`4dd9454`](https://github.com/Gigas002/imgvwr/commit/4dd9454), [@Gigas002](https://github.com/Gigas002))
- updated vello to 0.12 ([`a83d822`](https://github.com/Gigas002/imgvwr/commit/a83d822), [@Gigas002](https://github.com/Gigas002))
- added the `clock` (`Clock`, `SystemClock`, `ManualClock`) and `files` (`Files`, `RealFiles`) ports, which a frontend is tested through
- the `wayland` module and the `decorations` feature moved to the new `imgvwr-wayland` crate, with `keysym_from_str` (now `imgvwr_wayland::keys`, returning the raw keysym); `KeybindMap` maps `keybinds::Key` codes, so libimgvwr no longer depends on Wayland or xkbcommon
- the `renderer` module and the `gpu-vulkan`, `gpu-gles` and `dmabuf` features moved to the new `imgvwr-gui-ui` crate, which draws a plain RGBA `Image`; `loader::load` and the animation loaders return RGBA `loader::Bitmap`s instead of `image::DynamicImage`s

#### Fixed

- animations and JPEG XL images could allocate unbounded memory; animations over 1 GiB show their first frame ([`38e659e`](https://github.com/Gigas002/imgvwr/commit/38e659e), [@Gigas002](https://github.com/Gigas002))
- pointer position was unknown until the first motion; non-left buttons panned ([`ed71226`](https://github.com/Gigas002/imgvwr/commit/ed71226), [@Gigas002](https://github.com/Gigas002))

### imgvwr

#### Changed

- the viewer is a screen (state, view model, view) run in a loop over injected ports (the window, the renderer, the clock, the files), tested with fakes
- decoded images are held as RGBA, whatever the file held: an RGB photo takes a third more memory (a 24 MP JPEG: 151 → 177 MB peak)
- several paths and directories can be opened and browsed in order ([`846525d`](https://github.com/Gigas002/imgvwr/commit/846525d), [@Gigas002](https://github.com/Gigas002))
- config mistakes (unknown keys, bad values, unreadable files) are reported; an unusable `--config` is an error ([`c707535`](https://github.com/Gigas002/imgvwr/commit/c707535), [@Gigas002](https://github.com/Gigas002))
- errors print as `imgvwr: <path>: <message>` with exit status 1 ([`876804a`](https://github.com/Gigas002/imgvwr/commit/876804a), [@Gigas002](https://github.com/Gigas002))
- the event loop sleeps until input or the next animation frame instead of polling ([`5433bdc`](https://github.com/Gigas002/imgvwr/commit/5433bdc), [@Gigas002](https://github.com/Gigas002))
- `RUST_LOG=imgvwr=debug` logs each frame's render time ([`1e1a032`](https://github.com/Gigas002/imgvwr/commit/1e1a032), [@Gigas002](https://github.com/Gigas002))
- added `docs/AUDIT.md`; documented navigation, mouse, directories and config ([`9c4cff1`](https://github.com/Gigas002/imgvwr/commit/9c4cff1), [@Gigas002](https://github.com/Gigas002))

#### Fixed

- Delete could remove a file that failed to load instead of the image on screen ([`818b3db`](https://github.com/Gigas002/imgvwr/commit/818b3db), [@Gigas002](https://github.com/Gigas002))
- the default build showed a black window until input arrived ([`d5b8967`](https://github.com/Gigas002/imgvwr/commit/d5b8967), [@Gigas002](https://github.com/Gigas002))
- `imgvwr file.png` (a bare file name) failed to open ([`846525d`](https://github.com/Gigas002/imgvwr/commit/846525d), [@Gigas002](https://github.com/Gigas002))
- images were fitted to an 800×600 placeholder instead of the window, and never refitted ([`5f8ab18`](https://github.com/Gigas002/imgvwr/commit/5f8ab18), [@Gigas002](https://github.com/Gigas002))
- one wheel notch zoomed 1.5× the configured `scale_step` ([`c86796f`](https://github.com/Gigas002/imgvwr/commit/c86796f), [@Gigas002](https://github.com/Gigas002))
- some scale settings crashed on the first frame ([`c707535`](https://github.com/Gigas002/imgvwr/commit/c707535), [@Gigas002](https://github.com/Gigas002))
- the window had no title without the `decorations` feature ([`4dd9454`](https://github.com/Gigas002/imgvwr/commit/4dd9454), [@Gigas002](https://github.com/Gigas002))
- cargo manifest warning; CI now runs every `cargo deny` check ([`18dcd2c`](https://github.com/Gigas002/imgvwr/commit/18dcd2c), [@Gigas002](https://github.com/Gigas002))

## [1.1.0] - 2026-09-04

### libimgvwr

#### Changed

- major performance improvement for JPEG XL loading, upgrading to `jxl` 0.6 ([#97](https://github.com/Gigas002/imgvwr/pull/97), [@Gigas002](https://github.com/Gigas002))
- migrated GPU renderer to wgpu 30 ([#85](https://github.com/Gigas002/imgvwr/pull/85), [@Gigas002](https://github.com/Gigas002))
- migrated from `libc` to `rustix` ([#77](https://github.com/Gigas002/imgvwr/pull/77), [@Gigas002](https://github.com/Gigas002))

#### Fixed

- incorrect docs metadata in `Cargo.toml` manifests ([#76](https://github.com/Gigas002/imgvwr/pull/76), [@Gigas002](https://github.com/Gigas002))

### imgvwr

#### Changed

- added `docs/ARCHITECTURE.md` ([`8e948d1`](https://github.com/Gigas002/imgvwr/commit/8e948d1), [@Gigas002](https://github.com/Gigas002))
- updated README and links ([`353c03f`](https://github.com/Gigas002/imgvwr/commit/353c03f), [`887e117`](https://github.com/Gigas002/imgvwr/commit/887e117), [@Gigas002](https://github.com/Gigas002))

#### Fixed

- deployed release binary was missing built-in features ([#69](https://github.com/Gigas002/imgvwr/pull/69), [@Gigas002](https://github.com/Gigas002))
- renamed `LICENSE,txt` to `LICENSE.txt` ([#70](https://github.com/Gigas002/imgvwr/pull/70), [@Gigas002](https://github.com/Gigas002))
- clippy lints for Rust 1.98 ([#99](https://github.com/Gigas002/imgvwr/pull/99), [@Gigas002](https://github.com/Gigas002))
- typos CI job ([`3ab9813`](https://github.com/Gigas002/imgvwr/commit/3ab9813), [@Gigas002](https://github.com/Gigas002))

## [1.0.0] - 2026-04-19

[Unreleased]: https://github.com/Gigas002/imgvwr/compare/v1.3.0...HEAD
[1.3.0]: https://github.com/Gigas002/imgvwr/compare/v1.2.0...v1.3.0
[1.2.0]: https://github.com/Gigas002/imgvwr/compare/v1.1.0...v1.2.0
[1.1.0]: https://github.com/Gigas002/imgvwr/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/Gigas002/imgvwr/releases/tag/v1.0.0
