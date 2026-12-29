# User stories: mail

Reviewed against the code on 2026-12-29, tests included (by an AI agent).

One entry per goal a developer reaches with the library, the Given/When/Then lines that confirm it, and the test that
proves it. Status: `built` (every line names a test that exists), `partial`, `planned`, `gap`.

## Index

| Id | Goal | Actor | Status |
| --- | --- | --- | --- |
| US-1 | send a sign-in mail while the primary provider is down | service developer | built |
| US-2 | keep staging mail away from real people | service developer | built |
| US-3 | read logs that hold no address or link token | operator | built |
| US-4 | submit over SMTP and know what to do on failure | service developer | built |

## US-1: send a sign-in mail while the primary provider is down

```yaml
schema: 1
id: US-1
actor: service developer
goal: send a sign-in mail while the primary provider is down
why: so that a provider outage does not lock users out
status: built
accept:
  - gwt: Given a primary that refuses our credential, when a security mail is sent, then the fallback takes it under the same Message-ID.
    test: security_mail_fails_over_and_keeps_its_message_id
  - gwt: Given an open breaker, when a transactional or notification mail is sent, then it is held.
    test: other_classes_are_held_while_the_breaker_is_open
  - gwt: Given a fallback share of two, when a third security mail needs it that day, then it is refused.
    test: the_fallback_share_stops_at_its_limit_until_the_next_day
proof:
  cmd: cargo run --example failover
```

## US-2: keep staging mail away from real people

```yaml
schema: 1
id: US-2
actor: service developer
goal: keep staging mail away from real people
why: so that a test run never writes to a user
status: built
accept:
  - gwt: Given an address that is not on the allowlist, when it is sent to, then nothing is sent.
    test: staging_refuses_an_address_off_the_allowlist
  - gwt: Given an allowlisted address, when it is sent to, then the subject starts with [staging].
    test: staging_delivers_to_the_allowlist_with_a_prefix
proof:
  cmd: cargo test --test failover staging
```

## US-3: read logs that hold no address or link token

```yaml
schema: 1
id: US-3
actor: operator
goal: read logs that hold no address or link token
why: so that a log file cannot be used to sign in as someone
status: built
accept:
  - gwt: Given a mail with a token in its link, when it fails over with errors that quote the link, then no log line or Debug output holds the token.
    test: a_token_in_the_body_never_reaches_debug_or_logs
  - gwt: Given a server reply with an address and a token, when it is stored, then both are removed.
    test: stored_errors_are_cut_before_tokens_and_lose_addresses
proof:
  cmd: cargo test --test practices
```

## US-4: submit over SMTP and know what to do on failure

```yaml
schema: 1
id: US-4
actor: service developer
goal: submit over SMTP and know what to do on failure
why: so that the outbox retries, drops or raises an alarm correctly
status: built
accept:
  - gwt: Given a server that accepts, when a mail is submitted, then it carries its Message-ID and Auto-Submitted headers.
    test: a_message_is_submitted_with_its_headers
  - gwt: Given a refused login, when a mail is submitted, then the transport is unavailable.
    test: a_refused_login_is_an_outage
  - gwt: Given an unknown recipient, when a mail is submitted, then it is a permanent refusal.
    test: an_unknown_recipient_is_a_permanent_refusal
  - gwt: Given a remote host, when plaintext is configured, then the transport is refused.
    test: plaintext_to_a_remote_host_is_refused
proof:
  cmd: cargo test --all-features --test smtp
```
