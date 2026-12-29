//! Delivery from staging to an allowlist only.

use async_trait::async_trait;

use crate::{
    message::{Message, Recipient},
    transport::{Accepted, MailTransport, Refusal, TransportError},
};

const PREFIX: &str = "[staging] ";

/// Sends through the inner transport only to allowlisted recipients, with `[staging]` in front of
/// the subject. Everyone else gets [`Refusal::NotAllowlisted`].
///
/// Addresses compare without regard to ASCII case. An entry `a@host` also allows `a+tag@host`;
/// an entry with a `+tag` allows only itself.
#[derive(Debug)]
pub struct StagingTransport<T> {
    inner: T,
    allowlist: Vec<Recipient>,
}

impl<T: MailTransport> StagingTransport<T> {
    /// Wraps a transport. An empty allowlist refuses everything.
    pub fn new(inner: T, allowlist: impl IntoIterator<Item = Recipient>) -> Self {
        Self {
            inner,
            allowlist: allowlist.into_iter().collect(),
        }
    }

    fn allows(&self, to: &Recipient) -> bool {
        let local = to.local();
        let base = local.split_once('+').map_or(local, |(base, _)| base);
        self.allowlist.iter().any(|entry| {
            entry.domain().eq_ignore_ascii_case(to.domain())
                && (entry.local().eq_ignore_ascii_case(local)
                    || entry.local().eq_ignore_ascii_case(base))
        })
    }
}

#[async_trait]
impl<T: MailTransport> MailTransport for StagingTransport<T> {
    fn name(&self) -> &str {
        self.inner.name()
    }

    async fn send(&self, message: &Message) -> Result<Accepted, TransportError> {
        if !self.allows(message.to()) {
            return Err(Refusal::NotAllowlisted.into());
        }
        let mut staged = message.clone();
        staged.prefix_subject(PREFIX);
        self.inner.send(&staged).await
    }
}
