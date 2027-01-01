# Contributing

mail is a small hobby project with one maintainer: there is no SLA or support contract, a first answer is meant to come
within a week, and a closed issue is not a verdict on you. Forks are welcome.

## Set up and check

```bash
just q-check               # the gate: fmt, clippy, docs, tests, features, cargo-deny, needs, workflows, licences
just q-secrets             # gitleaks over the whole history
just q-ommascan            # security scan (ommascan public profile)
just release 0.2.0         # on a clean main: the gate, then tag v0.2.0 (add `push` to push it)
```

CI runs the same `just q-check` on every pull request; the `gate` job must be green before a merge.

The public API is the exported items, the cargo features and the config keys. `just q-semver` checks it against the last
tag with `cargo-semver-checks`; `just release` runs it too. Tags are never moved or deleted.

## A change

1. Open an issue before a large change, so we agree on the direction.
2. A practice the library promises has a test in `tests/practices.rs`; changing one is a behaviour change for every
   consumer and gets a `CHANGELOG.md` line.
3. Test addresses are made up (`person@mail.test`); never add a real address, message or credential.
4. Every commit of an outside contribution carries a `Signed-off-by` line (`git commit --signoff`): with it you certify
   the [Developer Certificate of Origin 1.1](https://developercertificate.org/). There is no contributor agreement. Say
   in the pull request if an AI tool wrote part of the change; you must understand and be able to explain all of it.

A vulnerability goes through [SECURITY.md](SECURITY.md), not an issue.
