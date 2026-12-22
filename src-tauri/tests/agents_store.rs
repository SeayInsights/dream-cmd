// The agents of a project (ADR 0021): kept in `agents.db`, a file of Dream Command's own. Everything here runs against a real
// file, a second connection to it, and two writers on two threads.

mod support;

use std::sync::{Arc, Barrier};

use dream_command_lib::agents::{Agent, APPLICATION_ID, AgentChanges, AgentError, AgentStore, NewAgent};
use rusqlite::Connection;
use support::Dir;

const PROJECT: &str = "C:/work/app";

fn new(project: &str, name: &str, backend: &str, model: Option<&str>) -> NewAgent {
    NewAgent { project: project.to_string(), name: name.to_string(), backend: backend.to_string(), model: model.map(str::to_string), role: String::new(), profile: None }
}

fn made(store: &mut AgentStore, project: &str, name: &str) -> Agent {
    store.create(&new(project, name, "claude", Some("sonnet"))).unwrap()
}

fn file(dir: &Dir) -> std::path::PathBuf {
    dir.path().join("agents.db")
}

#[test]
fn an_agent_is_stored_per_project_read_back_updated_and_removed() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&file(&dir)).unwrap();
    let writer = store.create(&NewAgent { role: "writes the tests".to_string(), ..new(PROJECT, "writer", "claude", Some("claude-sonnet-5-5")) }).unwrap();
    let reviewer = store.create(&new(PROJECT, "reviewer", "codex", None)).unwrap();
    let elsewhere = made(&mut store, "C:/work/other", "writer");

    assert_eq!(writer.project, PROJECT);
    assert_eq!(writer.backend, "claude");
    assert_eq!(writer.model.as_deref(), Some("claude-sonnet-5-5"));
    assert_eq!(writer.role, "writes the tests");
    assert_eq!(writer.orchestrator_id, None, "a new agent answers to nobody");
    assert_eq!(reviewer.model, None, "no model is the backend's own default, and is stored as none");
    assert_ne!(writer.id, reviewer.id);

    // the list is one project's, in the order the agents were made; the same name in another project is another agent
    assert_eq!(store.list(PROJECT).unwrap(), vec![writer.clone(), reviewer.clone()]);
    assert_eq!(store.list("C:/work/other").unwrap(), vec![elsewhere.clone()]);
    assert_eq!(store.list("C:/work/nothing").unwrap(), vec![]);
    assert_eq!(store.get(&writer.id).unwrap(), Some(writer.clone()));

    // an edit replaces the four fields, keeps the project, and is read back
    let edited = store.update(&writer.id, &AgentChanges { name: "author".to_string(), backend: "codex".to_string(), model: None, role: "writes the code".to_string(), profile: None }).unwrap();
    assert_eq!((edited.name.as_str(), edited.backend.as_str(), edited.model.clone(), edited.role.as_str()), ("author", "codex", None, "writes the code"));
    assert_eq!(edited.project, PROJECT);
    assert_eq!(store.get(&writer.id).unwrap(), Some(edited.clone()));

    // what was written is there after the file is opened again, by another handle
    drop(store);
    let mut again = AgentStore::open(&file(&dir)).unwrap();
    assert_eq!(again.list(PROJECT).unwrap(), vec![edited.clone(), reviewer.clone()]);

    again.remove(&edited.id).unwrap();
    assert_eq!(again.get(&edited.id).unwrap(), None);
    assert_eq!(again.list(PROJECT).unwrap(), vec![reviewer]);
    assert_eq!(again.list("C:/work/other").unwrap(), vec![elsewhere], "removing one agent leaves another project's alone");
    assert_eq!(again.remove(&edited.id), Err(AgentError::NotFound(edited.id.clone())));
    assert_eq!(again.update("nobody", &AgentChanges { name: "x".into(), backend: "claude".into(), model: None, role: String::new(), profile: None }), Err(AgentError::NotFound("nobody".to_string())));
}

