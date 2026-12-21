# Plan: imgvwr

## Goal

Bring imgvwr onto the layered architecture of [ARCHITECTURE.md](ARCHITECTURE.md) (§0,
"Migration pending") without changing anything a user sees: the same keys, mouse, window,
frames pixel for pixel, config, flags and exit codes. Done when §0 lists no pending item
and `scripts/gates.sh`, with the `crates` gate, passes.

## Decisions

Asked (the user, 2026-12-05, QA selector): the full migration, not boundaries only;
dependencies to their latest versions, majors included; dependabot groups all updates
into one pull request.

Chosen (details in [DECISIONS.md](DECISIONS.md)):

- Key names are the platform's: resolving `"bracketleft"` to a keysym (xkbcommon) moves
  to `imgvwr-wayland`; libimgvwr's bindings map plain key codes to actions.
- The renderer moves to `imgvwr-gui-ui` and works on plain RGBA buffers: libimgvwr hands
  out decoded frames as its own RGBA type, so neither the design system nor the binary
  needs `image`. The CPU path resizes with the same arithmetic as `image`'s
  `imageops::resize`, which it already reimplements for regions.
- The loop's ports: the window (the platform's events, size, frame pacing, presenting
  pixels, the title), a `Clock` for animations, and a `Files` port for deleting.

## Interface

Unchanged: [README.md](../README.md).

## Architecture

| Crate | Module | Responsibility |
| ----- | ------ | -------------- |
| libimgvwr | `loader/` | Decoding stills and animations into RGBA frames |
| libimgvwr | `navigator/`, `viewport/`, `keybinds/` | As today; bindings on plain key codes |
| libimgvwr | `clock/`, `files/` | The `Clock` and `Files` ports |
| imgvwr-wayland | (from `libimgvwr/src/wayland`) | The connection, the window, shm and dmabuf handles, input as plain events, key names |
| imgvwr-gui-ui | `renderer/` (from `libimgvwr/src/renderer`) | An RGBA image drawn scaled, rotated and shifted into an ARGB8888 frame, on the CPU or the GPU (vello) |
| imgvwr | `ui/` | The loop over its ports |
| imgvwr | `screens/viewer/` | State and what input does; `view_model/` (title, fit, filter, frame); `view/` (the renderer) |
| imgvwr | `app/` | Connecting, the GPU context, the screen run in the loop |
| imgvwr | `cli/`, `config/`, `settings/`, `logger/`, `completions/` | As today |

**Crate rules**: [CRATES.md](../crates/README.md) as agreed; no change.

**Screens**: one, the viewer.

## Risks and unknowns

| Risk | Check | Decides |
| ---- | ----- | ------- |
| The split changes what is drawn | 216 scripted sessions (6 looks: antialiasing off and each filter; 12 scripts of keys, scrolls, drags, resizes, deletions; 3 window sizes; 8 formats and a broken file), on the CPU: every frame's hash, the title, the scale, offset and rotation, before and after | Nothing ships until they're identical |
| vello is not bit-deterministic | 150 GPU frames read back twice from the old code differ by at most 1 per channel on ≤ 0.01 % of bytes; after the refactor, the same tolerance | Same |
| Holding every image as RGBA costs memory (RGB and grey images grow) | `scripts/measure.py` peak RSS on a large JPEG, before and after | Kept if within a third; else frames keep their decoded format |

## Milestones and steps

### 1. The layered architecture

- [x] 1.1 Dependencies updated, dependabot grouped (72346b4).
- [x] 1.2 Workspace lints; public items documented; libimgvwr's `Clock` and `Files` ports.
- [x] 1.3 `imgvwr-wayland`: the Wayland module moves out of libimgvwr, with key names;
      bindings on plain key codes.
- [x] 1.4 libimgvwr hands out RGBA frames; `imgvwr-gui-ui`: the renderer on plain buffers,
      without `image`. Done when the CPU frames are identical and the GPU frames within
      the noise.
- [x] 1.5 The loop with its ports in `ui/`, `screens/viewer` as state + view model + view,
      `app/`, the fakes. Done when the frames are identical.
- [x] 1.6 The template's scripts and the `crates` gate in CI; AGENTS.md's commands; §0's
      Migration pending emptied.

## Progress

- 1.1 72346b4.
- 1.2: `unsafe_code` is denied workspace-wide and allowed at the four sites that need it
  (two shared-memory maps, the keymap, the GPU surface), each with its safety argument.
  The config tests no longer set `HOME` and `XDG_CONFIG_HOME` in the test process: the
  path functions take them. Deleting goes through `RealFiles` already; the clock is used
  from step 1.5.
