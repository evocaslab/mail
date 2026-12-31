# Why this library

`mail` (`evocaslab-mail`) is an embeddable Rust library for backend services that send transactional mail over SMTP and
must keep delivering security mail when their primary provider fails. An application that signs users in by mail stops
working when its mail provider stops. Each service then needs the same few things: a way to notice the outage, a second
route for the mails that cannot wait, a guard so a staging server does not write to real people, and logs that never
hold the link that signs someone in.

[lettre](https://lettre.rs/) does SMTP well, and this library uses it. It does not decide when to stop trying a
provider, which mail may use the second one, or what is safe to log. Those decisions are written here once, with a test
for each, instead of again in every service.

## When not to use it

- You only need single-provider SMTP and MIME sending in Rust: use [lettre](https://github.com/lettre/lettre) directly.
- You need Rust SMTP delivery with built-in DKIM signing and broad SMTP auth mechanisms: use
  [mail-send](https://github.com/stalwartlabs/mail-send) with `mail-builder`.
- You want one Rust interface across HTTP email APIs (Postmark, SendGrid, Amazon SES, Lettermint) and SMTP without
  failover or a circuit breaker: use [polymail](https://github.com/franzos/polymail-rs).
- You want language-agnostic failover, durable queueing, rate/quota limits, and persistent circuit-breaker state outside
  your application process: run [SMTP-Switch](https://github.com/saderi/SMTP-Switch).
- You are building in PHP with Symfony: use [Symfony Mailer](https://symfony.com/doc/current/mailer.html) for
  multi-transport failover and staging recipient controls.
- You run your own high-volume mail relay or MTA with queues, traffic shaping, and Lua routing policy: run
  [KumoMTA](https://github.com/KumoCorp/kumomta).

## Compared with

| Tool | What it does better | What it does not do of this job |
| --- | --- | --- |
| [lettre](https://github.com/lettre/lettre) | Full MIME message builder, SMTP connection pooling, file and stub transports, multiple TLS backends (`rustls`, `native-tls`), sync and async support, and SMTP auth (PLAIN, LOGIN, CRAM-MD5, XOAUTH2). | No failover, no circuit breaker, no mail-class routing, no staging recipient allowlist, and no log-redacting wrapper. |
| [mail-send](https://github.com/stalwartlabs/mail-send) | Built-in DKIMv1 and DKIMv2 signing, automatic SMTP auth negotiation (CRAM-MD5, DIGEST-MD5, XOAUTH2, LOGIN, PLAIN), and RFC 5322/MIME building with `mail-builder`. | No failover, no circuit breaker, no mail-class routing, and no staging recipient allowlist. |
| [polymail](https://github.com/franzos/polymail-rs) | Unified Rust interface over HTTP APIs (Lettermint, Postmark, SendGrid, Amazon SES) and SMTP via `lettre`, plus attachments, CC/BCC, tags, metadata, and batch sending. | No failover, no circuit breaker, no mail-class routing, and no staging recipient allowlist. |
| [SMTP-Switch](https://github.com/saderi/SMTP-Switch) | Persists queue and circuit-breaker state in SQLite with an on-disk spool, enforces rate limits and monthly quotas across upstream providers, and exposes Prometheus metrics, `/healthz`, and a web dashboard. | Standalone Python SMTP relay daemon, not an embeddable Rust library; does not hold non-security mail while failing over security mail; its allowlist filters ingress source IPs (`allowed_ips`), not staging recipients. |
| [Symfony Mailer](https://symfony.com/doc/current/mailer.html) | `failover(...)` and `roundrobin(...)` DSNs across SMTP and HTTP API providers with configurable `retry_period`, plus staging `recipients` redirection and regex `allowed_recipients` exceptions. | PHP library, not Rust; no stateful circuit breaker or half-open probe; does not restrict failover to security mail while holding ordinary mail. |
| [KumoMTA](https://github.com/KumoCorp/kumomta) | High-volume Rust MTA and relay with durable queueing, traffic shaping, retry scheduling, SMTP/HTTP injection, and Lua policy routing. | Standalone MTA daemon, not an in-process Rust library; does not ship a security-mail failover policy, a staging recipient allowlist, or a log-redacting `Message` type. |

Checked on 2026-12-31.

## What stays out

What it leaves out on purpose: queueing and retries (the application's outbox owns them), templates, HTTP provider APIs
and delivery tracking.

- **Queueing, retries, and durable state:** belong in the application's database outbox or in an external relay such as
  SMTP-Switch or KumoMTA. Breaker state stays in memory; an application that wants to keep its daily fallback count
  across restarts restores it via `Failover::seed_fallback_used`.
- **Templates and rich MIME (attachments, CC/BCC, inline images):** belong in a template engine and a MIME builder such
  as `lettre` or `mail-builder`.
- **HTTP provider APIs and batch sending:** belong in provider SDKs, a crate such as `polymail`, or a custom
  `MailTransport` implementation in the application.
- **DKIM signing and delivery tracking:** belong to the mail provider, an MTA such as KumoMTA, or a signing client such
  as `mail-send`. Applications that receive provider delivery events can feed them into `Failover::report_delivered`.

## Sources

- [lettre](https://lettre.rs/) and [lettre repository](https://github.com/lettre/lettre)
- [stalwartlabs/mail-send](https://github.com/stalwartlabs/mail-send)
- [franzos/polymail-rs](https://github.com/franzos/polymail-rs)
- [saderi/SMTP-Switch](https://github.com/saderi/SMTP-Switch)
- [Symfony Mailer documentation](https://symfony.com/doc/current/mailer.html)
- [KumoCorp/kumomta](https://github.com/KumoCorp/kumomta)