#[test]
fn a_name_is_taken_within_a_project_and_a_field_that_is_not_allowed_is_refused() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&file(&dir)).unwrap();
    let first = made(&mut store, PROJECT, "writer");
    let second = made(&mut store, PROJECT, "reviewer");

    assert_eq!(store.create(&new(PROJECT, "writer", "claude", None)), Err(AgentError::NameTaken("writer".to_string())));
    let rename = AgentChanges { name: "writer".to_string(), backend: "claude".to_string(), model: None, role: String::new(), profile: None };
    assert_eq!(store.update(&second.id, &rename), Err(AgentError::NameTaken("writer".to_string())));
    assert_eq!(store.get(&second.id).unwrap().unwrap().name, "reviewer", "the refused edit changed nothing");
    // an edit that keeps the agent's own name is not a clash with itself
    assert!(store.update(&first.id, &rename).is_ok());

    for (name, backend, model) in [
        ("", "claude", None),
        ("bad\nname", "claude", None),
        ("zero\u{200B}width", "claude", None),
        ("a", "", None),
        ("a", "Claude", None),
        ("a", "claude code", None),
        ("a", "claude", Some("")),
        ("a", "claude", Some("--dangerous")),
        ("a", "claude", Some("two words")),
    ] {
        let attempt = store.create(&new(PROJECT, name, backend, model));
        assert!(matches!(attempt, Err(AgentError::Invalid(_))), "{name:?} {backend:?} {model:?} should be refused, got {attempt:?}");
    }
    assert!(matches!(store.create(&new("", "a", "claude", None)), Err(AgentError::Invalid(_))), "an agent needs a project");

    // reviewer, builder, research, and custom are stored and read back. Another word is refused and changes nothing.
    for word in ["reviewer", "builder", "research", "custom"] {
        let made = store.create(&NewAgent { profile: Some(word.to_string()), ..new(PROJECT, &format!("p-{word}"), "claude", None) }).unwrap();
        assert_eq!(made.profile.as_deref(), Some(word));
        let padded = store.update(&made.id, &AgentChanges {
            name: made.name.clone(),
            backend: "claude".into(),
            model: None,
            role: String::new(),
            profile: Some(format!(" {word} ")),
        }).unwrap();
        assert_eq!(padded.profile.as_deref(), Some(word), "space around the word is not stored");
    }
    let refused = store.create(&NewAgent { profile: Some("owner".into()), ..new(PROJECT, "bad-profile", "claude", None) });
    assert!(matches!(refused, Err(AgentError::Invalid(_))), "{refused:?}");
    let before = store.get(&first.id).unwrap().unwrap();
    let bad_edit = store.update(&first.id, &AgentChanges {
        name: before.name.clone(),
        backend: before.backend.clone(),
        model: before.model.clone(),
        role: before.role.clone(),
        profile: Some("admin".into()),
    });
    assert!(matches!(bad_edit, Err(AgentError::Invalid(_))));
    assert_eq!(store.get(&first.id).unwrap().unwrap().profile, before.profile, "a refused profile changed nothing");
    let cleared = store.update(&first.id, &AgentChanges {
        name: before.name.clone(),
        backend: before.backend.clone(),
        model: before.model.clone(),
        role: before.role.clone(),
        profile: Some("  ".into()),
    }).unwrap();
    assert_eq!(cleared.profile, None, "a blank profile is the app's profile");
    assert_eq!(store.list(PROJECT).unwrap().len(), 6, "no refused agent was stored");
}

