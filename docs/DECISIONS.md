# Decisions

Why imgvwr is the way it is. One entry per decision: dependencies above all
(ARCHITECTURE.md §10.2), but also layouts, formats and trade-offs a newcomer would
question. Newest last. When a decision is reversed, add a new entry and point the old one
to it; don't delete history.

Format:

```markdown
## <YYYY-MM-DD> <short title>

**Decision**: <what>. **Why**: <the reason, the constraint>. **Alternatives**: <what else
was considered, and why not>. **Cost**: <weight, binary size, lock-in>, if any.
```

---

## 2026-12-05 The target architecture, from the rust template

### Layers and crate rules

**Decision** (the user, through the QA selector): imgvwr follows the rust template's
layers (ARCHITECTURE.md §1.1): `libimgvwr` holds the domain and the use cases together
(one frontend shares them, so a separate use-case crate would add nothing yet); the look
is the design system `imgvwr-gui-ui`; the Wayland connection is the platform crate
`imgvwr-wayland`. The crate rules are [CRATES.md](../crates/README.md), checked by the template's
`scripts/check_crates.py`; the crates stay at the repository root and keep their names.
**Why**: the frontends only read input and draw, so behaviour is the same everywhere and
tested without a UI; the compiler enforces the boundaries. **Alternatives**: moving every
crate into `crates/` (path churn for CI and packaging), a use-case crate in every
repository (busywork for one frontend). **Cost**: the refactor in ARCHITECTURE.md §0.

### UI: design system, screens as state + view model + view

**Decision** (the user): the UI's look lives in its own design system crate (tokens, atoms,
molecules; plain values, no domain), and each screen is state, a pure view model and a pure
view; widgets are props and render (ARCHITECTURE.md §4.1). **Why**: what a screen says is
tested without a terminal, its layout from a view model built by hand; the look is set in
one place. **Alternatives**: a design-system module inside the frontend (nothing stops
domain types leaking in), draw functions reading state directly (every test through the
screen).

### The Wayland connection in a platform crate

**Decision** (the user): the Wayland connection, surfaces, buffers, outputs and input are
`imgvwr-wayland`, a library of their own: neither in the headless `libimgvwr` nor in the binary
(ARCHITECTURE.md §4.1). **Why**: the domain stays testable without a compositor, and the
protocol plumbing, the look and the screens change and are tested apart. **Alternatives**:
Wayland in the library (not headless), or in the binary (protocol, look and screens mixed).

### Fakes at ports, no mock library

**Decision**: what tests can't use for real (time, input, a terminal, a service) sits behind
a port with a hand-written fake (ARCHITECTURE.md §7.7). **Why**: mocks pin how code works
inside and break on every refactor; fakes are asserted on results.

### Questions through the QA selector, up front

**Decision** (the user): agents ask every open question before a job, in the question
selector, each option with its pros and cons, the recommended one first (AGENTS.md rule
9); a point enters the docs only once agreed there (rule 12). **Why**: the user decides
what matters once, with the trade-offs in view, instead of finding a guess in the code.

### Dependabot: one grouped pull request

**Decision** (the user): dependabot groups every Cargo update, majors included, into one
weekly pull request, and every GitHub Actions update into another. **Why**: one pull
request a week to review, and the lockfile moves as a whole. **Alternatives**: majors in
pull requests of their own (more pull requests). **Cost**: a major that breaks the build
holds the whole group until it's fixed in that pull request.

## 2026-12-05 The migration (docs/PLAN.md milestone 1)

### `unsafe` is denied, not forbidden

**Decision**: the workspace denies `unsafe_code` instead of forbidding it, and the four
places that need it (mapping the shared-memory pool twice, the keymap the compositor
sends, the GPU surface on the Wayland handles) allow it with their safety argument.
**Why**: `forbid` cannot be lifted where the platform needs it, and those calls have no
safe form. **Alternatives**: no lint (any new `unsafe` goes unnoticed).

### Key names are the platform's

**Decision**: resolving a key name from the config (`"bracketleft"`, `"["`) to a keysym
lives in `imgvwr-wayland` (`keys`), and input events carry the raw keysym; libimgvwr's
bindings map plain `Key` codes to actions. **Why**: xkbcommon is the platform's library
(CRATES.md), and what a key does is domain, whatever the platform calls it.
**Alternatives**: libimgvwr keeping xkbcommon for names (the headless crate would link the
keyboard library).

