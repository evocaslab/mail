//! `SmtpTransport` against a scripted server on the local host.
#![cfg(feature = "smtp")]

mod common;

use std::time::Duration;

use common::{message, recipient};
use mail::{
    Class, MailTransport, Message, MessageId, Outage, SEND_TIMEOUT, Sensitive, SmtpConfig,
    SmtpConfigError, SmtpCredentials, SmtpSecurity, SmtpTransport, TransportError,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

fn config(port: u16) -> SmtpConfig {
    SmtpConfig {
        host: "127.0.0.1".to_owned(),
        port,
        security: SmtpSecurity::Plaintext,
        credentials: None,
        from: "App <noreply@app.test>".to_owned(),
        reply_to: Some("replies@app.test".to_owned()),
        extra_root_pem: None,
    }
}

/// Serves one connection, answering each command by its first word. Returns the port and, after
/// `QUIT` or the message, what the client sent.
async fn server(
    auth_reply: &'static str,
    rcpt_reply: &'static str,
) -> (u16, tokio::sync::mpsc::Receiver<String>) {
    server_offering("250-test\r\n250 AUTH PLAIN LOGIN", auth_reply, rcpt_reply).await
}

/// [`server`] with its own answer to `EHLO`.
async fn server_offering(
    ehlo_reply: &'static str,
    auth_reply: &'static str,
    rcpt_reply: &'static str,
) -> (u16, tokio::sync::mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    let (seen, receiver) = tokio::sync::mpsc::channel(1);
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let mut data = None::<String>;
        write.write_all(b"220 test\r\n").await.expect("greet");
        while let Some(line) = lines.next_line().await.expect("read") {
            if let Some(body) = data.as_mut() {
                if line == "." {
                    write.write_all(b"250 queued\r\n").await.expect("reply");
                    seen.send(data.take().expect("body")).await.expect("report");
                } else {
                    body.push_str(&line);
                    body.push('\n');
                }
                continue;
            }
            let reply = match line.split_whitespace().next().unwrap_or_default() {
                "EHLO" => ehlo_reply,
                "AUTH" => auth_reply,
                "RCPT" => rcpt_reply,
                "DATA" => {
                    data = Some(String::new());
                    "354 go on"
                }
                "QUIT" => "221 bye",
                _ => "250 ok",
            };
            if write
                .write_all(format!("{reply}\r\n").as_bytes())
                .await
                .is_err()
            {
                break;
            }
        }
    });
    (port, receiver)
}

#[tokio::test]
async fn a_message_is_submitted_with_its_headers() {
    let (port, mut seen) = server("235 ok", "250 ok").await;
    let transport = SmtpTransport::new("sink", config(port)).expect("config");
    let mail = message(Class::Security).with_html("<p>Body</p>");
    let accepted = transport.send(&mail).await.expect("accepted");
    assert_eq!(accepted.provider, "sink");
    let data = seen.recv().await.expect("data");
    for expected in [
        "Message-ID: <1@app.test>",
        "Auto-Submitted: auto-generated",
        "From: App <noreply@app.test>",
        "Reply-To: replies@app.test",
        "Subject: Subject",
        "Date: ",
        "multipart/alternative",
    ] {
        assert!(data.contains(expected), "{expected} not in {data}");
    }
    // `None < Some(_)`, so a missing plain part must be ruled out before the order is compared.
    let parts = data.find("text/plain").zip(data.find("text/html"));
    assert!(parts.is_some_and(|(plain, html)| plain < html), "{data}");
}

