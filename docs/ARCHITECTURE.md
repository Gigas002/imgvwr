# Architecture

How imgvwr is structured, and what must hold before any change is committed. These are
rules, not suggestions: "must" means a reviewer (or an audit) treats a violation as a
defect. When a rule doesn't fit, change this document in the same commit and record why in
[`DECISIONS.md`](DECISIONS.md). The rules come from the rust template; §0 says how they map
onto this repository, and what doesn't follow them yet.

## 0. This repository

| Crate | Layer | Status | Owns |
| ----- | ----- | ------ | ---- |
| `libimgvwr` | Domain and use cases | exists | Loading and decoding images and animations (the format features), the navigator over a folder, the viewport's zoom and pan maths, key bindings; headless |
| `imgvwr-wayland` | Platform (Wayland) | planned | The Wayland connection: the window surface, outputs and scaling, dmabuf, keyboard and pointer input as plain events (today `libimgvwr/src/wayland`) |
| `imgvwr-gui-ui` | Design system | planned | The look and the renderer: the image and overlays drawn on the GPU surface it is given (today `libimgvwr/src/renderer`) |
| `imgvwr` | Frontend | exists | The binary: cli, config, settings, logger, completions, the loop, the viewer's screen (state, view model, view) |

What each may depend on, and who owns what: [CRATES.md](CRATES.md). The crates sit at the
repository root, not in `crates/` (§2).

### Migration pending

The code predates these rules; the refactor that brings it here comes next (the user,
2026-12-05). Until it lands, this is what differs. Nothing here excuses new code from a rule:
new code follows the rules, and a change that touches an item below moves it toward them.

- **New crates** to create: `imgvwr-gui-ui`, `imgvwr-wayland`.
- **Manifests against [CRATES.md](CRATES.md)** (`check_crates.py`, run 2026-12-05 on the code as it was):
  - `imgvwr` depends on `image`, restricted to other crates
  - `libimgvwr` depends on `raw-window-handle`, restricted to other crates
  - `libimgvwr` depends on `vello`, restricted to other crates
  - `libimgvwr` depends on `wayland-client`, restricted to other crates
  - `libimgvwr` depends on `wayland-protocols`, restricted to other crates
  - `libimgvwr` depends on `wgpu`, restricted to other crates
  - `libimgvwr` depends on `xkbcommon`, restricted to other crates
- **GUI** (§4.1): the Wayland connection, buffers and input move into the platform crate, drawing into the design system crate, both out of the headless library; the frontend gets screens as state + `view_model/` + `view/`, reaching the platform through ports; UI tests by layer (§7.8).
- **Tooling** from the template: `scripts/gates.sh` (with the `crates` gate, `scripts/check_crates.py`), `stress.sh`, `coverage.sh` and `measure.py`. Until then, the commands in AGENTS.md.
- **Tests**: hand-written fakes at ports (§7.7) wherever a test needs time, input, a terminal or a service.

---

## 1. Principles

### 1.1 Separation of concerns

Each crate and each module owns one responsibility, and the boundaries are explicit. A
project is built in layers, each a crate (or several), and dependencies point down only:

| Layer | Crate | Holds | Never |
| ----- | ----- | ----- | ----- |
| **Domain** | `<name>-core` (or `lib<name>`) | rules, types, state, algorithms | IO of any kind, UI, file formats, a clock |
| **Use cases** | `<name>-app` | what a frontend does with the domain: load, run a session, save; IO on paths and values it is given; the **ports** frontends inject (`Clock`, ...) | parse a command line, read a config file, draw |
| **Design system** | `<name>-tui-ui`, `<name>-gui-ui` ... | one per UI toolkit: the look and reusable widgets, taking plain values | know the domain: it never depends on the core or the use cases |
| **Platform** (GUI) | `<name>-wayland` ... | the connection to a display server: surfaces, buffers, outputs, input events, behind ports | know the domain or the look |
| **Frontends** | `<name>` (CLI), `<name>-tui`, `<name>-gui` ... | the binaries: command line, config, settings, logging, screens, input | hold domain rules or use-case logic |

