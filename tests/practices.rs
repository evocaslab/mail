//! Practices the library builds in (HQ practices/transactional-email.md), asserted so a consumer
//! that upgrades gets them.

mod common;

use std::{
    io,
    sync::{Arc, Mutex, PoisonError},
};

use common::recipient;
use mail::{
    BreakerPolicy, Class, Detail, Failover, MailTransport, Message, MessageId, Outage, Recipient,
    ScriptedTransport, TransportError,
};
use proptest::prelude::*;
use tracing_subscriber::fmt::MakeWriter;

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Captured {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap_or_else(PoisonError::into_inner)).into_owned()
    }
}

impl io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Captured {
    type Writer = Captured;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

proptest! {
    /// The link token of a mail shows up neither in `Debug` nor in any log line, even when the
    /// server's error quotes the link back.
    #[test]
    fn a_token_in_the_body_never_reaches_debug_or_logs(token in "[A-Za-z0-9_-]{24,64}") {
        let link = format!("https://app.test/reset#token={token}");
        let query_link = format!("https://app.test/reset?token={token}");
        let message = Message::new(
            Class::Security,
            recipient("person@mail.test"),
            "Reset your password",
            format!("Open {link}"),
            MessageId::new("<1@app.test>").expect("valid id"),
        )
        .expect("valid message")
        .with_html(format!("<a href=\"{link}\">Open</a>"))
        .with_kind("password_reset")
        .with_outbox_id("7");

        let error = TransportError::unavailable(Outage::Down, &format!("554 blocked {link} {query_link}"));
        let primary = ScriptedTransport::new("primary");
        primary.push(Err(error.clone()));
        let fallback = ScriptedTransport::new("fallback");
        fallback.push(Err(TransportError::transient(&format!("451 {query_link}"))));
        let failover = Failover::new(primary, fallback, BreakerPolicy::RECOMMENDED, 5);

        let captured = Captured::default();
        let subscriber = tracing_subscriber::fmt().with_writer(captured.clone()).finish();
        let runtime = tokio::runtime::Builder::new_current_thread().build().expect("runtime");
        let result = tracing::subscriber::with_default(subscriber, || runtime.block_on(failover.send(&message)));

        let logs = captured.text();
        prop_assert!(logs.contains("password_reset") && logs.contains("fallback"), "{logs}");
        prop_assert!(!logs.contains(&token), "{logs}");
        prop_assert!(!logs.contains("person@"), "{logs}");
        prop_assert!(!logs.contains("Reset your password"), "{logs}");
        for shown in [format!("{message:?}"), format!("{message:#?}"), format!("{error:?} {error}"), format!("{result:?}")] {
            prop_assert!(!shown.contains(&token), "{shown}");
        }
    }
}

#[test]
fn stored_errors_are_cut_before_tokens_and_lose_addresses() {
    for (raw, expected) in [
        (
            "550 <jane.doe@mail.test> unknown",
            "550 …@mail.test> unknown",
        ),
        (
            "see https://app.test/a#secret now",
            "see https://app.test/a",
        ),
        ("bad TOKEN=abc123", "bad"),
        ("two\r\nlines", "two lines"),
    ] {
        assert_eq!(Detail::new(raw).as_str(), expected);
    }
    assert_eq!(Detail::new(&"x".repeat(500)).as_str().len(), 200);
}

#[test]
fn a_recipient_is_one_bare_address() {
    for bad in [
        "",
        "a",
        "@host",
        "a@",
        "a@b@c",
        "a b@host",
        "Name <a@host>",
        "a@host\r\nBcc: x@y",
        "a,b@host",
    ] {
        assert!(Recipient::new(bad).is_err(), "{bad:?}");
    }
    assert_eq!(format!("{:?}", recipient("jane@mail.test")), "…@mail.test");
}

#[test]
fn header_values_cannot_carry_a_line_break() {
    for bad in ["1@host", "<1>", "<a b@host>", "<1@host>\r\nBcc: x@y"] {
        assert!(MessageId::new(bad).is_err(), "{bad:?}");
    }
    let id = MessageId::new("<1@app.test>").expect("valid id");
    let subject = "Hello\r\nBcc: x@mail.test";
    assert!(Message::new(Class::Security, recipient("a@mail.test"), subject, "", id).is_err());
}
