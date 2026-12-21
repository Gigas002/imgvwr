# Agent workflow

How an agent takes a request from one sentence to a finished, tested, audited project.
[`ARCHITECTURE.md`](../ARCHITECTURE.md) says what the code must look like; this file says
in what order to work.

## Which phases a request needs

| Request | Phases |
| ------- | ------ |
| "I want an app (or a library) that does X", in the raw template | 0 → 8, all of them |
| "I want feature X", in a project | 0, 2, 3 (a new milestone in `docs/PLAN.md`), 4, 5, 8 |
| "Fix bug X" | 0, then reproduce with a failing test, fix, gates (phase 4 rules), 8 |
| "Audit the project" | [`AUDIT.md`](AUDIT.md) |
| "Prepare a release" | [`RELEASE.md`](RELEASE.md) |
| "Continue" / a new session in the middle of work | 0, then the next unchecked step of `docs/PLAN.md` |

Work autonomously through the phases: don't stop for approval between steps. Ask before
the job starts, in the QA selector (AGENTS.md rule 9): the branch the work goes into, the
upgrades of phase 0 and the decisions of phases 1 and 2, all at once. Stop and ask again
only when something blocks the plan, or before anything outward-facing (§ Hard limits).

---

## 0. Orient

Before changing anything:

1. Read `AGENTS.md`, then [`ARCHITECTURE.md`](../ARCHITECTURE.md).
2. `git status` and `git log --oneline -15`: what state the work is in, uncommitted
   changes included. Don't overwrite someone's uncommitted work.
3. If `docs/PLAN.md` exists, read it: its Progress section says what's done and what's
   next. It's the memory that survives between sessions.
4. If `scripts/init.sh` exists, this is still the raw template: phase 1 comes first.
5. Run `cargo update`. If `Cargo.lock` changed, it becomes the first commit on the job's
   branch, once the user has picked the branch: `scripts/gates.sh quick`, then the lock on
   its own (`chore: bump deps`) before anything else; a dependency that breaks the build
   is fixed in that same commit.
6. Check what `cargo update` could not apply: `cargo update --verbose` lists the
   dependencies held back by a version requirement (a new major, usually). For each, and
   for new APIs in the crates just updated, decide whether doing it by hand would improve
   the project: less code (a crate feature replacing code of ours), better performance, a
   feature users get. Each one that would becomes a question in the batch of phase 2 (or
   of the job's first questions), with its **pros** (what it buys), **cons** (breaking
   changes, a higher MSRV, new transitive dependencies) and **price** (files and roughly
   how many lines change, the risk). Upgrades the user picks are done as steps of their
   own, one commit each. If nothing would improve, say so in the report; don't ask.
7. Run `scripts/gates.sh quick` once: know whether the tree is green before you start. A
   failure that predates you gets fixed in its own commit first (or reported, if it isn't
   yours to fix).

## 1. Bootstrap (raw template only)

1. **Ask the license and the UI first**, in the QA selector, before anything else and even
   when the request is otherwise clear: they are the user's decisions alone, never
   defaults you pick. License options, each with its pros and cons: MIT (permissive; the
   template has its text), `MIT OR Apache-2.0` (the Rust ecosystem's convention, adds a
   patent grant), Apache-2.0, MPL-2.0 (file-level copyleft), GPL-3.0-only (strong
   copyleft); any SPDX expression works. UI options: a terminal UI (`--ui tui`: the
   design system and frontend crates, ARCHITECTURE.md §4.1) or none (`--ui none`: a
   command line or library). Wait for the answers; ask the phase 2 questions in the same
   batch.
2. Choose the project name: the user's, else a short lowercase name derived from the
   request (`imgshrink`, `todo-sync`). It names the crates: `<name>-core`, `<name>-app`,
   `<name>` (the command line) and, with a UI, `<name>-tui-ui` and `<name>-tui`.
