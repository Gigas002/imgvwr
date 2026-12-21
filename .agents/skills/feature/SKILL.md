---
name: feature
description: Add a feature or change to a project made from this Rust template ("I want feature X", "add a --json flag", "support Windows"). Plans it as a milestone in docs/PLAN.md, implements it in gated, tested, smallest commits, updates docs and the changelog, and verifies it by running the program.
---

# Feature

Follow `docs/agents/WORKFLOW.md` phases 0, 2, 3, 4, 5 and 8. Read it, with
`docs/ARCHITECTURE.md`.

1. Orient: `git status`, `git log`, `docs/PLAN.md` if present; `cargo update` (a changed
   `Cargo.lock` is the first commit on the branch, `chore: bump deps`);
   `scripts/gates.sh quick` once.
2. Clarify before building, in the QA selector (AGENTS.md rule 9), all at once: the branch
   the change goes into (always), manual dependency upgrades worth doing, with pros, cons
   and price (WORKFLOW.md phase 0); what changes what the user gets, anything you are
   unsure of, any change with several reasonable implementations. Decide the rest and
   record it in `docs/DECISIONS.md`.
3. Add a milestone to `docs/PLAN.md` (create it from `docs/templates/PLAN.md` if missing):
   interface changes, modules touched and their layer (`crates/README.md`), screens with
   sketches for UI work, Cargo feature if the capability is optional, steps.
4. Build step by step, smallest commits: tests first, implement, README/examples, quick
   gate, stress new tests, measure if it touches a hot path, commit, tick Progress.
5. Verify by running the release binary in a scratch HOME, as the README says to use it.
6. One changelog commit for the job (`docs: update changelog`); full `scripts/gates.sh`;
   fix what it finds in new commits.
7. Report: the change, how to try it, what was verified. Don't push.
