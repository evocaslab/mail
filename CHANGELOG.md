# Changelog

All notable changes to this library. Format: [Keep a Changelog](https://keepachangelog.com/en/1.1.0/);
versions: [SemVer](https://semver.org/) (breaking = major, minor while `0.x`).
Every major version carries a `Migration` line: what a consumer changes to upgrade.

## [Unreleased]

## [0.1.2] (2027-01-01)

### Added

- `SmtpTransport::connect_to`: connect to an address the application chose, with the certificate still checked for the
  host name. Plaintext then needs a loopback address too.
- `SmtpTransport::check`: connect and log in without sending a mail.

## [0.1.1] (2026-12-29)

### Changed

- First public release. Licensed `MIT OR Apache-2.0` (documentation CC BY 4.0). The public API and behaviour are those
  of 0.1.0; the history before this release is not published.

## [0.1.0] (2026-12-23)

### Added

- `Message` with `Class` and a redacting body, `MailTransport`, `TransportError`, `log_attempt`.
- `Failover`: circuit breaker on the primary, fallback for security mail only, per-application daily share.
- `StagingTransport`, `MemoryTransport`, `ScriptedTransport`.
- Feature `smtp`: `SmtpTransport` (lettre, rustls, 20 s timeout).

[Unreleased]: https://github.com/evocaslab/mail/compare/v0.1.2...main
[0.1.2]: https://github.com/evocaslab/mail/releases/tag/v0.1.2
[0.1.1]: https://github.com/evocaslab/mail/releases/tag/v0.1.1
