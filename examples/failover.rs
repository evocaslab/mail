//! Security mail through the fallback while the primary refuses our credential:
//! `cargo run --example failover`.

use std::sync::Arc;

use mail::{
    BreakerPolicy, Class, Failover, MailTransport, MemoryTransport, Message, MessageId, Outage,
    Recipient, ScriptedTransport, TransportError,
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let primary = ScriptedTransport::new("primary");
    primary.push(Err(TransportError::unavailable(Outage::Auth, "535 5.7.8")));
    let fallback = Arc::new(MemoryTransport::new());
    let failover = Failover::new(primary, fallback.clone(), BreakerPolicy::RECOMMENDED, 20);

    let message = Message::new(
        Class::Security,
        Recipient::new("person@mail.test")?,
        "Sign in",
        "Open https://app.test/sign-in#token=example",
        MessageId::new("<1@app.test>")?,
    )?;
    let accepted = failover.send(&message).await?;
    println!("{message:?} went through {}", accepted.provider);
    Ok(())
}
