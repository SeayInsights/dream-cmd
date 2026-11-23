//! What it takes to start Claude for a session, with nothing started (work order 5180c9e9, ADR 0018): the session id
//! the CLI accepts, the arguments, the environment, and the rule that batches streamed text.

use std::ffi::OsString;
use std::time::{Duration, Instant};

use dream_command_lib::supervisor::claude::batch::{TextBatcher, MAX_BATCH_BYTES, WINDOW};
use dream_command_lib::supervisor::claude::launch::{arguments, scrub_environment, session_uuid, Approvals, ClaudeOptions, Mode, Settings};

// ---- the session id ----------------------------------------------------------------------------------------------

#[test]
fn a_session_name_becomes_the_same_uuid_every_time_and_these_are_the_values() {
    // Pinned: a resumed session finds its history by this id, so a change here orphans every session that exists.
    // The values were computed by a separate program (sha256 of the prefix and the name, version and variant bits set).
    assert_eq!(session_uuid("alpha"), "a6b5e19e-fd4c-49d9-a3fb-f521848c1aac");
    assert_eq!(session_uuid("wo-ce7832e2"), "648f6781-3572-442b-b6b8-fddb1c078b92");
    assert_eq!(session_uuid("Alpha"), "9a1bddeb-6269-4f6a-8ba9-23c440b2d3ae");
}

#[test]
fn a_session_uuid_has_the_shape_the_cli_checks() {
    for name in ["a", "alpha", "wo-ce7832e2", "x".repeat(128).as_str(), "ünï", "名前"] {
        let id = session_uuid(name);
        let parts: Vec<&str> = id.split('-').collect();
        assert_eq!(parts.iter().map(|p| p.len()).collect::<Vec<_>>(), vec![8, 4, 4, 4, 12], "{id}");
        assert!(id.chars().all(|c| c == '-' || c.is_ascii_digit() || ('a'..='f').contains(&c)), "{id}: lower-case hexadecimal");
        assert!(parts[2].starts_with('4'), "{id}: version 4");
        assert!(matches!(parts[3].chars().next().unwrap(), '8' | '9' | 'a' | 'b'), "{id}: variant 1");
    }
}

#[test]
fn different_names_are_different_sessions() {
    let mut seen = std::collections::HashSet::new();
    for n in 0..2000 {
        assert!(seen.insert(session_uuid(&format!("session-{n}"))));
    }
}

// ---- the arguments -----------------------------------------------------------------------------------------------

const U: &str = "11111111-2222-4333-8444-555555555555";

fn base() -> Vec<String> {
    ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages"].iter().map(|s| s.to_string()).collect()
}

fn with(args: &[&str]) -> Vec<String> {
    let mut v = base();
    v.extend(args.iter().map(|s| s.to_string()));
    v
}

#[test]
fn the_default_is_the_owner_s_settings_a_new_session_and_nothing_that_would_prompt() {
    let options = ClaudeOptions::default();
    assert_eq!(options.program, std::path::PathBuf::from("claude"));
    assert_eq!(arguments(&options, U, Mode::New), with(&["--session-id", U, "--permission-prompts", "none"]));
}

#[test]
fn a_resumed_session_names_its_id_with_resume() {
    let options = ClaudeOptions::default();
    assert_eq!(arguments(&options, U, Mode::Resume), with(&["--resume", U, "--permission-prompts", "none"]));
}

#[test]
fn asking_the_host_uses_the_prompt_tool_and_not_the_none_setting() {
    let options = ClaudeOptions { approvals: Approvals::AskHost, ..ClaudeOptions::default() };
    let args = arguments(&options, U, Mode::New);
    assert_eq!(args, with(&["--session-id", U, "--permission-prompt-tool", "stdio"]));
    assert!(!args.iter().any(|a| a == "--permission-prompts"));
}

