//! The Codex backend (ADR 0009, ADR 0020): a long-lived `codex app-server` process speaking JSON-RPC over stdio, behind the
//! supervisor's `SessionBackend`.
//!
//! `protocol` sorts what the server prints and makes what this host writes, `launch` is what a start is made of (the program,
//! the environment, the model, the record of a session's thread), and `backend` is the process and its threads.

pub mod backend;
pub mod launch;
pub mod protocol;

pub use backend::{default_model, CodexBackend, CodexFactory, BACKEND_NAME};
pub use launch::{Approvals, CodexOptions, McpServers, Sandbox};