### The renderer draws plain RGBA buffers

**Decision**: `imgvwr-gui-ui` draws an `Image` (width, height, RGBA8 bytes) placed by a
`View`; libimgvwr decodes into its own RGBA `Bitmap`; neither the design system nor the
binary uses `image`. The CPU path's full resize is its own resampler, which matched
`imageops::resize` byte for byte when it moved. **Why**: `image` is the domain's
(CRATES.md), and a design system takes plain values. **Alternatives**: allowing `image`
in the design system (the look would depend on the decoder), keeping frames in their
decoded format (a pixel type per format in the renderer). **Cost**: an RGB image takes a
third more memory (measured: 151 → 177 MB peak for a 24 MP JPEG).

### The loop's ports: a window and a renderer

**Decision**: `ui::run` takes a `Window` (dispatch, input, size, frame pacing, title,
committing shared-memory frames; `WaylandContext` implements it) and a `Renderer` (draws a
`FrameVm` onto the window), plus the `Clock` and `Files` ports. The app picks the renderer
for the build: CPU into shared memory, GPU read back into shared memory, or the dmabuf
swapchain. **Why**: the three drawing paths differ only in where pixels go, so one port
keeps the loop and the screen free of the build's features, and a recording fake tests
them. **Alternatives**: one port per path (the loop would branch on features again); the
renderer as part of the window (the platform crate would depend on the design system).

### The GPU tests take turns across processes

**Decision**: the GPU render tests hold an exclusive lock on a file in the system's temp
directory while their context exists. **Why**: `scripts/stress.sh` runs every test
binary at once, and a vello context per test ran a 6 GB GPU out of memory (9 of 80 runs
failed; the code before the refactor failed the same way). **Alternatives**: one context
per process (still one per process at once, and a failed render broke the others: 11
failures); treating out of memory as "no GPU" (it would hide real failures). **Cost**:
the GPU tests run one at a time across processes.

## 2026-12-18 Rework architecture and UX decisions

### Renderer crates separated from design system (no `winit`)

**Decision** (the user, through the QA selector): drop `imgvwr-gui-ui` until actual UI
widgets (status bar/HUD) exist, keep custom `imgvwr-wayland` (no `winit`), and split
rendering into `imgvwr-render` (shared plain types and geometry), `imgvwr-render-sw`
(direct CPU pixel resampler), `imgvwr-render-vello-cpu` (`vello_cpu`), and
`imgvwr-render-gpu` (`wgpu` + Vello, with separated `vulkan/`, `egl/`, `readback/`, and
`swapchain/` for `dmabuf`).
**Why**: a design system owns visual tokens and widgets, not rasterizers or GPU backends;
per-rasterizer crates let `scripts/check_crates.py` enforce that `sw` cannot pull
`vello_cpu` or `wgpu`, and `vulkan`/`egl` no longer leak into each other's builds.
**Alternatives**: keeping renderers inside `imgvwr-gui-ui`, a single `imgvwr-render` crate
with submodules, or moving windowing to `winit`. **Cost**: 7 workspace crates instead of 4.

### Pure-Rust AVIF via `zenavif 0.2`

**Decision** (the user): replace `image/avif-native` (`dav1d 0.11`), `dav1d 0.12`,
`mp4parse`, and the hand-written YUV→RGB converter with pure-Rust `zenavif 0.2` (default
safe features, no `unsafe-asm`), keeping the `avif` and `avif-anim` Cargo features.
**Why**: removes the system `libdav1d` dependency and duplicate `dav1d` crates in
`Cargo.lock`, adds 10/12-bit, alpha, and `irot`/`imir`/EXIF support, and matches imgvwr's
`AGPL-3.0-only` license. **Alternatives**: keeping `dav1d` + `mp4parse`, or enabling
`zenavif/unsafe-asm` (requires asm build tooling). **Cost**: slightly slower pure-Rust
AV1 decoding on very large files.

### Unified background color, runtime renderer and prefetch, and Wayland UX

