//! The loopback test transport (ADR 0005): the supervisor reached only through JSON text, in and out.
//!
//! A test that holds a `Loopback` cannot touch a Rust-internal type of the supervisor: requests go in as text, replies
//! and events come back as text. If the message contract were to leak something that does not survive that, the test
//! would not compile or would not pass. The same shape fits a pipe or a socket later.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::Duration;

use super::engine::Supervisor;
use super::protocol::Event;

pub struct Loopback {
    supervisor: Supervisor,
    events: Mutex<Receiver<Event>>,
}

impl Loopback {
    /// Connects to a supervisor and starts receiving its events from this moment.
    pub fn new(supervisor: &Supervisor) -> Loopback {
        Loopback { supervisor: supervisor.clone(), events: Mutex::new(supervisor.subscribe()) }
    }

    /// One request as text, one response as text.
    pub fn request(&self, text: &str) -> String {
        self.supervisor.handle_json(text)
    }

    /// The next event as text, waiting up to `timeout` for one.
    pub fn next_event(&self, timeout: Duration) -> Option<String> {
        let rx = self.events.lock().unwrap_or_else(|e| e.into_inner());
        match rx.recv_timeout(timeout) {
            Ok(event) => Some(serde_json::to_string(&event).expect("an event is always JSON")),
            Err(RecvTimeoutError::Timeout) | Err(RecvTimeoutError::Disconnected) => None,
        }
    }

    /// Every event that has arrived and not yet been taken, as text, oldest first.
    pub fn drain_events(&self) -> Vec<String> {
        let rx = self.events.lock().unwrap_or_else(|e| e.into_inner());
        let mut out = Vec::new();
        while let Ok(event) = rx.try_recv() {
            out.push(serde_json::to_string(&event).expect("an event is always JSON"));
        }
        out
    }
}
