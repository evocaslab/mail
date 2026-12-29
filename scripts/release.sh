#!/usr/bin/env bash
# Tag a release. Run it as `just release <version> [push]`, which runs the gate (`just q-check`) first.
# Usage: scripts/release.sh <version> [push]
#        scripts/release.sh --semver    only compare the public API with the latest tag (`just q-semver`)
#   <version>  e.g. 0.3.0, no "v"; must equal the version in Cargo.toml
#   push       also push the tag to origin, which starts the release workflow
# Refuses unless: on main, clean tree, HEAD equals origin/main, the tag is free, CHANGELOG.md has a
# "## [<version>]" section and cargo-semver-checks accepts the API. Tags are never moved or deleted.
set -euo pipefail

die() {
    echo "release: $1" >&2
    exit 1
}

semver_check() {
    local previous
    previous="$(git tag --list 'v*' --sort=-v:refname | head -n 1)"
    if [[ -z "${previous}" ]]; then
        echo "semver-checks: no previous tag, nothing to compare"
        return 0
    fi
    command -v cargo-semver-checks >/dev/null ||
        die "cargo-semver-checks is missing: cargo install --locked cargo-semver-checks"
    cargo semver-checks --baseline-rev "${previous}"
}

cd "$(git rev-parse --show-toplevel)"

if [[ "${1:-}" == --semver ]]; then
    semver_check
    exit 0
fi

version="${1:-}"
push="${2:-}"
if [[ ! "${version}" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || [[ -n "${push}" && "${push}" != push ]]; then
    echo "usage: scripts/release.sh <X.Y.Z> [push]" >&2
    exit 2
fi
tag="v${version}"

branch="$(git branch --show-current)"
[[ "${branch}" == main ]] || die "not on main"
changes="$(git status --porcelain)"
[[ -z "${changes}" ]] || die "the tree has uncommitted changes"
git fetch --quiet origin main --tags
head="$(git rev-parse HEAD)"
remote="$(git rev-parse origin/main)"
[[ "${head}" == "${remote}" ]] || die "main differs from origin/main"
if git rev-parse --quiet --verify "refs/tags/${tag}" >/dev/null; then
    die "tag ${tag} exists"
fi
grep -q "^version = \"${version//./\\.}\"\$" Cargo.toml || die "Cargo.toml does not have version ${version}"
grep -q "^## \[${version//./\\.}\]" CHANGELOG.md || die "CHANGELOG.md has no '## [${version}]' section"
semver_check

git tag -a "${tag}" -m "Release ${tag}"
echo "release: created tag ${tag} on ${head}"
if [[ "${push}" == push ]]; then
    git push origin "${tag}"
    echo "release: pushed ${tag}"
else
    echo "release: not pushed; run: git push origin ${tag}"
fi