#[test]
fn a_model_and_isolated_settings_are_passed_when_asked_for() {
    let options = ClaudeOptions { model: Some("haiku".to_string()), settings: Settings::Isolated, ..ClaudeOptions::default() };
    assert_eq!(
        arguments(&options, U, Mode::New),
        with(&["--session-id", U, "--model", "haiku", "--setting-sources", "project", "--strict-mcp-config", "--permission-prompts", "none"])
    );
}

#[test]
fn no_argument_switches_the_checks_off_or_throws_the_session_away() {
    for options in [
        ClaudeOptions::default(),
        ClaudeOptions { approvals: Approvals::AskHost, ..ClaudeOptions::default() },
        ClaudeOptions { model: Some("sonnet".to_string()), settings: Settings::Isolated, ..ClaudeOptions::default() },
    ] {
        for mode in [Mode::New, Mode::Resume] {
            for a in arguments(&options, U, mode) {
                let a = a.to_lowercase();
                assert!(!a.contains("dangerously") && !a.contains("bypass") && !a.contains("skip-permissions"), "{a}");
                assert_ne!(a, "--no-session-persistence", "a session that cannot be resumed is not a session");
                assert_ne!(a, "--permission-mode", "the permission mode is the owner's setting, not ours to loosen");
            }
        }
    }
}

#[test]
fn a_model_is_a_name_and_cannot_be_an_option() {
    for good in ["haiku", "sonnet", "opus", "claude-haiku-5-5", "claude-sonnet-5-5[1m]", "us.anthropic.claude-x:1"] {
        assert!(ClaudeOptions::with_model(good).is_ok(), "{good}");
    }
    for bad in ["", "-p", "--dangerously-skip-permissions", "a b", "a\nb", &"m".repeat(129), "é"] {
        assert!(ClaudeOptions::with_model(bad).is_err(), "{bad:?}");
    }
}

// ---- the environment --------------------------------------------------------------------------------------------

fn os(s: &str) -> OsString {
    OsString::from(s)
}

#[test]
fn the_environment_loses_every_claude_variable_but_the_one_that_says_where_the_owner_s_configuration_is() {
    let vars = vec![
        (os("PATH"), os("C:\\bin")),
        (os("CLAUDECODE"), os("1")),
        (os("CLAUDE_CODE_ENTRYPOINT"), os("cli")),
        (os("CLAUDE_CODE_SSE_PORT"), os("5000")),
        (os("claude_code_session"), os("x")),
        (os("Claude_Weird"), os("x")),
        (os("CLAUDE_CONFIG_DIR"), os("C:\\cfg")),
        (os("ANTHROPIC_API_KEY"), os("kept: it is the owner's own and the CLI would use it in the owner's terminal")),
        (os("SystemRoot"), os("C:\\Windows")),
    ];
    let out = scrub_environment(vars);
    let kept: Vec<String> = out.kept.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    assert_eq!(kept, vec!["PATH", "CLAUDE_CONFIG_DIR", "ANTHROPIC_API_KEY", "SystemRoot"]);
    assert_eq!(out.removed, vec!["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_SSE_PORT", "Claude_Weird", "claude_code_session"]);
}

#[test]
fn the_names_of_what_was_removed_are_given_and_never_their_values() {
    let out = scrub_environment(vec![(os("CLAUDE_CODE_OAUTH_TOKEN"), os("sk-ant-secret-value"))]);
    assert!(out.kept.is_empty());
    assert_eq!(out.removed, vec!["CLAUDE_CODE_OAUTH_TOKEN"]);
    assert!(!format!("{out:?}").contains("sk-ant-secret-value"), "{out:?}");
}

#[test]
fn a_name_that_is_not_text_is_kept_and_not_lost() {
    #[cfg(windows)]
    let weird = {
        use std::os::windows::ffi::OsStringExt;
        OsString::from_wide(&[0x0041, 0xD800, 0x0042])
    };
    #[cfg(not(windows))]
    let weird = {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(vec![0x41, 0xFF, 0x42])
    };
    let out = scrub_environment(vec![(weird.clone(), os("v")), (os("CLAUDEX"), os("v"))]);
    assert_eq!(out.kept.len(), 1);
    assert_eq!(out.kept[0].0, weird);
    assert_eq!(out.removed, vec!["CLAUDEX"]);
}

