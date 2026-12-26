//! What it takes to start Claude for a session, with nothing started (work order 5180c9e9, ADR 0018): the session id
//! the CLI accepts, the arguments, the environment, and the rule that batches streamed text.

use std::ffi::OsString;
use std::time::{Duration, Instant};

mod support;
use support::Dir;

use dream_command_lib::supervisor::claude::batch::{TextBatcher, MAX_BATCH_BYTES, WINDOW};
use dream_command_lib::supervisor::claude::launch::{arguments, is_trusted, HOST_ASK_SETTINGS, scrub_environment, session_uuid, setting_sources, Approvals, ClaudeOptions, Mode, Settings};

/// What the spike found set in a child of Claude Code (ADR 0016): the record keeps the names.
const SPIKE: &str = include_str!("../../docs/measurements/2026-11-19-agent-backends.json");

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
    assert_eq!(options.probe_timeout, Duration::from_secs(30));
    assert!(options.trusted_folders.is_empty(), "nothing is trusted until the owner says so");
    assert_eq!(arguments(&options, U, Mode::New, false), with(&["--session-id", U, "--setting-sources", "user", "--permission-prompts", "none"]));
}

#[test]
fn a_resumed_session_names_its_id_with_resume() {
    let options = ClaudeOptions::default();
    assert_eq!(arguments(&options, U, Mode::Resume, false), with(&["--resume", U, "--setting-sources", "user", "--permission-prompts", "none"]));
}

#[test]
fn asking_the_host_uses_the_prompt_tool_and_not_the_none_setting() {
    let options = ClaudeOptions { approvals: Approvals::AskHost, ..ClaudeOptions::default() };
    let args = arguments(&options, U, Mode::New, false);
    assert_eq!(args, with(&["--session-id", U, "--setting-sources", "user", "--permission-prompt-tool", "stdio", "--settings", HOST_ASK_SETTINGS]));
    assert!(!args.iter().any(|a| a == "--permission-prompts"));
}

#[test]
fn the_host_gives_the_cli_a_hook_that_says_ask_for_every_tool_only_when_it_is_the_host_that_decides() {
    // work order e65420ef: a hook or a rule that allows a tool took the question away from the host's gate; the host's own hook puts it back
    let settings: serde_json::Value = serde_json::from_str(HOST_ASK_SETTINGS).expect("the settings the host gives are JSON");
    let groups = settings["hooks"]["PreToolUse"].as_array().expect("a PreToolUse hook");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["matcher"], "*", "every tool, not the tools somebody thought of");
    let command = groups[0]["hooks"][0]["command"].as_str().unwrap();
    assert_eq!(groups[0]["hooks"][0]["type"], "command");
    let said = command.strip_prefix("echo '").and_then(|c| c.strip_suffix('\'')).expect("the hook is echo of one JSON answer");
    let said: serde_json::Value = serde_json::from_str(said).expect("what the hook prints is JSON");
    assert_eq!(said["hookSpecificOutput"]["hookEventName"], "PreToolUse");
    assert_eq!(said["hookSpecificOutput"]["permissionDecision"], "ask", "ask, never allow: an allow would take the question away again");
    assert!(settings.get("permissions").is_none(), "the host's settings allow and deny nothing themselves");
    assert_eq!(settings.as_object().unwrap().keys().collect::<Vec<_>>(), vec!["hooks"], "nothing else is set: not `disableAllHooks`, not an allowing hook of another event");
    assert_eq!(settings["hooks"].as_object().unwrap().keys().collect::<Vec<_>>(), vec!["PreToolUse"]);

    // a session that is resumed is started the same way as a new one: it is a production path too (the hook is not a thing of a new session)
    for mode in [Mode::New, Mode::Resume] {
        for settings in [Settings::Owner, Settings::Isolated] {
            for trusted in [false, true] {
                let asking = arguments(&ClaudeOptions { approvals: Approvals::AskHost, settings, ..ClaudeOptions::default() }, U, mode, trusted);
                assert_eq!(asking.iter().filter(|a| a.as_str() == "--settings").count(), 1, "{mode:?} {settings:?} {trusted}: {asking:?}");
                let at = asking.iter().position(|a| a == "--settings").unwrap();
                assert_eq!(asking[at + 1], HOST_ASK_SETTINGS);
                let refusing = arguments(&ClaudeOptions { approvals: Approvals::Refuse, settings, ..ClaudeOptions::default() }, U, mode, trusted);
                assert!(!refusing.iter().any(|a| a == "--settings"), "a hook that says ask would refuse every tool when nothing is asked: {refusing:?}");
            }
        }
    }
}

