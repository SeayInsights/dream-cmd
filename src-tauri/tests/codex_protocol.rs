//! What the Codex backend reads and writes before any process is involved (ADR 0020): how a line the server printed is
//! sorted, the lines this host makes, the answers to approvals, how a turn's end is read, which environment a process is
//! given, which MCP servers are switched off, which model is named, and the record of a session's thread.

mod support;

use std::ffi::OsString;

use dream_command_lib::supervisor::codex::launch::{arguments, codex_home, environment, mcp_server_names, CodexOptions, McpServers, ThreadRecord};
use dream_command_lib::supervisor::codex::protocol::{self, approval_answer, asked, classify, decline, turn_end, Asked, Message};
use dream_command_lib::supervisor::codex::{default_model, Approvals, Sandbox};
use serde_json::{json, Value};
use support::Dir;

#[test]
fn a_line_is_sorted_by_its_method_and_its_id() {
    assert_eq!(classify(r#"{"jsonrpc":"2.0","id":3,"result":{"a":1}}"#), Message::Response { id: json!(3), result: json!({"a": 1}) });
    assert_eq!(classify(r#"{"id":"x","result":null}"#), Message::Response { id: json!("x"), result: Value::Null }, "a result of null is still an answer");
    assert_eq!(classify(r#"{"id":4,"error":{"code":-32600,"message":"no such thread"}}"#), Message::Error { id: json!(4), code: -32600, message: "no such thread".into() });
    assert_eq!(classify(r#"{"method":"turn/started","params":{"threadId":"t"}}"#), Message::Notification { method: "turn/started".into(), params: json!({"threadId": "t"}) });
    assert_eq!(classify(r#"{"method":"item/fileChange/requestApproval","id":7,"params":{}}"#), Message::Request { id: json!(7), method: "item/fileChange/requestApproval".into(), params: json!({}) });
    assert_eq!(classify(r#"{"method":"x","id":"abc"}"#), Message::Request { id: json!("abc"), method: "x".into(), params: Value::Null }, "an id may be text");
}

#[test]
fn a_line_that_is_not_a_message_is_unreadable_and_never_text() {
    for line in ["", "hello", "[1,2]", "42", r#"{"id":1}"#, r#"{"foo":"bar"}"#, r#"{"method":"m","id":1.5}"#, r#"{"method":"m","id":true}"#, r#"{"id":null,"result":{}}"#] {
        assert!(matches!(classify(line), Message::Unreadable { .. }), "{line:?} was taken for a message: {:?}", classify(line));
    }
}

#[test]
fn the_lines_this_host_writes_are_json_rpc_and_name_what_they_ask() {
    let init: Value = serde_json::from_str(&protocol::initialize(1)).unwrap();
    assert_eq!((init["jsonrpc"].as_str(), init["id"].as_u64(), init["method"].as_str()), (Some("2.0"), Some(1), Some("initialize")));
    assert_eq!(init["params"]["clientInfo"]["name"], "dream-command");
    let turn: Value = serde_json::from_str(&protocol::user_turn(5, "thr", "do the thing")).unwrap();
    assert_eq!(turn["method"], "turn/start");
    assert_eq!(turn["params"]["threadId"], "thr");
    assert_eq!(turn["params"]["input"], json!([{"type": "text", "text": "do the thing", "text_elements": []}]));
    let stop: Value = serde_json::from_str(&protocol::interrupt_turn(6, "thr", "turn-9")).unwrap();
    assert_eq!((stop["method"].as_str(), stop["params"]["threadId"].as_str(), stop["params"]["turnId"].as_str()), (Some("turn/interrupt"), Some("thr"), Some("turn-9")));
    let note: Value = serde_json::from_str(&protocol::notification("initialized")).unwrap();
    assert!(note.get("id").is_none(), "a notification has no id: {note}");
    let said: Value = serde_json::from_str(&protocol::result(&json!("srv-1"), json!({"decision": "accept"}))).unwrap();
    assert_eq!((said["id"].as_str(), said["result"]["decision"].as_str()), (Some("srv-1"), Some("accept")), "an answer carries the server's own id, text or number");
    let refused: Value = serde_json::from_str(&protocol::error(&json!(9), protocol::METHOD_NOT_FOUND, "no")).unwrap();
    assert_eq!((refused["id"].as_u64(), refused["error"]["code"].as_i64()), (Some(9), Some(-32601)));
}

#[test]
fn commands_and_file_changes_are_the_gate_s_bash_and_edit_and_the_rest_is_not_handled() {
    assert_eq!(asked("item/commandExecution/requestApproval", &json!({})), Asked::Command);
    assert_eq!(asked("item/commandExecution/requestApproval", &json!({"kind": "writeStdin"})), Asked::Command);
    assert_eq!(asked("item/fileChange/requestApproval", &json!({})), Asked::FileChange);
    assert_eq!((Asked::Command.tool(), Asked::FileChange.tool()), (Some("Bash"), Some("Edit")));
    for method in ["item/permissions/requestApproval", "item/tool/requestUserInput", "mcpServer/elicitation/request", "item/tool/call", "applyPatchApproval", "execCommandApproval", "something/new"] {
        let a = asked(method, &json!({}));
        assert!(matches!(a, Asked::Unhandled { .. }), "{method} was taken as {a:?}");
        assert_eq!(a.tool(), None, "{method} must not reach the gate as a tool");
    }
}

#[test]
fn a_request_that_is_not_handled_is_declined_in_its_own_shape_or_refused_as_unknown() {
    assert_eq!(decline("item/permissions/requestApproval"), Some(json!({"permissions": {}})), "no permission is granted");
    assert_eq!(decline("item/tool/requestUserInput"), Some(json!({"answers": {}})));
    assert_eq!(decline("mcpServer/elicitation/request"), Some(json!({"action": "decline"})));
    assert_eq!(decline("item/tool/call"), Some(json!({"contentItems": [], "success": false})));
    assert_eq!(decline("applyPatchApproval"), Some(json!({"decision": "denied"})));
    assert_eq!(decline("execCommandApproval"), Some(json!({"decision": "denied"})));
    for method in ["account/chatgptAuthTokens/refresh", "attestation/generate", "something/new"] {
        assert_eq!(decline(method), None, "{method} has no answer that means no: it is refused as a method this host does not have (and no token is given)");
    }
}

#[test]
fn an_owner_s_no_is_a_decline_that_lets_the_turn_go_on_and_a_yes_is_an_accept() {
    assert_eq!(approval_answer(true), json!({"decision": "accept"}));
    assert_eq!(approval_answer(false), json!({"decision": "decline"}), "`cancel` would also end the turn, which the owner did not ask for; and never `acceptForSession`");
}

#[test]
fn a_turn_ends_well_only_when_the_server_says_completed_and_a_failed_one_carries_its_words() {
    assert_eq!(turn_end(&json!({"turn": {"id": "t", "status": "completed"}})), (true, None));
    assert_eq!(turn_end(&json!({"turn": {"id": "t", "status": "interrupted"}})).0, false);
    assert_eq!(turn_end(&json!({"turn": {"id": "t", "status": "failed", "error": {"message": "model_not_found: not supported with a ChatGPT account"}}})), (false, Some("model_not_found: not supported with a ChatGPT account".to_string())));
    assert_eq!(turn_end(&json!({"turn": {"status": "failed"}})), (false, Some("the server gave no reason".to_string())));
    let (ok, why) = turn_end(&json!({"turn": {"status": "inProgress"}}));
    assert!(!ok && why.unwrap().contains("inProgress"), "a status this host does not know is not a success");
    assert!(!turn_end(&json!({})).0, "a turn/completed with no turn is not a success");
}

fn vars(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    pairs.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect()
}

#[test]
fn a_process_is_given_what_is_named_and_no_key_token_or_marker_of_the_app() {
    let got = environment(vars(&[
        ("PATH", "C:\\bin"),
        ("Path", "C:\\bin2"),
        ("USERPROFILE", "C:\\Users\\x"),
        ("CODEX_HOME", "D:\\codex"),
        ("HTTPS_PROXY", "http://p"),
        ("OPENAI_API_KEY", "sk-aaaaaaaa"),
        ("CODEX_API_KEY", "sk-bbbbbbbb"),
        ("GITHUB_TOKEN", "ghp_cccccccc"),
        ("AWS_SECRET_ACCESS_KEY", "dddd"),
        ("CLAUDE_CODE_SSE_PORT", "1234"),
        ("ANTHROPIC_API_KEY", "sk-ant-eeee"),
    ]));
    let kept: Vec<String> = got.kept.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    assert_eq!(kept, ["PATH", "Path", "USERPROFILE", "CODEX_HOME", "HTTPS_PROXY"]);
    assert_eq!(got.removed.len(), 6);
    assert!(got.removed.iter().all(|n| !n.contains("sk-")), "names only, never a value");
    assert!(!format!("{:?}", got.removed).contains("ghp_"));
}

#[test]
fn the_owner_s_mcp_servers_are_switched_off_by_name_unless_they_are_to_be_inherited() {
    let config = r#"
model = "gpt-6-sol"

[mcp_servers.github]
command = "npx"

[mcp_servers.github.env]
TOKEN = "x"

[mcp_servers."cloudflare-mcp"]
url = "http://x"

[mcp_servers.dream_studio]
command = "y"

[projects."C:\\x"]
trust_level = "trusted"
"#;
    let names = mcp_server_names(config).unwrap();
    assert_eq!(names, ["cloudflare-mcp", "dream_studio", "github"], "each once");
    let options = CodexOptions { approvals: Approvals::AskHost, ..CodexOptions::default() };
    let args = arguments(&options, &names);
    assert_eq!(args[0], "app-server");
    assert_eq!(args[1..], ["-c", "mcp_servers.cloudflare-mcp.enabled=false", "-c", "mcp_servers.dream_studio.enabled=false", "-c", "mcp_servers.github.enabled=false"]);
    let inherit = CodexOptions { mcp_servers: McpServers::Inherit, ..CodexOptions::default() };
    assert_eq!(arguments(&inherit, &names), ["app-server"]);
}

#[test]
fn every_way_toml_can_name_a_server_names_it() {
    for (spelling, config) in [
        ("a comment after the header", "[mcp_servers.github] # my server\ncommand = \"x\"\n"),
        ("a single-quoted name", "[mcp_servers.'github']\ncommand = \"x\"\n"),
        ("a double-quoted name", "[mcp_servers.\"github\"]\ncommand = \"x\"\n"),
        ("spaces in the header", "[ mcp_servers . github ]\ncommand = \"x\"\n"),
        ("a dotted key", "mcp_servers.github.command = \"x\"\n"),
        ("an inline table", "mcp_servers = { github = { command = \"x\" } }\n"),
        ("a header after another table", "[other]\na = 1\n\n[mcp_servers.github]\ncommand = \"x\"\n"),
    ] {
        assert_eq!(mcp_server_names(config).unwrap(), ["github"], "{spelling}");
    }
    assert!(mcp_server_names("model = \"x\"\n").unwrap().is_empty(), "a configuration with no server names none");
    assert!(mcp_server_names("").unwrap().is_empty());
}

#[test]
fn a_configuration_that_cannot_be_read_or_names_a_server_that_cannot_be_switched_off_is_refused() {
    let err = mcp_server_names("[mcp_servers.github\ncommand = ").unwrap_err();
    assert!(err.contains("not valid TOML") && err.contains("cannot be switched off"), "{err}");
    let err = mcp_server_names("[mcp_servers.\"bad name; rm\"]\ncommand = \"x\"\n").unwrap_err();
    assert!(err.contains("bad name; rm") && err.contains("inherited"), "{err}");
    let err = mcp_server_names("mcp_servers = 3\n").unwrap_err();
    assert!(err.contains("not a table"), "{err}");
}

#[test]
fn the_environment_keeps_whole_names_and_the_names_a_process_needs_and_nothing_that_only_begins_or_ends_like_one() {
    let got = environment(vars(&[
        ("SYSTEMROOT", "C:\\Windows"),
        ("HOME", "/home/u"),
        ("SSL_CERT_FILE", "/etc/ca.pem"),
        ("TEMP", "/tmp"),
        ("HOME_API_TOKEN", "t1"),
        ("TEMPORARY_SECRET", "t2"),
        ("OSS_ACCESS_KEY", "t3"),
        ("PATHEXT_TOKEN", "t4"),
        ("MYHOME", "t5"),
    ]));
    let kept: Vec<String> = got.kept.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    assert_eq!(kept, ["SYSTEMROOT", "HOME", "SSL_CERT_FILE", "TEMP"]);
    assert_eq!(got.removed.len(), 5);
    let found: Vec<&str> = got.kept.iter().map(|(_, v)| v.to_str().unwrap()).collect();
    assert_eq!(found, ["C:\\Windows", "/home/u", "/etc/ca.pem", "/tmp"], "a value is kept as it is");
}

#[test]
fn the_defaults_ask_the_host_wait_a_minute_and_switch_the_owner_s_mcp_servers_off() {
    let d = CodexOptions::default();
    assert_eq!(d.approvals, Approvals::AskHost);
    assert_eq!(d.mcp_servers, McpServers::None);
    assert_eq!(d.handshake_timeout, std::time::Duration::from_secs(60));
    assert!(d.model.is_none() && d.state_dir.is_none());
}

#[test]
fn the_codex_folder_is_codex_home_or_dot_codex_in_the_home_folder() {
    let find = |pairs: &'static [(&'static str, &'static str)]| move |name: &str| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| OsString::from(v));
    assert_eq!(codex_home(&find(&[("CODEX_HOME", "D:\\c"), ("USERPROFILE", "C:\\u")])), Some("D:\\c".into()));
    assert_eq!(codex_home(&find(&[("CODEX_HOME", ""), ("USERPROFILE", "C:\\u")])), Some(std::path::Path::new("C:\\u").join(".codex")));
    assert_eq!(codex_home(&find(&[("HOME", "/home/u")])), Some(std::path::Path::new("/home/u").join(".codex")));
    assert_eq!(codex_home(&find(&[])), None);
}

#[test]
fn the_model_is_the_accounts_default_named_and_never_one_that_is_hidden() {
    let list = json!({"data": [
        {"id": "a", "model": "a", "hidden": true, "isDefault": true},
        {"id": "b", "model": "b-model", "hidden": false, "isDefault": false},
        {"id": "c", "model": "c-model", "hidden": false, "isDefault": true}
    ]});
    assert_eq!(default_model(&list), Some("c-model".to_string()), "the default that is shown, by its model name");
    let no_default = json!({"data": [{"id": "a", "model": "a", "hidden": true}, {"id": "b", "model": "b-model", "hidden": false}]});
    assert_eq!(default_model(&no_default), Some("b-model".to_string()), "else the first that is shown");
    assert_eq!(default_model(&json!({"data": []})), None);
    assert_eq!(default_model(&json!({"data": [{"id": "a", "model": "a", "hidden": true}]})), None, "a hidden model is not chosen for the owner");
    assert_eq!(default_model(&json!({})), None);
}

#[test]
fn a_session_s_thread_is_kept_and_found_and_a_record_that_cannot_be_read_is_an_error_not_an_empty_record() {
    let dir = Dir::new();
    let record = ThreadRecord::new(&dir.path().join("state"));
    assert_eq!(record.get("s1").unwrap(), None, "no file is an empty record");
    record.put("s1", "thread-a").unwrap();
    record.put("s2", "thread-b").unwrap();
    record.put("s1", "thread-c").unwrap();
    assert_eq!(record.get("s1").unwrap(), Some("thread-c".to_string()));
    assert_eq!(record.get("s2").unwrap(), Some("thread-b".to_string()));
    assert_eq!(record.get("s3").unwrap(), None);
    assert_eq!(std::fs::read_dir(dir.path().join("state")).unwrap().count(), 1, "no half-written file is left beside it");
    std::fs::write(dir.path().join("state").join("threads.json"), "{ this is not json").unwrap();
    let err = record.get("s1").unwrap_err();
    assert!(err.contains("not readable"), "{err}");
    let put = record.put("s4", "t").unwrap_err();
    assert!(put.contains("not readable"), "a write does not replace a record it could not read: {put}");
    assert_eq!(std::fs::read_to_string(dir.path().join("state").join("threads.json")).unwrap(), "{ this is not json", "it was left as it was");
}

#[test]
fn approvals_say_which_policy_and_the_sandbox_says_which_sandbox_codex_is_started_with() {
    assert_eq!(Approvals::AskHost.policy(), "untrusted");
    assert_eq!(Approvals::Refuse.policy(), "never");
    assert_eq!((Sandbox::ReadOnly.word(), Sandbox::FullAccess.word()), ("read-only", "danger-full-access"));
    assert_eq!(Sandbox::default(), Sandbox::ReadOnly);
}

#[test]
fn a_record_that_is_there_and_cannot_be_read_is_an_error_even_when_it_is_not_corrupt() {
    let dir = Dir::new();
    let state = dir.path().join("state");
    // a folder where the file should be: it can be neither read nor replaced
    std::fs::create_dir_all(state.join("threads.json")).unwrap();
    let record = ThreadRecord::new(&state);
    assert!(record.get("s1").unwrap_err().contains("could not be read"));
    assert!(record.put("s1", "t").is_err(), "a record that could not be read is not written over");
    assert!(state.join("threads.json").is_dir());
}

#[test]
fn a_record_that_cannot_be_written_is_an_error() {
    let dir = Dir::new();
    // the folder of the record is a file
    std::fs::write(dir.path().join("state"), "x").unwrap();
    let record = ThreadRecord::new(&dir.path().join("state"));
    assert!(record.put("s1", "t").is_err());
}