- 1.3: the 216 CPU sessions are identical. libimgvwr's `tracing` is optional now, on for
  the features that log (the animation loaders, the GPU renderer): the Wayland code was
  its only user in the other builds.
- 1.4: the 216 CPU sessions are identical; the 150 GPU frames match the old code's
  within its noise (this run: bit for bit). Before `image` left, the resampler over a
  whole image was checked against `imageops::resize`: 300 resizes (6 sizes, 10 scales
  from 0.01 to 3.3, every filter) identical, so the zoomed-out cache uses it. Peak RSS
  showing a 24 MP JPEG in a headless sway (`scripts/measure.py`, 5 runs): 151.1 MB before,
  177.3 MB after (+17 %, an RGB image held as RGBA), same time; within the risk's third.
- 1.5: the 216 CPU sessions are identical, now driven through `ViewerScreen`; the 150 GPU
  frames are within the noise (at most 1 per channel). The old and new release binaries
  in a private headless sway, captured with `grim`: three images, as opened and after a
  resize to 333 x 222, pixel for pixel the same (CPU and GPU readback builds). The
  `dmabuf` build finds no GPU adapter for a surface in that sway, before as after, so it
  was not compared there. Animations step on the injected clock (`ImageHolder::next_at`
  is a `Duration` on it, no longer an `Instant`).
- 1.6: `scripts/gates.sh` passes with the `crates` gate ("4 crates follow docs/CRATES.md");
  `stress.sh 20`: 20 x 4 binaries, no failures, after dcb580f (the GPU tests had run the
  GPU out of memory when every binary ran at once). Release builds are stripped
  (`[profile.release]`); `deploy.yml` already stripped its binary. Only libimgvwr is
  published, as before: the new crates are path dependencies of the binary.

---

## Rework (2026-12-18)

### Goal

Rework imgvwr across codecs, rendering architecture, performance, and Wayland UX:
pure-Rust AVIF (`zenavif 0.2`), natural filename sorting, EXIF orientation, headless
session logic in `libimgvwr`, off-UI-thread decoding with optional prefetch, per-rasterizer
renderer crates (`imgvwr-render`, `imgvwr-render-sw`, `imgvwr-render-vello-cpu`,
`imgvwr-render-gpu` with separated `vulkan/` and `egl/`), premultiplied alpha + unified
configurable background color, zero-copy SHM rendering, benchmark-driven Vello selection
(`vello` vs `vello_gpu` and `sw` vs `vello_cpu`), runtime `--renderer` selection,
frontend-owned fd polling, fractional/integer HiDPI, key repeat, and `wp_cursor_shape_v1`.

### Decisions (agreed via QA selector, 2026-12-18)

- **No `winit`**: keep custom `imgvwr-wayland`.
- **Crate topology (7 crates)**: drop `imgvwr-gui-ui` until widgets exist; split rendering
  into `imgvwr-render` (shared contract/types/geometry), `imgvwr-render-sw` (direct CPU
  pixel resampler), `imgvwr-render-vello-cpu` (`vello_cpu`), and `imgvwr-render-gpu`
  (`wgpu` + Vello, with `vulkan/`, `egl/`, `readback/`, and `swapchain/` for `dmabuf`).
- **GPU backend separation**: `gpu-vulkan` compiles only `wgpu/vulkan`, `gpu-egl` (renamed
  from `gpu-gles`) compiles only `wgpu/gles`; `dmabuf` swapchain stays Vulkan-only.
- **Benchmark spike**: measure `vello 0.12` vs `vello_gpu 0.5` AND `sw` vs `vello_cpu`
  with `scripts/measure.py` on 24 MP & 96 MP images to choose the GPU engine and default
  CPU rasterizer.
- **Runtime renderer selector**: `window.renderer` / `--renderer` (`auto | sw | vello-cpu | vulkan | egl`, default `auto`).
- **AVIF**: pure-Rust `zenavif 0.2` (no `unsafe-asm`) for both `avif` and `avif-anim`,
  dropping `libdav1d` and `mp4parse`.
- **Background color & alpha**: `window.background` / `--background` (`#RRGGBB`,
  `#RRGGBBAA`, or `"transparent"`, default `#000000`) unified across all paths, with
  premultiplied alpha everywhere.
- **Dispatch in frontend + headless session**: frontend `ui` owns `poll()` multiplexing
  Wayland + async loader + timers; `libimgvwr` owns format loading, broken-file skipping,
  and animation/session logic.
- **Async decoding + prefetch**: background worker thread with stale-load cancellation and
  bounded neighbor prefetch (prev + current + next), toggled at runtime via `viewer.prefetch`
  / `--prefetch` (default `true`).
