//! The message and the types that keep its secrets out of logs.

use std::fmt;

/// What a mail is for. It decides whether the mail may use the fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Class {
    /// Sign-in links and codes, resets, security alerts: the only class that fails over.
    Security,
    /// Invites, receipts and other mail the user waits for: stays queued while the primary is down.
    Transactional,
    /// Digests and reminders: stays queued while the primary is down.
    Notification,
}

/// A value that must not reach a log: `Debug` prints `<redacted>` and there is no `Display`.
#[derive(Clone, PartialEq, Eq)]
pub struct Sensitive<T>(T);

impl<T> Sensitive<T> {
    /// Wraps a value.
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// The value itself. Every call is a place where the secret leaves its wrapper.
    pub fn expose(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Sensitive<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Why a message, a recipient or a message id was not accepted. It never quotes the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum MessageError {
    /// Not one bare `local@domain` address.
    #[error("recipient is not one bare local@domain address")]
    Recipient,
    /// Not of the form `<local@domain>`.
    #[error("message id is not of the form <local@domain>")]
    MessageId,
    /// The subject holds a line break or another control character.
    #[error("subject holds a control character")]
    Subject,
}

/// One bare e-mail address. `Debug` shows the domain only.
#[derive(Clone, PartialEq, Eq)]
pub struct Recipient(String);

impl Recipient {
    /// Checks and wraps an address such as `someone@example.com`, without a display name.
    ///
    /// # Errors
    ///
    /// [`MessageError::Recipient`] when the text is not one bare address.
    pub fn new(address: impl Into<String>) -> Result<Self, MessageError> {
        let address = address.into();
        let forbidden =
            |c: char| c.is_control() || c.is_whitespace() || "<>,;:\"()[]\\".contains(c);
        match address.split_once('@') {
            Some((local, domain))
                if !local.is_empty()
                    && !domain.is_empty()
                    && !domain.contains('@')
                    && !address.contains(forbidden) =>
            {
                Ok(Self(address))
            }
            _ => Err(MessageError::Recipient),
        }
    }

    /// The whole address, for the transport. Do not log it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// The part after `@`, safe to log.
    #[must_use]
    pub fn domain(&self) -> &str {
        self.0.split_once('@').map_or("", |(_, domain)| domain)
    }

    /// The part before `@`.
    pub(crate) fn local(&self) -> &str {
        self.0.split_once('@').map_or("", |(local, _)| local)
    }
}

impl fmt::Debug for Recipient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "…@{}", self.domain())
    }
}

/// The `Message-ID` header value. The application sets it once, so a retry and the fallback path
/// send the same id. It is logged: put no secret and no address in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageId(String);

impl MessageId {
    /// Checks and wraps a value of the form `<local@domain>`.
    ///
    /// # Errors
    ///
    /// [`MessageError::MessageId`] for any other text.
    pub fn new(value: impl Into<String>) -> Result<Self, MessageError> {
        let value = value.into();
        let inner = value
            .strip_prefix('<')
            .and_then(|rest| rest.strip_suffix('>'))
            .ok_or(MessageError::MessageId)?;
        let printable = inner
            .chars()
            .all(|c| c.is_ascii_graphic() && c != '<' && c != '>');
        match inner.split_once('@') {
            Some((local, domain))
                if printable
                    && !local.is_empty()
                    && !domain.is_empty()
                    && !domain.contains('@') =>
            {
                Ok(Self(value))
            }
            _ => Err(MessageError::MessageId),
        }
    }

    /// The value with its angle brackets.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One mail to one recipient. The sender address belongs to the transport's configuration.
///
/// `Debug` shows the class, the id, the recipient's domain, the kind and the outbox id; never the
/// address, subject or body.
#[derive(Clone, PartialEq, Eq)]
pub struct Message {
    class: Class,
    to: Recipient,
    subject: String,
    text: Sensitive<String>,
    html: Option<Sensitive<String>>,
    id: MessageId,
    kind: Option<&'static str>,
    outbox_id: Option<String>,
}

impl Message {
    /// A plain-text message.
    ///
    /// # Errors
    ///
    /// [`MessageError::Subject`] when the subject holds a control character.
    pub fn new(
        class: Class,
        to: Recipient,
        subject: impl Into<String>,
        text: impl Into<String>,
        message_id: MessageId,
    ) -> Result<Self, MessageError> {
        let subject = subject.into();
        if subject.contains(char::is_control) {
            return Err(MessageError::Subject);
        }
        Ok(Self {
            class,
            to,
            subject,
            text: Sensitive::new(text.into()),
            html: None,
            id: message_id,
            kind: None,
            outbox_id: None,
        })
    }

    /// Adds the HTML alternative of the plain text.
    #[must_use]
    pub fn with_html(mut self, html: impl Into<String>) -> Self {
        self.html = Some(Sensitive::new(html.into()));
        self
    }

    /// Names the kind of mail for the log, for example `password_reset`. A constant, so no data
    /// can slip in.
    #[must_use]
    pub fn with_kind(mut self, kind: &'static str) -> Self {
        self.kind = Some(kind);
        self
    }

    /// Ties the log lines to the application's outbox row.
    #[must_use]
    pub fn with_outbox_id(mut self, outbox_id: impl Into<String>) -> Self {
        self.outbox_id = Some(outbox_id.into());
        self
    }

    /// What the mail is for.
    #[must_use]
    pub fn class(&self) -> Class {
        self.class
    }

    /// Who gets it.
    #[must_use]
    pub fn to(&self) -> &Recipient {
        &self.to
    }

    /// The subject line.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// The plain-text body.
    #[must_use]
    pub fn text(&self) -> &Sensitive<String> {
        &self.text
    }

    /// The HTML body, if any.
    #[must_use]
    pub fn html(&self) -> Option<&Sensitive<String>> {
        self.html.as_ref()
    }

    /// The `Message-ID` header value.
    #[must_use]
    pub fn message_id(&self) -> &MessageId {
        &self.id
    }

    /// The kind set with [`Message::with_kind`].
    #[must_use]
    pub fn kind(&self) -> Option<&'static str> {
        self.kind
    }

    /// The id set with [`Message::with_outbox_id`].
    #[must_use]
    pub fn outbox_id(&self) -> Option<&str> {
        self.outbox_id.as_deref()
    }

    pub(crate) fn prefix_subject(&mut self, prefix: &str) {
        if !self.subject.starts_with(prefix) {
            self.subject = format!("{prefix}{}", self.subject);
        }
    }
}

impl fmt::Debug for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Message")
            .field("class", &self.class)
            .field("message_id", &self.id)
            .field("to", &self.to)
            .field("kind", &self.kind)
            .field("outbox_id", &self.outbox_id)
            .finish_non_exhaustive()
    }
}
