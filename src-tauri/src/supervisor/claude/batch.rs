//! Batching the text a reply streams, so the session log is appended to a few times a second and not once per token.
//!
//! The log's append costs about 1.5 ms (ADR 0017, measured), and Claude prints a delta for every few tokens. The rule:
//! the first words after a quiet moment go out at once, so the reply starts to show as soon as it starts; words that
//! follow inside the window are held and go out together when it ends, or when they are large. Nothing is dropped and
//! nothing is reordered: whatever else is to be said (a turn's end, a failure, a request) takes what is held first.
//!
//! The batcher never reads a clock. The loop that owns it passes the time in and sleeps until `deadline`.

use std::time::{Duration, Instant};

/// At most one batch is sent per window, except the first after a quiet moment and a full one.
pub const WINDOW: Duration = Duration::from_millis(50);

/// A batch this large goes out without waiting for the window.
pub const MAX_BATCH_BYTES: usize = 16 * 1024;

#[derive(Debug, Default)]
pub struct TextBatcher {
    pending: String,
    last_flush: Option<Instant>,
}

impl TextBatcher {
    pub fn new() -> TextBatcher {
        TextBatcher::default()
    }

    /// Adds words. Returns what is to be sent now, if anything.
    pub fn push(&mut self, text: &str, now: Instant) -> Option<String> {
        if text.is_empty() {
            return None;
        }
        self.pending.push_str(text);
        if self.pending.len() >= MAX_BATCH_BYTES || self.window_open(now) {
            self.flush(now)
        } else {
            None
        }
    }

    /// When the words held must go out, if any are held.
    pub fn deadline(&self) -> Option<Instant> {
        if self.pending.is_empty() {
            return None;
        }
        self.last_flush.map(|at| at + WINDOW)
    }

    /// What is to be sent now because its window has ended.
    pub fn due(&mut self, now: Instant) -> Option<String> {
        if !self.pending.is_empty() && self.window_open(now) {
            self.flush(now)
        } else {
            None
        }
    }

    /// Everything that is held, whatever the window says.
    pub fn take(&mut self, now: Instant) -> Option<String> {
        self.flush(now)
    }

    fn window_open(&self, now: Instant) -> bool {
        match self.last_flush {
            None => true,
            Some(at) => now >= at + WINDOW,
        }
    }

    fn flush(&mut self, now: Instant) -> Option<String> {
        if self.pending.is_empty() {
            return None;
        }
        self.last_flush = Some(now);
        Some(std::mem::take(&mut self.pending))
    }
}
