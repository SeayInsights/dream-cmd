//! The owner's Codex configuration, as the backend reads it to switch the owner's MCP servers off (ADR 0020, decision 10). One test
//! in a file of its own: it names another Codex folder through the environment of the process, which no other test may see.

mod support;

use std::sync::{Arc, Mutex};

use dream_command_lib::supervisor::backend::{BackendFactory, BackendSink, StartSpec};
use dream_command_lib::supervisor::codex::{CodexFactory, CodexOptions, McpServers};
use support::{fake_codex, Dir};

fn start(dir: &Dir, options: CodexOptions) -> Result<(), String> {
    let spec = StartSpec { session_id: "c1".to_string(), backend: "codex".to_string(), cwd: dir.text(), resume: false, had_messages: false, agent_id: None, model: None };
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink: BackendSink = Arc::new(move |e| events.lock().unwrap().push(e));
    CodexFactory::new(options).start(&spec, sink).map(|backend| backend.stop())
}

#[test]
fn a_configuration_that_cannot_be_read_stops_a_start_that_would_switch_its_servers_off_and_not_one_that_inherits() {
    let home = Dir::new();
    std::env::set_var("CODEX_HOME", home.path());
    let work = Dir::new();
    let off = || CodexOptions { program: fake_codex(), ..CodexOptions::default() };
    let inherit = || CodexOptions { program: fake_codex(), mcp_servers: McpServers::Inherit, ..CodexOptions::default() };

    // no configuration file: no server to switch off
    start(&work, off()).expect("a folder with no configuration names no server");

    // a file that is not TOML
    std::fs::write(home.path().join("config.toml"), "[mcp_servers.github\ncommand = ").unwrap();
    let err = start(&work, off()).expect_err("a configuration that is not TOML cannot be read for its servers");
    assert!(err.contains("not valid TOML") && err.contains("cannot be switched off"), "{err}");
    start(&work, inherit()).expect("a session that inherits the servers does not read the file");

    // a server whose name cannot be switched off by name
    std::fs::write(home.path().join("config.toml"), "[mcp_servers.\"bad name; rm\"]\ncommand = \"x\"\n").unwrap();
    let err = start(&work, off()).expect_err("a name that is not plain is refused");
    assert!(err.contains("bad name; rm"), "{err}");

    // a configuration that is there and cannot be read (a folder where the file should be)
    std::fs::remove_file(home.path().join("config.toml")).unwrap();
    std::fs::create_dir(home.path().join("config.toml")).unwrap();
    let err = start(&work, off()).expect_err("a configuration that cannot be read is not taken for an empty one");
    assert!(err.contains("could not be read"), "{err}");
    start(&work, inherit()).expect("and the session that inherits does not read it");
}
