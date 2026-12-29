//! The transport trait, its errors and the one log line per attempt.

use std::{fmt, sync::Arc, time::Duration};

use async_trait::async_trait;

use crate::message::Message;

/// Longest error text kept, in characters.
const DETAIL_MAX: usize = 200;

/// A transport's error text made safe to log and to store: cut before any `#` or `token=` (link
/// tokens live there), address local parts removed, one line, at most 200 characters.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Detail(String);

impl Detail {
    /// Cleans a server reply or a client error.
    #[must_use]
    pub fn new(raw: &str) -> Self {
        // ASCII lowercasing keeps every byte position.
        let lower = raw.to_ascii_lowercase();
        let cut = [lower.find('#'), lower.find("token=")]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(raw.len());
        let words: Vec<String> = raw[..cut]
            .split(|c: char| c.is_whitespace() || c.is_control())
            .filter(|word| !word.is_empty())
            .map(|word| match word.rsplit_once('@') {
                Some((_, domain)) => format!("…@{domain}"),
                None => word.to_owned(),
            })
            .collect();
        Self(words.join(" ").chars().take(DETAIL_MAX).collect())
    }

    /// The cleaned text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Detail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, f)
    }
}

impl fmt::Display for Detail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Why a provider cannot be used at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outage {
    /// Our credential is refused (SMTP `535 5.7.8`, HTTP `401`/`403`): retries will not fix it.
    Auth,
    /// The provider locked, revoked or invalidated the sending domain.
    SenderBlocked,
    /// The provider is down.
    Down,
}

/// Why the library itself did not hand a mail to a provider. The mail is not lost: the
/// application's outbox keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Refusal {
    /// The staging allowlist does not hold the recipient.
    #[error("recipient is not on the staging allowlist")]
    NotAllowlisted,
    /// The primary is down and this class does not use the fallback; try again later without
    /// counting an attempt.
    #[error("primary is down, held for {} s", retry_after.as_secs())]
    PrimaryDown {
        /// The earliest useful time to try again.
        retry_after: Duration,
    },
    /// The application used up its daily share of the fallback.
    #[error("daily share of the fallback is used up")]
    FallbackShareSpent,
}

/// What went wrong, in terms of what to do next.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TransportError {
    /// Worth a retry: timeout, TLS failure, `421`, `4.3.x`, `4.4.x`, HTTP `5xx`, `429`.
    #[error("transient failure: {detail}")]
    Transient {
        /// The provider's `Retry-After`, if it gave one.
        retry_after: Option<Duration>,
        /// The cleaned error text.
        detail: Detail,
    },
    /// The provider cannot be used until something changes.
    #[error("transport unavailable ({cause:?}): {detail}")]
    Unavailable {
        /// Why.
        cause: Outage,
        /// The cleaned error text.
        detail: Detail,
    },
    /// The provider answered and refused this mail or recipient. It never fails over.
    #[error("rejected (permanent: {permanent}): {detail}")]
    Rejected {
        /// `true` when a retry cannot help.
        permanent: bool,
        /// The cleaned error text.
        detail: Detail,
    },
    /// The library did not send.
    #[error("refused: {0}")]
    Refused(#[from] Refusal),
}

impl TransportError {
    /// A transient failure without a `Retry-After`.
    #[must_use]
    pub fn transient(detail: &str) -> Self {
        Self::Transient {
            retry_after: None,
            detail: Detail::new(detail),
        }
    }

    /// A transient failure the provider asked us to retry after a delay (HTTP `429`).
    #[must_use]
    pub fn retry_after(delay: Duration, detail: &str) -> Self {
        Self::Transient {
            retry_after: Some(delay),
            detail: Detail::new(detail),
        }
    }

    /// The provider cannot be used.
    #[must_use]
    pub fn unavailable(cause: Outage, detail: &str) -> Self {
        Self::Unavailable {
            cause,
            detail: Detail::new(detail),
        }
    }

    /// The provider refused the mail or the recipient.
    #[must_use]
    pub fn rejected(permanent: bool, detail: &str) -> Self {
        Self::Rejected {
            permanent,
            detail: Detail::new(detail),
        }
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Transient { .. } => "transient",
            Self::Unavailable { .. } => "unavailable",
            Self::Rejected { .. } => "rejected",
            Self::Refused(_) => "refused",
        }
    }
}

/// A provider took the mail. It says nothing about delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    /// The [`MailTransport::name`] of the transport that took it.
    pub provider: String,
}

/// Something that can send one [`Message`].
///
/// Implementations use `#[async_trait]`, so `Box<dyn MailTransport>` works.
#[async_trait]
pub trait MailTransport: Send + Sync {
    /// A short stable name for logs, for example `primary`.
    fn name(&self) -> &str;

    /// Hands the mail to the provider.
    ///
    /// # Errors
    ///
    /// A [`TransportError`] that says whether to retry, give up or fix the configuration.
    async fn send(&self, message: &Message) -> Result<Accepted, TransportError>;
}

#[async_trait]
impl<T: MailTransport + ?Sized> MailTransport for Arc<T> {
    fn name(&self) -> &str {
        (**self).name()
    }

    async fn send(&self, message: &Message) -> Result<Accepted, TransportError> {
        (**self).send(message).await
    }
}

#[async_trait]
impl<T: MailTransport + ?Sized> MailTransport for Box<T> {
    fn name(&self) -> &str {
        (**self).name()
    }

    async fn send(&self, message: &Message) -> Result<Accepted, TransportError> {
        (**self).send(message).await
    }
}

/// Writes the one log line of a send attempt: kind, outbox id, provider, `Message-ID`, result and
/// the recipient's domain, plus the cleaned error text. Never the address, subject or body.
///
/// [`crate::Failover`] calls it for its attempts; call it yourself around a lone transport.
pub fn log_attempt(provider: &str, message: &Message, result: &Result<Accepted, TransportError>) {
    let kind = message.kind().unwrap_or("-");
    let outbox_id = message.outbox_id().unwrap_or("-");
    let message_id = message.message_id().as_str();
    let recipient_domain = message.to().domain();
    match result {
        Ok(_) => tracing::info!(
            kind,
            outbox_id,
            provider,
            message_id,
            result = "accepted",
            recipient_domain,
            "mail"
        ),
        Err(error) => tracing::warn!(
            kind,
            outbox_id,
            provider,
            message_id,
            result = error.label(),
            recipient_domain,
            error = %error,
            "mail"
        ),
    }
}
