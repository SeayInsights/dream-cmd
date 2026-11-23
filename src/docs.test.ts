import { describe, expect, it } from "vitest";
import adrRaw from "../docs/adr/0013-terminal-gives-the-webview-a-shell.md?raw";
import ptyCommandsRaw from "../src-tauri/src/pty/commands.rs?raw";
import gitRaw from "../src-tauri/src/commands/git.rs?raw";
import gitWatchRaw from "../src-tauri/src/commands/git_watch.rs?raw";
import fsRaw from "../src-tauri/src/commands/fs.rs?raw";
import adrIndexRaw from "../docs/adr/README.md?raw";
import adr14Raw from "../docs/adr/0014-file-access-for-the-tree-and-the-editor.md?raw";
import adr12Raw from "../docs/adr/0012-writes-to-dream-studio-policy-and-context.md?raw";
import adr17Raw from "../docs/adr/0017-session-supervisor-message-contract-and-log.md?raw";
import supervisorProtocolRawAsIs from "../src-tauri/src/supervisor/protocol.rs?raw";
import supervisorEngineRawAsIs from "../src-tauri/src/supervisor/engine.rs?raw";
import supervisorProtocolTestsRaw from "../src-tauri/tests/supervisor_protocol.rs?raw";
import supervisorLogTestsRaw from "../src-tauri/tests/supervisor_event_log.rs?raw";
import supervisorCoreTestsRaw from "../src-tauri/tests/supervisor_core.rs?raw";
import supervisorCostRaw from "../docs/measurements/2026-11-20-supervisor-log-cost.json?raw";
import supervisorMutantsRawAsIs from "../docs/measurements/2026-11-20-supervisor-mutants.txt?raw";

// A checkout with CRLF line endings (a Windows git with autocrlf, and the review lane's) and one with LF read the same here.
const lf = (text: string) => text.replace(/\r\n/g, "\n");
const supervisorProtocolRaw = lf(supervisorProtocolRawAsIs);
const supervisorEngineRaw = lf(supervisorEngineRawAsIs);
const supervisorMutantsRaw = lf(supervisorMutantsRawAsIs);

