# AGENTS.md

Instructions for coding agents working in this repository. Read this first, then follow
the links it gives for the task at hand.

## Coding agents

One set of instructions for every agent: this file, the documents it links, and the skills
in `.agents/skills/` (`new-project`, `feature`, `fix`, `audit`, `release`), each of which
loads the documents for its task.

| Agent | Reads | Skills from | QA selector (rule 9) |
| ----- | ----- | ----------- | -------------------- |
| Claude Code | `CLAUDE.md`, which imports this file | `.claude/skills`, a link to `.agents/skills` | `AskUserQuestion` |
| Codex | `AGENTS.md` | `.agents/skills` | `request_user_input`: in Plan mode, or in any mode after `codex features enable default_mode_request_user_input` |
| Antigravity (`agy`) | `AGENTS.md` | `.agents/skills` | `ask_question` |
| Any other | `AGENTS.md` | its own skills path, if any | its question tool |

An agent without a question tool asks in one message instead: numbered questions,
lettered options with the recommended one first, each with its pros and cons; then it
stops until the user answers. A tool that takes fewer questions per call than are open is
called several times in a row, before any work starts.

Scratch files (probe fixtures, measurement data, base builds) go in a temporary directory
outside the repository (Claude Code: its scratchpad), never in it.

## Where to look

| You need to... | Read |
| -------------- | ---- |
| Build something from a request ("I want X") | [docs/agents/WORKFLOW.md](docs/agents/WORKFLOW.md) |
| Write or update the plan | [docs/agents/PLANNING.md](docs/agents/PLANNING.md), [docs/templates/PLAN.md](docs/templates/PLAN.md) |
| Know how code must be structured (always), and this repository's crates (§0) | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| Know the crates and what may depend on what (a rule, checked by a gate) | [crates/README.md](crates/README.md), each crate's `README.md` |
| Build or change a UI (screens, widgets, the design system) | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) §4.1, §7.8 |
| Know why something is the way it is | [docs/DECISIONS.md](docs/DECISIONS.md) |
| Resume work in progress | `docs/PLAN.md` (Progress section), `git log` |
| Audit the project | [docs/agents/AUDIT.md](docs/agents/AUDIT.md), [docs/templates/AUDIT.md](docs/templates/AUDIT.md) |
| Prepare a release | [docs/agents/RELEASE.md](docs/agents/RELEASE.md) |
| Find the last audit's results | `docs/AUDIT.md` |

## Commands

```sh
scripts/gates.sh                 # all quality gates (fmt, typos, crates, deny, clippy x3, test x3, doc)
scripts/gates.sh quick           # fmt, clippy and test at the default level only
scripts/gates.sh test full       # one gate at one level: minimal | default | full
scripts/stress.sh 20             # every test binary 20x in parallel: catches flaky tests
scripts/coverage.sh              # coverage summary (cargo-llvm-cov)
scripts/measure.py -n 30 'a=CMD' 'b=CMD'   # time and peak memory, before vs after
cargo run -p imgvwr -- --help    # the binary
```

Tools the gates need: `typos` (`cargo install typos-cli`), `cargo-deny`, Python 3
(`check_crates.py`, `measure.py`), and for coverage `cargo-llvm-cov`.

## Rules

These hold for every change. Details and reasons are in the linked docs.

1. **Quick gate before every commit, all gates before a push.** `scripts/gates.sh quick`
   (fmt, clippy and tests at the default level) must pass before each commit; the full
   `scripts/gates.sh` (every gate at every feature level, as CI runs them) runs once,
   before a push and before reporting a job done, never on each commit. Never skip or
   weaken a gate to get a commit through.