#[test]
fn an_orchestrator_is_in_the_same_project_never_itself_never_a_cycle_and_is_not_removed_while_others_answer_to_it() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&file(&dir)).unwrap();
    let lead = made(&mut store, PROJECT, "lead");
    let mid = made(&mut store, PROJECT, "mid");
    let worker = made(&mut store, PROJECT, "worker");
    let stranger = made(&mut store, "C:/work/other", "lead");

    assert_eq!(store.set_orchestrator(&mid.id, Some(&lead.id)).unwrap().orchestrator_id.as_deref(), Some(lead.id.as_str()));
    assert_eq!(store.set_orchestrator(&worker.id, Some(&mid.id)).unwrap().orchestrator_id.as_deref(), Some(mid.id.as_str()));
    assert_eq!(store.get(&worker.id).unwrap().unwrap().orchestrator_id.as_deref(), Some(mid.id.as_str()), "the link is read back");

    // not itself, not an agent of another project, not an agent that does not exist
    for (agent, boss) in [(&lead.id, &lead.id), (&lead.id, &stranger.id), (&lead.id, &"nobody".to_string())] {
        let attempt = store.set_orchestrator(agent, Some(boss));
        assert!(attempt.is_err(), "{agent} -> {boss} should be refused");
    }
    assert!(matches!(store.set_orchestrator(&lead.id, Some(&lead.id)), Err(AgentError::Orchestrator(_))));
    assert!(matches!(store.set_orchestrator(&lead.id, Some(&stranger.id)), Err(AgentError::Orchestrator(_))));
    assert_eq!(store.set_orchestrator(&lead.id, Some("nobody")), Err(AgentError::NotFound("nobody".to_string())));
    assert_eq!(store.set_orchestrator("nobody", None), Err(AgentError::NotFound("nobody".to_string())));

    // a ring of two, and a ring of three, through the chain lead <- mid <- worker
    assert!(matches!(store.set_orchestrator(&mid.id, Some(&mid.id)), Err(AgentError::Orchestrator(_))));
    assert!(matches!(store.set_orchestrator(&lead.id, Some(&mid.id)), Err(AgentError::Orchestrator(_))), "lead <- mid, so mid cannot answer to... lead answering to mid is a ring of two");
    assert!(matches!(store.set_orchestrator(&lead.id, Some(&worker.id)), Err(AgentError::Orchestrator(_))), "a ring of three");
    assert_eq!(store.get(&lead.id).unwrap().unwrap().orchestrator_id, None, "a refused link changed nothing");

    // an orchestrator that others answer to is not removed, and the refusal names them
    let refused = store.remove(&lead.id).unwrap_err();
    assert!(matches!(&refused, AgentError::Orchestrator(why) if why.contains("mid")), "{refused:?}");
    assert!(store.get(&lead.id).unwrap().is_some());
    // taking them off it, then it goes; the chain below stays whole
    store.set_orchestrator(&mid.id, None).unwrap();
    store.remove(&lead.id).unwrap();
    assert_eq!(store.get(&worker.id).unwrap().unwrap().orchestrator_id.as_deref(), Some(mid.id.as_str()));
    // an agent that answers to someone may itself be removed
    store.remove(&worker.id).unwrap();
}

#[test]
fn two_writers_each_making_a_link_that_is_fine_alone_do_not_make_a_ring() {
    let dir = Dir::new();
    let path = file(&dir);
    let (a, b) = {
        let mut store = AgentStore::open(&path).unwrap();
        (made(&mut store, PROJECT, "a"), made(&mut store, PROJECT, "b"))
    };
    for round in 0..20 {
        // each round starts with nobody answering to anybody
        {
            let mut store = AgentStore::open(&path).unwrap();
            store.set_orchestrator(&a.id, None).unwrap();
            store.set_orchestrator(&b.id, None).unwrap();
        }
        let barrier = Arc::new(Barrier::new(2));
        let handles: Vec<_> = [(a.id.clone(), b.id.clone()), (b.id.clone(), a.id.clone())]
            .into_iter()
            .map(|(agent, boss)| {
                let (path, barrier) = (path.clone(), barrier.clone());
                std::thread::spawn(move || {
                    let mut store = AgentStore::open(&path).unwrap();
                    barrier.wait();
                    store.set_orchestrator(&agent, Some(&boss))
                })
            })
            .collect();
        let outcomes: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let linked = outcomes.iter().filter(|o| o.is_ok()).count();
        assert_eq!(linked, 1, "round {round}: exactly one of two opposite links is made, got {outcomes:?}");
        // the one that lost waited for the other and was then told why (the ring), not turned away with a busy file
        let refused = outcomes.iter().find_map(|o| o.as_ref().err()).unwrap();
        assert!(matches!(refused, AgentError::Orchestrator(why) if why.contains("ring")), "round {round}: the loser is refused for the ring, got {refused:?}");
        let store = AgentStore::open(&path).unwrap();
        let (a_now, b_now) = (store.get(&a.id).unwrap().unwrap(), store.get(&b.id).unwrap().unwrap());
        assert!(a_now.orchestrator_id.is_none() || b_now.orchestrator_id.is_none(), "round {round}: a ring was stored");
    }
}

