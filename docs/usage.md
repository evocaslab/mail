# Usage

It sends over SMTP. When the primary provider fails, it stops trying it for a while (a circuit breaker) and sends
security mail through a second one. On a staging server it delivers to an allowlist only. Queueing and retries are not
included: they belong to the application's outbox.

## Use

The core of the application's code; `primary_config` and `fallback_config` are its two SMTP servers, `to`, `text` and
`id` the recipient, the body and a `Message-ID` such as `<1@app.example>`. A complete program without a server is
[examples/failover.rs](../examples/failover.rs).

```rust,ignore
let primary = SmtpTransport::new("primary", primary_config)?;
let fallback = SmtpTransport::new("fallback", fallback_config)?;
// 20 = this application's share of the fallback per UTC day.
let mail = Failover::new(primary, fallback, BreakerPolicy::RECOMMENDED, 20);
let message = Message::new(Class::Security, Recipient::new(to)?, "Sign in", text, MessageId::new(id)?)?;
mail.send(&message).await?;
```

| Type | What it does |
| --- | --- |
| `Message` | class, recipient, subject, body and `Message-ID`; `Debug` shows no address, subject or body |
| `MailTransport`, `TransportError` | the sender trait; `Transient`, `Unavailable`, `Rejected`, `Refused` |
| `Failover` | breaker on the primary; only `Class::Security` uses the fallback, within the daily share |
| `SmtpTransport` | submits over SMTP; `check` connects and logs in without sending; `connect_to` takes an address the application resolved, and still checks the certificate for the host name |
| `StagingTransport` | delivers to an allowlist only, subject prefixed `[staging]` |
| `MemoryTransport`, `ScriptedTransport` | tests; nothing leaves the process |
| `log_attempt` | the one log line per attempt, through `tracing` |

Breaker (`BreakerPolicy::RECOMMENDED`): a refused credential or blocked sending domain opens it for 30 min; 3 transient
failures in a row within 5 min open it for 10 min, then one probe; `Retry-After` is honoured; a quota count at 95 %
(`report_quota`) holds the primary; a recipient refusal never opens it. A delivery-lag signal (`DeliveryLag`) is off in
`BreakerPolicy::RECOMMENDED`; set `delivery_lag: Some(DeliveryLag::RECOMMENDED)` and feed delivery events to
`report_delivered` to enable it.

Limits: breaker state and the used share live in memory, per process (`seed_fallback_used` restores the count); a timeout
can hide a mail the primary took, so failing over may deliver twice under one `Message-ID`; SMTP does not say which
command was refused, so report a blocked sending domain with `report_outage`.

API: `cargo doc --all-features --open`.

## Upgrading

1. Change `tag = "vX.Y.Z"` in the consumer's `Cargo.toml`, run `cargo update -p evocaslab-mail`.
2. Read [CHANGELOG.md](../CHANGELOG.md) between the two tags, the `Migration` lines first.
3. Run the consumer's tests; if red, stay on the old tag and report it.

A fix needed in the library is a change here and a new patch release, never a `[patch]` in the consumer.
