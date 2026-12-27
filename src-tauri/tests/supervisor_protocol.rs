// The session supervisor's message contract (ADR 0005): commands in, events out, as JSON, from day one.
// The contract is an API that a separate process may one day sit behind, so these tests pin the wire text
// itself, not only that a value survives a round trip, and pin the rules for folding a session's events into a state.

use dream_command_lib::supervisor::protocol::{
    check_version, replay, AlwaysScope, Command, Event, EventKind, Outcome, ProtocolError, RejectCode, Request, Response, ReplayError, SessionState, SessionSummary,
    PROTOCOL_VERSION,
};

fn ev(seq: u64, kind: EventKind) -> Event {
    Event { v: PROTOCOL_VERSION, session_id: "s1".to_string(), seq, at_ms: 1000 + seq, kind }
}

fn started() -> EventKind {
    EventKind::SessionStarted { backend: "claude".to_string(), cwd: "C:/work".to_string(), agent_id: None, model: None }
}

fn sent() -> EventKind {
    EventKind::MessageSent { from: "owner".to_string(), text: "hi".to_string() }
}

fn ended_turn() -> EventKind {
    EventKind::TurnEnded { ok: true, reason: None }
}

/// Every command with the exact text it travels as. The match below has no wildcard, so a command added without a row
/// here stops this file from compiling.
fn commands() -> Vec<(Command, &'static str)> {
    let s = || "s1".to_string();
    vec![
        (Command::StartSession { session_id: s(), backend: "claude".into(), cwd: "C:/work".into(), agent_id: None, model: None }, r#"{"type":"start_session","session_id":"s1","backend":"claude","cwd":"C:/work"}"#),
        (Command::SendMessage { session_id: s(), from: "owner".into(), text: "hi".into() }, r#"{"type":"send_message","session_id":"s1","from":"owner","text":"hi"}"#),
        (Command::Interrupt { session_id: s() }, r#"{"type":"interrupt","session_id":"s1"}"#),
        (Command::AnswerApproval { session_id: s(), request_id: "r1".into(), allow: true }, r#"{"type":"answer_approval","session_id":"s1","request_id":"r1","allow":true}"#),
        (Command::AllowAlways { session_id: s(), request_id: "r1".into(), scope: AlwaysScope::Project }, r#"{"type":"allow_always","session_id":"s1","request_id":"r1","scope":"project"}"#),
        (Command::Suspend { session_id: s() }, r#"{"type":"suspend","session_id":"s1"}"#),
        (Command::Resume { session_id: s() }, r#"{"type":"resume","session_id":"s1"}"#),
        (Command::End { session_id: s() }, r#"{"type":"end","session_id":"s1"}"#),
        (Command::Replay { session_id: s(), after_seq: 3 }, r#"{"type":"replay","session_id":"s1","after_seq":3}"#),
        (Command::ListSessions {}, r#"{"type":"list_sessions"}"#),
    ]
}

fn command_name(c: &Command) -> &'static str {
    match c {
        Command::StartSession { .. } => "start_session",
        Command::SendMessage { .. } => "send_message",
        Command::Interrupt { .. } => "interrupt",
        Command::AnswerApproval { .. } => "answer_approval",
        Command::AllowAlways { .. } => "allow_always",
        Command::Suspend { .. } => "suspend",
        Command::Resume { .. } => "resume",
        Command::End { .. } => "end",
        Command::Replay { .. } => "replay",
        Command::ListSessions { .. } => "list_sessions",
    }
}

fn kinds() -> Vec<(EventKind, &'static str)> {
    vec![
        (started(), r#"{"type":"session_started","backend":"claude","cwd":"C:/work"}"#),
        (sent(), r#"{"type":"message_sent","from":"owner","text":"hi"}"#),
        (EventKind::AgentText { text: "hello".into() }, r#"{"type":"agent_text","text":"hello"}"#),
        (EventKind::TurnEnded { ok: true, reason: None }, r#"{"type":"turn_ended","ok":true,"reason":null}"#),
        (EventKind::TurnEnded { ok: false, reason: Some("boom".into()) }, r#"{"type":"turn_ended","ok":false,"reason":"boom"}"#),
        (EventKind::CheckRan { exit_code: Some(0), timed_out: false }, r#"{"type":"check_ran","exit_code":0,"timed_out":false}"#),
        (EventKind::ApprovalRequested { request_id: "r1".into(), tool: "Bash".into(), detail: None }, r#"{"type":"approval_requested","request_id":"r1","tool":"Bash"}"#),
        (EventKind::ToolUsed { tool: "Edit".into(), summary: None, file: Some("C:/work/a.ts".into()) }, r#"{"type":"tool_used","tool":"Edit","file":"C:/work/a.ts"}"#),
        (EventKind::ApprovalAnswered { request_id: "r1".into(), allow: false }, r#"{"type":"approval_answered","request_id":"r1","allow":false}"#),
        (
            EventKind::ApprovalDecided { request_id: "r1".into(), allow: false, by: "profile reviewer sets edit_files".into(), audit_unavailable: false },
            r#"{"type":"approval_decided","request_id":"r1","allow":false,"by":"profile reviewer sets edit_files","audit_unavailable":false}"#,
        ),
        (EventKind::ApprovalWithdrawn { request_id: "r1".into() }, r#"{"type":"approval_withdrawn","request_id":"r1"}"#),
        (EventKind::Interrupted {}, r#"{"type":"interrupted"}"#),
        (EventKind::Suspended { reason: "idle".into() }, r#"{"type":"suspended","reason":"idle"}"#),
        (EventKind::Resumed {}, r#"{"type":"resumed"}"#),
        (EventKind::BackendFailed { reason: "exited".into() }, r#"{"type":"backend_failed","reason":"exited"}"#),
        (EventKind::SessionEnded { reason: "owner".into() }, r#"{"type":"session_ended","reason":"owner"}"#),
    ]
}

fn kind_name(k: &EventKind) -> &'static str {
    match k {
        EventKind::SessionStarted { .. } => "session_started",
        EventKind::MessageSent { .. } => "message_sent",
        EventKind::AgentText { .. } => "agent_text",
        EventKind::TurnEnded { .. } => "turn_ended",
        EventKind::CheckRan { .. } => "check_ran",
        EventKind::ApprovalRequested { .. } => "approval_requested",
        EventKind::ToolUsed { .. } => "tool_used",
        EventKind::ApprovalAnswered { .. } => "approval_answered",
        EventKind::ApprovalDecided { .. } => "approval_decided",
        EventKind::ApprovalWithdrawn { .. } => "approval_withdrawn",
        EventKind::Interrupted { .. } => "interrupted",
        EventKind::Suspended { .. } => "suspended",
        EventKind::Resumed { .. } => "resumed",
        EventKind::BackendFailed { .. } => "backend_failed",
        EventKind::SessionEnded { .. } => "session_ended",
    }
}

#[test]
fn every_command_travels_as_exactly_this_text_and_reads_back() {
    for (command, text) in commands() {
        assert_eq!(serde_json::to_string(&command).unwrap(), text, "{}", command_name(&command));
        assert_eq!(serde_json::from_str::<Command>(text).unwrap(), command, "{}", command_name(&command));
    }
}

#[test]
fn every_event_kind_travels_as_exactly_this_text_and_reads_back() {
    for (kind, text) in kinds() {
        assert_eq!(serde_json::to_string(&kind).unwrap(), text, "{}", kind_name(&kind));
        assert_eq!(serde_json::from_str::<EventKind>(text).unwrap(), kind, "{}", kind_name(&kind));
    }
}

#[test]
fn a_start_names_its_agent_and_model_and_leaves_them_out_when_there_are_none() {
    let with = Command::StartSession { session_id: "s1".into(), backend: "claude".into(), cwd: "C:/work".into(), agent_id: Some("a1".into()), model: Some("sonnet".into()) };
    let text = r#"{"type":"start_session","session_id":"s1","backend":"claude","cwd":"C:/work","agent_id":"a1","model":"sonnet"}"#;
    assert_eq!(serde_json::to_string(&with).unwrap(), text);
    assert_eq!(serde_json::from_str::<Command>(text).unwrap(), with);
    // either alone
    let only_model = Command::StartSession { session_id: "s1".into(), backend: "claude".into(), cwd: "C:/work".into(), agent_id: None, model: Some("sonnet".into()) };
    assert_eq!(serde_json::to_string(&only_model).unwrap(), r#"{"type":"start_session","session_id":"s1","backend":"claude","cwd":"C:/work","model":"sonnet"}"#);

    // the event the start appends, and the summary of the session, carry them the same way
    let started = EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into(), agent_id: Some("a1".into()), model: Some("sonnet".into()) };
    let started_text = r#"{"type":"session_started","backend":"claude","cwd":"C:/work","agent_id":"a1","model":"sonnet"}"#;
    assert_eq!(serde_json::to_string(&started).unwrap(), started_text);
    assert_eq!(serde_json::from_str::<EventKind>(started_text).unwrap(), started);
    let summary = SessionSummary { session_id: "s1".into(), backend: "claude".into(), cwd: "C:/work".into(), state: SessionState::Idle, last_seq: 1, agent_id: Some("a1".into()), model: Some("sonnet".into()) };
    let summary_text = r#"{"session_id":"s1","backend":"claude","cwd":"C:/work","state":"idle","last_seq":1,"agent_id":"a1","model":"sonnet"}"#;
    assert_eq!(serde_json::to_string(&summary).unwrap(), summary_text);
    assert_eq!(serde_json::from_str::<SessionSummary>(summary_text).unwrap(), summary);

    // text written before the fields existed still reads, as a session that is no agent and names no model
    let old = r#"{"type":"session_started","backend":"claude","cwd":"C:/work"}"#;
    assert_eq!(serde_json::from_str::<EventKind>(old).unwrap(), EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into(), agent_id: None, model: None });
    // and a field the contract still does not name is still refused
    assert!(serde_json::from_str::<Command>(r#"{"type":"start_session","session_id":"s1","backend":"claude","cwd":"C:/work","provider":"x"}"#).is_err());
}

#[test]
fn the_table_names_every_command_and_event_kind_once() {
    let mut names: Vec<_> = commands().iter().map(|(c, _)| command_name(c)).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 10, "each of the ten commands has one row");
    // turn_ended has two rows (ok and failed), every other kind has one: fifteen kinds, sixteen rows.
    let mut kinds_seen: Vec<_> = kinds().iter().map(|(k, _)| kind_name(k)).collect();
    kinds_seen.sort();
    kinds_seen.dedup();
    assert_eq!(kinds_seen.len(), 15);
    assert_eq!(kinds().len(), 16);
}

#[test]
fn a_request_event_response_and_summary_have_a_fixed_shape() {
    let request = Request { v: PROTOCOL_VERSION, id: 7, command: Command::Interrupt { session_id: "s1".into() } };
    assert_eq!(serde_json::to_string(&request).unwrap(), r#"{"v":1,"id":7,"command":{"type":"interrupt","session_id":"s1"}}"#);

    let event = ev(1, started());
    assert_eq!(
        serde_json::to_string(&event).unwrap(),
        r#"{"v":1,"session_id":"s1","seq":1,"at_ms":1001,"kind":{"type":"session_started","backend":"claude","cwd":"C:/work"}}"#
    );

    let ok = Response { v: PROTOCOL_VERSION, id: 7, outcome: Outcome::Ok { events: vec![] } };
    assert_eq!(serde_json::to_string(&ok).unwrap(), r#"{"v":1,"id":7,"outcome":{"status":"ok","events":[]}}"#);

    let rejected = Response { v: PROTOCOL_VERSION, id: 8, outcome: Outcome::Rejected { code: RejectCode::WrongState, message: "ended".into() } };
    assert_eq!(serde_json::to_string(&rejected).unwrap(), r#"{"v":1,"id":8,"outcome":{"status":"rejected","code":"wrong_state","message":"ended"}}"#);

    let sessions = Outcome::Sessions {
        sessions: vec![SessionSummary { session_id: "s1".into(), backend: "claude".into(), cwd: "C:/work".into(), state: SessionState::WaitingApproval, last_seq: 3, agent_id: None, model: None }],
    };
    assert_eq!(
        serde_json::to_string(&sessions).unwrap(),
        r#"{"status":"sessions","sessions":[{"session_id":"s1","backend":"claude","cwd":"C:/work","state":"waiting_approval","last_seq":3}]}"#
    );
}

#[test]
fn the_reject_codes_travel_as_these_words() {
    for (code, word) in [
        (RejectCode::UnsupportedVersion, "unsupported_version"),
        (RejectCode::MalformedRequest, "malformed_request"),
        (RejectCode::UnknownSession, "unknown_session"),
        (RejectCode::SessionExists, "session_exists"),
        (RejectCode::WrongState, "wrong_state"),
        (RejectCode::BackendUnavailable, "backend_unavailable"),
        (RejectCode::LogUnavailable, "log_unavailable"),
    ] {
        assert_eq!(serde_json::to_string(&code).unwrap(), format!("\"{word}\""));
        // an exhaustive match: a code added without a row above stops this file compiling
        match code {
            RejectCode::UnsupportedVersion
            | RejectCode::MalformedRequest
            | RejectCode::UnknownSession
            | RejectCode::SessionExists
            | RejectCode::WrongState
            | RejectCode::BackendUnavailable
            | RejectCode::LogUnavailable => {}
        }
    }
}

#[test]
fn a_field_the_contract_does_not_name_is_refused_not_ignored() {
    // a peer on a newer contract must not be half-understood
    assert!(serde_json::from_str::<Command>(r#"{"type":"end","session_id":"s1","force":true}"#).is_err());
    assert!(serde_json::from_str::<Command>(r#"{"type":"teleport","session_id":"s1"}"#).is_err());
    assert!(serde_json::from_str::<Request>(r#"{"v":1,"id":1,"command":{"type":"list_sessions"},"extra":1}"#).is_err());
    assert!(serde_json::from_str::<EventKind>(r#"{"type":"resumed","why":"x"}"#).is_err());
    assert!(serde_json::from_str::<EventKind>(r#"{"type":"interrupted","why":"x"}"#).is_err());
    assert!(serde_json::from_str::<Command>(r#"{"type":"list_sessions","all":true}"#).is_err());
}

#[test]
fn only_this_version_is_accepted() {
    assert_eq!(PROTOCOL_VERSION, 1);
    assert_eq!(check_version(PROTOCOL_VERSION), Ok(()));
    assert_eq!(check_version(0), Err(ProtocolError::UnsupportedVersion { got: 0, supported: 1 }));
    assert_eq!(check_version(2), Err(ProtocolError::UnsupportedVersion { got: 2, supported: 1 }));
}

#[test]
fn a_session_replays_to_the_state_its_events_left_it_in() {
    let steps: Vec<(Vec<EventKind>, SessionState)> = vec![
        (vec![started()], SessionState::Idle),
        (vec![started(), sent()], SessionState::Running),
        (vec![started(), sent(), EventKind::AgentText { text: "a".into() }], SessionState::Running),
        (vec![started(), sent(), ended_turn()], SessionState::Idle),
        (vec![started(), sent(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "Bash".into(), detail: None }], SessionState::WaitingApproval),
        (
            vec![
                started(),
                sent(),
                EventKind::ApprovalRequested { request_id: "r".into(), tool: "Bash".into(), detail: None },
                EventKind::ApprovalDecided { request_id: "r".into(), allow: false, by: "gate".into(), audit_unavailable: false },
            ],
            SessionState::Running,
        ),
        (vec![started(), sent(), ended_turn(), sent()], SessionState::Running),
        (vec![started(), sent(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "Bash".into(), detail: None }], SessionState::WaitingApproval),
        (
            vec![started(), sent(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "Bash".into(), detail: None }, EventKind::ApprovalAnswered { request_id: "r".into(), allow: true }],
            SessionState::Running,
        ),
        // the backend says the request it put to the owner is withdrawn (ADR 0018): the session runs again, with nothing to answer
        (vec![started(), sent(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "Bash".into(), detail: None }, EventKind::ApprovalWithdrawn { request_id: "r".into() }], SessionState::Running),
        (vec![started(), sent(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "Bash".into(), detail: None }, EventKind::ApprovalWithdrawn { request_id: "r".into() }, ended_turn()], SessionState::Idle),
        (vec![started(), sent(), EventKind::Interrupted {}], SessionState::Running),
        // an interrupt of a turn that waits for an approval ends the turn (the CLI withdraws the request and aborts): ADR 0018
        (vec![started(), sent(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "Bash".into(), detail: None }, EventKind::Interrupted {}], SessionState::WaitingApproval),
        (vec![started(), sent(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "Bash".into(), detail: None }, EventKind::Interrupted {}, ended_turn()], SessionState::Idle),
        (vec![started(), sent(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "Bash".into(), detail: None }, ended_turn(), sent()], SessionState::Running),
        // words after a request mean it was withdrawn and the turn went on: ADR 0018
        (vec![started(), sent(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "Bash".into(), detail: None }, EventKind::AgentText { text: "on".into() }], SessionState::Running),
        (vec![started(), sent(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "Bash".into(), detail: None }, EventKind::AgentText { text: "on".into() }, ended_turn()], SessionState::Idle),
        (vec![started(), EventKind::Suspended { reason: "idle".into() }], SessionState::Suspended),
        (vec![started(), sent(), EventKind::Suspended { reason: "app closed".into() }], SessionState::Suspended),
        (vec![started(), EventKind::Suspended { reason: "idle".into() }, EventKind::Resumed {}], SessionState::Idle),
        (vec![started(), sent(), EventKind::BackendFailed { reason: "exited".into() }], SessionState::Suspended),
        (vec![started(), EventKind::SessionEnded { reason: "owner".into() }], SessionState::Ended),
        (vec![started(), sent(), EventKind::SessionEnded { reason: "owner".into() }], SessionState::Ended),
    ];
    for (n, (kinds, expected)) in steps.into_iter().enumerate() {
        let events: Vec<Event> = kinds.into_iter().enumerate().map(|(i, k)| ev(i as u64 + 1, k)).collect();
        assert_eq!(replay(&events), Ok(expected), "case {n}");
    }
}

#[test]
fn an_event_that_cannot_follow_the_state_is_refused_and_names_where() {
    let bad: Vec<(&str, Vec<EventKind>, u64)> = vec![
        ("a turn ended with none running", vec![started(), ended_turn()], 2),
        ("text from an idle agent", vec![started(), EventKind::AgentText { text: "a".into() }], 2),
        ("an approval with no turn", vec![started(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "t".into(), detail: None }], 2),
        ("a withdrawal of a request when none waits", vec![started(), sent(), EventKind::ApprovalWithdrawn { request_id: "r".into() }], 3),
        ("a withdrawal from an idle session", vec![started(), EventKind::ApprovalWithdrawn { request_id: "r".into() }], 2),
        ("an answer after the withdrawal", vec![started(), sent(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "Bash".into(), detail: None }, EventKind::ApprovalWithdrawn { request_id: "r".into() }, EventKind::ApprovalAnswered { request_id: "r".into(), allow: true }], 5),
        ("an answer to nothing", vec![started(), sent(), EventKind::ApprovalAnswered { request_id: "r".into(), allow: true }], 3),
        ("a decision of the gate on nothing", vec![started(), sent(), EventKind::ApprovalDecided { request_id: "r".into(), allow: true, by: "gate".into(), audit_unavailable: false }], 3),
        // Found with the real CLI (2.1.330, ADR 0018): a message sent while a turn runs is run as a turn of its own after
        // this one, so the turn's end would make the session look idle while the second turn is still being said.
        ("a message to a session whose turn is running", vec![started(), sent(), sent()], 3),
        ("a message to a session whose turn is running and has said something", vec![started(), sent(), EventKind::AgentText { text: "a".into() }, sent()], 4),
        ("a message to a session waiting on an approval",vec![started(), sent(), EventKind::ApprovalRequested { request_id: "r".into(), tool: "t".into(), detail: None }, sent()], 4),
        ("resumed while not suspended", vec![started(), EventKind::Resumed {}], 2),
        ("an interrupt while idle", vec![started(), EventKind::Interrupted {}], 2),
        ("a message to a suspended session", vec![started(), EventKind::Suspended { reason: "x".into() }, sent()], 3),
        ("suspended twice", vec![started(), EventKind::Suspended { reason: "x".into() }, EventKind::Suspended { reason: "y".into() }], 3),
        ("a second start", vec![started(), started()], 2),
        ("anything after the end", vec![started(), EventKind::SessionEnded { reason: "owner".into() }, sent()], 3),
        ("ended twice", vec![started(), EventKind::SessionEnded { reason: "a".into() }, EventKind::SessionEnded { reason: "b".into() }], 3),
    ];
    for (why, kinds, at) in bad {
        let events: Vec<Event> = kinds.into_iter().enumerate().map(|(i, k)| ev(i as u64 + 1, k)).collect();
        match replay(&events) {
            Err(ReplayError::OutOfOrder { seq, .. }) => assert_eq!(seq, at, "{why}"),
            other => panic!("{why}: expected a refusal at seq {at}, got {other:?}"),
        }
    }
}

#[test]
fn a_log_that_does_not_begin_at_one_or_skips_a_number_or_starts_with_something_else_is_refused() {
    assert_eq!(replay(&[]), Err(ReplayError::Empty));
    assert!(matches!(replay(&[ev(1, sent())]), Err(ReplayError::OutOfOrder { seq: 1, .. })), "the first event must be the start");
    assert_eq!(replay(&[ev(2, started())]), Err(ReplayError::Gap { expected: 1, found: 2 }));
    assert_eq!(replay(&[ev(1, started()), ev(3, sent())]), Err(ReplayError::Gap { expected: 2, found: 3 }));
    assert_eq!(replay(&[ev(1, started()), ev(1, sent())]), Err(ReplayError::Gap { expected: 2, found: 1 }));
}

#[test]
fn events_of_two_sessions_are_not_folded_together() {
    let mut other = ev(2, sent());
    other.session_id = "s2".to_string();
    assert_eq!(replay(&[ev(1, started()), other]), Err(ReplayError::MixedSessions { first: "s1".into(), found: "s2".into() }));
}

#[test]
fn an_allow_always_scope_the_contract_does_not_name_is_refused_and_never_read_as_a_wider_one() {
    for word in ["everywhere", "User", "PROJECT", "all", "", "global"] {
        let text = format!(r#"{{"type":"allow_always","session_id":"s1","request_id":"r1","scope":"{word}"}}"#);
        assert!(serde_json::from_str::<Command>(&text).is_err(), "{word:?} was read as a scope");
    }
    for (word, scope) in [("session", AlwaysScope::Session), ("project", AlwaysScope::Project), ("user", AlwaysScope::User)] {
        let text = format!(r#"{{"type":"allow_always","session_id":"s1","request_id":"r1","scope":"{word}"}}"#);
        assert_eq!(serde_json::from_str::<Command>(&text).unwrap(), Command::AllowAlways { session_id: "s1".into(), request_id: "r1".into(), scope });
    }
}