- **Headless first**: everything the project does runs without a UI, through the use
  cases, so the command line, the tests and every frontend share it and behave the same. A
  frontend only reads input and draws.
- **A second frontend reuses, never copies**: loading, saving, a session's logic go in the
  use-case layer the moment a second frontend (or a tool) needs them.
- **Cross-cutting infrastructure** (logging, config loading, settings resolution) lives in
  its own modules of the binary, never mixed into domain or UI code.
- Small projects merge layers they don't need yet (the use cases may live in `lib<name>`
  until a second frontend exists), but never a design system with the domain, and never
  domain rules in a frontend.

Which crate may depend on which, and which may use the libraries that decide a terminal, a
toolkit, a command line or a file format, is a rule table in
[`docs/CRATES.md`](CRATES.md), checked by a gate (§11, §14). Don't reach across
layers: a UI module doesn't read environment variables, a library doesn't parse flags.

### 1.2 Slim `main`

`main.rs` is an entry point only. It:

1. Parses the command line (`cli/`).
2. Loads the config file (`config/`) and resolves `Settings` (`settings/`).
3. Starts logging from the settings (`logger/`).
4. Runs the application (`app/`) and turns the outcome into an exit code (§4.3).

Everything else belongs in modules.

### 1.3 Directory modules with sibling tests

Every module lives in its own folder, with its unit tests in a sibling file:

```text
src/
  feature/
    mod.rs      # implementation, ending its imports with `#[cfg(test)] mod tests;`
    tests.rs    # unit tests for this module (`use super::*;`)
```

Tests never live in the same file as production code. Integration tests go in the crate's
`tests/` directory. A module grows sub-modules as sub-folders with the same layout.

### 1.4 Cargo features for slim builds

Separate logical capabilities into optional Cargo features, so users can build or depend
on a slimmer package.

- **One feature per capability** (`network`, `json`, `tui`), not one catch-all `full`.
- **Heavy or niche dependencies** are `optional = true` behind their feature.
- **`default`** is the smallest useful set for typical use, not everything.
- Gate optional code at **module boundaries** with `#[cfg(feature = "...")]`; the module
  keeps the `mod.rs` + `tests.rs` layout, and its tests run only with the feature.
- A feature that needs another says so: `b = ["a"]`.
- A crate forwards the features of the crate below it: `extra = ["<name>-app/extra"]` in
  a binary, `extra = ["<name>-core/extra"]` in the use cases.

Everything must build, lint and test at **three levels**: `--no-default-features`
(minimal), default, and `--all-features` (full). The gates (§11) run all three; a feature
isn't done until it passes them.

---

## 2. Repository layout

```text
README.md               # for users: what it is, install, usage, configuration
CHANGELOG.md            # Keep a Changelog; every change adds a line under Unreleased
Cargo.toml              # workspace: members, metadata, every dependency version, lints
deny.toml               # licenses, advisories, bans, sources
.github/workflows/      # build, lint (+crates), test (+codecov), doc, typos, deny (+daily), deploy (tags)
scripts/                # gates.sh, check_crates.py, stress.sh, coverage.sh, measure.py
examples/               # example config files, fixtures; each one tested (§7.5)
docs/
  ARCHITECTURE.md       # this file
  DECISIONS.md          # why things are the way they are (dependencies above all)
  PLAN.md               # the current plan and its progress, when there is one
  AUDIT.md              # the last audit's report, when there is one
  agents/               # optional: how coding agents work here
  templates/            # PLAN.md and AUDIT.md skeletons
AGENTS.md, CLAUDE.md,   # optional: entry points for coding agents; the project doesn't
  .claude/              #   depend on them, delete them if unused
crates/
  README.md             # the crate rules: graph, table, owners (§14); checked by a gate
  <name>-core/          # domain library (§1.1), each crate with its own README.md
    src/
      lib.rs            # module list and re-exports only
      error/            # the crate's error type
      <module>/
        mod.rs
        tests.rs
  <name>-app/           # use cases and ports
  <name>/               # the command line (binary)
    src/
      main.rs           # slim entry point (§1.2)
      cli/              # argument definitions (clap)
      config/           # TOML discovery, read, deserialize
      settings/         # cli > config > defaults → Settings
      logger/           # tracing subscriber setup
      app/              # application logic; sees Settings only
      commands/         # subcommand handlers, when there are several
    tests/              # integration tests: run the real binary (§7.3)
  <name>-tui-ui/        # a design system (§4.1): tokens/, atoms/, molecules/
  <name>-tui/           # a UI frontend (binary, §4.1): the binary modules above, and
    src/                #   ui/ (the loop, input), screens/, widgets/
```