#[test]
fn a_file_from_a_newer_layout_or_made_by_something_else_is_refused_and_left_as_it_was() {
    let dir = Dir::new();

    let newer = dir.path().join("newer.db");
    {
        let conn = Connection::open(&newer).unwrap();
        conn.execute_batch(&format!("CREATE TABLE agents (id TEXT); PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 99;")).unwrap();
    }
    let before = std::fs::read(&newer).unwrap();
    assert_eq!(AgentStore::open(&newer).err(), Some(AgentError::UnsupportedLayout { found: 99, supported: 2 }));
    assert_eq!(std::fs::read(&newer).unwrap(), before, "a newer file is left byte for byte");
    // the very next layout number is newer too
    let next = dir.path().join("next.db");
    {
        let conn = Connection::open(&next).unwrap();
        conn.execute_batch(&format!("CREATE TABLE agents (id TEXT); PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 3;")).unwrap();
    }
    let before_next = std::fs::read(&next).unwrap();
    assert_eq!(AgentStore::open(&next).err(), Some(AgentError::UnsupportedLayout { found: 3, supported: 2 }), "layout 3 is not ours to write to");
    assert_eq!(std::fs::read(&next).unwrap(), before_next, "layout 3 is left byte for byte");

    // layout 1 of this application gains the profile column and keeps the row
    let old = dir.path().join("layout1.db");
    {
        let conn = Connection::open(&old).unwrap();
        conn.execute_batch(&format!(
            "CREATE TABLE agents (
                 id TEXT PRIMARY KEY, project TEXT NOT NULL, name TEXT NOT NULL, backend TEXT NOT NULL,
                 model TEXT, role TEXT NOT NULL, orchestrator_id TEXT, UNIQUE (project, name)
             );
             INSERT INTO agents (id, project, name, backend, model, role, orchestrator_id) VALUES ('a1', 'C:/work', 'writer', 'claude', NULL, '', NULL);
             PRAGMA application_id = {APPLICATION_ID};
             PRAGMA user_version = 1;"
        )).unwrap();
    }
    {
        let store = AgentStore::open(&old).unwrap();
        let agent = store.get("a1").unwrap().unwrap();
        assert_eq!(agent.profile, None);
        assert_eq!(agent.name, "writer");
    }

    let foreign = dir.path().join("foreign.db");
    {
        let conn = Connection::open(&foreign).unwrap();
        conn.execute_batch("CREATE TABLE notes (text TEXT); INSERT INTO notes VALUES ('keep me');").unwrap();
    }
    let before = std::fs::read(&foreign).unwrap();
    assert!(matches!(AgentStore::open(&foreign), Err(AgentError::NotAnAgentsFile(_))));
    assert_eq!(std::fs::read(&foreign).unwrap(), before, "a file made by something else is left byte for byte");

    // and the other way: the session log is not made in the agents file (it would add its table to it)
    let agents = dir.path().join("agents-only.db");
    drop(AgentStore::open(&agents).unwrap());
    let before = std::fs::read(&agents).unwrap();
    assert!(matches!(dream_command_lib::supervisor::event_log::EventLog::open(&agents), Err(dream_command_lib::supervisor::event_log::LogError::NotALog(_))));
    assert_eq!(std::fs::read(&agents).unwrap(), before, "the agents file is left byte for byte by an attempt to open it as a log");

    // the session log is such a file: agents do not go into it
    let log = dir.path().join("sessions.db");
    {
        dream_command_lib::supervisor::event_log::EventLog::open(&log).unwrap();
    }
    let before = std::fs::read(&log).unwrap();
    assert!(matches!(AgentStore::open(&log), Err(AgentError::NotAnAgentsFile(_))), "the session log is layout 1 too and is not an agents file");
    assert_eq!(std::fs::read(&log).unwrap(), before, "and it is left byte for byte");

    // a file of another layout number and no mark of ours is not ours either
    let marked_elsewhere = dir.path().join("elsewhere.db");
    {
        let conn = Connection::open(&marked_elsewhere).unwrap();
        conn.execute_batch("PRAGMA user_version = 99;").unwrap();
    }
    assert!(matches!(AgentStore::open(&marked_elsewhere), Err(AgentError::NotAnAgentsFile(_))));
}