**Decision** (the user): unify background color across all rendering paths via
`window.background` / `--background` (default `#000000`, supporting `#RRGGBB`, `#RRGGBBAA`,
and `"transparent"`), add runtime `window.renderer` / `--renderer` (`auto` default) and
`viewer.prefetch` / `--prefetch` (default `true`), apply EXIF orientation automatically on
load, use a zero-dependency case-insensitive natural sort with case-sensitive tiebreaker,
support fractional + integer HiDPI (`scale = 1.0` = 1 physical pixel), repeat only
navigation and rotation on `wl_keyboard.repeat_info`, and set cursor shapes via
`wp_cursor_shape_v1` only (`Default` / `Grabbing`).
**Why**: consistent rendering across CPU/GPU/swapchain, responsive browsing on large
images, crisp HiDPI display, and safe key repeat that cannot accidentally bulk-delete.

### 2026-12-18: Benchmark spike locks `vello_gpu 0.5` for GPU and `cpu-vello` in default features

Measured with `scripts/measure.py` at 1920×1080 (`FilterMethod::Triangle`, panning) on
RTX 3060 Laptop GPU (Vulkan) + Ryzen CPU:

- **`vello 0.12` vs `vello_gpu 0.5` (Vulkan, SHM readback)**:
  - 24 MP zoomed-out (`scale=0.32`, 40 frames, n=8): `535.94 ms` (676.5 MB RSS) → **`447.52 ms` (-16.5 %, 570.4 MB RSS)**
  - 24 MP zoomed-in (`scale=2.5`, 40 frames, n=8): `496.67 ms` (653.6 MB RSS) → **`412.43 ms` (-17.0 %, 638.9 MB RSS)**
  - 96 MP zoomed-in (`scale=2.5`, 20 frames, n=5): `565.60 ms` (1213.6 MB RSS) → **`573.62 ms` (+1.4 %, 822.1 MB RSS, -391.5 MB RSS)** while uploading full 12000×8000 texture without 8192-atlas crop churn.
- **`sw` vs `vello_cpu 0.5` (CPU, zero-copy SHM)**:
  - 24 MP zoomed-out (`scale=0.32`, 40 frames, n=6): `307.31 ms` (229.7 MB RSS) → **`183.85 ms` (-40.2 %, 151.4 MB RSS)**
  - 24 MP zoomed-in (`scale=2.5`, 40 frames, n=6): `1.110 s` (123.8 MB RSS) → **`148.13 ms` (-86.7 %, 7.5× faster, 197.1 MB RSS)**
  - 96 MP zoomed-in (`scale=2.5`, 20 frames, n=5): `694.64 ms` (398.4 MB RSS) → **`283.10 ms` (-59.2 %, 746.4 MB RSS)**

**Decision**:
- Migrate `imgvwr-render-gpu` from `vello 0.12` to `vello_gpu 0.5` (`default-features = false, features = ["wgpu", "full_image_support"]`): faster on 24 MP, far lower RSS, renders directly to the swapchain without `TextureBlitter`, works on EGL/GLES 3.0 without compute shaders, and shares `vello_common 0.5` with `vello_cpu 0.5`.
- Include `cpu-vello` in `imgvwr`'s `default` features (`imgvwr-render-sw` remains always compiled in for `--no-default-features` and `--renderer sw`).
- Expose runtime selection via `window.renderer` / `--renderer` (`auto | sw | vello-cpu | vulkan | egl`).

## 2026-12-21 Quick gate per commit, all gates before a push

**Decision**: every commit passes `scripts/gates.sh quick` (formatting, clippy and tests at
the default level); the full `scripts/gates.sh` runs once, before a push and before an
agent reports a job done (AGENTS.md rule 1, ARCHITECTURE.md §11). **Why**: the full run
builds clippy and the tests three times, too slow for small commits; the quick gate still
keeps each commit building and passing its tests, so commits can be cherry-picked and
bisected. **Alternatives**: the full gates on every commit (slow, and it pushes towards
bigger commits); only `cargo check` and fmt per commit (a commit with a failing test can
land). **Cost**: a failure at another feature level, in the docs or in `cargo deny` shows
up at the end of a job instead of at the commit that caused it.

## 2026-12-21 `cargo update` at the start of every job

**Decision**: every job starts with `cargo update`; a changed `Cargo.lock` passes the quick
gate and is committed on its own, `chore: bump deps`, before any other change (AGENTS.md
rule 7, WORKFLOW.md phase 0). **Why**: the work is built and tested against current
dependencies, and the bump can be cherry-picked or reverted apart from the work.
**Alternatives**: updating once before a push (the work was tested against stale
dependencies; a break shows up late); folding the lock into the first change (unrelated
churn in that commit). **Cost**: one more commit in most jobs.