2. **The smallest possible commits.** Each commit is the smallest change that stands on
   its own: it builds, passes the quick gate, and carries its own tests and the docs it
   makes true, nothing else. Never bundle unrelated changes: any commit must cherry-pick
   cleanly onto another branch. CHANGELOG lines are not part of these commits: they are
   written together in one `docs: update changelog` commit before a push
   ([WORKFLOW.md](docs/agents/WORKFLOW.md) § Commits). Conventional Commits style. Stage
   files by name; never `git add -A`; check for stray files (`*.profraw`, `lcov.info`,
   probes) before committing.
3. **Architecture is not optional.** Layers kept apart (domain without IO, use cases,
   design systems without domain logic, frontends that only read input and draw), the crate
   rules of [crates/README.md](crates/README.md), module folders with sibling `tests.rs`,
   slim `main`, `Settings` only below the resolver, screens as state + view model + view,
   errors that name their input, no panics on input, optional capabilities behind Cargo
   features passing at all three levels ([ARCHITECTURE.md](docs/ARCHITECTURE.md)).
4. **Every bug fix has a regression test that fails without the fix.** Prove it by
   reverting the fix and running the test.
5. **Tests are isolated and deterministic**: their own temp dirs, never the real `HOME`,
   config, services or network; no wall-clock assertions or sleeps; hand-written fakes at
   ports, never a mock library. New tests pass `scripts/stress.sh 20`; a flaky test is
   fixed or removed, never retried.
6. **Measure, don't guess**: performance changes come with before/after numbers from
   `scripts/measure.py`, in the commit message.
7. **Dependencies**: latest version, maintained (released within a year, not archived, no
   advisory), only needed features, justified in [DECISIONS.md](docs/DECISIONS.md). Run
   `cargo update` at the start of every job; if `Cargo.lock` changed, it passes the quick
   gate and is committed on its own (`chore: bump deps`) before any other change. Then
   check the updates it could not apply (`cargo update --verbose` lists them: new majors,
   requirements to raise) and new APIs in the updated crates: for each that could improve
   the project (less code, better performance, a feature worth having), weigh its pros,
   cons and price (the code it changes, the risk) and ask the user in the QA selector
   (rule 9) whether to do it. Never upgrade a major silently.
8. **Docs move with the code**: README, `examples/` (tested), `docs/PLAN.md` progress;
   `CHANGELOG.md` under `## [Unreleased]` (never add a release date) in the changelog
   commit of rule 2.
9. **Ask in advance, in the QA selector.** Before starting any job, ask every open
   question at once, through the question selector (your agent's question tool, see
   [Coding agents](#coding-agents); never as prose questions in a reply):
   one decision per question, selectable options with the recommended one first, each
   option explaining its pros and cons in plain terms (what it costs and what it buys,
   not just its name), and a short preview where designs, layouts or code are compared.
   Ask whenever you are unsure what the user means, or a change has several reasonable
   implementations (scope, interface, UI, platforms, crate structure, external effects).
   Never guess the user's intent and build on the guess; never ask halfway through what
   could have been asked up front. Purely internal engineering choices with one sensible
   answer are yours: decide them and record them in DECISIONS.md. **Always ask which
   branch the change goes into**, even when nothing else is open: a new branch (named
   in the option), the current one, or another the user names; never pick it yourself.
10. **Never without an explicit request**: push, tag, publish, open PRs, force-push,
    rewrite history, or touch anything outside the repository (user config, real data,
    running processes, live services).
11. **Report honestly**: what was verified and how, with numbers; what wasn't; anything
    that went wrong. Never claim a check you didn't run.
12. **The docs are the single source of truth: no two may conflict.** Every fact lives in
    one doc (the one that owns the topic); others link to it. A point enters the docs only
    after the user agreed to it through the QA selector (rule 9); drafts, reviews and
    proposals stay out of the repository until then. When a decision changes a fact,
    update every doc and code comment that states it in the same commit, and search the
    whole repository for the old statement before calling it done. `docs/DECISIONS.md` is
    the one exception: a dated log, never rewritten.
13. **Done means done.** Never say a task is finished while any part of it is left: say
    exactly what is done, what isn't, and why.
