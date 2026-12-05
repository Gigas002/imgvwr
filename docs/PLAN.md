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

**Crate rules**: [CRATES.md](CRATES.md) as agreed; no change.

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