Names are the project's: an existing `lib<name>` or `<name>-cli` keeps its name, as long as
the layers stay apart. **This repository** keeps its crates at the root, not in `crates/`:
§0 lists them. Shared dependency versions live in `[workspace.dependencies]`, the
workspace's own crates included; crates use `name.workspace = true`. Every crate has
`[lints] workspace = true`.

---

## 3. Settings resolution

All binaries resolve configuration through one pipeline. Raw CLI values and config-file
values never travel past the resolver.

### 3.1 Precedence

```text
command line  >  config file (TOML)  >  built-in defaults
```

Field by field: a flag overrides its key, a key overrides its default.

### 3.2 Flow

```mermaid
flowchart LR
  CLI["cli/ — parsed in main"] --> SET["settings::resolve"]
  CFG["config/ — FileConfig, if any"] --> SET
  DEF["Settings::default()"] --> SET
  SET --> APP["app/, ui/"]
```

1. `main` parses the command line into `Cli`. This is the only place that happens.
2. `config/` finds and deserializes the file into `FileConfig` (every field `Option`). It
   applies no precedence.
3. `settings::resolve(&cli, file)` merges them over `Settings::default()` and returns a
   fully resolved `Settings`.
4. `logger::init` runs with the resolved settings.
5. From here on, only `Settings` is passed down. No function below the resolver takes
   `Cli`, clap types, or config paths.

### 3.3 Config files

- The format is **TOML**. A user-named path (`--config`) must exist; the default location
  (`dirs::config_dir()/<name>/config.toml`) is read only if present; `--no-config` skips it.
- Deserialization structs use `#[serde(deny_unknown_fields)]`: a typo is an error that names
  the key, never silently ignored. Errors name the file.
- `examples/config.toml` shows **every key with its default value**, and a test resolves it
  and compares with `Settings::default()`, so the example can't drift.