#[test]
fn the_file_itself_refuses_an_orchestrator_that_does_not_exist() {
    let dir = Dir::new();
    let path = file(&dir);
    let mut store = AgentStore::open(&path).unwrap();
    let agent = made(&mut store, PROJECT, "a");
    // another connection, as a second copy of the app or a stray tool would be: the file's own constraint holds without the store
    let other = Connection::open(&path).unwrap();
    other.execute_batch("PRAGMA foreign_keys = ON").unwrap();
    let attempt = other.execute("UPDATE agents SET orchestrator_id = 'ghost' WHERE id = ?1", [&agent.id]);
    assert!(attempt.is_err(), "a link to nothing is refused by the file");
}

#[test]
fn an_edit_keeps_who_an_agent_answers_to_and_who_answers_to_it_and_is_refused_what_a_new_agent_is_refused() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&file(&dir)).unwrap();
    let lead = made(&mut store, PROJECT, "lead");
    let mid = made(&mut store, PROJECT, "mid");
    let worker = made(&mut store, PROJECT, "worker");
    store.set_orchestrator(&mid.id, Some(&lead.id)).unwrap();
    store.set_orchestrator(&worker.id, Some(&mid.id)).unwrap();

    // an edit of the middle agent does not touch the link above it or the one below it
    let edited = store.update(&mid.id, &AgentChanges { name: "middle".into(), backend: "codex".into(), model: Some("gpt-5".into()), role: "reviews".into(), profile: None }).unwrap();
    assert_eq!(edited.orchestrator_id.as_deref(), Some(lead.id.as_str()), "it still answers to the lead");
    assert_eq!(store.get(&worker.id).unwrap().unwrap().orchestrator_id.as_deref(), Some(mid.id.as_str()), "the worker still answers to it");
    assert_eq!(store.get(&mid.id).unwrap(), Some(edited));

    // an edit is refused what a new agent is refused, and changes nothing
    let before = store.list(PROJECT).unwrap();
    for (name, backend, model, role) in [
        ("", "claude", None, ""),
        ("bad\nname", "claude", None, ""),
        ("zero\u{200B}width", "claude", None, ""),
        ("a", "Claude", None, ""),
        ("a", "claude", Some("--dangerous"), ""),
        ("a", "claude", Some("two words"), ""),
        ("a", "claude", None, "bell\u{7}"),
    ] {
        let attempt = store.update(&mid.id, &AgentChanges { name: name.into(), backend: backend.into(), model: model.map(str::to_string), role: role.into(), profile: None });
        assert!(matches!(attempt, Err(AgentError::Invalid(_))), "{name:?} {backend:?} {model:?} {role:?} should be refused by an edit, got {attempt:?}");
    }
    assert_eq!(store.list(PROJECT).unwrap(), before, "no refused edit changed anything");
}