#[test]
fn a_model_and_isolated_settings_are_passed_when_asked_for() {
    let options = ClaudeOptions { model: Some("haiku".to_string()), settings: Settings::Isolated, ..ClaudeOptions::default() };
    assert_eq!(
        arguments(&options, U, Mode::New, true),
        with(&["--session-id", U, "--model", "haiku", "--setting-sources", "project", "--strict-mcp-config", "--permission-prompts", "none"])
    );
}

/// A text of instructions as awkward as one can be and as long as one may be (8000 bytes, the limit): over several lines, blanks at both
/// ends, a tab, a line that starts with a dash, quotes, a variable-looking word, non-ASCII.
fn awkward_8000() -> String {
    let head = format!("\n  spaces at both ends  \n\n\t- a tabbed line that starts with a dash\n\"quoted\" 'single' %PATH% \u{e9}\u{20ac}\n");
    let tail = "last line \n";
    let mut fill = "a long line of text, ".repeat(400);
    fill.truncate(8000 - head.len() - tail.len());
    let text = format!("{head}{fill}{tail}");
    assert_eq!(text.len(), 8000, "the text is the longest one may be");
    text
}

/// The longest text of instructions there can be in characters as well as in bytes: 8000 ASCII characters, awkward in the same ways as
/// `awkward_8000` but with no multi-byte character, so that a cut at 7999 characters changes it (the other has 7997 characters).
fn ascii_8000() -> String {
    let head = "\n  longest: spaces at both ends  \n\n\t- a tabbed line that starts with a dash\n\"quoted\" 'single' %PATH% $HOME\n";
    let tail = "last line \n";
    let mut fill = "a long line of text, ".repeat(400);
    fill.truncate(8000 - head.len() - tail.len());
    let text = format!("{head}{fill}{tail}");
    assert!(text.is_ascii() && text.len() == 8000 && text.chars().count() == 8000);
    text
}

/// Every kind of character an instruction may hold, so that a text changed on its way (an escape, a dropped character, a stripped mark)
/// is seen: it starts with a byte order mark and ends with a backslash, and has backslashes, quotes, shell and cmd characters,
/// variable-looking words, emoji (one joined by a zero-width joiner), a no-break space, a zero-width space, a tab, new lines, lone dashes
/// and non-Latin text.
fn every_character_8000() -> String {
    let long_run = "x".repeat(200);
    let rules = format!("{}\n{}", "=".repeat(60), "-".repeat(60));
    let parts = [
        "\u{feff}first line after a byte order mark",
        "C:\\Users\\x\\file.txt \\n \\\" \\\\",
        "\"double\" 'single' `tick`",
        "& | < > ^ ! % $ ( ) ; { } [ ] * ? ~ #",
        "%PATH% $HOME ${x} $(y) %%",
        "\u{1F600} \u{1F9D1}\u{200D}\u{1F4BB}",
        "a\u{a0}b c\u{200b}d",
        "three blank lines follow\n\n\nthis line comes after them",
        "line separator\u{2028}then paragraph separator\u{2029}end",
        "decomposed accents e\u{301} a\u{308}",
        "bidi \u{200e}\u{200f}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2066}\u{2067}\u{2068}\u{2069} soft\u{ad}hyphen joiner\u{2060} selectors \u{fe0f}\u{e0100} ideographic\u{3000}space \u{2000}\u{2001}\u{2002}\u{2003}\u{2009}\u{200a} spaces    four\n\n\n\nnewlines \u{fffd} private\u{e000}\u{f8ff} tag\u{e0041}\u{e007f} # starts with a hash",
        long_run.as_str(),
        rules.as_str(),
        "# a line that starts with a hash",
        "\u{e9} \u{20ac} \u{4e2d}\u{6587} \u{627}\u{644}\u{639}\u{631}\u{628}\u{64a}\u{629}",
        "-",
        "--",
        "- x",
        "tab\there",
        "ends with a backslash \\",
    ];
    let text = parts.join("\n");
    assert!(text.len() < 8000);
    text
}

