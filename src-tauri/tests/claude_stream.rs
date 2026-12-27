//! Reading what `claude -p --output-format stream-json` prints (work order 5180c9e9, ADR 0018).
//!
//! The fixtures in `tests/fixtures/claude/` are lines the real CLI (2.1.330) printed, recorded by
//! `scripts/record-claude-stream.mjs` with the machine's and the account's details removed. A reader that only
//! worked on lines somebody imagined would prove nothing, so every fixture line goes through it.

use dream_command_lib::supervisor::claude::stream::{classify, Frame, Incoming, LineFramer, MAX_LINE_BYTES};
use dream_command_lib::supervisor::usage::TurnUsage;

const PLAIN: &str = include_str!("fixtures/claude/plain-turn.jsonl");
const INTERRUPT: &str = include_str!("fixtures/claude/interrupt.jsonl");
const DENIED: &str = include_str!("fixtures/claude/tool-denied.jsonl");
const ALLOWED: &str = include_str!("fixtures/claude/tool-allowed.jsonl");
const NO_PROMPT_TOOL: &str = include_str!("fixtures/claude/tool-no-prompt-tool.jsonl");
const RESUME_MISSING: &str = include_str!("fixtures/claude/resume-missing.jsonl");
const TOOL_INTERRUPT: &str = include_str!("fixtures/claude/tool-interrupt.jsonl");
const TOOL_PARALLEL: &str = include_str!("fixtures/claude/tool-parallel.jsonl");
const TOOL_HOST: &str = include_str!("fixtures/claude/tool-host-no-prompt-tool.jsonl");
const MODEL_ERROR: &str = include_str!("fixtures/claude/model-error.jsonl");
const QUEUED_TURNS: &str = include_str!("fixtures/claude/queued-turns.jsonl");

fn all_fixtures() -> Vec<(&'static str, &'static str)> {
    vec![
        ("plain-turn", PLAIN),
        ("interrupt", INTERRUPT),
        ("tool-denied", DENIED),
        ("tool-allowed", ALLOWED),
        ("tool-no-prompt-tool", NO_PROMPT_TOOL),
        ("resume-missing", RESUME_MISSING),
        ("tool-interrupt", TOOL_INTERRUPT),
        ("tool-parallel", TOOL_PARALLEL),
        ("tool-host-no-prompt-tool", TOOL_HOST),
        ("model-error", MODEL_ERROR),
        ("queued-turns", QUEUED_TURNS),
    ]
}

fn classify_all(fixture: &str) -> Vec<Incoming> {
    fixture.lines().filter(|l| !l.trim().is_empty()).map(classify).collect()
}

fn lines_of(frames: Vec<Frame>) -> Vec<String> {
    frames
        .into_iter()
        .map(|f| match f {
            Frame::Line(l) => l,
            Frame::TooLong { bytes } => panic!("a line of {bytes} bytes was refused"),
        })
        .collect()
}

fn text_of(incoming: &[Incoming]) -> String {
    incoming.iter().filter_map(|i| if let Incoming::Text(t) = i { Some(t.as_str()) } else { None }).collect()
}

// ---- the real lines -----------------------------------------------------------------------------------------------

#[test]
fn every_line_the_real_cli_printed_is_understood_as_json() {
    for (name, fixture) in all_fixtures() {
        let lines = classify_all(fixture);
        assert!(!lines.is_empty(), "{name} has no lines");
        for (n, l) in lines.iter().enumerate() {
            assert!(!matches!(l, Incoming::Unreadable { .. }), "{name} line {} was not read: {l:?}", n + 1);
        }
    }
}

#[test]
fn a_plain_turn_is_an_init_then_its_text_then_an_ok_result() {
    let incoming = classify_all(PLAIN);
    let inits: Vec<_> = incoming.iter().filter(|i| matches!(i, Incoming::Init { .. })).collect();
    assert_eq!(inits.len(), 1);
    if let Incoming::Init { session_id } = inits[0] {
        assert_eq!(session_id.len(), 36, "a session id is a UUID");
    }
    assert_eq!(text_of(&incoming), "OK");
    let results: Vec<_> = incoming.iter().filter(|i| matches!(i, Incoming::Result { .. })).collect();
    assert_eq!(
        results,
        vec![&Incoming::Result {
            ok: true,
            reason: None,
            usage: Some(TurnUsage { input_tokens: 2, output_tokens: 4, cache_creation_tokens: 9176, cache_read_tokens: 17651, model: None }),
        }]
    );
    // the result is the last thing said of the turn that matters: nothing after it is text
    let at = incoming.iter().position(|i| matches!(i, Incoming::Result { .. })).unwrap();
    assert!(incoming[at + 1..].iter().all(|i| !matches!(i, Incoming::Text(_))));
}

