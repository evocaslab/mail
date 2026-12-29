# Brand book: mail

mail is a shared Rust library of EvoCASLab. Its logo is a generated letter mark in the family colours: it carries the
lab's umbrella brand and writes its name in lower case. Colours and the name live in
[`brand/brand.yaml`](../brand/brand.yaml); no other file defines them.

## Name

**mail**, always lower-case, in text and in code (`use mail::...`). The package is `evocaslab-mail`, so the ordinary word
does not clash in a manifest.

## Audience

Developers of Rust services that send their own mail: sign-in links, password resets, security notices.

## Mission

Give every Rust service the same tested way to send its own mail (SMTP, a breaker with a fallback for security mail, a
staging guard), so a provider outage does not lock users out.

## Vision

A new service sends sign-in and security mail by choosing this library, without writing failover or redaction again.

## Values

1. **Small.** No queue, storage or environment of its own; the application owns them.
2. **Tested as a rule.** Each practice it claims is asserted by a test (`tests/practices.rs`).
3. **Leaks nothing.** No address, subject, body or token in logs, `Debug` or stored errors.
4. **Honest.** Limits are written down where the feature is.

## Tagline

Sign-in mail that still arrives.

## Voice

Plain and exact, short sentences, no hype. Name the type and the behaviour.

| Do | Do not |
| --- | --- |
| "a refused credential opens the breaker for 30 min" | "bulletproof delivery" |
| Say what is not included (queueing, retries) | Promise delivery: an accepted mail is not a delivered one |

## Logo rules

The logo is a generated letter mark: the letters ML on a rounded square in the family accent colour.
[brandforge](https://github.com/evocaslab/brandforge) (0.4.0 or newer) makes it, the wordmark, the icons and the colour
tokens in [`brand/generated/`](../brand/generated/) from the `mark:` line of
[`brand/brand.yaml`](../brand/brand.yaml). After a change there, run `brandforge build .` and commit what it wrote.
Do not draw another logo by hand, and do not edit a generated file. Use of the logo:
[TRADEMARKS.md](../TRADEMARKS.md).