- **HiDPI**: `wp_fractional_scale_v1` + `wp_viewporter` with fallback to
  `wl_surface::preferred_buffer_scale` + `set_buffer_scale`; `scale = 1.0` = 1 image pixel
  per physical display pixel.
- **Key repeat**: `wl_keyboard.repeat_info` + `xkb_keymap_key_repeats`; repeats navigation
  (`Left`/`Right`) and rotation (`[`/`]`), never `Delete` or `Quit`.
- **Cursor shape**: `wp_cursor_shape_v1` only (`Default` normally, `Grabbing` while dragging).
- **EXIF orientation**: applied automatically on load for all formats (no extra toggle).
- **Natural sort**: own zero-dependency case-insensitive ASCII natural sort with
  case-sensitive tiebreaker.

### Milestones and steps

#### 2. Core library (`libimgvwr`) & codecs

- [x] 2.1 Zero-dependency case-insensitive natural sort in `libimgvwr::navigator`.
- [x] 2.2 Automatic EXIF/container orientation in `libimgvwr::loader`.
- [x] 2.3 Replace `dav1d` + `mp4parse` with pure-Rust `zenavif 0.2` for `avif` and `avif-anim`.
- [x] 2.4 Headless viewer session (`libimgvwr::session`) owning media loading, animation
      ticking, skip-broken-file navigation, deletion, and action dispatch.

#### 3. Renderer crates, alpha/background, zero-copy SHM & benchmark spike

- [x] 3.1 Split `imgvwr-gui-ui` into `imgvwr-render`, `imgvwr-render-sw`,
      `imgvwr-render-vello-cpu`, and `imgvwr-render-gpu` (with separated `vulkan/` and
      `egl/` modules, `gpu-egl` feature, and `dmabuf` swapchain in GPU crate); update
      `docs/CRATES.md`, `docs/ARCHITECTURE.md`, and CI workflows.
- [x] 3.2 Fix premultiplied alpha in `imgvwr-render-sw` and mip halving, and unify
      configurable background color (`window.background` / `--background`, default `#000000`)
      across all paths.
- [x] 3.3 Zero-copy SHM (`render_into(&mut [u8])`) + reusable GPU staging buffer, measured
      before/after with `scripts/measure.py`.
- [x] 3.4 Benchmark spike (`vello` vs `vello_gpu`, `sw` vs `vello_cpu` on 24 MP & 96 MP
      images), lock chosen GPU engine and default CPU rasterizer, and add runtime
      `window.renderer` / `--renderer`.

#### 4. Frontend polling, async decoding & Wayland UX

- [x] 4.1 Move blocking `poll()` out of `imgvwr-wayland` into frontend `imgvwr::ui`
      (non-blocking `imgvwr-wayland` exposing `AsFd` / `prepare_read` / `dispatch_pending`).
- [x] 4.2 Background decode worker + bounded neighbor prefetch (`viewer.prefetch` /
      `--prefetch`, default `true`), waking the frontend poller via `eventfd`.
- [x] 4.3 Fractional + integer HiDPI (`wp_fractional_scale_v1`, `wp_viewporter`,
      `preferred_buffer_scale`), physical-pixel rendering and pointer scaling.
- [x] 4.4 Key repeat (`wl_keyboard.repeat_info` + `xkb_keymap_key_repeats`), repeating
      navigation and rotation only, never Delete or Quit.
- [x] 4.5 Cursor shape (`wp_cursor_shape_v1`: `Default`, `Grabbing` while dragging).

#### 5. Docs, verification & final audit

- [x] 5.1 Sync README, `examples/config.toml`, `CHANGELOG.md`, `docs/DECISIONS.md`, and
      CI workflows; grep repo for stale references.
- [x] 5.2 Run full `scripts/gates.sh` (all 3 levels), `cargo deny check`, `scripts/stress.sh 20`,
      `scripts/coverage.sh`, and release binary smoke checks.

### Rework Progress

