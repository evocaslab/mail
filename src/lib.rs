//! `mail`: transactional mail for web applications.
//!
//! - [`Message`] carries its [`Class`] and a body that never shows up in `Debug`.
//! - [`MailTransport`] is what every sender implements; [`TransportError`] says what to do next.
//! - [`Failover`] puts a circuit breaker in front of a primary transport and sends security mail
//!   through a fallback, within the application's daily share of it.
//! - [`StagingTransport`] delivers only to an allowlist.
//! - [`MemoryTransport`] and [`ScriptedTransport`] are for tests.
//! - `SmtpTransport` (feature `smtp`) submits over SMTP.
//!
//! The library keeps no environment, database or hidden clock: the application passes
//! configuration and, for tests, a [`Clock`]. Queueing and retries belong to the application's
//! outbox.
#![deny(missing_docs)]

mod clock;
mod failover;
mod message;
#[cfg(feature = "smtp")]
mod smtp;
mod staging;
mod testing;
mod transport;

pub use clock::{Clock, ManualClock, SystemClock};
pub use failover::{BreakerPolicy, DeliveryLag, Failover};
pub use message::{Class, Message, MessageError, MessageId, Recipient, Sensitive};
#[cfg(feature = "smtp")]
pub use smtp::{
    SEND_TIMEOUT, SmtpConfig, SmtpConfigError, SmtpCredentials, SmtpSecurity, SmtpTransport,
};
pub use staging::StagingTransport;
pub use testing::{MemoryTransport, ScriptedTransport};
pub use transport::{
    Accepted, Detail, MailTransport, Outage, Refusal, TransportError, log_attempt,
};