/// A text of instructions as awkward as one can be and as long as one may be (8000 bytes, the limit): over several lines, blanks at both
/// ends, a tab, a line that starts with a dash, quotes, a variable-looking word, non-ASCII. `tag` tells two such texts apart.
fn awkward_instructions(tag: &str) -> String {
    let head = format!("\n  {tag}: spaces at both ends  \n\n\t- a tabbed line that starts with a dash\n\"quoted\" 'single' %PATH% \u{e9}\u{20ac}\n");
    let tail = "last line \n";
    let mut fill = "a long line of text, ".repeat(400);
    fill.truncate(8000 - head.len() - tail.len());
    let text = format!("{head}{fill}{tail}");
    assert_eq!(text.len(), 8000, "the text is the longest one may be");
    text
}

/// The longest text of instructions there can be in characters as well as in bytes: 8000 ASCII characters, awkward in the same ways as
/// `awkward_instructions` but with no multi-byte character, so that a cut at 7999 characters changes it (the other has 7997 characters).
fn longest_ascii_instructions() -> String {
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
fn every_character_instructions() -> String {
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

#[test]
fn a_role_is_kept_as_written_when_it_is_long_over_several_lines_and_has_blanks_at_its_ends() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&file(&dir)).unwrap();
    let awkward = awkward_instructions;
    let made = store.create(&NewAgent { role: awkward("made"), ..new(PROJECT, "writer", "claude", None) }).unwrap();
    assert_eq!(made.role, awkward("made"), "what create gives back");
    assert_eq!(store.get(&made.id).unwrap().unwrap().role, awkward("made"), "what get reads");
    assert_eq!(store.list(PROJECT).unwrap()[0].role, awkward("made"), "what list reads");
    let edited = store.update(&made.id, &AgentChanges { name: "writer".into(), backend: "claude".into(), model: None, role: awkward("edited"), profile: None }).unwrap();
    assert_eq!(edited.role, awkward("edited"), "what update gives back");
    assert_eq!(store.get(&made.id).unwrap().unwrap().role, awkward("edited"), "what get reads after an edit");
    // and the text with no multi-byte character, which is 8000 characters as well as 8000 bytes, is kept as well
    let ascii = longest_ascii_instructions();
    let again = store.update(&made.id, &AgentChanges { name: "writer".into(), backend: "claude".into(), model: None, role: ascii.clone(), profile: None }).unwrap();
    assert_eq!((again.role == ascii, store.get(&made.id).unwrap().unwrap().role == ascii, store.list(PROJECT).unwrap()[0].role == ascii), (true, true, true));
    let other = store.create(&NewAgent { role: ascii.clone(), ..new(PROJECT, "other", "claude", None) }).unwrap();
    assert_eq!((other.role == ascii, store.get(&other.id).unwrap().unwrap().role == ascii), (true, true));
    // and every kind of character: a byte order mark, backslashes, emoji, a no-break and a zero-width space, shell characters
    let every = every_character_instructions();
    let third = store.create(&NewAgent { role: every.clone(), ..new(PROJECT, "third", "claude", None) }).unwrap();
    assert_eq!((third.role == every, store.get(&third.id).unwrap().unwrap().role == every), (true, true), "create");
    let changed = store.update(&other.id, &AgentChanges { name: "other".into(), backend: "claude".into(), model: None, role: every.clone(), profile: None }).unwrap();
    assert_eq!((changed.role == every, store.get(&other.id).unwrap().unwrap().role == every, store.list(PROJECT).unwrap().iter().filter(|a| a.role == every).count()), (true, true, 2), "update");
}

