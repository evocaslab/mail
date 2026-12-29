# Security policy

## Supported versions

Only the latest release (the newest `v*` tag) gets fixes.

## Reporting a vulnerability

Report it privately through GitHub: **Security** tab, **Report a vulnerability**
(<https://github.com/evocaslab/mail/security/advisories/new>). Do not open a public issue for it. If you cannot use
GitHub, email **[security@evocaslab.com](mailto:security@evocaslab.com)**.

Include what you found, how to reproduce it and the version. A first answer comes within a week.

## What counts

An address, subject, body or link token that reaches `Debug` output, a log line or a stored error; a header that can be
injected through a public API; a connection to a remote host without TLS; and security mail or a password sent where the
configuration does not say. The application's own secret store, outbox and SMTP provider are out of scope.