/// Every way the app may launch the CLI: the approvals mode (the shipped app asks the host), the settings it reads, and whether the folder is trusted.
fn launches() -> Vec<(Approvals, Settings, bool)> {
    let mut all = Vec::new();
    for approvals in [Approvals::Refuse, Approvals::AskHost] {
        for settings in [Settings::Owner, Settings::Isolated] {
            for trusted in [true, false] {
                all.push((approvals, settings, trusted));
            }
        }
    }
    all
}

#[test]
fn a_text_of_instructions_is_one_argument_and_whole_in_a_new_session_and_a_resumed_one() {
    let awkward = awkward_8000();
    let ascii = ascii_8000();
    let every = every_character_8000();
    for (approvals, settings, trusted) in launches() {
        let base = ClaudeOptions { approvals, settings, ..ClaudeOptions::default() };
        for text in [awkward.as_str(), ascii.as_str(), every.as_str(), "-x", "--dangerously-skip-permissions", "  \n\t "] {
            for mode in [Mode::New, Mode::Resume] {
                let how = format!("{approvals:?} {settings:?} trusted={trusted} {mode:?}");
                let plain = arguments(&base, U, mode, trusted);
                let given = arguments(&ClaudeOptions { instructions: Some(text.to_string()), ..base.clone() }, U, mode, trusted);
                let wanted = format!("--append-system-prompt={text}");
                assert_eq!(given.iter().filter(|a| a.starts_with("--append-system-prompt")).collect::<Vec<_>>(), vec![&wanted], "{how}: the text is one argument and arrives whole");
                let flag = if mode == Mode::New { "--session-id" } else { "--resume" };
                let at = given.iter().position(|a| a == flag).unwrap();
                assert_eq!(given[at + 1], U, "{how}: the session id stays next to {flag}: {given:?}");
                let mut without = given.clone();
                without.retain(|a| a != &wanted);
                assert_eq!(without, plain, "{how}: nothing else changes");
            }
        }
    }
}

#[test]
fn a_resume_of_an_agents_session_is_told_not_to_reuse_the_system_prompt_it_recorded_and_nothing_else_is() {
    // the CLI records the system prompt once per conversation and sends the record on every resume (seen with 2.1.331), so a resume that is
    // given other instructions, or none, must say not to, however the app launches the CLI
    let snapshot = |args: &[String]| args.windows(2).filter(|w| w[0] == "--system-prompt-snapshot").map(|w| w[1].clone()).collect::<Vec<_>>();
    for (approvals, settings, trusted) in launches() {
        let base = ClaudeOptions { approvals, settings, ..ClaudeOptions::default() };
        let how = format!("{approvals:?} {settings:?} trusted={trusted}");
        for instructions in [Some("write the tests first".to_string()), None] {
            let agent = ClaudeOptions { instructions: instructions.clone(), reread_instructions: true, ..base.clone() };
            let resumed = arguments(&agent, U, Mode::Resume, trusted);
            assert_eq!(resumed.iter().filter(|a| a.as_str() == "--system-prompt-snapshot").count(), 1, "{how} {instructions:?}: {resumed:?}");
            let at = resumed.iter().position(|a| a == "--resume").unwrap();
            assert_eq!(resumed[at + 1], U, "{how} {instructions:?}: the session id stays next to --resume, the flag is not put between them: {resumed:?}");
            assert_eq!(snapshot(&resumed), vec!["off".to_string()], "{how} {instructions:?}: the value is off, as the next argument");
            assert!(snapshot(&arguments(&agent, U, Mode::New, trusted)).is_empty(), "{how} {instructions:?}: a new conversation records the prompt it is given");
        }
        // a session that is no agent's is left as it was, with or without instructions
        for options in [base.clone(), ClaudeOptions { instructions: Some("x".to_string()), ..base.clone() }] {
            assert!(snapshot(&arguments(&options, U, Mode::Resume, trusted)).is_empty(), "{how} {options:?}");
        }
        // and the flag is all that is added
        let plain = arguments(&base, U, Mode::Resume, trusted);
        let mut told = arguments(&ClaudeOptions { reread_instructions: true, ..base.clone() }, U, Mode::Resume, trusted);
        let at = told.iter().position(|a| a == "--system-prompt-snapshot").unwrap();
        told.drain(at..at + 2);
        assert_eq!(told, plain, "{how}");
    }
}

