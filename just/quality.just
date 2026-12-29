# Quality: format, lint, docs, tests, dependencies. `q-check` is the gate.

# Format the code.
[group('quality')]
q-fmt:
    cargo fmt --all

# Check the format and clippy (warnings are errors).
[group('quality')]
q-lint:
    cargo fmt --all --check
    cargo clippy --all-targets --all-features --locked -- -D warnings

# Build the API docs; a broken link or a missing doc fails.
[group('quality')]
q-doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features --locked

# Run the tests, the practice tests among them (tests/practices.rs).
[group('quality')]
q-test:
    cargo test --all-features --locked

# The library compiles with no feature and with each feature alone.
[group('quality')]
q-features:
    cargo check --lib --no-default-features --locked
    cargo check --lib --no-default-features --features smtp --locked

# Advisories, licences, bans and sources of the dependencies (cargo-deny, deny.toml).
[group('quality')]
q-deny:
    cargo deny --locked check

# needs.yaml is valid and the README needs table is current (evocaslab-needs==0.1.2).
[group('quality')]
q-needs:
    uvx --from evocaslab-needs==0.1.2 needs lint
    uvx --from evocaslab-needs==0.1.2 needs render --check

# Audit the GitHub workflows and dependabot.yml with zizmor (pinned; offline audits unless GH_TOKEN is set).
[group('quality')]
q-actions:
    uvx zizmor@1.32.0 .github

# Every file has a licence and a copyright holder (REUSE.toml, reuse-tool pinned).
[group('quality')]
q-reuse:
    uvx reuse@6.2.0 lint

# The gate: format, clippy, docs, tests, features, dependencies, needs, workflows and licences.
[group('quality')]
q-check: q-lint q-doc q-test q-features q-deny q-needs q-actions q-reuse

# Check the public API against the latest release tag (cargo-semver-checks); nothing to compare before the first tag.
[group('quality')]
q-semver:
    scripts/release.sh --semver

# Scan the whole git history for leaked secrets (gitleaks).
[group('quality')]
q-secrets:
    uvx prek@0.6.1 run gitleaks-history --hook-stage manual --all-files

# Ommascan public-profile scan; needs `ommascan` on PATH and OMMASCAN_RULES (findings: fix or record in SECURITY.md).
[group('quality')]
q-ommascan:
    ommascan scan static . --rules "${OMMASCAN_RULES:?set OMMASCAN_RULES to the ommascan rules directory}" --preset public --format result
