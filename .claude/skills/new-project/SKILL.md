---
name: new-project
description: Build a new application or library from this Rust template, starting from a one-line idea, asking the license and the UI first (in the QA selector) ("I want an app that does X", "make me a CLI for Y", "a library to parse Z"). Bootstraps the project with scripts/init.sh, asks the few decisions that are the user's, writes docs/PLAN.md, implements it step by step with tests and quality gates, verifies it by hand, audits it, and prepares the release.
---

# New project

Follow `docs/agents/WORKFLOW.md`, phases 0 to 8, in order. Read it now, with
`docs/ARCHITECTURE.md` and `docs/agents/PLANNING.md`.

Checklist:

1. Orient: `git status`, `git log`; `cargo update` (a changed `Cargo.lock` is the first
   commit on the branch, `chore: bump deps`); `scripts/gates.sh quick` once.
2. Ask first, in the QA selector (AGENTS.md rule 9: options with pros and cons, the
   recommended one first), all in one batch: the branch (always), the license (MIT, `MIT OR Apache-2.0`,
   Apache-2.0, MPL-2.0, GPL-3.0-only, or any SPDX expression), the UI (`--ui tui` or
   `none`), manual dependency upgrades worth doing, with pros, cons and price
   (WORKFLOW.md phase 0), and the phase 2 decisions (interface, screens, scope,
   platforms, external effects). Wait for the answers; never pick these yourself.
3. Bootstrap: `scripts/init.sh <name> --ui <tui|none> --description "<line>" --license
   "<SPDX>"` (for a library only, `--ui none`, then delete `crates/<name>/` and its
   entries); for anything but MIT, put the license's official text in `LICENSE`; quick gate,
   commit.
4. Record the engineering choices you made in `docs/DECISIONS.md`.
5. Plan: `docs/PLAN.md` from `docs/templates/PLAN.md`; commit; summarise it to the user;
   continue.
6. Build: per step (smallest commits), tests first, implement, docs, `scripts/gates.sh
   quick`, `scripts/stress.sh 20` for new tests, measure hot paths, commit, tick Progress.
7. Verify each milestone by running the release binary in a scratch HOME.
8. Audit: `docs/agents/AUDIT.md` → `docs/AUDIT.md`.
9. One changelog commit for the job (`docs: update changelog`); release prep:
   `docs/agents/RELEASE.md`, no tag, no push.
10. Full `scripts/gates.sh`; fix what it finds in new commits.
11. Report: what was built, how to try it, what was verified (with numbers), open decisions.
