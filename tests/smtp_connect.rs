//! `SmtpTransport::connect_to` and `SmtpTransport::check`, against a TLS server on the local host whose certificate
//! names a host that does not resolve.
#![cfg(feature = "smtp")]

use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
};

use mail::{
    Outage, Sensitive, SmtpConfig, SmtpConfigError, SmtpCredentials, SmtpSecurity, SmtpTransport,
    TransportError,
};
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::mpsc,
};
use tokio_rustls::{
    TlsAcceptor,
    rustls::{ServerConfig, crypto::ring, pki_types::PrivateKeyDer},
};

const NAME: &str = "smtp.example.test";
const LOCAL: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// An acceptor with a certificate for [`NAME`] and the authority that signed it, as PEM.
fn certificate() -> (TlsAcceptor, Vec<u8>) {
    let authority_key = KeyPair::generate().expect("key");
    let mut authority = CertificateParams::new(Vec::new()).expect("authority");
    authority.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let root = authority.self_signed(&authority_key).expect("signed");
    let issuer = Issuer::new(authority, authority_key);
    let key = KeyPair::generate().expect("key");
    let leaf = CertificateParams::new(vec![NAME.to_owned()])
        .expect("leaf")
        .signed_by(&key, &issuer)
        .expect("signed");
    #[expect(
        deprecated,
        reason = "ring is the one provider the library builds; a loopback test server needs no post-quantum key exchange"
    )]
    let provider = ring::default_provider();
    let config = ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_no_client_auth()
        .with_single_cert(
            vec![leaf.der().clone()],
            PrivateKeyDer::try_from(key.serialize_der()).expect("key"),
        )
        .expect("config");
    (TlsAcceptor::from(Arc::new(config)), root.pem().into_bytes())
}

/// Answers commands until the client leaves or asks for `STARTTLS`, reporting the first word of
/// each. `true`: TLS is to start now.
async fn converse<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut BufReader<S>,
    greet: bool,
    auth_reply: &str,
    seen: &mpsc::UnboundedSender<String>,
) -> bool {
    if greet && stream.write_all(b"220 test\r\n").await.is_err() {
        return false;
    }
    let mut line = String::new();
    loop {
        line.clear();
        if stream.flush().await.is_err() || !matches!(stream.read_line(&mut line).await, Ok(1..)) {
            return false;
        }
        let command = line
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned();
        let reply = match command.as_str() {
            "EHLO" => "250-test\r\n250-STARTTLS\r\n250 AUTH PLAIN LOGIN",
            "AUTH" => auth_reply,
            "STARTTLS" => "220 go on",
            "QUIT" => "221 bye",
            _ => "250 ok",
        };
        let start_tls = command == "STARTTLS";
        seen.send(command).expect("report");
        if stream
            .write_all(format!("{reply}\r\n").as_bytes())
            .await
            .is_err()
        {
            return false;
        }
        if start_tls {
            return stream.flush().await.is_ok();
        }
    }
}

async fn serve(
    stream: TcpStream,
    acceptor: TlsAcceptor,
    security: SmtpSecurity,
    auth_reply: &'static str,
    seen: mpsc::UnboundedSender<String>,
) {
    let mut stream = stream;
    if security == SmtpSecurity::StartTls {
        let mut plain = BufReader::new(stream);
        if !converse(&mut plain, true, auth_reply, &seen).await {
            return;
        }
        stream = plain.into_inner();
    }
    // A client that refuses the certificate ends the handshake.
    let Ok(protected) = acceptor.accept(stream).await else {
        return;
    };
    let greet = security == SmtpSecurity::ImplicitTls;
    converse(&mut BufReader::new(protected), greet, auth_reply, &seen).await;
}

/// A server for one connection: its settings for the client and the commands it was sent.
async fn server(
    security: SmtpSecurity,
    auth_reply: &'static str,
) -> (SmtpConfig, mpsc::UnboundedReceiver<String>) {
    let (acceptor, root) = certificate();
    let listener = TcpListener::bind((LOCAL, 0)).await.expect("bind");
    let port = listener.local_addr().expect("address").port();
    let (seen, receiver) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        serve(stream, acceptor, security, auth_reply, seen).await;
    });
    let config = SmtpConfig {
        host: NAME.to_owned(),
        port,
        security,
        credentials: Some(SmtpCredentials {
            username: "app".to_owned(),
            password: Sensitive::new("secret".to_owned()),
        }),
        from: "App <noreply@app.test>".to_owned(),
        reply_to: None,
        extra_root_pem: Some(root),
    };
    (config, receiver)
}

fn received(commands: &mut mpsc::UnboundedReceiver<String>) -> Vec<String> {
    std::iter::from_fn(|| commands.try_recv().ok()).collect()
}

#[tokio::test]
async fn a_login_is_checked_at_the_given_address_and_no_mail_is_sent() {
    for security in [SmtpSecurity::ImplicitTls, SmtpSecurity::StartTls] {
        let (config, mut commands) = server(security, "235 ok").await;
        let transport = SmtpTransport::connect_to("sink", config, LOCAL).expect("config");
        transport.check().await.expect("logged in");
        let commands = received(&mut commands);
        assert!(commands.contains(&"AUTH".to_owned()), "{commands:?}");
        for mail in ["MAIL", "RCPT", "DATA"] {
            assert!(!commands.contains(&mail.to_owned()), "{commands:?}");
        }
    }
}

#[tokio::test]
async fn the_certificate_is_checked_for_the_host_name_not_the_address() {
    for security in [SmtpSecurity::ImplicitTls, SmtpSecurity::StartTls] {
        let (mut config, mut commands) = server(security, "235 ok").await;
        "other.example.test".clone_into(&mut config.host);
        let transport = SmtpTransport::connect_to("sink", config, LOCAL).expect("config");
        let error = transport.check().await.expect_err("another name");
        assert!(
            matches!(error, TransportError::Transient { .. }),
            "{error:?}"
        );
        let commands = received(&mut commands);
        assert!(!commands.contains(&"AUTH".to_owned()), "{commands:?}");
    }
}

#[tokio::test]
async fn a_refused_login_is_found_by_the_check() {
    let reply = "535 5.7.8 authentication credentials invalid";
    let (config, _commands) = server(SmtpSecurity::ImplicitTls, reply).await;
    let transport = SmtpTransport::connect_to("sink", config, LOCAL).expect("config");
    let error = transport.check().await.expect_err("refused");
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
async fn plaintext_needs_a_local_address_as_well_as_a_local_name() {
    let (mut config, _commands) = server(SmtpSecurity::ImplicitTls, "235 ok").await;
    "localhost".clone_into(&mut config.host);
    config.security = SmtpSecurity::Plaintext;
    let remote = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
    assert_eq!(
        SmtpTransport::connect_to("sink", config, remote).map(drop),
        Err(SmtpConfigError::PlaintextRemote)
    );
}
