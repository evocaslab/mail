# Why this library

`mail` (`evocaslab-mail`) is an embeddable Rust library for backend services that send transactional mail over SMTP and
must keep delivering security mail when their primary provider fails. An application that signs users in by mail stops
working when its mail provider stops. Each service then needs the same few things: a way to notice the outage, a second
route for the mails that cannot wait, a guard so a staging server does not write to real people, and logs that never
hold the link that signs someone in.

[lettre](https://lettre.rs/) does SMTP well, and this library uses it. It does not decide when to stop trying a
provider, which mail may use the second one, or what is safe to log. Those decisions are written here once, with tests,
instead of again in every service.

## When not to use it

- You only need single-provider SMTP and MIME sending in Rust: use [lettre](https://github.com/lettre/lettre) directly.
- You want DKIM signing together with automatic choice among several SMTP authentication methods: use
  [mail-send](https://github.com/stalwartlabs/mail-send).
- You want one Rust interface across HTTP email APIs (Postmark, SendGrid, Amazon SES, Lettermint) and SMTP, with a
  fallback that tries providers in order for all mail: use [polymail](https://github.com/franzos/polymail-rs).
- You want failover, durable queueing, rate and quota limits and persisted circuit breakers outside your application,
  for any language: run [SMTP-Switch](https://github.com/saderi/SMTP-Switch).
- You are building in PHP with Symfony: use [Symfony Mailer](https://symfony.com/doc/current/mailer.html) for
  multi-transport failover and staging recipient controls.
- You run your own high-volume mail relay with queues, traffic shaping and Lua policy: run
  [KumoMTA](https://github.com/KumoCorp/kumomta).
- You need a package from a registry or a stable API: this library is `0.x` and is taken by git tag.

## Compared with

Checked on 2026-12-31.

| Tool | What it does better | What it does not do of this job | Pick it instead when |
| --- | --- | --- | --- |
| [lettre](https://github.com/lettre/lettre) | Full message builder, SMTP connection pooling, several transports and TLS backends, sync and async, DKIM. | No failover, circuit breaker, mail classes, staging allowlist or redacted message type. | one provider is enough |
| [mail-send](https://github.com/stalwartlabs/mail-send) | DKIMv1 and DKIMv2 signing and automatic choice of SMTP authentication (CRAM-MD5, DIGEST-MD5, XOAUTH2, LOGIN, PLAIN). | Its README describes no failover or staging controls. | you sign mail yourself and send through one server |
| [polymail](https://github.com/franzos/polymail-rs) | One interface over HTTP APIs and SMTP, a `FallbackMailer` that tries providers in order, attachments, CC and BCC, batch sending. | Its README describes no circuit breaker, mail classes or staging allowlist. | every mail may use the second provider, or you need HTTP APIs |
| [SMTP-Switch](https://github.com/saderi/SMTP-Switch) | A relay with a durable queue, persisted circuit breakers, rate and quota limits, metrics and a dashboard. It calls itself alpha. | A separate Python service, not a Rust library; its allowlist is for the source IPs that submit mail. | several applications in any language should share one relay |
| [Symfony Mailer](https://symfony.com/doc/current/mailer.html) | `failover(...)` and `roundrobin(...)` across SMTP and HTTP providers with `retry_period`, plus staging `recipients` and `allowed_recipients`. | PHP only; its docs describe no failover limited to one class of mail. | the application is a Symfony application |
| [KumoMTA](https://github.com/KumoCorp/kumomta) | A high-volume mail transfer agent with queues, traffic shaping, retries, SMTP and HTTP injection and Lua policy. | A separate server to run, not an in-process library. | you deliver large volumes from your own servers |

## What stays out

What it leaves out on purpose: queueing and retries (the application's outbox owns them), templates, HTTP provider APIs
and delivery tracking.

- **Queueing, retries and durable state:** belong in the application's database outbox or in an external relay such as
  SMTP-Switch or KumoMTA. Breaker state stays in memory; an application that wants to keep its daily fallback count
  across restarts restores it with `Failover::seed_fallback_used`.
- **Templates and rich messages (attachments, CC/BCC, inline images):** belong in a template engine and a message
  builder such as `lettre` or `mail-builder`.
- **HTTP provider APIs and batch sending:** belong in provider SDKs, a crate such as `polymail`, or the application's
  own `MailTransport`.
- **DKIM signing and delivery tracking:** belong to the mail provider, a mail server such as KumoMTA, or a signing
  client such as `mail-send`. An application that receives provider delivery events can pass them to
  `Failover::report_delivered`.

## Sources

- [lettre](https://lettre.rs/) and [lettre repository](https://github.com/lettre/lettre)
- [stalwartlabs/mail-send](https://github.com/stalwartlabs/mail-send)
- [franzos/polymail-rs](https://github.com/franzos/polymail-rs)
- [saderi/SMTP-Switch](https://github.com/saderi/SMTP-Switch)
- [Symfony Mailer documentation](https://symfony.com/doc/current/mailer.html)
- [KumoCorp/kumomta](https://github.com/KumoCorp/kumomta) and [KumoMTA documentation](https://docs.kumomta.com/)
