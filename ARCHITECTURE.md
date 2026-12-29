# Architecture

Not yet reviewed.

A Rust library that applications link to send transactional mail. It runs inside the application's process and keeps no
database, environment or queue of its own.

## Context

```mermaid
flowchart LR
    accTitle: Context
    accDescr: An application uses the library, which submits mail to a primary provider and, for security mail, a fallback.
    app["Application and its outbox [Rust]"] -->|"Message"| lib["mail [Rust library]"]
    lib -->|"submits [SMTP over TLS]"| primary["Primary provider [external]"]
    lib -->|"security mail only [SMTP over TLS]"| fallback["Fallback provider [external]"]
    classDef service fill:#D9EAF3,stroke:#0072B2,stroke-width:2px,color:#1B1F24
    classDef external fill:#E9E9E9,stroke:#6E6E6E,stroke-width:2px,color:#1B1F24,stroke-dasharray:5 3
    class app,lib service
    class primary,fallback external
```

## Containers

The library is no container of its own: it is linked into the application's process, which owns every store.

```mermaid
flowchart TB
    accTitle: Containers
    accDescr: The application process links the library and owns the outbox database.
    subgraph process["Application process"]
        worker["Outbox worker [Rust]"] -->|"calls [async]"| lib["mail [Rust library]<br/>breaker state in memory"]
    end
    worker -->|"reads, writes [SQL]"| outbox[("outbox [database]")]
    classDef service fill:#D9EAF3,stroke:#0072B2,stroke-width:2px,color:#1B1F24
    classDef store fill:#E0ECE0,stroke:#2E7D32,stroke-width:2px,color:#1B1F24
    class worker,lib service
    class outbox store
```

## Breaker states

```mermaid
stateDiagram-v2
    accTitle: Breaker of the primary transport
    accDescr: Closed opens on an outage, turns half-open after the open time, and one probe closes or reopens it.
    [*] --> Closed
    Closed --> Open: auth or domain outage, 3 transient failures, Retry-After, delivery lag
    Open --> HalfOpen: open time passed
    HalfOpen --> Closed: probe accepted or refused for its recipient
    HalfOpen --> Open: probe failed
```

A used-up quota holds the primary beside these states until a lower count is reported.

## Codemap

- `src/message.rs`: the message and its redaction; knows no transport.
- `src/transport.rs`: the trait, errors, the log line.
- `src/failover.rs`, `src/clock.rs`: breaker and fallback share; reads time only through `Clock`.
- `src/staging.rs`: the allowlist guard.
- `src/testing.rs`: memory and scripted transports.
- `src/smtp.rs` (feature `smtp`): the only module that knows lettre.

## Invariants

- No address, subject or body in `Debug` or logs; no link token in a stored error (`tests/practices.rs`).
- Only security mail uses the fallback; a recipient refusal never opens the breaker (`tests/failover.rs`).
- Each feature compiles alone (`just q-features`).
