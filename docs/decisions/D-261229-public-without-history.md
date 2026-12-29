---
id: D-261229-public-without-history
status: accepted
date: 2026-12-29
reopen_when: a consumer needs a registry release instead of a git tag, or the licence of a dependency no longer fits
---

# The library is published as one commit, dual licensed, and delivered by git tag

## Context

The maintainer decided to make the library public. The history before that holds repository tooling and notes that are
not meant for readers.

## Considered options

| Option | Fits | Cost | Hard to undo | Evidence |
| --- | --- | --- | --- | --- |
| **A fresh copy with one commit** (chosen) | yes | a new patch tag for consumers | yes: published code stays public | the privacy and public-readiness checks run on the copy |
| Make the existing repository public with its history | no: old commits hold private tooling and notes | small | yes | the privacy check's history findings |
| Stay private | no: the maintainer decided to publish | none | no | the maintainer's decision |

## Decision

Publish a fresh copy with one commit, under `MIT OR Apache-2.0` (documentation CC BY 4.0, the logo reserved), and keep
delivering releases as git tags. The first public release is `v0.1.1`; its API and behaviour are those of `0.1.0`.

## Consequences

- Good: nothing from the earlier history has to be cleaned or kept safe; consumers choose either licence.
- Bad: the `v0.1.0` tag does not exist in the public repository, so a consumer pinned to it moves to `v0.1.1`.