- 2.1: zero-dependency case-insensitive ASCII natural sort (`natural_cmp`) in `libimgvwr::navigator` with deterministic byte-order tiebreaker; verified strict total order over 8000 triples, all gates and `stress.sh 20` pass.
- 2.2: automatic EXIF orientation applied via `image::ImageDecoder::orientation()` + `DynamicImage::apply_orientation()` for stills and animations (`jxl` 0.8 already defaults `adjust_orientation = true`); verified all 8 EXIF orientations on PNG + 90° CW JPEG, all gates and `stress.sh 20` pass.
- 2.3: replaced `image/avif-native` (`dav1d 0.11`), `dav1d 0.12`, `mp4parse`, and manual YUV→RGB with pure-Rust `zenavif 0.2` (`prefer_8bit`, MIAF `irot`/`imir`/EXIF orientation, streaming animation budget); dropped `libdav1d-dev` from CI and README; `cargo deny check`, all gates, and `stress.sh 20` pass.
- 2.4: moved format-extension dispatch (`loader::load_media`), animation playback (`ImageHolder`), broken-file skipping, deletion, and repeat-safe action handling into `libimgvwr::session::Session`; `ViewerScreen` now only translates platform input and holds display options; all gates and `stress.sh 20` pass.
- 3.1: replaced `imgvwr-gui-ui` with 4 dedicated crates (`imgvwr-render`, `imgvwr-render-sw`, `imgvwr-render-vello-cpu`, `imgvwr-render-gpu`); renamed `gpu-gles` → `gpu-egl` and verified via `cargo tree` that `gpu-vulkan` compiles only `ash` and `gpu-egl` compiles only `glow`/`khronos-egl`; `7 crates follow docs/CRATES.md`, `cargo deny check`, all gates, and `stress.sh 20` (20 × 7 binaries) pass.
- 3.2: fixed premultiplied alpha in `imgvwr-render::mip::halve`, `imgvwr-render-sw` resampling/compositing, and `imgvwr-render-gpu::readback` (verified all three regression tests failed before the fix); added unified `window.background` / `--background` (default `#000000`, supporting `#RRGGBB`, `#RRGGBBAA`, `transparent`) across all paths; all gates and `stress.sh 20` pass.
- 3.3: switched SHM rendering to zero-copy `Window::present_with` / `WaylandContext::commit_frame_with` + `render_into(&mut [u8])` and reused `wgpu` readback staging buffer across same-size frames; `scripts/measure.py` (10 runs, 60 panning frames at 1920×1080 on 24 MP): 442.95 ms → 361.48 ms median (-18.4 %). All gates pass.
- 3.4: benchmarked `vello 0.12` vs `vello_gpu 0.5` (-16.5% to -17.0% on 24 MP, -106 to -391 MB RSS) and `sw` vs `vello_cpu 0.5` (-40.2% to -86.7% wall time, -78 MB RSS zoomed-out after lazy level-0 cache fix); migrated `imgvwr-render-gpu` to `vello_gpu 0.5` (direct swapchain rendering without `TextureBlitter`, GLES 3.0 compatible), added `cpu-vello` to `imgvwr` default features, and added runtime `window.renderer` / `--renderer` (`auto | sw | vello-cpu | vulkan | egl`). All gates, `cargo deny check`, and `stress.sh 20` pass.
- 4.1: moved `rustix::event::poll` out of `imgvwr-wayland` into frontend `imgvwr::ui`; `WaylandContext` now exposes non-blocking `AsFd`, `flush`, `prepare_read` (`ReadGuard`), and `dispatch_pending` (dropping `event`/`time` features from `imgvwr-wayland`), while `imgvwr::ui` owns multi-fd polling (`poll_fds` / `poll_wayland`). All gates and `stress.sh 20` pass.
- 4.2: added `libimgvwr::async_loader::AsyncLoader` (background worker thread, stale-request cancellation, 256 MiB bounded neighbor cache), wired `EventFdDecoder` into `imgvwr::ui` (`poll_wayland` wakes immediately via `eventfd`), added `viewer.prefetch` / `--prefetch` (default `true`), and preserved the Delete-displayed-image invariant across async navigation. All gates and `stress.sh 20` pass.
- 4.3: added HiDPI scaling in `imgvwr-wayland` via `wp_fractional_scale_v1` + `wp_viewporter` (with `wl_surface.preferred_buffer_scale` + `set_buffer_scale` integer fallback), rendering buffers/swapchain at native physical pixels and scaling pointer coordinates/deltas so `scale = 1.0` equals 1 image pixel per physical display pixel. All gates and `stress.sh 20` pass.
- 4.4: added client-side Wayland key repeat (`wl_keyboard.repeat_info`, `wl_keyboard.leave`, `xkb_keymap_key_repeats`) via clock-injected `RepeatTracker` in `imgvwr-wayland` and integrated repeat timers into `imgvwr::ui::run`; repeats navigation and rotation while blocking repeated `Delete` and `Quit`. All gates and `stress.sh 20` pass.
- 4.5: added `wp_cursor_shape_v1` support in `imgvwr-wayland` (`Default` normally, `Grabbing` while left-button dragging, using the `wl_pointer.enter` serial; no-op when unsupported). All gates and `stress.sh 20` pass.
- 5.1–5.2: synced README, `examples/config.toml`, `CHANGELOG.md`, and crate READMEs; verified zero stale references, all quality gates (minimal/default/full), `cargo deny check`, `stress.sh 20`, `coverage.sh`, and release binary smoke checks.