#[tokio::test]
async fn a_refused_login_is_an_outage() {
    let (port, _seen) = server("535 5.7.8 authentication credentials invalid", "250 ok").await;
    let mut settings = config(port);
    settings.credentials = Some(SmtpCredentials {
        username: "app".to_owned(),
        password: Sensitive::new("wrong".to_owned()),
    });
    let transport = SmtpTransport::new("sink", settings).expect("config");
    let error = transport
        .send(&message(Class::Security))
        .await
        .expect_err("refused");
    assert!(
        matches!(
            error,
            TransportError::Unavailable {
                cause: Outage::Auth,
                ..
            }
        ),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_server_offering_no_login_mechanism_is_an_outage() {
    let (port, _seen) = server_offering("250-test\r\n250 8BITMIME", "235 ok", "250 ok").await;
    let mut settings = config(port);
    settings.credentials = Some(SmtpCredentials {
        username: "app".to_owned(),
        password: Sensitive::new("secret".to_owned()),
    });
    let transport = SmtpTransport::new("sink", settings).expect("config");
    let error = transport
        .send(&message(Class::Security))
        .await
        .expect_err("refused");
    assert!(
        matches!(
            error,
            TransportError::Unavailable {
                cause: Outage::Auth,
                ..
            }
        ),
        "{error:?}"
    );
}

// On a runtime: a transport built by mistake must fail the assertion, not abort on drop.
#[tokio::test]
async fn an_extra_root_that_is_not_pem_is_refused() {
    let mut settings = config(465);
    settings.host = "smtp.example.org".to_owned();
    settings.security = SmtpSecurity::ImplicitTls;
    settings.extra_root_pem = Some(b"not a certificate".to_vec());
    assert_eq!(
        SmtpTransport::new("sink", settings).map(drop),
        Err(SmtpConfigError::Tls)
    );
}

#[tokio::test]
async fn an_unparseable_from_or_reply_to_is_refused() {
    let mut from = config(25);
    from.from = "not an address".to_owned();
    let mut reply_to = config(25);
    reply_to.reply_to = Some("not an address".to_owned());
    for settings in [from, reply_to] {
        assert_eq!(
            SmtpTransport::new("sink", settings).map(drop),
            Err(SmtpConfigError::Address)
        );
    }
}

#[tokio::test]
async fn an_unknown_recipient_is_a_permanent_refusal() {
    let (port, _seen) = server("235 ok", "550 5.1.1 <person@mail.test> unknown").await;
    let transport = SmtpTransport::new("sink", config(port)).expect("config");
    let error = transport
        .send(&message(Class::Security))
        .await
        .expect_err("refused");
    assert!(
        matches!(
            error,
            TransportError::Rejected {
                permanent: true,
                ..
            }
        ),
        "{error:?}"
    );
    assert!(!error.to_string().contains("person@"), "{error}");
}

#[tokio::test]
async fn a_closed_port_is_a_transient_failure() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    drop(listener);
    let transport = SmtpTransport::new("sink", config(port)).expect("config");
    let error = transport
        .send(&message(Class::Security))
        .await
        .expect_err("refused");
    assert!(
        matches!(
            error,
            TransportError::Transient {
                retry_after: None,
                ..
            }
        ),
        "{error:?}"
    );
}

#[tokio::test]
async fn an_address_lettre_rejects_is_a_permanent_refusal() {
    let transport = SmtpTransport::new("sink", config(25)).expect("config");
    let mail = Message::new(
        Class::Security,
        recipient("person@bad..mail.test"),
        "Subject",
        "Body",
        MessageId::new("<1@app.test>").expect("valid test id"),
    )
    .expect("valid test message");
    let error = transport.send(&mail).await.expect_err("rejected");
    assert!(
        matches!(
            error,
            TransportError::Rejected {
                permanent: true,
                ..
            }
        ),
        "{error:?}"
    );
    let text = error.to_string();
    assert!(!text.contains("person@"), "{text}");
    assert!(!text.contains("bad..mail.test"), "{text}");
}

#[tokio::test(start_paused = true)]
async fn a_silent_server_times_out_after_20_seconds() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    let held = tokio::spawn(async move {
        let connection = listener.accept().await;
        std::future::pending::<()>().await;
        drop(connection);
    });
    let transport = SmtpTransport::new("sink", config(port)).expect("config");
    let started = tokio::time::Instant::now();
    let error = transport
        .send(&message(Class::Security))
        .await
        .expect_err("timed out");
    assert!(
        matches!(error, TransportError::Transient { .. }),
        "{error:?}"
    );
    assert_eq!(SEND_TIMEOUT, Duration::from_secs(20));
    let waited = started.elapsed();
    assert!(
        (SEND_TIMEOUT..=SEND_TIMEOUT + Duration::from_secs(1)).contains(&waited),
        "{waited:?}"
    );
    held.abort();
}

#[test]
fn plaintext_to_a_remote_host_is_refused() {
    let mut settings = config(25);
    settings.host = "smtp.example.org".to_owned();
    assert_eq!(
        SmtpTransport::new("sink", settings).map(drop),
        Err(SmtpConfigError::PlaintextRemote)
    );
}

#[tokio::test]
async fn tls_modes_build_without_a_connection() {
    for security in [SmtpSecurity::ImplicitTls, SmtpSecurity::StartTls] {
        let mut settings = config(465);
        settings.host = "smtp.example.org".to_owned();
        settings.security = security;
        SmtpTransport::new("sink", settings).expect("builds");
    }
}