#[test]
fn an_interrupted_turn_ends_with_a_failed_result_that_says_why_and_the_next_turn_is_ok() {
    let incoming = classify_all(INTERRUPT);
    let results: Vec<_> = incoming
        .iter()
        .filter_map(|i| if let Incoming::Result { ok, reason, .. } = i { Some((*ok, reason.clone())) } else { None })
        .collect();
    assert_eq!(results.len(), 2, "the aborted turn and the turn after it");
    assert!(!results[0].0);
    let reason = results[0].1.as_deref().expect("a failed turn says why");
    assert!(reason.contains("aborted_streaming"), "{reason}");
    assert!(reason.contains("error_during_execution"), "{reason}");
    assert_eq!(results[1], (true, None));
    // the CLI answers the interrupt request, by the id it was sent
    assert!(incoming.contains(&Incoming::ControlResponse { request_id: "int-1".to_string(), ok: true, error: None }));
    assert_eq!(incoming.iter().filter(|i| matches!(i, Incoming::Init { .. })).count(), 2, "each turn of this CLI prints its own init");
}

#[test]
fn a_message_sent_during_a_turn_is_a_second_turn_of_its_own_after_the_first_one_ends() {
    // This is why the supervisor refuses a message while a turn runs (ADR 0018): the first `result` would make the session
    // look idle while the second turn is still being said.
    let incoming = classify_all(QUEUED_TURNS);
    let results = incoming.iter().filter(|i| matches!(i, Incoming::Result { .. })).count();
    let inits = incoming.iter().filter(|i| matches!(i, Incoming::Init { .. })).count();
    assert_eq!((inits, results), (2, 2), "two turns, each with its own init and its own result");
    let first_result = incoming.iter().position(|i| matches!(i, Incoming::Result { .. })).unwrap();
    let second_init = incoming.iter().rposition(|i| matches!(i, Incoming::Init { .. })).unwrap();
    assert!(second_init > first_result, "the second turn began after the first one ended");
    assert!(text_of(&incoming[second_init..]).contains("SECOND"));
}

#[test]
fn an_interrupt_during_a_permission_wait_withdraws_the_request_and_ends_the_turn_aborted() {
    let incoming = classify_all(TOOL_INTERRUPT);
    let asked = incoming.iter().position(|i| matches!(i, Incoming::PermissionRequest { .. })).expect("a request was made");
    let Incoming::PermissionRequest { request_id, .. } = &incoming[asked] else { unreachable!() };
    let withdrawn = incoming.iter().position(|i| *i == Incoming::CancelRequest { request_id: request_id.clone() }).expect("the CLI withdrew the request it made");
    let answered = incoming.iter().position(|i| matches!(i, Incoming::ControlResponse { request_id, ok: true, .. } if request_id == "int-ask")).expect("and answered the interrupt");
    let ended = incoming.iter().position(|i| matches!(i, Incoming::Result { ok: false, .. })).expect("and ended the turn as a failure");
    assert!(asked < withdrawn && withdrawn < ended && answered < ended, "{asked} {withdrawn} {answered} {ended}");
    let Incoming::Result { reason, .. } = &incoming[ended] else { unreachable!() };
    assert_eq!(reason.as_deref(), Some("error_during_execution (aborted_tools)"));
    assert!(incoming[ended + 1..].iter().any(|i| matches!(i, Incoming::Result { ok: true, .. })), "and the process took the next turn");
}

#[test]
fn two_tool_calls_in_one_step_were_asked_about_one_at_a_time() {
    // The reader hands over both requests; the CLI made the second only after the first was answered (a tool result came
    // between them), which is why the backend can put them to the owner one at a time without ever holding one back.
    let lines: Vec<&str> = TOOL_PARALLEL.lines().collect();
    let requests: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.contains("\"can_use_tool\"")).map(|(i, _)| i).collect();
    assert_eq!(requests.len(), 2);
    let result_between = lines[requests[0]..requests[1]].iter().any(|l| l.contains("\"tool_result\""));
    assert!(result_between, "the second request came before the first was answered");
    let incoming = classify_all(TOOL_PARALLEL);
    assert_eq!(incoming.iter().filter(|i| matches!(i, Incoming::PermissionRequest { .. })).count(), 2);
}