- Behaviour is configured by flags and the config file, not by environment variables
  (beyond the platform's own: `HOME`, XDG dirs).

---

## 4. User-facing binaries (CLI / TUI / GUI)

### 4.1 UI architecture

An interactive frontend (TUI or GUI) is two crates over the use cases: a **design system**
and the **frontend**. The rust template's TUI crates are a working example of every part
below; a GUI follows the same shape with its toolkit.

**The design system** (`<name>-tui-ui`): the look and the reusable widgets, with no domain
logic. It depends on no workspace crate, only on its toolkit, and every widget takes plain
values (strings, numbers, flags), so it is previewed and tested on its own. Three levels,
each built only from those below it:

| Level | Module | What |
| ----- | ------ | ---- |
| tokens | `tokens/` | colours, styles, spacing, type: the one place the look is set |
| atoms | `atoms/<name>/` | one element each: a key hint, a meter, a label |
| molecules | `molecules/<name>/` | atoms composed: a line of hints, a dialog |

There is no bigger level: anything that knows the domain is a widget of the frontend. Paths
name the level (`<name>_tui_ui::atoms::meter::Meter`); the crate root re-exports nothing.

**The frontend** (`<name>-tui`): a binary with the modules of §4.2, plus:

- `ui/`: the loop and input. The loop drives a `Screen` (bring it up to a time, hand it a
  key) and draws through a function it is given. **The clock and the key source are
  injected** (`Clock`, `Events`), so the loop runs in tests without a terminal or waiting
  (§7.7). `input/` turns the toolkit's events into the few keys the screens read; only
  presses count.
- `screens/<name>/`: one whole screen (or overlay), Elm-like, in three parts:
  - `mod.rs`: the screen's **state** and what keys do. No drawing.
  - `view_model/`: a **pure** `build` from the state (and the use cases' values) to a plain
    struct (`HomeVm`: strings, numbers, flags, widget props). All wording, formatting and
    what's enabled is decided here, and tested here without a terminal.
  - `view/`: a **pure** `draw` from that struct to the frame; it reads nothing else. Tested
    with the toolkit's test backend (ratatui's `TestBackend`) from a view model built by
    hand, so layout tests need no state.
- `widgets/<name>/`: a piece of a screen that knows the domain, built from the design
  system: `Props` (plain values), a pure `props(...)` from domain values, and `render`.
- `app/`: checks for a terminal (or display), sets it up, runs the loop, restores it on
  every path. Errors before the screen (bad config, missing files, no terminal) are
  reported like the CLI's (§4.3), so scripts see them.

Rules:

- Screens and widgets **never call IO or the clock** directly: time comes into `update`,
  data from the use cases. A frontend holds no domain rules: what the program does is the
  same from every frontend and from the tests.
- The frontend's logs go to a file (`--log-file`), never to the screen it draws on.
- A screen's sketch (ASCII for a TUI) heads its `mod.rs`, so the code and its intended
  look sit together.
- A GUI frontend keeps toolkit-specific asset IO (fonts, images, sounds) in the frontend
  or a crate of its own; domain data never goes through a toolkit's asset system, so the
  headless parts never need the toolkit.

**A GUI on a display protocol** (Wayland, X11), without a toolkit that owns the window:
the protocol work is a **platform crate** of its own (`<name>-wayland`), a library that is
neither the headless domain nor the frontend. It owns the connection, the surfaces and
layer-shell roles, buffers and their pixels' memory, outputs and scaling, and turns input
into plain events; it knows neither the domain nor the look. The design system
(`<name>-gui-ui`) draws atoms and molecules from plain values onto a pixel canvas it is
given (no surface, no protocol), so it is tested on an in-memory canvas. The frontend
binary wires them: it gets events from the platform crate, runs its screens (state, view
model, view) and has the view draw through the design system onto the platform's buffer.
The platform crate's events and surfaces reach the screens through ports, so screens and
the loop are tested without a compositor.

```text
<name> (frontend: screens, widgets, loop) ──> <name>-gui-ui (look) ──> canvas library
       │                                └──> <name>-wayland (platform) ──> wayland-client
       └──> lib<name> / <name>-app (headless)
```

### 4.2 Modules

| Module      | Responsibility                                               |
| ----------- | ------------------------------------------------------------ |
| `cli/`      | Argument and subcommand definitions; parsed only in `main`   |
| `config/`   | TOML discovery, read, deserialize                            |
| `settings/` | Merge cli + config + defaults → `Settings`                   |
| `logger/`   | `tracing` subscriber from `Settings`                         |
| `app/`      | The application: runs the use cases; writes to a `Write` it's given |
| `commands/` | Subcommand handlers, one sub-folder each, when there are several |
| `ui/`       | UI frontends: the loop and `input/` (§4.1)                   |
| `screens/`  | UI frontends: one folder per screen, `mod.rs` + `view_model/` + `view/` (§4.1) |
| `widgets/`  | UI frontends: domain-aware widgets, `Props` + `props` + `render` (§4.1) |

### 4.3 Output and exit codes

- **stdout is for output** (what the user asked for); **stderr is for diagnostics** (logs,
  warnings, errors). Piping stdout must give clean data.
- `app::run` writes to an `impl Write` it's given, so tests capture output without a
  process. A closed stdout (`app | head`) is not an error: exit 0.
- Exit codes: `0` success, `1` the operation failed, `2` bad usage or a bad config file
  (clap uses 2 for usage errors too). Document any others in the README.
- Errors print as one line, `error: <message>`, naming the input or path that was wrong.

### 4.4 Interaction

- Prompts treat cancel (Esc) and interrupt (Ctrl-C) differently: cancel skips the
  question, interrupt stops the program. Without a terminal, a prompt is an error that
  points to the non-interactive flag; it never silently picks an answer.
- Every interactive choice has a flag for scripts (`--yes`, `--auto`).

---

## 5. Logging

Use the **`tracing`** ecosystem.

- `logger/` installs the subscriber once, from `Settings`, writing to stderr.
- Libraries emit events and spans; they never install subscribers.
- `println!` is for program output only, never for diagnostics.
- A UI frontend logs to a file only: the screen has no room for logs.
- Levels: `error` (the operation failed), `warn` (suspicious, continuing), `info` (what
  happens), `debug` (how), `trace` (everything). Put identifiers and counts in fields.
- Never log secrets: tokens and keys are wrapped in a type whose `Debug`/`Display` redact.

---

## 6. Errors

- Each library has one error enum (`thiserror`), one variant per failure a caller can act
  on. Messages say what was wrong with which input: `cannot read /x/config.toml: ...`, not
  `IO error`.
- Binaries wrap library errors in their own enum (`#[from]`) and map them to exit codes in
  `main`.
- **No panic on input.** `unwrap`/`expect` only for invariants the code itself guarantees,
  and `expect`'s message states the invariant. Anything that comes from a file, the network,
  the user or another process is validated and returns an error.
- An operation that fails part-way leaves things as they were (§8.3).

---

## 7. Testing

### 7.1 Unit tests

- In `tests.rs` next to the module (§1.3). Test behaviour and edge cases, not
  implementation details.
- Every bug fix comes with a regression test that **fails without the fix**: check it by
  reverting the fix (`git stash push -- <file>`) and running the test.
- Feature-gated code is tested under its feature; tests compiled at every level must pass
  at every level (`cfg!(feature = "...")` for expectations that differ).

### 7.2 Determinism

- **No wall-clock assertions** and no `sleep` to wait for something: block on the event,
  inject a clock, or test the logic without time. A test that can be slow on a loaded
  machine will fail in CI.
- No dependence on test order, the current directory, the locale or the machine.
- New and changed tests must pass `scripts/stress.sh 20` (every test binary 20 times in
  parallel). A test that fails there is rewritten or removed, never retried.

### 7.3 Isolation

Tests must never touch the user's real files, services or network:

- Each test gets its own `tempfile::tempdir()`; no fixed paths under `/tmp`, nothing
  shared between tests.
- Code that writes outside its inputs (a trash dir, a cache) takes the location as a
  parameter, so tests point it into their temp dir.
- Integration tests run the real binary (`env!("CARGO_BIN_EXE_<name>")`) with
  `env_clear()` and `HOME`/`XDG_*` set to a temp dir.
- Network code is tested against a local mock server, never a live API.
- Tests that need real hardware or services are `#[ignore]`, with the reason in the
  attribute and a manual checklist in the docs.

### 7.4 Integration tests

In `<crate>/tests/`: the binary end to end, as a user runs it: exit codes, stdout and
stderr, config precedence, and the error paths.

### 7.5 Examples are tested

Every file under `examples/` is loaded by a test: example configs parse and match the
defaults, fixtures are used by the tests that need them.

### 7.6 Coverage

`scripts/coverage.sh` reports line and region coverage; CI shows it on every run. New
public API and every error path get tests. Coverage shouldn't drop; there's no percentage
target for its own sake.

### 7.7 Fakes at ports, no mock library

What a test can't use for real (time, input, a terminal, a disk, a network) sits behind a
port: a small trait or a value the code takes. Tests give it a **hand-written fake** that
behaves like the real thing: `ManualClock` for `Clock`, scripted keys for `Events`,
ratatui's `TestBackend` for the terminal, an in-memory database, a temp dir, a local mock
server. No mock library (`mockall` and the like): expectations on calls pin how the code
works inside, so every refactor breaks them while the behaviour is unchanged. Assert on
results and state instead. Fakes shared by a crate's tests live in its `testing.rs`
(`#[cfg(test)]`); a fake other crates' tests need (`ManualClock`) is public in the crate
that owns the port.

### 7.8 UI tests

A UI is tested at each layer, never only through the screen:

| What | How |
| ---- | --- |
| What a screen says and enables | its view model, from a state built in the test; no terminal |
| How it's laid out | its view, from a view model built by hand, on the test backend |
| What keys do | the screen's state: a key in, the state or the use case's result out |
| The loop | scripted keys and a manual clock; no waiting |
| The binary | run without a terminal: errors before the screen and the "needs a terminal" exit (§7.4) |

The design system's atoms and molecules are tested on their own, on a buffer.

---

## 8. Robustness and security

Recurring defects found by audits of projects built this way. Check new code against them.

### 8.1 Untrusted input

- **Sizes and counts from outside are never trusted**: don't allocate, loop or recurse by
  a number taken from a file, a header or the user without a bound. Clamp ranges to what
  exists.
- **Text that reaches the terminal** (names, descriptions, error messages quoting a
  server) has control characters replaced, or is rejected where it enters: an escape
  sequence can set the title, write the clipboard or hide text.
- **Paths from outside** (archive entries, config values, names from a server) are
  checked to stay inside the directory they belong to before anything is written or
  removed.
- **Encodings**: text files may have a BOM or not be UTF-8; read bytes and decode lossily
  when the content is informational.

### 8.2 Logic

- Boolean filters with negation: `!(a == x && b == y)`, not `a != x && b != y`.
  Test both halves.
- Empty input (an empty archive, an empty list, a missing section) is an error or a
  deliberate no-op, never a silent "success" that did nothing.
- Lookups that "can't fail" in maps built from external data return an error when they do.

### 8.3 Files and processes

- Write files **atomically**: write a temporary file in the same directory, then rename.
- **Prepare, then commit**: an operation that replaces something builds the new version
  completely (extract, download, compute) before touching the old one.
- Temporary files are deleted when the operation ends (a drop guard), and caches have an
  eviction or a clean command.
- Moving across filesystems is a copy: don't put large data in `/tmp` (often RAM) or
  shared directories other users can create first.
- External commands get arguments as a list, never through a shell string.

### 8.4 Secrets and network

- Secrets come from the config file or a credential helper, are redacted in `Debug` and
  logs, and are sent only to the host they belong to.
- Network calls have timeouts; retries are bounded; downloads are checked (size, checksum
  when the source publishes one).

---

## 9. Performance

- **Measure before and after** any change meant to be faster, and any change to a hot path:
  `scripts/measure.py` gives median and minimum time and peak memory for commands. Put the
  numbers in the commit message (and the audit report).
- Optimize what a measurement shows matters. Prefer streaming over loading whole files,
  borrowing over cloning in loops, and one pass over many.
- Allocations sized by input must be bounded (§8.1).
- Release builds are stripped (`[profile.release]`). Note binary size when adding a
  dependency.

---

## 10. Dependencies

### 10.1 Latest versions

Use the latest stable release of every dependency; versions live in
`[workspace.dependencies]`. Dependabot proposes all updates in one weekly pull request
(one for Cargo, one for GitHub Actions); apply it once CI passes, fixing what a major
breaks in the same pull request.

### 10.2 Active crates only

A dependency is acceptable only when **all** of these hold:

- Its latest release is **within the past year**.
- Its repository is **not archived**.
- It has no RustSec advisory, `unmaintained` included, without an upgrade
  (`cargo deny check` passes).

Prefer std and existing dependencies. Every new dependency gets an entry in
[`DECISIONS.md`](DECISIONS.md): what it's for, the alternatives, its weight. Enable only the
features you use (`default-features = false` where the defaults are heavy).

### 10.3 Enforcement

- `deny.toml`: allowed licenses, advisories, wildcard and source bans.
- `cargo deny check` is a gate (§11), and `.github/workflows/deny.yml` also runs it
  daily, because new advisories appear without any push.

---

## 11. Quality gates: required before every commit

`scripts/gates.sh` runs them all locally; the lint, typos, deny, test and doc workflows
run the same commands in CI.

| Gate | Command |
| ---- | ------- |
| Formatting | `cargo fmt --all -- --check` |
| Spelling | `typos` |
| Crate rules ([docs/CRATES.md](CRATES.md)) | `python3 scripts/check_crates.py` |
| Licenses, advisories, sources | `cargo deny check` |
| Clippy ×3 levels | `cargo clippy --workspace --all-targets <level> -- -D warnings` |
| Tests ×3 levels | `cargo test --workspace <level>` |
| Documentation | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features` |

Levels: `--no-default-features`, none, `--all-features`. One step at one level:
`scripts/gates.sh clippy full`.

Also, outside the gates:

- `scripts/stress.sh 20` on every commit that adds or changes tests.
- `scripts/coverage.sh` before and after larger changes.

A gate that fails is fixed, never skipped. If the failure predates the change (a new
advisory, a new clippy lint), fix it in its own commit first.

---

## 12. Documentation and changelog

Docs are part of the change that makes them true:

- **README.md**: what the program does, install, usage, configuration, exit codes. Each
  crate's own README says what it is for, what it may depend on, and how to use it.
- **CHANGELOG.md**: every user-visible change gets a line under `## [Unreleased]`, in
  Added / Changed / Deprecated / Removed / Fixed / Security. Write for users: what changed
  for them, not which function. No release date until the release is tagged.
- **docs/**: anything a user or contributor needs beyond the README; this file when a rule
  changes; `DECISIONS.md` when a choice is made.
- **examples/**: kept in sync by tests (§7.5).
- Public items have doc comments (`missing_docs` warns, and the gates deny warnings);
  `# Errors` sections on fallible public functions.

---

## 13. Versioning

- Semantic versioning. Before 1.0, a breaking change bumps the minor version.
- One version for the workspace, in `[workspace.package]` and in each workspace crate's
  `[workspace.dependencies]` entry.
- The version is bumped in its own commit before tagging; pushing a `v*` tag runs
  `.github/workflows/deploy.yml`.

---

## 14. Crate boundaries

| Layer | Responsibility | Typical dependencies |
| ----- | -------------- | -------------------- |
| **Domain** | Types, rules, state, algorithms, protocols; no IO | `thiserror`, `tracing` (events), `serde` (derive only) if needed |
| **Use cases** | What frontends do with the domain; IO on paths it's given; ports | the domain, `thiserror`, `tracing`, format and backend crates it owns |
| **Design system** | The look and reusable widgets of one toolkit | the toolkit (`ratatui`) or a canvas library only |
| **Platform** (GUI) | A display protocol: connection, surfaces, buffers, input as events | the protocol's crates (`wayland-client`, `smithay-client-toolkit`) only |
| **Frontend** | CLI, config, settings, logging, wiring; for a UI the loop, screens, widgets | the use cases, its design system, `clap`, `toml`, `dirs`, `tracing-subscriber` |

[`docs/CRATES.md`](CRATES.md) is the rule: the
graph, a table of what each crate may depend on (workspace crates, those its tests add, and the **restricted
libraries**: those that decide a terminal, a toolkit, a command line or a file format), and
who owns what. `scripts/check_crates.py` fails the gates on any manifest that breaks it, or
on a diagram that disagrees with the table. A new crate or edge lands there first, with the
user's agreement.

Forbidden crossings:

- Libraries don't depend on `clap`, UI toolkits or subscriber setup, and don't read config
  files or environment variables.
- The domain does no IO; the design system never sees the domain or the use cases; a
  platform crate never sees the domain or the look.
- `app/`, `ui/`, `screens/` and `widgets/` don't parse the command line or read config
  files.
- Library tests don't need a binary.

---

## 15. Checklist for every change

- [ ] Modules are folders with `mod.rs` + `tests.rs`; `main.rs` stays slim.
- [ ] Code sits in its layer (§1.1); `docs/CRATES.md` allows every dependency.
- [ ] UI: screens are state + view model + view, widgets are props + render, built from
      the design system; no IO or clock in them (§4.1).
- [ ] Only `Settings` passes below the resolver; config structs deny unknown fields.
- [ ] Optional capabilities are features; all three levels pass.
- [ ] Errors name their input; nothing panics on input (§6, §8).
- [ ] Tests: behaviour and errors covered, isolated (§7.3), deterministic, stress-run;
      bug fixes have a regression test that fails without the fix.
- [ ] Performance-relevant changes have before/after numbers (§9).
- [ ] New dependencies are current, maintained, justified in `DECISIONS.md`.
- [ ] README, docs, examples and CHANGELOG match the change.
- [ ] `scripts/gates.sh` passes.
