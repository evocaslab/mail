# mail: rules for agents

Read [README.md](README.md) first. `mail` (package `evocaslab-mail`) is a shared Rust library: do not publish it to a
registry and do not change the repo's visibility; those are the maintainer's decisions.

- Keep it simple: prefer the smallest change that solves the task; do not refactor outside its scope unless asked.
- Edit files with Edit/Write, not `cat >`, `sed -i` or Python heredocs through Bash.
- Keep `ARCHITECTURE.md` current: a change that adds or removes a module, external system or state updates it in the
  same commit (it says "Not yet reviewed." until a person has read the code).
- The README is updated in the same commit as any change to a command, config key, feature or layout.
- Every public item has docs (`#![deny(missing_docs)]`); every practice the library promises has a test in
  `tests/practices.rs`. Changing a practice test is a behaviour change for all consumers: CHANGELOG entry.
- The public API is the exported items, the cargo features and the config keys. A breaking change is a major version
  (minor while `0.x`) with a `Migration` line in `CHANGELOG.md`.
- Dependencies: keep the list short, a library's dependencies become every consumer's. `cargo deny check` is part of
  the gate.
- Test addresses are made up; never add a real address, message or credential.
- Licence: code `MIT OR Apache-2.0`, docs CC BY 4.0, the logo reserved (`TRADEMARKS.md`). New files take these.
- Lints are strict: fix the code, do not silence a lint without a comment that says why. Never weaken a gate to get
  green; a commit that removes or changes a check carries a `Gate-change: <reason>` line.
- Gate: `just q-check`. CI runs the same recipe; hosted runners only, actions pinned by full commit SHA.

- Conformance: edit-rule-present, dev-flow
- Development flow: this repo follows [HQ practices/dev-flow.md](https://hq.evocaslab.com/id/P-d3vf1/dev-flow)
  (kind: library, released by tag `vX.Y.Z`; tiers T0 to T4); its path is the Atlas model
  `docs/architecture/dev-flow/`.
- T0 commit: the `prek` commit hooks. T1 push: the `pre-push` hooks of `.pre-commit-config.yaml`. T2 landing: a pull request with the check `gate`,
  or HQ's ship, both running `just q-check`. T3 after merge: `ci.yml` on `main`. T4 nightly: `nightly.yml`
  (`just q-check` and `just q-secrets`). A red T3 or T4 blocks a release tag, never a landing.
- Release: `just release <X.Y.Z> [push]` from a green `main` runs the gate, then tags; never tag by hand. Tags are
  never moved or deleted; a bad release is superseded by the next patch.
- A refusal at commit or landing is fixed at its cause on the branch, then run again. Never `--no-verify` or `SKIP=`,
  never a hand-written push to main.
- WIP is committed and pushed to the work branch too. An unlanded or WIP branch merges `origin/main` first, then
  continues, and lands only by the dev flow.

## Recipes

| Prefix | Meaning |
| --- | --- |
| `q-` | quality: `q-fmt`, `q-lint`, `q-doc`, `q-test`, `q-features`, `q-deny`, `q-needs`, `q-actions`, `q-reuse`, `q-check` (the gate), `q-semver`, `q-secrets`, `q-ommascan` |
| `release` | `release <X.Y.Z> [push]`: the gate, then the annotated tag (`scripts/release.sh`) |

The root `justfile` imports `just/*.just`.

## Tasks live in HQ

This repo keeps no `docs/backlog/B-*.md` files: its tasks live in HQ's backlog, and the `no-backlog-files` hook refuses
an item file.
