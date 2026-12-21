---
name: fix
description: Fix a bug in a project made from this Rust template ("X crashes when...", "Y prints the wrong thing", a failing test or CI job). Reproduces it with a test that fails, fixes it, proves the test fails without the fix, and commits with gates passing.
---

# Fix

Rules: `docs/ARCHITECTURE.md` §6–§8 and `docs/agents/WORKFLOW.md` (Commits, Hard limits).

1. Orient: `git status`, `git log`; `cargo update` (a changed `Cargo.lock` is the first
   commit on the branch, `chore: bump deps`); `scripts/gates.sh quick` to see the
   starting state.
2. Ask in the QA selector, all at once, before fixing: the branch the fix goes into
   (always), and manual dependency upgrades worth doing, with pros, cons and price
   (WORKFLOW.md phase 0).
3. Reproduce: a test in the affected module's `tests.rs` (or `tests/` for the binary) that
   fails the way the bug report says. If it can't be reproduced, say so and stop.
4. Fix the cause, not the symptom. Check the same mistake elsewhere
   (ARCHITECTURE.md §8 lists the usual suspects).
5. Prove the test: `git stash push -- <fixed files>`, test fails; `git stash pop`, passes.
6. Docs if they described the bug.
7. `scripts/gates.sh quick`, `scripts/stress.sh 20`, commit `fix(scope): ...` saying what
   happened, why, and how it was verified.
8. CHANGELOG line under `## [Unreleased]` → Fixed, in its own commit
   (`docs: update changelog`); full `scripts/gates.sh`; fix what it finds in new commits.
9. Report. Don't push.
