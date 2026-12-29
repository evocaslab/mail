//! Shared helpers of the integration tests.
#![allow(dead_code, reason = "each test binary uses its own part")]

use mail::{Class, Message, MessageId, Recipient};

pub fn recipient(address: &str) -> Recipient {
    Recipient::new(address).expect("valid test address")
}

pub fn message(class: Class) -> Message {
    Message::new(
        class,
        recipient("person@mail.test"),
        "Subject",
        "Body",
        MessageId::new("<1@app.test>").expect("valid test id"),
    )
    .expect("valid test message")
}