## 2026-12-21 Manual upgrades weighed, never silent

**Decision**: after `cargo update`, agents check what it could not apply (new majors) and
new APIs of updated crates; each that would improve the project goes to the user in the QA
selector with its pros, cons and price, and is done only if picked (AGENTS.md rule 7,
WORKFLOW.md phase 0). **Why**: a major upgrade can remove code or speed things up, but it
can also break an interface or raise the MSRV; the user decides with the trade-off in
front of them. **Alternatives**: waiting for dependabot's weekly pull request (no
assessment of what the upgrade buys); upgrading majors without asking (surprise breakage).
**Cost**: one more question in jobs where an upgrade is worth it.

## 2026-12-21 Smallest commits, one changelog commit per job

**Decision**: each commit is the smallest change that stands on its own (builds, passes the
quick gate, carries its tests and the docs it makes true); CHANGELOG lines are written
together in one `docs: update changelog` commit before a push (AGENTS.md rule 2,
WORKFLOW.md § Commits). **Why**: small commits can be cherry-picked onto other branches and
reverted alone; a CHANGELOG line in each commit makes nearly every cherry-pick conflict on
`CHANGELOG.md`. **Alternatives**: the changelog line in each commit (complete commits, but
conflicting cherry-picks); tests, code and docs in separate commits (a fix could be picked
without its regression test, and a test-only commit fails on its own). **Cost**: a
cherry-picked change needs its changelog line picked or written by hand.

## 2026-12-21 The user picks the branch

**Decision**: agents always ask, in the QA selector, which branch a change goes into (a new
branch, the current one, or another), even when nothing else is open (AGENTS.md rule 9).
**Why**: where a change lands (a pull request, a release branch, straight onto the default
branch) is the user's decision, and a wrong guess means moving commits around.
**Alternatives**: always a new `feat/`/`fix/` branch (wrong when the user works on one
branch, or wants the change on an existing one). **Cost**: one question in every job.

## 2026-12-21 Skills in `.agents/skills`, linked for Claude Code

**Decision**: the skills live in `.agents/skills/`, which Codex and Antigravity read; the
symbolic link `.claude/skills` points there for Claude Code, which reads only
`.claude/skills/`. **Why**: one copy of each skill for every agent; the vendor-neutral path
is read by two of the three without help. **Alternatives**: a copy per agent (they drift
apart); `.claude/skills` as the real directory and `.agents/skills` as the link (the same,
with the link on the side of the agents that read the shared path). **Cost**: a Windows
clone without symbolic links enabled (`core.symlinks`) gets a text file instead of the
link, and Claude Code finds no skills there.

## 2026-12-21 One `AGENTS.md` for every coding agent