// ADR 0013 is the one place that says what a script in the webview can reach through the app's own commands, so it
// has to name every command that gives it something. config.test.ts holds the list of commands to what the sources
// declare; this holds the ADR to the same sources.
const commandNames = (source: string) => [...source.matchAll(/#\[tauri::command\]\s*pub (?:async )?fn ([a-z_]+)/g)].map((m) => m[1]);

// The ADR's own sections, by heading, so a name has to be in the section that is meant to describe it.
const section = (heading: string) => {
  const start = adrRaw.indexOf(`## ${heading}`);
  expect(start, `no "## ${heading}" section`).toBeGreaterThanOrEqual(0);
  const next = adrRaw.indexOf("\n## ", start + 1);
  return adrRaw.slice(start, next < 0 ? undefined : next);
};

describe("ADR 0013", () => {
  it("names every terminal command somewhere, and describes every git command in its Decision", () => {
    const terminal = commandNames(ptyCommandsRaw);
    const git = [...commandNames(gitRaw), ...commandNames(gitWatchRaw)];
    expect(terminal.length).toBe(5);
    expect(git.length).toBe(4);
    const decision = section("Decision");
    expect(terminal.filter((name) => !adrRaw.includes(`\`${name}\``))).toEqual([]);
    // The introduction also lists them, which is why this reads the Decision alone.
    // A command is described where it is written with its parameters, `name(`; `git_watch.rs` and the like do not count.
    expect(git.filter((name) => !decision.includes(`\`${name}(`))).toEqual([]);
  });

  it("says what the git commands let the webview read, and what they never run", () => {
    const decision = section("Decision");
    expect(decision).toMatch(/file contents?/i);
    expect(decision).toMatch(/filter\.<name>\.clean/);
    expect(decision).toMatch(/only git is started/i);
  });

  it("says the owner can trust a repository's filters, and what that changes, as the code does", () => {
    expect(adrRaw).toMatch(/`trust_filters`/);
    expect(adrRaw).toMatch(/off by default/);
    expect(adrRaw).toMatch(/stay off/);
    expect(gitRaw).toMatch(/pub fn status_trusting\(repo: &Path, trust_filters: bool\)/);
    expect(gitRaw).toMatch(/pub fn diff_trusting\(repo: &Path, path: &str, area: DiffArea, trust_filters: bool\)/);
    // the plain functions the rest of the code and the tests use are the untrusted ones
    expect(gitRaw).toMatch(/pub fn status\(repo: &Path\)[^{]*\{\s*status_trusting\(repo, false\)/);
    expect(gitRaw).toMatch(/pub fn diff\(repo: &Path, path: &str, area: DiffArea\)[^{]*\{\s*diff_trusting\(repo, path, area, false\)/);
  });

  it("says a time limit ends everything git started, as the code does", () => {
    expect(adrRaw).toMatch(/ends everything git started too/);
    expect(gitRaw).toMatch(/ProcessTree::adopt\(&child\)/);
    // every way execute ends git ends its tree: the timeout, the cap and a failed wait
    expect(gitRaw.match(/tree\.kill\(\);/g)?.length).toBe(3);
  });

  it("says reading a repository runs no hook, as the code does", () => {
    expect(adrRaw).toMatch(/hooks switched off/);
    expect(adrRaw).toMatch(/post-index-change/);
    expect(gitRaw).toContain('"core.hooksPath=/dev/null"');
  });

  it("does not claim more than the code does", () => {
    // A response names the filters it did not run only when one governs a file it lists (see filter_notice).
    expect(adrRaw).not.toMatch(/every response carries a notice/i);
    // An untracked file is served only if git lists it as untracked and not ignored (see the Untracked arm of diff).
    expect(gitRaw).toMatch(/ls-files[\s\S]{0,200}--others[\s\S]{0,200}--exclude-standard/);
    expect(adrRaw).toMatch(/--others --exclude-standard/);
  });
});

describe("ADR 0014", () => {
  const decision = (() => {
    const start = adr14Raw.indexOf("## Decision");
    return adr14Raw.slice(start, adr14Raw.indexOf("\n## ", start + 1));
  })();

  it("describes every file command in its Decision, written with its parameters", () => {
    const files = commandNames(fsRaw);
    expect(files.length).toBe(3);
    expect(files.filter((name) => !decision.includes(`\`${name}(`))).toEqual([]);
  });

  it("states the limits and the skipped folders the code has", () => {
    const constant = (name: string) => fsRaw.match(new RegExp(`const ${name}: [a-z0-9]+ = ([^;]+);`))?.[1];
    expect(constant("MAX_ENTRIES")).toBe("5000");
    expect(decision).toContain("5000 entries");
    expect(constant("MAX_SCAN")).toBe("100_000");
    expect(decision).toContain("100,000 entries");
    expect(constant("MAX_FILE_BYTES")).toBe("10 * 1024 * 1024");
    expect(decision).toContain("10 MiB");
    const skipped = [...(fsRaw.match(/const SKIPPED: \[&str; \d+\] = \[([^\]]*)\]/)?.[1] ?? "").matchAll(/"([^"]+)"/g)].map((m) => m[1]);
    expect(skipped).toEqual([".git", "node_modules", "target"]);
    expect(skipped.filter((name) => !decision.includes(`\`${name}\``))).toEqual([]);
  });

  it("says what is refused beyond a path that leaves the folder: a pipe or device, and a save over a changed file", () => {
    expect(decision).toMatch(/not a regular file or a directory/);
    expect(decision).toMatch(/named pipe/);
    expect(decision).toMatch(/`conflict`/);
    expect(fsRaw).toMatch(/it is not a regular file/);
  });

  it("says how a save tells a changed file from an unchanged one, as the code does", () => {
    expect(decision).toMatch(/hash of its bytes/);
    expect(fsRaw).toMatch(/fn content_hash/);
    expect(fsRaw).toMatch(/fn version_on_disk/);
  });

  it("is listed in the index of decisions", () => {
    expect(adrIndexRaw).toContain("(0014-file-access-for-the-tree-and-the-editor.md)");
  });
});

// ADR 0012 says how the write path was tested, in numbers that were measured (review of work order 3a5b10f0, round 2: a
// claim of test strength that did not add up was a finding). The numbers are held here so they cannot drift from the
// sentence, and so that a claim in a pull request body is also a claim in the repository, where a test can read it.
describe("ADR 0012 on the write path's tests", () => {
  const one = (text: string) => text.replace(/\s+/g, " ");
  it("gives the number of breakages and how many were caught, and says which one was not and why", () => {
    const adr = one(adr12Raw);
    expect(adr).toContain("breaking the module 47 ways");
    expect(adr).toContain("a test or the guard caught 46 of them");
    expect(adr).toContain("The 47th, removing the kill of the whole process tree on a timeout, is not caught on Windows");
    expect(adr).toContain("where the job object ends the helper anyway, and is caught on Linux");
    // the numbers add up: all but one
    expect(47 - 46).toBe(1);
  });
});

// ADR 0017 states a contract, a cost and how the code was tested. Each is held to the file it comes from (the protocol's
// source, the committed timings, the committed list of deliberate breakages), so the prose cannot drift from them, and the
// limits it declares are held word for word so that none is dropped quietly.
describe("ADR 0017", () => {
  const adr = adr17Raw.replace(/\s+/g, " ");
  const snake = (name: string) => name.replace(/([a-z])([A-Z])/g, "$1_$2").toLowerCase();
  const variants = (name: string) => {
    const start = supervisorProtocolRaw.indexOf(`pub enum ${name} {`);
    expect(start, `no enum ${name}`).toBeGreaterThanOrEqual(0);
    const end = supervisorProtocolRaw.indexOf("\n}", start);
    return [...supervisorProtocolRaw.slice(start, end).matchAll(/^ {4}([A-Z][A-Za-z]+)[ ,{]/gm)].map((m) => m[1]);
  };

  it("counts the commands and the kinds of event the contract has, and names each one", () => {
    const commands = variants("Command");
    const kinds = variants("EventKind");
    expect(commands).toHaveLength(9);
    expect(kinds).toHaveLength(11);
    expect(adr).toContain("nine commands");
    expect(adr).toContain("eleven kinds of event");
    // the two sentences that list them, in the order the source declares them
    const listed = (names: string[]) => `${names.slice(0, -1).map((n) => `\`${snake(n)}\``).join(", ")} and \`${snake(names[names.length - 1])}\``;
    expect(adr).toContain(`The commands are ${listed(commands)}.`);
    expect(adr).toContain(`The events, which are the log, are ${listed(kinds)}.`);
    expect(supervisorProtocolRaw).toContain("pub const PROTOCOL_VERSION: u32 = 1;");
    expect(adr).toContain("version 1");
  });

  it("gives the limits the code has: the size of a message and the name of a session", () => {
    expect(supervisorEngineRaw).toContain("pub const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;");
    expect(supervisorEngineRaw).toContain("const MAX_ID_BYTES: usize = 128;");
    expect(supervisorEngineRaw).toContain("pub const MAX_FIELD_BYTES: usize = 4096;");
    expect(supervisorEngineRaw).toContain("pub const MAX_REQUEST_BYTES: usize = MAX_MESSAGE_BYTES + 64 * 1024;");
    expect(adr).toContain("a request is at most 4 MiB and 64 KiB; a message is at most 4 MiB");
    expect(adr).toContain("1 to 4096 bytes with no control character");
    expect(adr).toContain("1 to 128 letters, digits, dots, dashes or underscores");
    expect(adr).toContain("or text over 4 MiB, or a request id or tool name over 4096 bytes");
    expect(adr).toContain("A failure's reason is cut to 4096 bytes");
  });

  it("gives the cost it measured, as the committed timings give it", () => {
    const record = JSON.parse(supervisorCostRaw) as {
      events_of_200_bytes_appended_one_at_a_time_three_runs_each_on_a_new_log: number[][];
      events_of_200_bytes_appended_to_a_session_of_150000: number[];
      log_of_20000_events: { file_bytes: number; event_log_open_us: number; read_10000_event_session_us: number; supervisor_open_us_first_then_four_more: number[] };
    };
    const ms = (us: number) => (Math.round(us / 100) / 10).toFixed(1);
    const medianOf = (values: number[]) => {
      const sorted = [...values].sort((a, b) => a - b);
      const mid = sorted.length / 2;
      return sorted.length % 2 === 0 ? (sorted[mid - 1] + sorted[mid]) / 2 : sorted[Math.floor(mid)];
    };
    const fresh = record.events_of_200_bytes_appended_one_at_a_time_three_runs_each_on_a_new_log;
    expect(fresh).toHaveLength(3);
    for (const run of fresh) expect(run).toHaveLength(2000);
    const medians = fresh.map(medianOf);
    const slowest = Math.max(...fresh.flat());
    expect(adr).toContain(`the medians are ${ms(medians[0])} ms, ${ms(medians[1])} ms and ${ms(medians[2])} ms and the slowest of the 6000 is ${ms(slowest)} ms`);
    expect(adr).toContain(`about ${Math.round(1e6 / Math.max(...medians) / 10) * 10} to ${Math.round(1e6 / Math.min(...medians) / 10) * 10} events a second`);
    // a session that already held 150,000 events: two kinds of append, split at a millisecond
    const long = record.events_of_200_bytes_appended_to_a_session_of_150000;
    expect(long).toHaveLength(2000);
    const slow = long.filter((x) => x >= 1000);
    const fast = long.filter((x) => x < 1000);
    const firstFast = long.findIndex((x) => x < 1000);
    expect(adr).toContain(`${slow.length} of 2000 appends took 1 ms or more (median ${ms(medianOf(slow))} ms, as slow as on a new log) and the other ${fast.length.toLocaleString("en-US")} took a median of ${ms(medianOf(fast))} ms`);
    expect(adr).toContain(`(the first ${firstFast} were all slow)`);
    expect(long.slice(0, firstFast).every((x) => x >= 1000)).toBe(true);
    // the slow kind in the long session is as slow as the appends on a new log, which is what "no longer costs more as the session grows" rests on
    expect(medianOf(slow)).toBeLessThan(1.25 * Math.max(...medians));
    expect(medianOf(slow)).toBeGreaterThan(0.75 * Math.min(...medians));
    // the first append by a handle counts the session once: it is the long run's first timing, and the ADR says so
    expect(adr).toContain(`it took ${ms(long[0])} ms for this one`);
    expect(long[0]).toBeGreaterThan(3 * medianOf(slow));
    const log = record.log_of_20000_events;
    const opens = log.supervisor_open_us_first_then_four_more;
    expect(opens).toHaveLength(5);
    expect(adr).toContain(`${log.file_bytes.toLocaleString("en-US")} bytes`);
    expect(adr).toContain(`the log opens in ${ms(log.event_log_open_us)} ms`);
    expect(adr).toContain(`a 10,000-event session reads in ${ms(log.read_10000_event_session_us)} ms`);
    expect(adr).toContain(`the supervisor opens, replaying all of it, in ${ms(Math.min(...opens))} to ${ms(Math.max(...opens))} ms`);
  });

  it("gives how many deliberate breakages were tried and caught, and says why the others are not", () => {
    const rows = supervisorMutantsRaw.split("\n").filter((l) => /^(KILLED|EQUIVALENT|SURVIVED|ERROR)\t/.test(l));
    const count = (status: string) => rows.filter((l) => l.startsWith(`${status}\t`)).length;
    expect(rows).toHaveLength(112);
    expect(count("KILLED")).toBe(111);
    expect(count("EQUIVALENT")).toBe(1);
    expect(count("SURVIVED") + count("ERROR")).toBe(0);
    expect(adr).toContain("112 deliberate breakages");
    expect(adr).toContain("a test failed for 111 of them");
    expect(adr).toContain("the other one changes nothing the code can do: re-suspending a suspended session on open, which the protocol rule refuses anyway");
    // the one called equivalent is the one the record names
    expect(rows.filter((l) => l.startsWith("EQUIVALENT\t")).map((l) => l.split("\t")[1])).toEqual(["a suspended session is suspended again on open"]);
    // and the first list's mistake is owned, with what it was
    expect(adr).toContain("A first list of 39 called two breakages equivalent and the review's first round showed that one of them, the generation count in `take_backend`, was not");
  });

  it("gives the counts of tests and races it states, as the test files have them", () => {
    const count = (raw: string, needle: string) => raw.split(needle).length - 1;
    const core = count(supervisorCoreTestsRaw, "#[test]");
    const ignored = count(supervisorCoreTestsRaw, "#[ignore]");
    expect(count(supervisorProtocolTestsRaw, "#[test]")).toBe(11);
    expect(count(supervisorLogTestsRaw, "#[test]")).toBe(23);
    expect(ignored).toBe(1); // the cost measurement, run by hand
    expect(adr).toContain("supervisor_protocol.rs` (11 tests)");
    expect(adr).toContain("supervisor_event_log.rs` (23, including");
    expect(adr).toContain(`supervisor_core.rs\` (${core - ignored}, through the loopback`);
    // the race it names: twenty rounds of two copies beginning one name
    expect(supervisorCoreTestsRaw).toContain("for round in 0..20 {");
    expect(adr).toContain("a test runs 20 races");
  });

  it("holds the limits it declares, word for word", () => {
    for (const hedge of [
      "is not tamper-evident",
      "One supervisor per log file, which nothing enforces yet",
      "work order 99873f25",
      "The contract carries no caller",
      "No Tauri command passes JSON to the supervisor in this change",
      "No cap on warm sessions",
      "Nothing but the loopback reaches it",
      "A backend must not record every streamed text delta",
      "The figures are for the synchronous setting and were not compared with a faster one",
      "Measured in a release build, on this machine (Windows 11, local disk), in one sitting",
      "why the machine got faster was not investigated",
      "Sessions share one lock across the log's append, so a log another writer holds stalls every command",
      "a review measured 9.7 s for `list_sessions`",
      "A hole made by hand after a handle has appended to a session is found by the next read and the next open",
      "Nothing tests a power cut or the suspend-on-open failing to write",
      "also lets any sender choose the `backend`",
      "it does not make it supported",
      "the error returned by a call to a replaced backend failed the backend that had replaced it",
      "Two pieces of code that this list showed no test could need were removed instead of being called redundant",
      "it now waits for the stop",
      "so it cannot fail the backend that replaced it",
      "cannot leave a process running for a session that is over",
      "no command waits behind a delivery except another message to the same session",
      "while the joiners, direction marks and emoji presentation selectors that real names need (U+200C to U+200F, U+061C, U+FE0E and U+FE0F: Persian, emoji sequences, Hebrew, Arabic) are allowed",
      "the marks are a list of ranges and not a property, so a character Unicode adds later passes until it is added",
      "the variation selectors other than the two emoji presentation selectors, and the tag characters, which carry text that is not shown), while the joiners",
      "so a process may be started and stopped at once for a session that changed in the moment before its start",
      "my test harness left a temporary directory behind for every test on Windows",
      "the rule for invisible marks is narrowed to the ones that mislead a viewer",
      "showed that the sentence about invisible marks promised more than the code did",
      "and the allowed marks are held as firmly as the refused ones"
    ]) {
      expect(adr, hedge).toContain(hedge);
    }
  });

  it("is listed in the index of decisions and settles ADR 0012's open point as the owner decided", () => {
    expect(adrIndexRaw).toContain("[0017](0017-session-supervisor-message-contract-and-log.md)");
    expect(adr).toContain("Status: proposed (2026-11-20)");
    expect(adr).toContain("Dream Command's own database");
  });
});
