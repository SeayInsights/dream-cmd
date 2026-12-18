//! The Claude backend (ADR 0009, ADR 0018): a long-lived `claude -p` process speaking `stream-json`, behind the
//! supervisor's `SessionBackend`.
//!
//! `stream` reads what the CLI prints, `launch` is what a start is made of, `batch` is the rule for streamed text; the
//! rest is added task by task.

pub mod backend;
pub mod batch;
pub mod launch;
pub mod stream;

pub use backend::{ClaudeBackend, ClaudeFactory, InstructionsOf, BACKEND_NAME};
pub use launch::{is_trusted, setting_sources, Approvals, ClaudeOptions, Settings};