**Decision**: `AGENTS.md` holds the instructions for every agent, with a table of what
each one reads, where its skills are and which tool is its QA selector (Claude Code
`AskUserQuestion`, Codex `request_user_input`, Antigravity `ask_question`), and how to
ask without one. `CLAUDE.md` only imports it (`@AGENTS.md`), because Claude Code reads
`AGENTS.md` itself only when there is no `CLAUDE.md`. **Why**: Codex, Antigravity and most
other agents read `AGENTS.md`; one file means no two agents follow different rules
(AGENTS.md rule 12). Procedures stay in `docs/agents/` and the skills, so `AGENTS.md`
stays short, well under Codex's 32 KiB and Antigravity's 24 KB per-file limits.
**Alternatives**: a file per agent (`CLAUDE.md`, `GEMINI.md`, ...) with copied rules
(they drift apart); a symbolic link `CLAUDE.md` → `AGENTS.md` (no place for lines only
Claude Code needs, and Claude Code's editing tools refuse to write through it).

## 2026-12-21 Crates in `crates/`

**Decision**: the crates sit in `crates/`, each in the folder of its name, as in the
template; they were at the repository root. **Why**: the user asked for it: the root keeps
the workspace, docs and scripts apart from the crates, and the layout matches the
template's other projects. **Alternatives**: the crates at the root (the old layout).

## 2026-12-21 `libimgvwr` is `imgvwr-core`

**Decision**: the domain crate is `imgvwr-core` (folder `crates/imgvwr-core`, Rust path
`imgvwr_core`), the template's name for it, instead of `libimgvwr`. **Why**: the user
chose the template's names for this project. crates.io keeps `libimgvwr` at its last
version; `imgvwr-core` is a new name there. **Alternatives**: keep `libimgvwr` (no rename
for dependents, but unlike the template).

## 2026-12-21 crates.io publishing off for now

**Decision**: `deploy.yml`'s crates.io job is commented out; a tag makes the GitHub
release only. **Why**: the user stopped crates.io publishing until they decide what
happens there to the renamed crates. **Alternatives**: keep publishing (it would publish
the new names before that decision).

## 2026-12-21 The crate rules in `crates/README.md`

**Decision**: the crate rules (the graph, what each crate may depend on, who owns what)
moved from `docs/CRATES.md` to `crates/README.md`, where the template keeps them.
**Why**: the user asked for a README at the `crates/` level, as in the way* projects; the
rules are what that README says, so one file holds them. **Alternatives**: keep
`docs/CRATES.md` and add a short `crates/README.md` pointing to it (two files to keep in
step).

## 2026-12-22 The Wayland window on smithay-client-toolkit

**Decision** (the user, through the QA selector): `imgvwr-wayland` is built on
`smithay-client-toolkit` 0.21 (default features off: no calloop, no xkbcommon) where it
has a module (registry, compositor and frame callbacks, outputs, the xdg window and its
decorations, seat and pointer, shared memory, cursor shape), and dispatches the rest raw:
`wp_fractional_scale_v1` and `wp_viewporter` (sctk has neither), `wl_keyboard` (sctk's
needs its xkbcommon feature and repeats keys only through calloop; imgvwr keeps its own
repeat tracker) and `wl_buffer.release` (the two buffer slots stay imgvwr's). Globals are
bound at sctk's highest versions: `xdg_wm_base` 6 (was 5), `wl_seat` 10 (was 9),
`wp_cursor_shape_manager_v1` 2 (was 1); `wl_compositor` 6 as before; `wl_output` 4 and
`zxdg_output_manager_v1` 3 are new.

What changes with it:
- **Integer scale** on compositors without `wl_compositor` 6
  (`wl_surface.preferred_buffer_scale`): sctk takes it from the outputs the surface is on;
  before, it stayed 1 there.
- **Pointer**: sctk groups each `wl_pointer.frame` (and makes every event its own frame
  before v5, as imgvwr did for scrolling).
- **Buffers**: the pool is sctk's `RawPool` (the `shm` module and its `memfd`/`mmap` code
  are gone); the same two slots alternate on `wl_buffer.release` as before.
- **Decorations**: sctk's window asks for server-side decorations with the
  `decorations` feature and `decorations = true`; otherwise no decoration object is made,
  as before.
- **API** (breaking for code using `imgvwr-wayland` directly): the public `shm` module is
  removed.

Checked in a headless sway at scales 1, 1.5 and 2 against the previous build, with a
virtual pointer scrolling and dragging: the same zoom steps, offsets and screenshots.

**Why**: the user's choice: less protocol code to keep (sctk does the binding, the
configure acks, ping/pong, decorations, the frame callbacks and the pointer frames), at
sctk's protocol versions. **Alternatives**: keeping the raw `wayland-client` code.
**Cost**: a dependency with its own release pace; `imgvwr-wayland` no longer depends on
rustix.

## 2026-12-22 The keymap is read, not mapped

**Decision** (the user asked for every `unsafe` block that has a safe form without losing
speed to go): the keymap the compositor sends is read with one positional read (`pread`,
`FileExt::read_exact_at` at offset 0) and compiled with `xkb::Keymap::new_from_string`,
instead of `unsafe` `Keymap::new_from_fd`, which maps it. **Why**: no `unsafe`; a
positional read neither uses nor moves a file offset the compositor may share between
clients; a file shorter than the size it announced is an error instead of a `SIGBUS`.
**Alternatives**: keeping the mapping. **Cost**: one copy of the keymap (a few dozen
kilobytes) per `wl_keyboard.keymap`, which comes at start and on a layout change.
The one `unsafe` block left is the GPU surface on the raw Wayland handles
(`create_surface_unsafe`), which has no safe form.
