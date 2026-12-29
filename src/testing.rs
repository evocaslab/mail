//! Transports for tests: nothing leaves the process.

use std::{
    collections::VecDeque,
    sync::{Mutex, PoisonError},
};

use async_trait::async_trait;

use crate::{
    message::Message,
    transport::{Accepted, MailTransport, TransportError},
};

/// Accepts every mail and remembers it.
#[derive(Debug, Default)]
pub struct MemoryTransport {
    sent: Mutex<Vec<Message>>,
}

impl MemoryTransport {
    /// An empty one.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Everything sent so far, oldest first.
    pub fn sent(&self) -> Vec<Message> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl MailTransport for MemoryTransport {
    fn name(&self) -> &'static str {
        "memory"
    }

    async fn send(&self, message: &Message) -> Result<Accepted, TransportError> {
        self.sent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(message.clone());
        Ok(Accepted {
            provider: self.name().to_owned(),
        })
    }
}

/// Answers with the scripted outcomes in order, then accepts. Records every call.
///
/// Wrap it in an `Arc` to look at it after handing it to another transport.
#[derive(Debug)]
pub struct ScriptedTransport {
    name: &'static str,
    script: Mutex<VecDeque<Result<(), TransportError>>>,
    calls: Mutex<Vec<Message>>,
}

impl ScriptedTransport {
    /// A transport that accepts until told otherwise.
    #[must_use]
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            script: Mutex::default(),
            calls: Mutex::default(),
        }
    }

    /// Adds the outcome of a later call.
    pub fn push(&self, outcome: Result<(), TransportError>) {
        self.script
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(outcome);
    }

    /// Every message it was asked to send, whatever the outcome.
    pub fn calls(&self) -> Vec<Message> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl MailTransport for ScriptedTransport {
    fn name(&self) -> &str {
        self.name
    }

    async fn send(&self, message: &Message) -> Result<Accepted, TransportError> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(message.clone());
        let next = self
            .script
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        next.unwrap_or(Ok(())).map(|()| Accepted {
            provider: self.name.to_owned(),
        })
    }
}