#[test]
fn a_model_the_account_does_not_have_fails_the_turn_in_the_cli_s_own_words_and_no_text_is_streamed() {
    let incoming = classify_all(MODEL_ERROR);
    assert_eq!(text_of(&incoming), "", "the words are in a message of the CLI's, not in a delta");
    let results: Vec<_> = incoming.iter().filter_map(|i| if let Incoming::Result { ok, reason, .. } = i { Some((*ok, reason.clone().unwrap_or_default())) } else { None }).collect();
    assert_eq!(results.len(), 1);
    assert!(!results[0].0);
    assert!(results[0].1.starts_with("api_error: There's an issue with the selected model (no-such-model-5180)"), "{}", results[0].1);
}

#[test]
fn host_mode_with_no_prompt_tool_asks_nobody_either() {
    let incoming = classify_all(TOOL_HOST);
    assert!(incoming.iter().all(|i| !matches!(i, Incoming::PermissionRequest { .. })));
    assert!(incoming.iter().any(|i| matches!(i, Incoming::Result { ok: true, .. })));
}

#[test]
fn what_the_cli_said_is_kept_plain() {
    use dream_command_lib::supervisor::claude::stream::plain;
    // an escape sequence for colour is removed, and any other control character is replaced
    assert_eq!(plain("a\u{1b}[31mred\u{1b}[0m\u{7}\u{8}b"), "ared\u{fffd}\u{fffd}b");
    assert_eq!(plain("a\u{1b}b"), "a\u{fffd}b");
    assert_eq!(plain("two\nlines\tand a tab é 名前"), "two\nlines\tand a tab é 名前");
    let Incoming::Result { reason, .. } = classify("{\"type\":\"result\",\"is_error\":true,\"result\":\"\\u001b[31mred\"}") else { panic!() };
    assert!(!reason.unwrap().contains('\u{1b}'));
    let Incoming::ControlResponse { error, .. } = classify("{\"type\":\"control_response\",\"response\":{\"subtype\":\"error\",\"request_id\":\"x\",\"error\":\"bad \\u001b[0m\"}}") else { panic!() };
    assert!(!error.unwrap().contains('\u{1b}'));
}