#[test]
fn the_settings_a_session_reads_depend_on_whether_the_folder_is_trusted_and_a_folder_is_not_by_default() {
    // The owner's decision of 2026-11-24 (work order 96738fbb, ADR 0018): a session does not automatically read the settings
    // of a folder they have not chosen to trust. Whatever the setting, an untrusted folder's own sources are never read.
    assert_eq!(setting_sources(Settings::Owner, false), "user");
    assert_eq!(setting_sources(Settings::Owner, true), "user,project,local");
    assert_eq!(setting_sources(Settings::Isolated, false), "", "none at all: the folder's project settings are not read either");
    assert_eq!(setting_sources(Settings::Isolated, true), "project");
    for settings in [Settings::Owner, Settings::Isolated] {
        for part in setting_sources(settings, false).split(',') {
            assert!(part != "project" && part != "local", "an untrusted folder's own settings are read: {part}");
        }
    }
    // and the arguments carry it, for a new session and a resumed one, with the empty value as one argument of its own
    let isolated = ClaudeOptions { settings: Settings::Isolated, ..ClaudeOptions::default() };
    for mode in [Mode::New, Mode::Resume] {
        let args = arguments(&isolated, U, mode, false);
        let at = args.iter().position(|a| a == "--setting-sources").expect("the sources are always given");
        assert_eq!(args[at + 1], "", "{args:?}");
        assert!(args.iter().any(|a| a == "--strict-mcp-config"));
        let owner = arguments(&ClaudeOptions::default(), U, mode, true);
        let at = owner.iter().position(|a| a == "--setting-sources").unwrap();
        assert_eq!(owner[at + 1], "user,project,local");
    }
}

/// A link from `link` to `target`, or false where the system will not make one (a link needs a privilege on some Windows
/// machines; a junction does not).
fn make_link(link: &std::path::Path, target: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link).is_ok()
            || std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(link).arg(target).output().map(|o| o.status.success()).unwrap_or(false)
    }
}

