//! A stand-in for the app, for `tests/claude_app_death.rs`: it starts one Claude backend (the program and the folder are
//! its two arguments), has it start a grandchild, prints the two process ids, and then waits to be killed.

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use dream_command_lib::supervisor::backend::{BackendEvent, BackendFactory, StartSpec};
use dream_command_lib::supervisor::claude::{ClaudeFactory, ClaudeOptions};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let factory = ClaudeFactory::new(ClaudeOptions { program: args[0].clone().into(), ..ClaudeOptions::default() });
    let sink = Arc::new(|event: BackendEvent| {
        if let BackendEvent::Text(text) = event {
            let out = std::io::stdout();
            let mut out = out.lock();
            let _ = writeln!(out, "{text}");
            let _ = out.flush();
        }
    });
    let spec = StartSpec { session_id: "app-death".to_string(), backend: "claude".to_string(), cwd: args[1].clone(), resume: false, had_messages: false, agent_id: None, model: None };
    let backend = factory.start(&spec, sink).expect("the backend starts");
    backend.send("spawn-child").expect("the message is taken");
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}