#[test]
fn a_withdrawn_request_without_an_id_is_not_a_request() {
    assert_eq!(classify(r#"{"type":"control_cancel_request"}"#), Incoming::Other);
    assert_eq!(classify(r#"{"type":"control_cancel_request","request_id":""}"#), Incoming::Other);
    assert_eq!(classify(r#"{"type":"control_cancel_request","request_id":"r-7"}"#), Incoming::CancelRequest { request_id: "r-7".to_string() });
}

#[test]
fn a_permission_request_names_the_tool_and_carries_the_input_to_hand_back() {
    for (name, fixture) in [("tool-denied", DENIED), ("tool-allowed", ALLOWED)] {
        let incoming = classify_all(fixture);
        let requests: Vec<_> = incoming.iter().filter(|i| matches!(i, Incoming::PermissionRequest { .. })).collect();
        assert_eq!(requests.len(), 1, "{name}");
        let Incoming::PermissionRequest { request_id, tool, input } = requests[0] else { unreachable!() };
        assert_eq!(tool, "Bash", "{name}");
        assert!(request_id.len() >= 8, "{name}: {request_id}");
        assert!(input["command"].as_str().unwrap().contains("writeFileSync"), "{name}: {input}");
        assert!(incoming.iter().any(|i| matches!(i, Incoming::Result { ok: true, .. })), "{name}: the turn still ends ok");
    }
}

#[test]
fn a_refused_tool_does_not_end_the_turn_in_failure_and_the_allowed_one_says_its_word() {
    assert_eq!(text_of(&classify_all(ALLOWED)), "DONE");
    // the denied turn ends with the model explaining the refusal, in text
    assert!(text_of(&classify_all(DENIED)).contains("refused"));
}

#[test]
fn without_a_prompt_tool_the_cli_never_asks() {
    let incoming = classify_all(NO_PROMPT_TOOL);
    assert!(incoming.iter().all(|i| !matches!(i, Incoming::PermissionRequest { .. })));
    assert!(incoming.iter().any(|i| matches!(i, Incoming::Result { ok: true, .. })));
}

#[test]
fn resuming_a_session_that_has_no_history_is_a_failed_result_that_says_so() {
    let incoming = classify_all(RESUME_MISSING);
    assert_eq!(incoming.len(), 1);
    let Incoming::Result { ok, reason, .. } = &incoming[0] else { panic!("{incoming:?}") };
    assert!(!ok);
    assert!(reason.as_deref().unwrap().contains("error_during_execution"));
}

#[test]
fn thinking_and_tool_input_fragments_are_not_text() {
    // 30 text deltas are in the denied fixture; the thinking and the streamed tool input are not among the text
    let incoming = classify_all(DENIED);
    let text = text_of(&incoming);
    assert!(!text.contains("writeFileSync"), "streamed tool input leaked into the text: {text}");
    assert!(!text.contains("partial_json"));
}

// ---- framing --------------------------------------------------------------------------------------------------------

fn frame_in_chunks(bytes: &[u8], size: usize) -> Vec<String> {
    let mut framer = LineFramer::new();
    let mut out = Vec::new();
    for chunk in bytes.chunks(size) {
        out.extend(lines_of(framer.push(chunk)));
    }
    out.extend(lines_of(framer.finish()));
    out
}

#[test]
fn lines_come_out_the_same_however_the_bytes_were_cut() {
    for (name, fixture) in all_fixtures() {
        let expected: Vec<String> = fixture.lines().filter(|l| !l.trim().is_empty()).map(|l| l.to_string()).collect();
        for size in [1usize, 2, 3, 7, 64, 1000, 4096, fixture.len()] {
            assert_eq!(frame_in_chunks(fixture.as_bytes(), size), expected, "{name} in chunks of {size}");
        }
    }
}

#[test]
fn a_character_cut_in_the_middle_is_not_broken() {
    let line = "{\"text\":\"héllo wörld 🦜 ok\"}\n";
    for size in 1..=8 {
        let got = frame_in_chunks(line.as_bytes(), size);
        assert_eq!(got, vec!["{\"text\":\"héllo wörld 🦜 ok\"}".to_string()], "chunks of {size}");
    }
}

#[test]
fn line_endings_blank_lines_and_a_last_line_without_one() {
    let got = frame_in_chunks(b"one\r\n\r\n  \ntwo\nthree", 5);
    assert_eq!(got, vec!["one", "two", "three"]);
}

#[test]
fn nothing_is_lost_when_the_stream_ends_in_the_middle_of_a_line() {
    let mut framer = LineFramer::new();
    assert!(framer.push(b"{\"type\":\"res").is_empty());
    let rest = lines_of(framer.finish());
    assert_eq!(rest, vec!["{\"type\":\"res"]);
    assert!(framer.finish().is_empty(), "finish leaves nothing behind");
}

#[test]
fn a_line_over_the_limit_is_refused_by_its_size_and_the_next_line_still_comes() {
    let mut framer = LineFramer::new();
    let mut frames = Vec::new();
    // push the long line in pieces so that it is never held whole
    let piece = vec![b'x'; 1024 * 1024];
    for _ in 0..(MAX_LINE_BYTES / piece.len() + 2) {
        frames.extend(framer.push(&piece));
    }
    frames.extend(framer.push(b"\nnext line\n"));
    let too_long: Vec<_> = frames.iter().filter(|f| matches!(f, Frame::TooLong { .. })).collect();
    assert_eq!(too_long.len(), 1, "{} frames", frames.len());
    if let Frame::TooLong { bytes } = too_long[0] {
        assert!(*bytes > MAX_LINE_BYTES);
    }
    assert_eq!(frames.last(), Some(&Frame::Line("next line".to_string())));
}

#[test]
fn a_line_that_is_exactly_the_limit_is_taken() {
    let mut framer = LineFramer::new();
    let mut line = vec![b'a'; MAX_LINE_BYTES];
    line.push(b'\n');
    let frames = framer.push(&line);
    assert_eq!(frames.len(), 1);
    assert!(matches!(&frames[0], Frame::Line(l) if l.len() == MAX_LINE_BYTES));
}

// ---- classifying -----------------------------------------------------------------------------------------------------

#[test]
fn what_is_not_json_is_unreadable_and_says_what_it_was() {
    for (line, expect) in [("not json at all", "not JSON"), ("[1,2]", "not a JSON object"), ("42", "not a JSON object"), ("{\"type\":", "not JSON")] {
        let Incoming::Unreadable { why } = classify(line) else { panic!("{line}") };
        assert!(why.contains(expect), "{line}: {why}");
    }
}

fn delta(text: &str, parent: &str) -> String {
    format!(r#"{{"type":"stream_event","event":{{"type":"content_block_delta","index":0,"delta":{{"type":"text_delta","text":{}}}}},"parent_tool_use_id":{parent}}}"#, serde_json::to_string(text).unwrap())
}

#[test]
fn only_the_main_agent_s_non_empty_text_is_text() {
    assert_eq!(classify(&delta("hi", "null")), Incoming::Text("hi".to_string()));
    assert_eq!(classify(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"no parent key"}}}"#), Incoming::Text("no parent key".to_string()));
    assert_eq!(classify(&delta("", "null")), Incoming::Other);
    assert_eq!(classify(&delta("a subagent's words", "\"toolu_1\"")), Incoming::Other, "a subagent's text is not the session's");
    assert_eq!(classify(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}}"#), Incoming::Other);
    assert_eq!(classify(r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"a\""}}}"#), Incoming::Other);
    // the whole assistant message repeats what the deltas said; it must not be said twice
    assert_eq!(classify(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"OK"}]}}"#), Incoming::Other);
}

#[test]
fn a_result_is_ok_unless_it_says_it_is_an_error_and_then_it_says_why() {
    assert_eq!(classify(r#"{"type":"result","subtype":"success","is_error":false,"result":"OK"}"#), Incoming::Result { ok: true, reason: None, usage: None });
    assert_eq!(classify(r#"{"type":"result","subtype":"success"}"#), Incoming::Result { ok: true, reason: None, usage: None });
    let Incoming::Result { ok, reason, .. } = classify(r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error: 400 model_not_found","terminal_reason":"completed"}"#) else { panic!() };
    assert!(!ok);
    let reason = reason.unwrap();
    assert_eq!(reason, "API Error: 400 model_not_found", "no `success` and no `completed` in front of what the CLI said");
    let Incoming::Result { ok, reason, .. } = classify(r#"{"type":"result","is_error":true}"#) else { panic!() };
    assert!(!ok);
    assert_eq!(reason.as_deref(), Some("the turn failed"));
    // what names the failure goes in front of what the CLI said, and only what says something
    let Incoming::Result { reason, .. } = classify(r#"{"type":"result","subtype":"error_during_execution","is_error":true,"terminal_reason":"aborted_streaming","result":"stopped by the owner"}"#) else { panic!() };
    assert_eq!(reason.as_deref(), Some("error_during_execution (aborted_streaming): stopped by the owner"));
    let Incoming::Result { reason, .. } = classify(r#"{"type":"result","subtype":"error_max_turns","is_error":true}"#) else { panic!() };
    assert_eq!(reason.as_deref(), Some("error_max_turns"));
}

#[test]
fn a_very_long_error_text_is_cut_on_a_character_boundary() {
    // one byte of ASCII first, so that byte 1000 is the middle of a two-byte character and a cut there would split it
    let long = format!("a{}", "é".repeat(5000));
    let line = format!(r#"{{"type":"result","is_error":true,"result":"{long}"}}"#);
    let Incoming::Result { reason, .. } = classify(&line) else { panic!() };
    let reason = reason.unwrap();
    assert_eq!(reason.len(), 999, "the longest whole-character cut at or under 1000 bytes");
    assert!(reason.starts_with('a') && reason.ends_with('é'));
    // a short one is not touched, and one of exactly the limit is not cut
    assert_eq!(dream_command_lib::supervisor::claude::stream::clip("abc", 3), "abc");
    assert_eq!(dream_command_lib::supervisor::claude::stream::clip("abcd", 3), "abc");
}

#[test]
fn a_request_for_anything_but_a_tool_is_reported_so_that_it_can_be_refused_and_not_waited_on() {
    let Incoming::UnknownRequest { request_id, subtype } = classify(r#"{"type":"control_request","request_id":"r-9","request":{"subtype":"hook_callback","callback_id":"x"}}"#) else { panic!() };
    assert_eq!((request_id.as_str(), subtype.as_str()), ("r-9", "hook_callback"));
}

#[test]
fn a_permission_request_without_an_id_cannot_be_answered_and_one_without_a_tool_is_refused_by_name() {
    // with an id and no tool (a name that is missing, or empty): the CLI waits, so it is refused by name and not dropped
    for line in [
        r#"{"type":"control_request","request_id":"r-1","request":{"subtype":"can_use_tool","tool_name":"","input":{}}}"#,
        r#"{"type":"control_request","request_id":"r-1","request":{"subtype":"can_use_tool","input":{}}}"#,
    ] {
        let Incoming::UnknownRequest { request_id, subtype } = classify(line) else { panic!("{line}") };
        assert_eq!(request_id, "r-1");
        assert!(subtype.contains("no tool name"), "{subtype}");
    }
    // with no id: nothing can be addressed to it
    for line in [
        r#"{"type":"control_request","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{}}}"#,
        r#"{"type":"control_request","request_id":"","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{}}}"#,
    ] {
        assert!(matches!(classify(line), Incoming::UnanswerableRequest { .. }), "{line}");
    }
}

#[test]
fn an_error_answer_to_a_control_request_carries_its_error() {
    let got = classify(r#"{"type":"control_response","response":{"subtype":"error","request_id":"int-2","error":"no turn is running"}}"#);
    assert_eq!(got, Incoming::ControlResponse { request_id: "int-2".to_string(), ok: false, error: Some("no turn is running".to_string()) });
}

#[test]
fn the_end_of_a_text_can_be_kept_on_a_character_boundary() {
    use dream_command_lib::supervisor::claude::stream::clip_end;
    assert_eq!(clip_end("abcdef", 3), "def");
    assert_eq!(clip_end("abc", 3), "abc");
    assert_eq!(clip_end("abc", 10), "abc");
    // byte 1 of "éé" is the middle of the first character: the cut moves forward to the next whole one
    assert_eq!(clip_end("éé", 3), "é");
    assert_eq!(clip_end("aéb", 2), "b");
}

#[test]
fn a_request_with_no_input_hands_back_an_empty_object_and_an_id_that_is_not_text_cannot_be_answered() {
    let Incoming::PermissionRequest { input, .. } = classify(r#"{"type":"control_request","request_id":"r-3","request":{"subtype":"can_use_tool","tool_name":"Bash"}}"#) else { panic!() };
    assert_eq!(input, serde_json::json!({}), "an allow hands this back, and the CLI wants an object");
    // a request id that is a number is no id this host can address an answer to: the answer carries it as text
    for line in [
        r#"{"type":"control_request","request_id":7,"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{}}}"#,
        r#"{"type":"control_request"}"#,
    ] {
        assert!(matches!(classify(line), Incoming::UnanswerableRequest { .. }), "{line}");
    }
}

#[test]
fn what_looks_like_a_secret_is_masked_and_what_does_not_is_left_alone() {
    use dream_command_lib::supervisor::claude::stream::plain;
    for (said, kept) in [
        ("sk-ant-api03-ABCDEFGHIJKLMNOP1234", "[redacted]"),
        ("died: ANTHROPIC_API_KEY=sk-ant-api03-ABCDEFGHIJKLMNOP1234 and so on", "died: ANTHROPIC_API_KEY=[redacted] and so on"),
        ("CLAUDE_CODE_OAUTH_TOKEN=abc", "CLAUDE_CODE_OAUTH_TOKEN=[redacted]"),
        ("token=ghp_0123456789abcdefghij", "token=[redacted]"),
        ("Authorization: Bearer abc.def.ghi rest", "Authorization: Bearer [redacted] rest"),
        ("key AKIAIOSFODNN7EXAMPLE here", "key [redacted] here"),
        ("{\"api_key\":\"sk-ABCDEFGHIJKLMNOPQRSTUV\"}", "{\"api_key\":\"[redacted]\"}"),
        ("ANTHROPIC_MODEL=sonnet", "ANTHROPIC_MODEL=sonnet"),
        ("PATH=C:\\bin;C:\\tools", "PATH=C:\\bin;C:\\tools"),
        ("MY_KEYBOARD=us monkey=1", "MY_KEYBOARD=us monkey=1"),
        ("sk-learn is short, and so is sk-1234", "sk-learn is short, and so is sk-1234"),
        ("No conversation found with session ID: 11111111-2222-4333-8444-555555555555", "No conversation found with session ID: 11111111-2222-4333-8444-555555555555"),
        ("two\nlines and a\ttab", "two\nlines and a\ttab"),
    ] {
        assert_eq!(plain(said), kept, "{said}");
    }
    // and in the reason of a failed turn
    let Incoming::Result { reason, .. } = classify(r#"{"type":"result","is_error":true,"result":"died with ANTHROPIC_API_KEY=sk-ant-api03-ABCDEFGHIJKLMNOP1234"}"#) else { panic!() };
    let reason = reason.unwrap();
    assert!(reason.contains("ANTHROPIC_API_KEY=[redacted]") && !reason.contains("sk-ant-api03"), "{reason}");
}

#[test]
fn a_secret_is_masked_whatever_is_glued_to_it_or_wrapped_around_its_name() {
    use dream_command_lib::supervisor::claude::stream::plain;
    for (said, kept) in [
        // a colour code written against the key
        ("\u{1b}[31msk-ant-api03-ABCDEFGHIJKLMNOP1234\u{1b}[0m done", "[redacted] done"),
        ("\u{1b}[1;31mANTHROPIC_API_KEY=sk-ant-api03-ABCDEFGHIJKLMNOP1234\u{1b}[0m", "ANTHROPIC_API_KEY=[redacted]"),
        // the value in quotes, spaced, and in JSON, whatever it looks like
        ("export OPENAI_API_KEY=\"abcdefghijkl\" more", "export OPENAI_API_KEY=\"[redacted]\" more"),
        ("ANTHROPIC_API_KEY = sk-ant-api03-ABCDEFGHIJKLMNOP1234 end", "ANTHROPIC_API_KEY = [redacted] end"),
        ("ANTHROPIC_API_KEY= plainvalue end", "ANTHROPIC_API_KEY= [redacted] end"),
        ("{\"api_key\": \"plainvalue\", \"model\": \"haiku\"}", "{\"api_key\": \"[redacted]\", \"model\": \"haiku\"}"),
        // a name followed by a colon, with no quotes (a line of YAML or of a log)
        ("api_key: plainvalue and more", "api_key: [redacted] and more"),
        ("OPENAI_API_KEY: abcdefghijkl end", "OPENAI_API_KEY: [redacted] end"),
        // a name alone is not a secret
        ("the key is not here and TOKEN alone", "the key is not here and TOKEN alone"),
        ("model: haiku, id: 11111111-2222-4333-8444-555555555555", "model: haiku, id: 11111111-2222-4333-8444-555555555555"),
    ] {
        assert_eq!(plain(said), kept, "{said}");
    }
}

#[test]
fn a_name_that_says_it_holds_a_secret_is_known_in_camel_case_and_with_hyphens_and_a_flag_takes_it_as_the_next_word() {
    use dream_command_lib::supervisor::claude::stream::plain;
    for (said, kept) in [
        ("apiKey: abcdefghijkl end", "apiKey: [redacted] end"),
        ("myKey: abcdefghijkl end", "myKey: [redacted] end"),
        ("x-api-key: abcdefghijkl end", "x-api-key: [redacted] end"),
        ("--api-key=abcdefghijkl end", "--api-key=[redacted] end"),
        ("run --api-key abcdefghijkl --model haiku", "run --api-key [redacted] --model haiku"),
        ("clientSecret=abc and Password = def", "clientSecret=[redacted] and Password = [redacted]"),
        // a name that only contains the letters is not one
        ("monkey=1 keyboard=us Content-Type: text/plain", "monkey=1 keyboard=us Content-Type: text/plain"),
    ] {
        assert_eq!(plain(said), kept, "{said}");
    }
}

#[test]
fn a_bare_key_of_each_prefix_is_masked_with_no_name_to_say_what_it_is() {
    use dream_command_lib::supervisor::claude::stream::plain;
    // the review's fourteenth round found that only `AKIA` was held by a test of its own: the others were given a name in the tests
    // before, and the name rule masks whatever follows it
    for prefix in ["sk-", "sk-ant-api03-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"] {
        let said = format!("the call failed with {prefix}ABCDEFGHIJKLMNOPQRSTUVWXYZ0123 and gave up");
        assert_eq!(plain(&said), "the call failed with [redacted] and gave up", "{prefix}");
    }
    // a word that begins like a prefix but has less after it than a key has is not one
    assert_eq!(plain("see ghp_short and sk-1"), "see ghp_short and sk-1");
}

#[test]
fn a_name_is_known_when_its_words_are_run_together_follow_an_acronym_or_end_in_a_number_or_a_plural() {
    use dream_command_lib::supervisor::claude::stream::plain;
    // the spellings the review's twelfth round found kept: the names it tried, in the forms of one line each
    for name in [
        "APIKey", "APIKEY", "apikey", "AUTHTOKEN", "ACCESSTOKEN", "JWTSecret", "AWSToken", "GITHUBToken", "HTTPKey", "SECRETKEY", "API_KEYS", "TOKENS",
        "PASSWORD1", "apiKey2", "passphrase", "AccessKey", "privatekey",
        // one for each ending a run-together name is known by, and the word `credentials` on its own and after a separator
        "CLIENTSECRET", "DBPASSWORD", "USERPASSWD", "ACCESSKEY", "CREDENTIALS", "aws_credentials",
    ] {
        let said = format!("startup: {name}=abcdefghijkl end");
        assert_eq!(plain(&said), format!("startup: {name}=[redacted] end"), "{name}");
    }
    // a word that only ends with the letters of `key`, or begins with those of a secret's name, is not a secret's name
    for said in ["monkey=1 turkey=2 hockey: x", "keyboard=us tokenizer=on secretary=none", "passwordless=true", "sockets=4 keystone=1", "bypass=1 compass=2"] {
        assert_eq!(plain(said), said, "{said}");
    }
}

#[test]
fn text_that_begins_at_a_cut_does_not_show_its_first_partial_word() {
    use dream_command_lib::supervisor::claude::stream::drop_partial_start;
    assert_eq!(drop_partial_start("tail-of-a-key and the rest"), "and the rest");
    assert_eq!(drop_partial_start("tail-of-a-key\nnext line"), "next line");
    assert_eq!(drop_partial_start("one-word-and-no-gap"), "", "text with no gap in it is all partial");
    assert_eq!(drop_partial_start(""), "");
    assert_eq!(drop_partial_start("  already whole"), "already whole", "text that begins with a gap begins at a word: nothing is lost");
}

// Tool use the owner sees (work order 67ba499c, review item 10): the CLI's own `assistant` lines say which tool it called and with
// what, including the tools the owner's settings allow without asking, which never reach the approval gate.

#[test]
fn a_tool_call_in_a_real_assistant_line_is_read_as_a_tool_use_with_a_short_summary() {
    let found: Vec<_> = classify_all(ALLOWED)
        .into_iter()
        .filter_map(|i| match i {
            Incoming::ToolUses(uses) => Some(uses),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].tool, "Bash");
    assert_eq!(found[0].file, None);
    assert_eq!(found[0].summary.as_deref(), Some("Write tool-ran marker file via node"));
}

#[test]
fn an_edit_names_the_file_and_a_subagents_tool_use_is_not_the_sessions() {
    let edit = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"ok"},{"type":"tool_use","id":"t1","name":"Edit","input":{"file_path":"C:/work/app/src/a.ts","old_string":"x","new_string":"y"}}]},"parent_tool_use_id":null}"#;
    match classify(edit) {
        Incoming::ToolUses(uses) => {
            assert_eq!(uses.len(), 1);
            assert_eq!((uses[0].tool.as_str(), uses[0].file.as_deref()), ("Edit", Some("C:/work/app/src/a.ts")));
            assert!(!format!("{uses:?}").contains("old_string"), "the text being replaced is not kept: {uses:?}");
        }
        other => panic!("{other:?}"),
    }
    let sub = edit.replace(r#""parent_tool_use_id":null"#, r#""parent_tool_use_id":"toolu_1""#);
    assert_eq!(classify(&sub), Incoming::Other, "a subagent's work is not the session's");
    let secret = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t","name":"Bash","input":{"command":"curl -H 'Authorization: sk-abcdefghijklmnop' x"}}]},"parent_tool_use_id":null}"#;
    match classify(secret) {
        Incoming::ToolUses(uses) => assert!(!uses[0].summary.clone().unwrap_or_default().contains("sk-abcdefghijklmnop"), "{uses:?}"),
        other => panic!("{other:?}"),
    }
}