#[test]
fn a_link_does_not_make_a_folder_trusted_and_does_not_hide_one_that_is() {
    let dir = Dir::new();
    let trusted = dir.path().join("trusted");
    let elsewhere = dir.path().join("elsewhere");
    for d in [&trusted, &elsewhere, &trusted.join("sub")] {
        std::fs::create_dir_all(d).unwrap();
    }
    let listed = ClaudeOptions { trusted_folders: vec![trusted.clone()], ..ClaudeOptions::default() };
    let to_trusted = dir.path().join("to-trusted");
    let out_of_trusted = trusted.join("leads-out");
    if !make_link(&to_trusted, &trusted) || !make_link(&out_of_trusted, &elsewhere) {
        eprintln!("this system would not make a link: the link cases are not run here");
        return;
    }
    // a link to the trusted folder is that folder; a link inside it that leads out is the folder it leads to, and that was not listed
    assert!(is_trusted(&listed, &to_trusted));
    assert!(!is_trusted(&listed, &out_of_trusted), "a link inside a trusted folder made another folder trusted");
    // `..` after a link is read by the system the process starts on, and the check asks the same system: on Unix it is the parent of
    // the folder the link leads to (`trusted/leads-out/..` holds `elsewhere`, and was not listed); Windows folds `..` as text before
    // it follows a link, so there the same path is `trusted` itself, which is where a process started in it would run
    assert_eq!(
        is_trusted(&listed, &out_of_trusted.join("..")),
        cfg!(windows),
        "`..` after a link was not read as the system reads it: on Unix it made another folder trusted, on Windows it hid the trusted one"
    );
    assert!(is_trusted(&listed, &trusted.join("sub").join("..")));
    // the same for a folder on the list: an entry `trusted/leads-out/..` is the folder the system says it is (on Unix the one that
    // holds `elsewhere`, so the trusted folder is not on that list and its parent is; on Windows it is `trusted` itself)
    let by_dots = ClaudeOptions { trusted_folders: vec![out_of_trusted.join("..")], ..ClaudeOptions::default() };
    assert_eq!(is_trusted(&by_dots, &trusted), cfg!(windows), "`..` after a link in the list was not read as the system reads it");
    assert_eq!(is_trusted(&by_dots, dir.path()), !cfg!(windows), "`..` after a link in the list was not read as the system reads it");
    // and the list can hold a link: it is the folder the link leads to
    let by_link = ClaudeOptions { trusted_folders: vec![to_trusted.clone()], ..ClaudeOptions::default() };
    assert!(is_trusted(&by_link, &trusted));
    assert!(!is_trusted(&by_link, &elsewhere));
}

#[test]
fn a_folder_is_trusted_only_when_the_owner_listed_that_folder_itself() {
    let dir = Dir::new();
    let trusted = dir.path().join("trusted");
    let child = trusted.join("child");
    let sibling = dir.path().join("sibling");
    // folders that are not on the list and are like it in the name only: beside it with a name that begins like its name, is the
    // beginning of it, ends like it, is the end of it or holds it, and one with its own name under another folder (a second
    // checkout of the same project)
    let like_it: Vec<std::path::PathBuf> = ["trusted2", "trust", "xtrusted", "rusted", "xtrustedx"].iter().map(|n| dir.path().join(n)).chain([dir.path().join("other").join("trusted")]).collect();
    for d in [&trusted, &child, &sibling].into_iter().chain(like_it.iter()) {
        std::fs::create_dir_all(d).unwrap();
    }
    let none = ClaudeOptions::default();
    let listed = ClaudeOptions { trusted_folders: vec![trusted.clone()], ..ClaudeOptions::default() };
    assert!(!is_trusted(&none, &trusted), "the list starts empty: nothing is trusted until the owner says so");
    assert!(is_trusted(&listed, &trusted));
    assert!(!is_trusted(&listed, &child), "a folder inside a trusted one is not trusted");
    assert!(!is_trusted(&listed, &sibling));
    for like in &like_it {
        assert!(!is_trusted(&listed, like), "a folder that is like a trusted one's in its name only is not trusted: {like:?}");
    }
    assert!(!is_trusted(&listed, dir.path()), "nor is the folder that holds a trusted one");
    // another spelling of the same folder is that folder, and a path that only starts at a trusted one is not
    assert!(is_trusted(&listed, &child.join("..")));
    assert!(!is_trusted(&listed, &trusted.join("..").join("sibling")));
    // the list can spell the folder another way too
    let spelled = ClaudeOptions { trusted_folders: vec![child.join("..")], ..ClaudeOptions::default() };
    assert!(is_trusted(&spelled, &trusted));
    assert!(!is_trusted(&spelled, &child), "the folder inside it is still not trusted");
    // a folder that is not there, and a listed folder that is not there, trust nothing
    assert!(!is_trusted(&listed, &dir.path().join("nothing")));
    let missing = ClaudeOptions { trusted_folders: vec![dir.path().join("nothing")], ..ClaudeOptions::default() };
    assert!(!is_trusted(&missing, &dir.path().join("nothing")));
}

