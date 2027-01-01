//! SMTP submission with lettre over rustls.
//!
//! lettre 0.11 gives the reply code through `Error::status` and the server's text as the error
//! source; the enhanced status (`5.7.8`) is part of that text. It does not say which command was
//! refused, so a permanent reply to `MAIL FROM` or to the greeting also reads as
//! [`TransportError::Rejected`]; a blocked sending domain is reported with
//! [`crate::Failover::report_outage`].

use std::{error::Error as _, net::IpAddr, time::Duration};

use async_trait::async_trait;
use lettre::{
    AsyncSmtpTransport, AsyncTransport, Tokio1Executor,
    message::{
        Mailbox, MultiPart, SinglePart,
        header::{HeaderName, HeaderValue},
    },
    transport::smtp::{
        authentication::Credentials,
        client::{Certificate, Tls, TlsParameters},
    },
};

use crate::{
    message::{Message, Sensitive},
    transport::{Accepted, MailTransport, Outage, TransportError},
};

/// The longest one send or one [`SmtpTransport::check`] may take, connection included.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(20);

/// How the connection is protected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpSecurity {
    /// TLS from the first byte (port 465). Preferred.
    ImplicitTls,
    /// `STARTTLS`, required (port 587).
    StartTls,
    /// No encryption, accepted for a test sink on the local host only.
    Plaintext,
}

/// The submission login.
#[derive(Debug, Clone)]
pub struct SmtpCredentials {
    /// The user name.
    pub username: String,
    /// The password.
    pub password: Sensitive<String>,
}

/// Where and as whom to submit.
#[derive(Debug, Clone)]
pub struct SmtpConfig {
    /// The server's host name, checked against its certificate.
    pub host: String,
    /// The port.
    pub port: u16,
    /// How the connection is protected.
    pub security: SmtpSecurity,
    /// The login, or `None` for a server that asks for none.
    pub credentials: Option<SmtpCredentials>,
    /// The `From` header, `address` or `Name <address>`.
    pub from: String,
    /// The `Reply-To` header.
    pub reply_to: Option<String>,
    /// A private certificate authority (PEM) trusted besides the system's roots.
    pub extra_root_pem: Option<Vec<u8>>,
}

/// Why an [`SmtpTransport`] could not be built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SmtpConfigError {
    /// `From` or `Reply-To` is not a mailbox.
    #[error("from or reply-to is not a mail address")]
    Address,
    /// Plaintext was asked for a server that is not the local host.
    #[error("plaintext SMTP is accepted for the local host only")]
    PlaintextRemote,
    /// The extra certificate or the TLS settings are unusable.
    #[error("TLS settings or the extra root certificate are unusable")]
    Tls,
}

/// Submits mail over SMTP, reusing connections. Needs a tokio runtime.
#[derive(Debug)]
pub struct SmtpTransport {
    name: String,
    from: Mailbox,
    reply_to: Option<Mailbox>,
    client: AsyncSmtpTransport<Tokio1Executor>,
}

impl SmtpTransport {
    /// Builds a transport; no connection is made yet. `name` is what the logs call it.
    ///
    /// # Errors
    ///
    /// [`SmtpConfigError`] for an unusable address or TLS setting, and for plaintext to a remote
    /// host.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use mail::{Sensitive, SmtpConfig, SmtpCredentials, SmtpSecurity, SmtpTransport};
    ///
    /// let config = SmtpConfig {
    ///     host: "smtp.example.com".to_owned(),
    ///     port: 465,
    ///     security: SmtpSecurity::ImplicitTls,
    ///     credentials: Some(SmtpCredentials {
    ///         username: "app".to_owned(),
    ///         // From the application's own secret store, never from source code.
    ///         password: Sensitive::new(std::env::var("SMTP_PASSWORD")?),
    ///     }),
    ///     from: "Example App <no-reply@example.com>".to_owned(),
    ///     reply_to: None,
    ///     extra_root_pem: None,
    /// };
    /// let primary = SmtpTransport::new("primary", config)?;
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn new(name: impl Into<String>, config: SmtpConfig) -> Result<Self, SmtpConfigError> {
        let server = config.host.clone();
        Self::build(name.into(), config, server)
    }