3. `scripts/init.sh <name> --ui <tui|none> --description "<one line>" --license "<SPDX>"`.
   For a library only, use `--ui none`, then delete `crates/<name>/` and its entries in
   `crates/README.md`, `deploy.yml` and `test.yml`. Check the output for warnings, and
   `git status`.
4. For any license but MIT, `init.sh` leaves `LICENSE` as a TODO: put the license's
   official, unmodified text there (the SPDX license list links it), never a version
   written from memory. For a choice like `MIT OR Apache-2.0`, use one file per license
   (`LICENSE-MIT`, `LICENSE-APACHE`) instead of `LICENSE`.
5. `scripts/gates.sh quick`, then commit: `chore: initialise <name> from the template`.

The counter and greeting code in the template's crates is a placeholder; so is the TUI's
`home` screen and `counter_panel` widget, kept as the pattern to copy. Replace them as the
plan's first steps implement real behaviour; delete what's left once nothing uses it.

## 2. Clarify

Collect the decisions that are the user's to make and ask them **once, together, up
front**, in the QA selector (AGENTS.md rule 9): selectable options, the recommended one
first, each with its pros and cons, a preview where designs are compared. Ask whenever you
are unsure what the user means or a change has several reasonable implementations; never
build on a guess. Typical ones:

- The interface: CLI, TUI or GUI; one command or subcommands.
- For a UI: the screens, and how a user moves between them (an ASCII sketch of each as
  the option's preview).
- Scope of the first version: what's in, what's explicitly out.
- Platforms (Linux only? Windows?), and whether it's published to crates.io.
- Anything with outside effects: which external services, accounts or files it touches.
- Always: the branch the work goes into (a new `feat/<topic>`, `fix/<topic>` or
  `chore/<topic>` branch, the current branch, or another). Switch to it before the first
  commit.

Everything else with one sensible answer (crate choices, module layout, file formats,
defaults) is yours to decide: choose it, and record it in
[`DECISIONS.md`](../DECISIONS.md). If nothing else is open, ask only the branch and say
which defaults you chose.

## 3. Plan

Write `docs/PLAN.md` from [`templates/PLAN.md`](../templates/PLAN.md), following
[`PLANNING.md`](PLANNING.md). In short:

- The goal and the user-visible interface (commands, flags, config keys, output, exit codes).
- How it maps onto the architecture: modules per crate and layer
  ([`crates/README.md`](../../crates/README.md)), Cargo features, dependencies; for a UI,
  each screen with its sketch, view model and widgets.
- Risks and unknowns, each with a spike step early in the plan.
- Milestones, each a working program, split into steps of one commit each.

Commit the plan (`docs: plan <name>`), show the user a short summary (milestones and the
decisions you made), and carry on with the first step unless they asked to review first.

## 4. Build: one step at a time

For each step of the plan:

1. **Tests first** where the behaviour is clear: write the test, see it fail.
2. **Implement**, following ARCHITECTURE.md: each piece in its layer (domain rules in the
   core, use cases in the app crate, look in the design system, screens as state + view
   model + view), module folders with `tests.rs`, errors that name their input, nothing
   that panics on input, `Settings` only below the resolver.
3. **Docs in the same change**: README, `examples/` (and their tests), `DECISIONS.md` for
   any new dependency or design choice. Not `CHANGELOG.md`: its lines come in one commit
   at the end (§ Commits).
4. **Quick gate**: `scripts/gates.sh quick`. Fix everything it reports; never skip a gate.
5. **Stress** new or changed tests: `scripts/stress.sh 20`.
6. **Measure** if the step touches a hot path: `scripts/measure.py`, before and after,
   numbers in the commit message.
7. **Commit** (§ Commits), then tick the step in `docs/PLAN.md`'s Progress section, with
   the commit hash and anything the next step needs to know. Commit that update with the
   step itself, or as `docs: update plan progress`.

If a step turns out wrong or too big, change the plan first (and say why in its log),
then continue. Keep the tree green between steps: every commit passes the quick gate.

## 5. Verify

When a milestone is complete, use the program the way a user would:

- Build the release binary and run it in a scratch environment (`HOME` and `XDG_*`
  pointed at a temporary directory), never against the user's real config or data.
- Go through the README's usage section command by command: the output, `--help`, the
  error messages, the exit codes, piping (`| head`).
- A TUI: run it in a pseudo-terminal (`script -qfec "<binary>" /dev/null`, keys piped
  in) or ask the user to try it; check every screen against its sketch, resizing, Esc and
  Ctrl-C, and the "needs a terminal" error without one.
- Fix what's wrong as new steps (test first, as in phase 4).

## 6. Audit

When the plan is done, audit the whole project: [`AUDIT.md`](AUDIT.md). It ends with
`docs/AUDIT.md` committed and its findings fixed.

## 7. Release prep

Write the changelog commit first (§ Commits). Then follow [`RELEASE.md`](RELEASE.md) up
to, not including, the tag: version bump, changelog review, release build checked. Tag and
push only when the user asks.

## 8. Report

First write the changelog commit (§ Commits) if the job's commits have no lines yet. Then
run the full `scripts/gates.sh` (every gate at every feature level): the branch must be
ready to push. Fix what it finds in new commits, each passing the quick gate. Then end
with a short report to the user:

- What was built (or fixed), and how to try it: the one or two commands that show it.
- What was verified and how: the full gates, stress runs, the scenarios run by hand,
  measurements with numbers.
- Decisions you made that they may want to revisit, and what's left open.
- The branch and commits; say plainly that nothing was pushed.

---

## Commits

- **The smallest possible commits**, each passing `scripts/gates.sh quick`: the smallest
  change that stands on its own, with its own tests and the docs it makes true. A fix and
  its regression test travel together; an unrelated cleanup, a rename or a dependency bump
  found on the way is a commit of its own. Any commit must cherry-pick cleanly onto
  another branch.
- **CHANGELOG lines come last, in one commit.** Before a push (and before release prep or
  the report, whichever comes first), add the lines for every user-visible commit of the
  job under `## [Unreleased]` in one commit, `docs: update changelog`. Spread over every
  commit, they would make each cherry-pick conflict on `CHANGELOG.md`.
- Messages follow Conventional Commits: `feat(scope): ...`, `fix`, `perf`, `refactor`,
  `test`, `docs`, `ci`, `chore`; `!` for breaking (`refactor!: ...`). The body says why,
  what changed, and how it was verified (and the numbers, for performance).
- Stage files by name (`git add path ...`), never `git add -A` or `git add .`. Check
  `git status` for strays first: `*.profraw`, `lcov.info`, probe files, editor files.
- Never commit secrets or files from outside the project.
- Commit only to the branch the user picked in the QA selector (phase 2); never choose it
  yourself.

## Hard limits

Never, without the user explicitly asking for that specific action:

- push, tag, publish to crates.io, open or merge pull requests;
- delete branches, rewrite pushed history, force-push;
- touch anything outside the repository: the user's config files, running processes,
  real services and accounts, other repositories;
- run tests or the program against real user data or live APIs (use scratch dirs and
  mock servers, ARCHITECTURE.md §7.3).

Approval for one of these doesn't carry over to the next one.

## When things go wrong

- **A test fails intermittently**: it's a bug in the test or the code, never noise.
  Reproduce with `scripts/stress.sh`, fix the cause, or remove the test.
- **A gate fails on code you didn't touch** (new clippy lint, new advisory): fix it in a
  separate commit before your change, or report it.
- **You're unsure whether something is a bug or intended**: write down both readings,
  pick the one the docs and tests support, and mention it in the report.
- **You made a mistake** (a wrong claim, a broken commit): say so plainly in the report
  and fix it; don't hide it in a later commit.