#[test]
fn no_argument_switches_the_checks_off_or_throws_the_session_away() {
    for options in [
        ClaudeOptions::default(),
        ClaudeOptions { approvals: Approvals::AskHost, ..ClaudeOptions::default() },
        ClaudeOptions { model: Some("sonnet".to_string()), settings: Settings::Isolated, ..ClaudeOptions::default() },
    ] {
        for mode in [Mode::New, Mode::Resume] {
            for a in arguments(&options, U, mode, true).into_iter().chain(arguments(&options, U, mode, false)) {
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
fn the_environment_loses_the_markers_of_a_host_and_keeps_what_the_owner_set_to_configure_the_cli() {
    let vars = vec![
        (os("PATH"), os("C:\\bin")),
        (os("CLAUDECODE"), os("1")),
        (os("CLAUDE_CODE_ENTRYPOINT"), os("cli")),
        (os("CLAUDE_CODE_SESSION_ID"), os("x")),
        (os("claude_code_messaging_socket"), os("x")),
        (os("CLAUDE_AGENT_SDK_FUTURE"), os("a family: its prefix is on the list")),
        (os("CLAUDE_CODE_CHILD_FUTURE"), os("x")),
        (os("CLAUDE_CODE_SESSION_FUTURE"), os("a family: its prefix is on the list")),
        (os("CLAUDE_CODE_MESSAGING_FUTURE"), os("a family: its prefix is on the list")),
        (os("CLAUDE_CODE_HOST_HONORS_DEFAULT_TO_NO_IN_DIFF"), os("seen set in the app's environment by a Claude Code host: on the list by name")),
        (os("CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS"), os("seen set in the app's environment by a Claude Code host: on the list by name")),
        (os("claude_code_host_honors_default_to_no_in_diff"), os("the same name, in any case")),
        (os("CLAUDE_CODE_HOST_CREDS_FILE"), os("a host marker since work order 9de0f913: removed (work order 9de0f913)")),
        (os("CLAUDE_CODE_HOST_OWNED_CONFIG_DIR"), os("a host marker since work order 9de0f913: removed (work order 9de0f913)")),
        (os("CLAUDE_CODE_STARTER_MAY_HOLD_CONNECTOR_FILE"), os("a host marker since work order 9de0f913: removed (work order 9de0f913)")),
        (os("CLAUDE_CODE_STARTER_OTHER_NAME"), os("of the same family as a marker, not on the list: kept")),
        (os("CLAUDE_CONFIG_DIR"), os("C:\\cfg")),
        (os("CLAUDE_CODE_OAUTH_TOKEN"), os("the owner's own login, from `claude setup-token`")),
        (os("CLAUDE_CODE_USE_BEDROCK"), os("1")),
        (os("CLAUDE_CODE_GIT_BASH_PATH"), os("C:\\Git\\bin\\bash.exe")),
        (os("ANTHROPIC_BASE_URL"), os("kept: the owner's own endpoint")),
        (os("ANTHROPIC_AUTH_TOKEN"), os("kept: the owner's own token")),
        (os("CLAUDE_CODE_USE_VERTEX"), os("1")),
        (os("ANTHROPIC_API_KEY"), os("kept: it is the owner's own and the CLI would use it in the owner's terminal")),
        (os("SystemRoot"), os("C:\\Windows")),
    ];
    let out = scrub_environment(vars);
    let kept: Vec<String> = out.kept.iter().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
    // and each value as it was, not only the name
    for (name, value) in [("CLAUDE_CODE_OAUTH_TOKEN", "the owner's own login, from `claude setup-token`"), ("ANTHROPIC_API_KEY", "kept: it is the owner's own and the CLI would use it in the owner's terminal")] {
        let found = out.kept.iter().find(|(k, _)| k == &os(name)).unwrap_or_else(|| panic!("{name} was not kept"));
        assert_eq!(found.1, os(value), "{name}");
    }
    assert_eq!(kept, vec!["PATH", "CLAUDE_CODE_STARTER_OTHER_NAME", "CLAUDE_CONFIG_DIR", "CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_GIT_BASH_PATH", "ANTHROPIC_BASE_URL", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_USE_VERTEX", "ANTHROPIC_API_KEY", "SystemRoot"]);
    assert_eq!(
        out.removed,
        vec![
            "CLAUDECODE",
            "CLAUDE_AGENT_SDK_FUTURE",
            "CLAUDE_CODE_CHILD_FUTURE",
            "CLAUDE_CODE_ENTRYPOINT",
            "CLAUDE_CODE_HOST_CREDS_FILE",
            "CLAUDE_CODE_HOST_HONORS_DEFAULT_TO_NO_IN_DIFF",
            "CLAUDE_CODE_HOST_OWNED_CONFIG_DIR",
            "CLAUDE_CODE_MESSAGING_FUTURE",
            "CLAUDE_CODE_SESSION_FUTURE",
            "CLAUDE_CODE_SESSION_ID",
            "CLAUDE_CODE_STARTER_MAY_HOLD_CONNECTOR_FILE",
            "CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS",
            "claude_code_host_honors_default_to_no_in_diff",
            "claude_code_messaging_socket"
        ]
    );
}

#[test]
fn every_variable_the_spike_found_set_in_a_child_of_claude_code_is_removed() {
    let record: serde_json::Value = serde_json::from_str(SPIKE).unwrap();
    let mut names: Vec<String> = record["runs"].as_array().unwrap().iter().flat_map(|r| r["scrubbedVariables"].as_array().cloned().unwrap_or_default()).filter_map(|v| v.as_str().map(str::to_string)).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), 16, "the record names sixteen: {names:?}");
    let out = scrub_environment(names.iter().map(|n| (os(n), os("v"))));
    assert!(out.kept.is_empty(), "kept: {:?}", out.kept);
    assert_eq!(out.removed.len(), 16);
}

#[test]
fn the_names_of_what_was_removed_are_given_and_never_their_values() {
    let out = scrub_environment(vec![(os("CLAUDE_CODE_MESSAGING_TOKEN"), os("sk-ant-secret-value"))]);
    assert!(out.kept.is_empty());
    assert_eq!(out.removed, vec!["CLAUDE_CODE_MESSAGING_TOKEN"]);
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
    let out = scrub_environment(vec![(weird.clone(), os("v")), (os("CLAUDE_PID"), os("v"))]);
    assert_eq!(out.kept.len(), 1);
    assert_eq!(out.kept[0].0, weird);
    assert_eq!(out.removed, vec!["CLAUDE_PID"]);
}

#[test]
fn a_value_that_is_not_text_is_kept_whole_and_not_made_into_text() {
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
    let out = scrub_environment(vec![(os("CLAUDE_CONFIG_DIR"), weird.clone()), (os("CLAUDE_PID"), os("v"))]);
    assert_eq!(out.kept, vec![(os("CLAUDE_CONFIG_DIR"), weird)], "the owner's value is kept as it was, not as lossy text");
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
fn a_batch_is_cut_at_16_kib_and_not_before() {
    // the sizes are written out: 16 KiB is what the ADR says, and a limit that moved with the constant would say nothing
    assert_eq!(MAX_BATCH_BYTES, 16 * 1024);
    let mut b = TextBatcher::new();
    let now = t0();
    assert!(b.push("first", now).is_some());
    // 1 byte short of the limit, held; 1 more byte, and the whole of it goes out
    let held = "x".repeat(16 * 1024 - 1);
    assert_eq!(b.push(&held, now + Duration::from_millis(1)), None);
    assert_eq!(b.push("y", now + Duration::from_millis(2)), Some(format!("{held}y")));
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
        let mut wakes = 0;
        while let Some(deadline) = b.deadline() {
            wakes += 1;
            assert!(wakes < 1000, "the batcher's deadline never moves: a loop that wakes at it would spin for ever");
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
