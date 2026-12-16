//! One factory that starts each session on the factory its backend names (ADR 0021): an agent's provider is its backend, so the
//! app can hold the Claude and the Codex factory side by side and the supervisor, which has one, still starts an agent on the
//! right one. A backend nobody registered is refused with the names that are, not started on another one.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::backend::{BackendFactory, BackendSink, GateLimit, SessionBackend, StartSpec};

#[derive(Default)]
pub struct RouterFactory {
    factories: BTreeMap<String, Arc<dyn BackendFactory>>,
}

impl RouterFactory {
    pub fn new() -> RouterFactory {
        RouterFactory::default()
    }

    /// Registers `factory` for sessions whose backend is `backend`. A name registered twice is the later factory.
    pub fn with(mut self, backend: &str, factory: Arc<dyn BackendFactory>) -> RouterFactory {
        self.factories.insert(backend.to_string(), factory);
        self
    }

    /// The backends that can be started, by name.
    pub fn backends(&self) -> Vec<String> {
        self.factories.keys().cloned().collect()
    }
}

impl BackendFactory for RouterFactory {
    fn start(&self, spec: &StartSpec, sink: BackendSink) -> Result<Arc<dyn SessionBackend>, String> {
        match self.factories.get(&spec.backend) {
            Some(factory) => factory.start(spec, sink),
            None => {
                let have = if self.factories.is_empty() { "none".to_string() } else { self.backends().join(", ") };
                Err(format!("no backend called {:?} can be started here (the backends that can: {have})", spec.backend))
            }
        }
    }

    /// What none of the registered factories can hold, each said once: a Deny is not shown as kept where any backend would not keep it.
    fn gate_limits(&self) -> Vec<GateLimit> {
        let mut limits: Vec<GateLimit> = Vec::new();
        for factory in self.factories.values() {
            for limit in factory.gate_limits() {
                if !limits.contains(&limit) {
                    limits.push(limit);
                }
            }
        }
        if limits.is_empty() {
            return vec![GateLimit { what: "anything", why: "no backend is registered, so nothing is known about what the approval gate can hold" }];
        }
        limits
    }
}