// ---- batching streamed text -------------------------------------------------------------------------------------

fn t0() -> Instant {
    Instant::now()
}

#[test]
fn the_first_words_go_out_at_once() {
    let mut b = TextBatcher::new();
    let now = t0();
    assert_eq!(b.push("Hel", now), Some("Hel".to_string()));
    assert_eq!(b.deadline(), None);
}

#[test]
fn words_that_follow_inside_the_window_are_held_and_go_out_together_when_it_ends() {
    let mut b = TextBatcher::new();
    let now = t0();
    assert_eq!(b.push("a", now), Some("a".to_string()));
    assert_eq!(b.push("b", now + Duration::from_millis(5)), None);
    assert_eq!(b.push("c", now + Duration::from_millis(9)), None);
    assert_eq!(b.deadline(), Some(now + WINDOW));
    assert_eq!(b.due(now + WINDOW - Duration::from_millis(1)), None);
    assert_eq!(b.due(now + WINDOW), Some("bc".to_string()));
    assert_eq!(b.deadline(), None);
    assert_eq!(b.due(now + WINDOW * 3), None, "nothing is sent twice");
}

#[test]
fn words_after_a_quiet_window_go_out_at_once_again() {
    let mut b = TextBatcher::new();
    let now = t0();
    assert!(b.push("a", now).is_some());
    assert_eq!(b.push("b", now + WINDOW), Some("b".to_string()));
}

#[test]
fn a_large_batch_goes_out_without_waiting_for_the_window() {
    let mut b = TextBatcher::new();
    let now = t0();
    assert!(b.push("first", now).is_some());
    let big = "x".repeat(MAX_BATCH_BYTES);
    assert_eq!(b.push(&big, now + Duration::from_millis(1)), Some(big.clone()));
    assert_eq!(b.deadline(), None);
}

#[test]
fn what_is_held_goes_out_when_asked_and_in_order_before_anything_else_is_said() {
    let mut b = TextBatcher::new();
    let now = t0();
    assert!(b.push("a", now).is_some());
    assert_eq!(b.push("b", now + Duration::from_millis(1)), None);
    assert_eq!(b.push("c", now + Duration::from_millis(2)), None);
    assert_eq!(b.take(now + Duration::from_millis(3)), Some("bc".to_string()));
    assert_eq!(b.take(now + Duration::from_millis(3)), None);
    assert_eq!(b.deadline(), None);
}

#[test]
fn empty_text_is_not_text() {
    let mut b = TextBatcher::new();
    let now = t0();
    assert_eq!(b.push("", now), None);
    assert_eq!(b.deadline(), None);
    assert_eq!(b.take(now), None);
}

#[test]
fn a_thousand_deltas_in_a_second_make_about_twenty_events_and_lose_nothing() {
    let mut b = TextBatcher::new();
    let start = t0();
    let mut sent = String::new();
    let mut said = String::new();
    let mut events = 0usize;
    let mut seed = 12345u64;
    for n in 0..1000u64 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let word = format!("w{}{} ", n, "z".repeat((seed >> 60) as usize));
        said.push_str(&word);
        let now = start + Duration::from_millis(n);
        // the loop that owns the batcher wakes at its deadline: do what it would
        while let Some(deadline) = b.deadline() {
            if deadline > now {
                break;
            }
            if let Some(text) = b.due(deadline) {
                sent.push_str(&text);
                events += 1;
            }
        }
        if let Some(text) = b.push(&word, now) {
            sent.push_str(&text);
            events += 1;
        }
    }
    if let Some(text) = b.take(start + Duration::from_secs(2)) {
        sent.push_str(&text);
        events += 1;
    }
    assert_eq!(sent, said, "every word, in order");
    // the log appends at about 1.5 ms each (ADR 0017): at most one event per window, plus the first and the last
    assert!(events <= 1000 / WINDOW.as_millis() as usize + 3, "{events} events");
    assert!(events >= 10, "{events} events: it should not hold everything back either");
}