    /// [`Self::new`], connecting to `address` instead of looking `config.host` up: for an
    /// application that resolves the name itself and checks the answer before anything is sent to
    /// it. The certificate is still checked for `config.host`.
    ///
    /// # Errors
    ///
    /// As [`Self::new`]; plaintext also needs a loopback `address`.
    pub fn connect_to(
        name: impl Into<String>,
        config: SmtpConfig,
        address: IpAddr,
    ) -> Result<Self, SmtpConfigError> {
        if config.security == SmtpSecurity::Plaintext && !address.is_loopback() {
            return Err(SmtpConfigError::PlaintextRemote);
        }
        Self::build(name.into(), config, address.to_string())
    }

    /// Connects, protects the connection and logs in as a send does, then asks for nothing more:
    /// no mail leaves. Without [`SmtpConfig::credentials`] it checks the connection only.
    ///
    /// A connection kept from an earlier call is used again, and was logged in when it was made:
    /// call this on a new transport to check a password.
    ///
    /// # Errors
    ///
    /// The [`TransportError`] a send would give: [`Outage::Auth`] for a refused login.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # async fn check(config: mail::SmtpConfig) -> Result<(), Box<dyn std::error::Error>> {
    /// mail::SmtpTransport::new("primary", config)?.check().await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn check(&self) -> Result<(), TransportError> {
        match tokio::time::timeout(SEND_TIMEOUT, self.client.test_connection()).await {
            Ok(Ok(true)) => Ok(()),
            Ok(Ok(false)) => Err(TransportError::transient("the server did not answer")),
            Ok(Err(error)) => Err(convert(&error)),
            Err(_) => Err(TransportError::transient("check timed out")),
        }
    }

    /// `server` is what is connected to; `config.host` is what its certificate is checked for.
    fn build(name: String, config: SmtpConfig, server: String) -> Result<Self, SmtpConfigError> {
        let mailbox = |text: &str| {
            text.parse::<Mailbox>()
                .map_err(|_| SmtpConfigError::Address)
        };
        let from = mailbox(&config.from)?;
        let reply_to = config.reply_to.as_deref().map(mailbox).transpose()?;
        let tls = if config.security == SmtpSecurity::Plaintext {
            if !matches!(config.host.as_str(), "localhost" | "127.0.0.1" | "::1") {
                return Err(SmtpConfigError::PlaintextRemote);
            }
            Tls::None
        } else {
            let mut parameters = TlsParameters::builder(config.host.clone());
            if let Some(pem) = &config.extra_root_pem {
                let certificate = Certificate::from_pem(pem).map_err(|_| SmtpConfigError::Tls)?;
                parameters = parameters.add_root_certificate(certificate);
            }
            let parameters = parameters
                .build_rustls()
                .map_err(|_| SmtpConfigError::Tls)?;
            if config.security == SmtpSecurity::ImplicitTls {
                Tls::Wrapper(parameters)
            } else {
                Tls::Required(parameters)
            }
        };
        let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(server)
            .port(config.port)
            .tls(tls)
            .timeout(Some(SEND_TIMEOUT));
        if let Some(credentials) = config.credentials {
            builder = builder.credentials(Credentials::new(
                credentials.username,
                credentials.password.expose().clone(),
            ));
        }
        Ok(Self {
            name,
            from,
            reply_to,
            client: builder.build(),
        })
    }

    fn compose(&self, message: &Message) -> Result<lettre::Message, TransportError> {
        let unbuildable = |_| TransportError::rejected(true, "message could not be composed");
        let to =
            message.to().expose().parse().map_err(|_| {
                TransportError::rejected(true, "recipient address was not accepted")
            })?;
        let mut builder = lettre::Message::builder()
            .from(self.from.clone())
            .to(Mailbox::new(None, to))
            .subject(message.subject())
            .date_now()
            .message_id(Some(message.message_id().as_str().to_owned()))
            .raw_header(HeaderValue::new(
                HeaderName::new_from_ascii_str("Auto-Submitted"),
                "auto-generated".to_owned(),
            ));
        if let Some(reply_to) = &self.reply_to {
            builder = builder.reply_to(reply_to.clone());
        }
        let text = message.text().expose().clone();
        match message.html() {
            Some(html) => builder.multipart(MultiPart::alternative_plain_html(
                text,
                html.expose().clone(),
            )),
            None => builder.singlepart(SinglePart::plain(text)),
        }
        .map_err(unbuildable)
    }
}