#[test]
fn the_limits_of_a_name_a_role_a_backend_a_model_and_a_project_hold_at_their_edge() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&file(&dir)).unwrap();
    let with = |name: String, backend: String, model: Option<String>, role: String| NewAgent { project: PROJECT.to_string(), name, backend, model, role, profile: None };
    let ok = |n: &str| (n.to_string(), "claude".to_string(), None::<String>, String::new());

    // a name: 128 characters is the longest (characters, not bytes)
    let (_, b, m, r) = ok("");
    assert!(store.create(&with("n".repeat(128), b.clone(), m.clone(), r.clone())).is_ok());
    assert!(matches!(store.create(&with("n".repeat(129), b.clone(), m.clone(), r.clone())), Err(AgentError::Invalid(_))));
    assert!(store.create(&with("\u{20ac}".repeat(128), b.clone(), m.clone(), r.clone())).is_ok(), "128 characters of three bytes each is a name");
    // a role (the agent's instructions): 8000 bytes is the longest; a new line and a tab are text, another control character is not
    assert!(store.create(&with("r1".into(), b.clone(), m.clone(), "x".repeat(8000))).is_ok());
    assert!(matches!(store.create(&with("r2".into(), b.clone(), m.clone(), "x".repeat(8001))), Err(AgentError::Invalid(_))));
    assert!(store.create(&with("r3".into(), b.clone(), m.clone(), "line one\n\tline two".into())).is_ok());
    assert!(store.create(&with("r5".into(), b.clone(), m.clone(), "\u{20ac}".repeat(2666))).is_ok(), "2666 characters of three bytes each is 7998 bytes");
    assert!(matches!(store.create(&with("r6".into(), b.clone(), m.clone(), "\u{20ac}".repeat(2667))), Err(AgentError::Invalid(_))), "2667 characters of three bytes each is 8001 bytes, more than 8000");
    for bad in ["bell\u{7}", "nul\u{0}", "esc\u{1b}[0m", "carriage\rreturn", "form\u{c}feed"] {
        assert!(matches!(store.create(&with("r4".into(), b.clone(), m.clone(), bad.into())), Err(AgentError::Invalid(_))), "{bad:?}");
    }
    // a backend: 64 bytes of lower-case letters, digits, - and _
    assert!(store.create(&with("b1".into(), "a".repeat(64), m.clone(), String::new())).is_ok());
    for good in ["gpt5", "my_codex", "a-b", "9lives"] {
        assert!(store.create(&with(format!("b-{good}"), good.to_string(), m.clone(), String::new())).is_ok(), "{good:?}");
    }
    for bad in ["a".repeat(65), "has space".into(), "UPPER".into(), "dots.here".into(), "".into()] {
        assert!(matches!(store.create(&with("b2".into(), bad.clone(), m.clone(), String::new())), Err(AgentError::Invalid(_))), "{bad:?}");
    }
    // a model: the letters, digits and . - _ : [ ] / the CLI is given as a name, 128 at most, nothing else
    for good in ["claude-sonnet-5-5", "gpt-5", "a.b_c:d[1m]/x", "A1", &"m".repeat(128)] {
        assert!(store.create(&with(format!("m-{}", good.len()), "claude".into(), Some(good.to_string()), String::new())).is_ok(), "{good:?}");
    }
    for bad in ["a;b", "a\"b", "a\\b", "a=b", "a$b", "a`b", "a|b", "a&b", "a<b", "a,b", "a b", "caf\u{e9}", "-x", "", &"m".repeat(129)] {
        assert!(matches!(store.create(&with("m-bad".into(), "claude".into(), Some(bad.to_string()), String::new())), Err(AgentError::Invalid(_))), "{bad:?}");
    }
    // a project: a folder string with no control characters
    for bad in ["", "C:/work\n/x", "C:/work\u{202E}/x"] {
        let attempt = store.create(&NewAgent { project: bad.to_string(), name: "p".into(), backend: "claude".into(), model: None, role: String::new(), profile: None });
        assert!(matches!(attempt, Err(AgentError::Invalid(_))), "{bad:?}");
    }
}

#[test]
fn a_model_with_marks_capitals_or_the_longest_length_is_kept_and_read_back_exactly_and_an_edit_to_a_non_name_changes_nothing() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&file(&dir)).unwrap();
    let models = ["claude-sonnet-5-5[1m]".to_string(), "a.b_c:d[1m]/x".to_string(), "Claude-Opus-5-5".to_string(), format!("{}abcdefgh", "a.b_c:d[1m]/".repeat(10))];
    for (i, model) in models.iter().enumerate() {
        let made = store.create(&NewAgent { project: PROJECT.to_string(), name: format!("a{i}"), backend: "claude".into(), model: Some(model.clone()), role: String::new(), profile: None }).unwrap();
        assert_eq!(made.model.as_deref(), Some(model.as_str()), "as made: {model}");
        assert_eq!(store.get(&made.id).unwrap().unwrap().model.as_deref(), Some(model.as_str()), "as read back: {model}");
    }
    let listed: Vec<Option<String>> = store.list(PROJECT).unwrap().into_iter().map(|a| a.model).collect();
    assert_eq!(listed, models.iter().cloned().map(Some).collect::<Vec<_>>(), "as listed");
    // an edit to a name with marks is kept exactly, and an edit to something that is not a name is refused and changes nothing
    let target = store.list(PROJECT).unwrap()[0].clone();
    let changes = |model: Option<String>| AgentChanges { name: target.name.clone(), backend: target.backend.clone(), model, role: target.role.clone(), profile: None };
    let updated = store.update(&target.id, &changes(Some(models[3].clone()))).unwrap();
    assert_eq!(updated.model.as_deref(), Some(models[3].as_str()));
    let capitals = store.update(&target.id, &changes(Some(models[2].clone()))).unwrap();
    assert_eq!(capitals.model.as_deref(), Some(models[2].as_str()), "capitals are kept by an edit");
    assert_eq!(store.get(&target.id).unwrap().unwrap().model.as_deref(), Some(models[2].as_str()), "and read back");
    for bad in ["--dangerous", "two words", "a&b", "", &"m".repeat(129)] {
        assert!(matches!(store.update(&target.id, &changes(Some(bad.to_string()))), Err(AgentError::Invalid(_))), "{bad:?}");
        assert_eq!(store.get(&target.id).unwrap().unwrap().model.as_deref(), Some(models[2].as_str()), "{bad:?} changed nothing");
    }
}

#[test]
fn removing_an_orchestrator_names_every_agent_that_answers_to_it() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&file(&dir)).unwrap();
    let lead = made(&mut store, PROJECT, "lead");
    let one = made(&mut store, PROJECT, "one");
    let two = made(&mut store, PROJECT, "two");
    store.set_orchestrator(&one.id, Some(&lead.id)).unwrap();
    store.set_orchestrator(&two.id, Some(&lead.id)).unwrap();
    let refused = store.remove(&lead.id).unwrap_err();
    assert!(matches!(&refused, AgentError::Orchestrator(why) if why.contains("one") && why.contains("two")), "the refusal names both: {refused:?}");
    store.set_orchestrator(&one.id, None).unwrap();
    assert!(matches!(store.remove(&lead.id), Err(AgentError::Orchestrator(why)) if why.contains("two") && !why.contains("one")), "one is still there");
    store.set_orchestrator(&two.id, None).unwrap();
    store.remove(&lead.id).unwrap();
}

#[test]
fn the_file_is_kept_in_write_ahead_mode_with_every_commit_synced_and_its_links_checked_by_the_file() {
    let dir = Dir::new();
    let store = AgentStore::open(&file(&dir)).unwrap();
    assert_eq!(store.settings().unwrap(), ("wal".to_string(), 2, 1));
    // and they hold for a file that already exists, opened again
    drop(store);
    assert_eq!(AgentStore::open(&file(&dir)).unwrap().settings().unwrap(), ("wal".to_string(), 2, 1));
}

#[test]
fn the_ids_of_every_agent_of_every_project_are_listed_in_the_order_they_were_made() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&file(&dir)).unwrap();
    assert!(store.ids().unwrap().is_empty());
    let first = made(&mut store, PROJECT, "writer");
    let second = made(&mut store, "C:/work/other", "writer");
    let third = made(&mut store, PROJECT, "reviewer");
    assert_eq!(store.ids().unwrap(), vec![first.id.clone(), second.id.clone(), third.id.clone()]);
    store.remove(&second.id).unwrap();
    assert_eq!(store.ids().unwrap(), vec![first.id, third.id]);
}