/// The enhanced status code (RFC 3463) in a reply, as (class, subject, detail).
fn enhanced_status(text: &str) -> Option<(u16, u16, u16)> {
    text.split_whitespace().find_map(|word| {
        let mut parts = word.split('.').map(|part| part.parse::<u16>().ok());
        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some(Some(class @ (4 | 5))), Some(Some(subject)), Some(Some(detail)), None) => {
                Some((class, subject, detail))
            }
            _ => None,
        }
    })
}

/// Turns a 4xx or 5xx reply into the next step.
fn classify(code: u16, text: &str) -> TransportError {
    let detail = format!("{code} {text}");
    let enhanced = enhanced_status(text);
    if matches!(code, 530 | 534 | 535 | 538) || enhanced == Some((5, 7, 8)) {
        return TransportError::unavailable(Outage::Auth, &detail);
    }
    if code >= 500 {
        return TransportError::rejected(true, &detail);
    }
    // 4xx: the server's own trouble is transient, one mailbox's trouble is not the provider's.
    let server = matches!(code, 421 | 454) || matches!(enhanced, Some((4, 3 | 4 | 7, _)));
    let mailbox = matches!(code, 450 | 452) || matches!(enhanced, Some((4, 1 | 2, _)));
    if !server && mailbox {
        TransportError::rejected(false, &detail)
    } else {
        TransportError::transient(&detail)
    }
}

fn convert(error: &lettre::transport::smtp::Error) -> TransportError {
    let text = error
        .source()
        .map_or_else(|| error.to_string(), ToString::to_string);
    match error
        .status()
        .and_then(|code| code.to_string().parse().ok())
    {
        Some(code) => classify(code, &text),
        None if error.is_client() && text.contains("authentication mechanism") => {
            TransportError::unavailable(Outage::Auth, &text)
        }
        None => TransportError::transient(&error.to_string()),
    }
}

#[async_trait]
impl MailTransport for SmtpTransport {
    fn name(&self) -> &str {
        &self.name
    }

    async fn send(&self, message: &Message) -> Result<Accepted, TransportError> {
        let composed = self.compose(message)?;
        match tokio::time::timeout(SEND_TIMEOUT, self.client.send(composed)).await {
            Ok(Ok(_)) => Ok(Accepted {
                provider: self.name.clone(),
            }),
            Ok(Err(error)) => Err(convert(&error)),
            Err(_) => Err(TransportError::transient("send timed out")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{classify, enhanced_status};
    use crate::transport::{Outage, TransportError};

    fn kind(code: u16, text: &str) -> &'static str {
        match classify(code, text) {
            TransportError::Unavailable {
                cause: Outage::Auth,
                ..
            } => "auth",
            TransportError::Rejected {
                permanent: true, ..
            } => "refused",
            TransportError::Rejected {
                permanent: false, ..
            } => "refused for now",
            TransportError::Transient { .. } => "transient",
            _ => "other",
        }
    }

    #[test]
    fn replies_are_classified_by_what_to_do_next() {
        for (code, text, expected) in [
            (535, "5.7.8 authentication credentials invalid", "auth"),
            (530, "5.7.0 authentication required", "auth"),
            (550, "5.1.1 user unknown", "refused"),
            (550, "5.7.1 not allowed", "refused"),
            (421, "4.7.0 try later", "transient"),
            (454, "4.7.0 temporary authentication failure", "transient"),
            (451, "4.7.1 rate limited", "transient"),
            (450, "4.3.2 not accepting messages", "transient"),
            (452, "4.3.1 insufficient storage", "transient"),
            (450, "mailbox unavailable", "refused for now"),
            (451, "4.2.1 mailbox disabled", "refused for now"),
            (451, "local error", "transient"),
        ] {
            assert_eq!(kind(code, text), expected, "{code} {text}");
        }
    }

    #[test]
    fn an_enhanced_status_is_not_confused_with_an_address() {
        assert_eq!(enhanced_status("5.1.1 unknown"), Some((5, 1, 1)));
        assert_eq!(enhanced_status("host 10.0.0.1 refused"), None);
        // A first octet of 4 or 5 looks like a class; the fourth part rules it out.
        assert_eq!(enhanced_status("host 5.7.8.1 refused"), None);
    }
}
