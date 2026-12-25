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
import adr18Raw from "../docs/adr/0018-claude-backend-over-stream-json.md?raw";
import claudeHooksRealRawAsIs from "../src-tauri/tests/claude_hooks_real.rs?raw";
import claudeStreamSrcAsIs from "../src-tauri/src/supervisor/claude/stream.rs?raw";
import claudeLaunchSrcAsIs from "../src-tauri/src/supervisor/claude/launch.rs?raw";
import claudeBatchSrcAsIs from "../src-tauri/src/supervisor/claude/batch.rs?raw";
import claudeBackendSrcAsIs from "../src-tauri/src/supervisor/claude/backend.rs?raw";
import claudeStreamTestsRaw from "../src-tauri/tests/claude_stream.rs?raw";
import claudeLaunchTestsRaw from "../src-tauri/tests/claude_launch.rs?raw";
import claudeBackendTestsRaw from "../src-tauri/tests/claude_backend.rs?raw";
import claudeDeathTestsRaw from "../src-tauri/tests/claude_app_death.rs?raw";
import claudeRealTestsRaw from "../src-tauri/tests/claude_real.rs?raw";
import claudeRecordRaw from "../docs/measurements/2026-11-23-claude-backend.json?raw";
import claudeMutantsRawAsIs from "../docs/measurements/2026-11-23-claude-backend-mutants.txt?raw";
import claudeMutantScriptRawAsIs from "../scripts/mutate-claude-backend.py?raw";
import claudeHostExampleRaw from "../src-tauri/examples/claude_host.rs?raw";
import claudeRecordScriptRaw from "../scripts/record-claude-stream.mjs?raw";
import adr19Raw from "../docs/adr/0019-approval-gate-v1.md?raw";
import adr20Raw from "../docs/adr/0020-codex-backend-over-app-server.md?raw";
import adr21Raw from "../docs/adr/0021-agents-per-project.md?raw";
import adr22Raw from "../docs/adr/0022-handoffs-between-agents.md?raw";
import adr23Raw from "../docs/adr/0023-connections-and-the-tool-gateway.md?raw";
import handoffDeliveryRaw from "../src-tauri/src/handoffs/delivery.rs?raw";
import handoffMutantsRaw from "../docs/measurements/2026-12-16-handoffs-mutants.txt?raw";
import handoffPanelMutantsRaw from "../docs/measurements/2026-12-17-handoffs-panel-mutants.txt?raw";
import handoffHostMutantsRaw from "../docs/measurements/2026-12-17-handoffs-host-mutants.txt?raw";
import agentsSrcAsIs from "../src-tauri/src/agents/mod.rs?raw";
import agentsTestsRawAsIs from "../src-tauri/tests/agents_store.rs?raw";
import routerSrcAsIs from "../src-tauri/src/supervisor/router.rs?raw";
import eventLogSrcAsIs from "../src-tauri/src/supervisor/event_log.rs?raw";
import agentsMutantsRawAsIs from "../docs/measurements/2026-12-15-agents-mutants.txt?raw";
import agentsMutantScriptRawAsIs from "../scripts/mutate-agents.py?raw";
import appSupervisorTestsRawAsIs from "../src-tauri/tests/app_supervisor.rs?raw";
import codexRealTestsRawAsIs from "../src-tauri/tests/codex_real.rs?raw";
import codexTeeRawAsIs from "../src-tauri/examples/codex_tee.rs?raw";
import codexBackendTestsRawAsIs from "../src-tauri/tests/codex_backend.rs?raw";
import codexBackendSrcAsIs from "../src-tauri/src/supervisor/codex/backend.rs?raw";
import codexLaunchSrcAsIs from "../src-tauri/src/supervisor/codex/launch.rs?raw";
import codexProtocolSrcAsIs from "../src-tauri/src/supervisor/codex/protocol.rs?raw";
import codexMutantsRawAsIs from "../docs/measurements/2026-12-13-codex-backend-mutants.txt?raw";
import codexMutantScriptRawAsIs from "../scripts/mutate-codex-backend.py?raw";
import enforcementMutantsRawAsIs from "../docs/measurements/2026-12-14-enforcement-proof-mutants.txt?raw";
import enforcementMutantScriptRawAsIs from "../scripts/mutate-enforcement-proof.py?raw";
import enforcementProofSrcAsIs from "../src-tauri/tests/enforcement_proof.rs?raw";
import backendTraitSrcAsIs from "../src-tauri/src/supervisor/backend.rs?raw";
import gateMutantsRawAsIs from "../docs/measurements/2026-12-04-approval-gate-mutants.txt?raw";
import gateMutantScriptRawAsIs from "../scripts/mutate-gate.py?raw";
import adr15Raw from "../docs/adr/0015-audit-log-owned-by-dream-command.md?raw";
import gatePolicySrcAsIs from "../src-tauri/src/gate/policy.rs?raw";
import gateStoreSrcAsIs from "../src-tauri/src/gate/store.rs?raw";
import gateModSrcAsIs from "../src-tauri/src/gate/mod.rs?raw";
import sessionsCommandsRaw from "../src-tauri/src/commands/sessions.rs?raw";
import agentsCommandsRaw from "../src-tauri/src/commands/agents.rs?raw";
import appSupervisorRaw from "../src-tauri/src/app_supervisor.rs?raw";
import libRaw from "../src-tauri/src/lib.rs?raw";
import approvalSrcAsIs from "../src-tauri/src/supervisor/approval.rs?raw";
import auditLogSrcAsIs from "../src-tauri/src/commands/audit_log.rs?raw";

// the folder of the CLI's recorded lines, by the names of its files (the contents are not wanted here)
const claudeFixtureFiles = import.meta.glob("../src-tauri/tests/fixtures/claude/*.jsonl", { query: "?raw", import: "default", eager: true });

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
    expect(commands).toHaveLength(10);
    expect(kinds).toHaveLength(14);
    expect(adr).toContain("ten commands");
    expect(adr).toContain("fourteen kinds of event");
    // what the decision had when it was made, and who added the rest
    expect(adr).toContain("This decision had nine commands and twelve kinds of event when it was made; work order 8aba9518 added `allow_always` and `approval_decided`");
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

  it("keeps the validation snapshot while allowing later event-log tests", () => {
    const count = (raw: string, needle: string) => raw.split(needle).length - 1;
    const core = count(supervisorCoreTestsRaw, "#[test]");
    const ignored = count(supervisorCoreTestsRaw, "#[ignore]");
    expect(count(supervisorProtocolTestsRaw, "#[test]")).toBe(13);
    expect(count(supervisorLogTestsRaw, "#[test]")).toBeGreaterThanOrEqual(27);
    expect(ignored).toBe(1); // the cost measurement, run by hand
    expect(adr).toContain("supervisor_protocol.rs` (13 tests: 11 when this was made, one added by work order 8aba9518 for the scope word of an allow always, and one by work order 46af24d5 for the agent and the model a start may name)");
    expect(adr).toContain("supervisor_event_log.rs` (27 when this decision was validated; later conversation-store tests add to that count, including");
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

// ADR 0018 states constants, figures and counts. Each is held to the file it comes from, and the limits it declares are
// held word for word so that none is dropped quietly.
describe("ADR 0018", () => {
  const adr = lf(adr18Raw).replace(/\s+/g, " ");
  const stream = lf(claudeStreamSrcAsIs);
  const launch = lf(claudeLaunchSrcAsIs);
  const batch = lf(claudeBatchSrcAsIs);
  const backend = lf(claudeBackendSrcAsIs);
  const count = (raw: string, needle: string) => raw.split(needle).length - 1;

  it("holds the evidence it names: every fixture is read by a test, the files named are there, and the counts the pull request gives are true", () => {
    const fixtures = Object.keys(claudeFixtureFiles).map((p) => p.split("/").pop() as string);
    // "11 recordings" (the pull request) and "claude_stream.rs reads every line of every fixture" (this ADR)
    expect(fixtures).toHaveLength(11);
    // "every line of every fixture": each one is named, and each one is in the list the every-line tests go through
    const streamTests = lf(claudeStreamTestsRaw);
    const listed = streamTests.slice(streamTests.indexOf("fn all_fixtures()"), streamTests.indexOf("fn classify_all("));
    // the entries as they are written, a line at a time: a line that is a comment is no entry, and each entry's constant must be
    // declared as the include of that very fixture (a constant of another fixture, or of none, reads nothing of this one)
    const entries = listed.split("\n").filter((l) => !l.trim().startsWith("//")).flatMap((l) => {
      const m = /^\s*\("([a-z-]+)", ([A-Z_]+)\),\s*$/.exec(l);
      return m ? [{ stem: m[1], constant: m[2] }] : [];
    });
    const declaredAs = (constant: string) => new RegExp(`^const ${constant}: &str = include_str!\\("fixtures/claude/([a-z-]+)\\.jsonl"\\);$`, "m").exec(streamTests)?.[1];
    expect(entries.map((e) => e.stem).sort(), "the list of claude_stream.rs the every-line tests go through, as the fixtures folder has it").toEqual(fixtures.map((f) => f.replace(/\.jsonl$/, "")).sort());
    for (const e of entries) {
      expect(declaredAs(e.constant), `the entry ${e.stem} of that list is read through ${e.constant}, which is not the include of ${e.stem}`).toBe(e.stem);
    }
    for (const name of fixtures) {
      expect(streamTests, `no test of claude_stream.rs reads the fixture ${name}`).toContain(`fixtures/claude/${name}`);
    }
    // the two files the Evidence names besides the sources
    expect(claudeHostExampleRaw.length).toBeGreaterThan(0);
    expect(claudeRecordScriptRaw.length).toBeGreaterThan(0);
    // "ADR 0018 lists ten observations" (the pull request): the numbered list of what the CLI was seen to do
    const raw = lf(adr18Raw);
    const seen = raw.slice(raw.indexOf("## What the CLI was seen to do"), raw.indexOf("## Decision"));
    const numbers = [...seen.matchAll(/^(\d+)\. \*\*/gm)].map((m) => Number(m[1]));
    expect(numbers).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
  });

  it("gives the constants the code has", () => {
    expect(stream).toContain("pub const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;");
    expect(adr).toContain("A line over 16 MiB fails the session");
    expect(stream).toContain("pub const MAX_REASON_BYTES: usize = 1000;");
    expect(adr).toContain("cut to 1000 bytes on a character boundary");
    expect(batch).toContain("pub const WINDOW: Duration = Duration::from_millis(50);");
    expect(batch).toContain("pub const MAX_BATCH_BYTES: usize = 16 * 1024;");
    expect(adr).toContain("words that follow within 50 ms are held and go out together when the window ends, or when they reach 16 KiB");
    expect(backend).toContain("const CONTROL_WAIT: Duration = Duration::from_secs(5);");
    expect(adr).toContain("waits at most 5 s for its line to be taken");
    expect(backend).toContain("const STDERR_TAIL: usize = 3500;");
    expect(adr).toContain("the last 3,500 bytes of what it wrote to stderr");
    expect(backend).toContain("const READER_GRACE: Duration = Duration::from_secs(2);");
    expect(adr).toContain("the readers are given at most 2 seconds");
    expect(launch).toContain("probe_timeout: Duration::from_secs(30)");
    expect(adr).toContain("The question is bounded: 30 seconds");
    expect(launch).toContain('b"dream-command/claude-session/v1/"');
    expect(adr).toContain("`dream-command/claude-session/v1/`");
    expect(backend).toContain('pub const BACKEND_NAME: &str = "claude";');
  });

  it("gives the arguments the code builds, and none that loosens a check", () => {
    for (const flag of ["-p", "--input-format", "--output-format", "--verbose", "--include-partial-messages", "--session-id", "--resume", "--permission-prompts", "--permission-prompt-tool"]) {
      expect(launch, flag).toContain(`"${flag}"`);
      expect(adr, flag).toContain(flag);
    }
    expect(launch).not.toMatch(/dangerously|bypass|no-session-persistence|"--permission-mode"/);
  });

  it("names the host variables the code removes and the owner's configuration it keeps", () => {
    const markers = [...launch.matchAll(/^ {4}"(CLAUDE[A-Z_]*)",$/gm)].map((m) => m[1]);
    expect(markers).toHaveLength(18);
    expect(launch).toContain("const SESSION_MARKERS: [&str; 18] = [");
    expect(adr).toContain("without the sixteen variables the spike found set in a child of Claude Code");
    for (const prefix of ["CLAUDE_AGENT_SDK_", "CLAUDE_CODE_SESSION_", "CLAUDE_CODE_MESSAGING_", "CLAUDE_CODE_CHILD_"]) {
      expect(launch, prefix).toContain(`"${prefix}"`);
      expect(adr, prefix).toContain(`\`${prefix}\``);
    }
    expect(launch).toContain("const SESSION_MARKER_PREFIXES: [&str; 4] = [");
    // two more by exact name, seen in the environment the app was started from, and not as the families they belong to (the CLI reads other names of those families, which are kept as before: work order 9de0f913)
    for (const name of ["CLAUDE_CODE_HOST_HONORS_DEFAULT_TO_NO_IN_DIFF", "CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS"]) {
      expect(markers, name).toContain(name);
      expect(adr, name).toContain(`\`${name}\``);
    }
    for (const family of ["CLAUDE_CODE_HOST_", "CLAUDE_CODE_STARTER_"]) {
      expect(launch).not.toContain(`"${family}"`);
    }
    expect(adr).toContain("the record of the code of work order 5180c9e9");
    // the owner's configuration is not on the list, and the ADR says it is kept
    for (const kept of ["CLAUDE_CONFIG_DIR", "CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_GIT_BASH_PATH"]) {
      expect(markers, kept).not.toContain(kept);
      expect(adr, kept).toContain(kept);
    }
  });

  it("gives the figures it measured, as the committed record gives them", () => {
    type Run = { start_ms: number; resume_with_history_ms: number; resume_without_history_ms: number; long_reply_ms: number; long_reply_bytes: number; long_reply_agent_text_events: number; owner_settings_turn_ms: number; isolated_turn_ms: number };
    const record = JSON.parse(claudeRecordRaw) as { claude_version: string; idle: { lines_before_any_input: number[]; exit_code_when_input_closed: number[]; waited_ms: number }; runs: Run[] };
    const runs = record.runs;
    expect(runs).toHaveLength(3);
    const n = (x: number) => x.toLocaleString("en-US");
    const range = (pick: (r: Run) => number) => `${n(Math.min(...runs.map(pick)))} to ${n(Math.max(...runs.map(pick)))}`;
    expect(record.claude_version).toBe("2.1.330 (Claude Code)");
    expect(new Set(runs.map((r) => r.start_ms)).size).toBe(1);
    expect(adr).toContain(`the CLI prints nothing until it has input) took ${runs[0].start_ms} ms in each run`);
    expect(adr).toContain(`${range((r) => r.resume_with_history_ms)} ms for a session with history and ${range((r) => r.resume_without_history_ms)} ms for one without`);
    const bytes = new Set(runs.map((r) => r.long_reply_bytes));
    expect(bytes.size).toBe(1);
    expect(adr).toContain(`(${n([...bytes][0])} bytes), took ${range((r) => r.long_reply_ms)} ms and reached the log as ${range((r) => r.long_reply_agent_text_events)} \`agent_text\` events`);
    for (const r of runs) {
      const every = r.long_reply_ms / r.long_reply_agent_text_events;
      expect(every).toBeGreaterThan(55);
      expect(every).toBeLessThan(65);
      expect(r.long_reply_agent_text_events).toBeLessThanOrEqual(r.long_reply_ms / 50 + 3);
    }
    expect(adr).toContain("about one event every 60 ms");
    expect(adr).toContain(`took ${range((r) => r.isolated_turn_ms)} ms with project-only settings and **${range((r) => r.owner_settings_turn_ms)} ms with the owner's own settings and hooks** (${((xs) => `${xs.slice(0, -1).join(", ")} and ${xs[xs.length - 1]}`)(runs.map((r) => n(r.owner_settings_turn_ms)))})`);
    // what is said of the idle CLI
    expect(record.idle.lines_before_any_input.every((x) => x === 0)).toBe(true);
    expect(record.idle.exit_code_when_input_closed.every((x) => x === 0)).toBe(true);
    expect(adr).toContain("it printed no line in 1.5 s and ended with exit code 0 when its input was closed");
    expect(record.idle.waited_ms).toBe(1500);
  });

  it("gives how many deliberate breakages were tried, and that a test failed for every one", () => {
    const rows = lf(claudeMutantsRawAsIs).split("\n").filter((l) => /^(KILLED|KILLED-TIMEOUT|SURVIVED|ERROR)\t/.test(l));
    const n = (status: string) => rows.filter((l) => l.startsWith(`${status}\t`)).length;
    expect(rows).toHaveLength(182);
    expect(n("KILLED")).toBe(182);
    expect(n("KILLED-TIMEOUT") + n("SURVIVED") + n("ERROR")).toBe(0);
    expect(adr).toContain("**182 deliberate breakages**");
    expect(adr).toContain("**a test failed for every one**");
    // the seven that survived once are named on their rows, in the order of the list
    expect(rows.filter((l) => l.includes("[first survived")).map((l) => l.split("\t")[1].split(" [")[0])).toEqual([
      "a cut can fall inside a character",
      "a tool with an empty name is asked about",
      "requests waiting when a turn ends are still waiting",
      "a withdrawn request is still waiting",
      "a stopped backend goes on saying what its process says",
      "words held are lost when the backend fails",
      "the stderr is cut before its control characters are replaced",
      "the value after a name and a colon with no quotes is kept",
      "the partial word at the cut to what is shown is shown"
    ]);
    expect(adr).toContain("Nine of the 182 survived their first run or a replay");
    // the row that survived a second time is one of the nine, not a tenth: the ADR, the record's header and its annotated rows agree on that
    expect(adr).toContain("One of the nine, the removal of the flush of held words when the backend fails, survived a second time, once in 23 runs on a loaded Linux host");
    expect(adr).not.toContain("One more survived");
    // the two rows on a value's mask are named for the branch each breaks: the colon of a JSON key is a word of its own and is held by the spaced-sign row
    expect(adr).toContain("after a spaced equals sign or the colon of a JSON key and after a name and a colon with no quotes");
    expect(lf(claudeMutantScriptRawAsIs)).not.toContain("the value after a JSON key is kept");
    // a row's label says what its breakage does: three that said the behaviour that is right, or only part of what breaks, were renamed
    for (const label of [
      "an answer to a request the CLI withdrew is refused as one that is not waiting and not as withdrawn",
      "a text is cut from the back and its front kept",
      "the value after a spaced equals sign or after the colon of a JSON key is kept"
    ]) {
      expect(lf(claudeMutantScriptRawAsIs)).toContain(`"${label}")`);
      expect(lf(claudeMutantsRawAsIs)).toContain(`KILLED\t${label}\n`);
    }
    for (const old of ["an answer to a request the CLI withdrew is refused\n", "the end of a text is cut from the front", "the value after a spaced equals sign is kept"]) {
      expect(lf(claudeMutantsRawAsIs)).not.toContain(old);
    }
    const firstSurvivedRows = lf(claudeMutantsRawAsIs).split("\n").filter((l) => l.includes("[first survived"));
    expect(firstSurvivedRows.length).toBe(9);
    expect(firstSurvivedRows.filter((l) => l.includes("once in 23 runs on a loaded Linux host")).map((l) => l.split("	")[1].split(" [first survived")[0])).toEqual(["words held are lost when the backend fails"]);
    expect(lf(claudeMutantsRawAsIs)).toContain("Nine rows survived their first run or a replay (one of them twice)");
    expect(adr).toContain("a unit test of `Pump::fail`, in `backend.rs`, now holds it with a time of its own and no process");
    expect(backend).toContain("fn a_failure_says_the_words_held_before_it_says_the_failure()");
    expect(claudeMutantScriptRawAsIs).toContain('TESTS = "--lib --test claude_stream');
    // the record's header names the targets the script runs, all of them and no other: it says what the rows were tried against
    const targets = /^TESTS = "([^"]+)"$/m.exec(lf(claudeMutantScriptRawAsIs))?.[1] ?? "";
    const ran = targets.split("--").filter(Boolean).map((t) => t.trim()).map((t) => (t === "lib" ? "the crate's own tests (--lib)" : t.replace(/^test /, "")));
    const header = lf(claudeMutantsRawAsIs).split("\n").filter((l) => l.startsWith("#")).join(" ").replace(/\s+/g, " ").replace(/# /g, "");
    const named = header.slice(header.indexOf("each tried once against ") + "each tried once against ".length, header.indexOf(", all against the final code")).replace(" and ", ", ").split(", ").map((t) => t.trim());
    expect(named, "the targets the record's header names, as the script's TESTS line has them").toEqual(ran);
    for (const step of ["it was 74 at first; after the review's first round 11 were restated and 18 added (92)", "after the second, 4 were added (96)", "after the third, 2 were added (98)", "after the fourth, 1 was added (99)", "after the grader at close, 3 were added (102)", "after the seventh round, 1 was added (103)", "after the grader's second run at close, 4 were added (107)", "after the review's tenth round, 5 were added (112)", "after the review's eleventh round, 5 were added (117)", "after the review's twelfth round, 6 were added (123)", "after the review's thirteenth round, 6 were added (129)", "after the review's fourteenth round, 10 were added (139)", "at the close grader's third run, 23 were added (162) and two were restated for the new code", "after the review's sixteenth round, 3 were added (165)", "after its seventeenth round, 2 were added (167)", "after its eighteenth round, 2 were added (169)", "after its nineteenth round, 2 were added (171)", "after its twentieth round, 3 were added (174)", "after its twenty-first round, 4 were added (178)", "after its twenty-third round, 2 were added (180)", "after its twenty-fourth round, 2 were added (182)"]) {
      expect(adr, step).toContain(step);
    }
    expect(adr).toContain("those five were hangs in my tests and not in the code");
  });

  it("holds a record of breakages whose rows are the rows of the script that makes it", () => {
    // the review's twelfth round found a record of 117 rows made by a script that held 112: each row is one `m(...)` of the script,
    // in its order, and the last quoted word of the call is the row's name
    const labels = lf(claudeMutantScriptRawAsIs)
      .split("\n")
      .filter((l) => l.startsWith("m("))
      .map((l) => {
        const hit = /, (?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)")\)$/.exec(l);
        expect(hit, l.slice(0, 80)).not.toBeNull();
        return (hit![1] ?? hit![2]).replace(/\\'/g, "'");
      });
    const rows = lf(claudeMutantsRawAsIs)
      .split("\n")
      .filter((l) => /^(KILLED|KILLED-TIMEOUT|SURVIVED|ERROR)\t/.test(l))
      .map((l) => l.split("\t")[1].split(" [first survived")[0]);
    expect(labels.length).toBeGreaterThan(100);
    expect(rows).toEqual(labels);
  });

  it("gives the counts of tests it states, as the test files have them", () => {
    expect(count(claudeStreamTestsRaw, "#[test]")).toBe(36);
    expect(count(claudeLaunchTestsRaw, "#[test]")).toBe(28);
    expect(count(claudeBackendTestsRaw, "#[test]")).toBe(77);
    expect(count(claudeDeathTestsRaw, "#[test]")).toBe(2);
    expect(count(claudeRealTestsRaw, "#[test]")).toBe(12);
    expect(count(claudeRealTestsRaw, "#[ignore")).toBe(12);
    // a test that is counted but ignored does not run: the files whose count the ADR gives as all running have no ignore in them
    // (the ones that have are `claude_real.rs`, above, and `supervisor_core.rs`, below, which gives its count less its ignored)
    for (const [name, raw] of [["claude_stream.rs", claudeStreamTestsRaw], ["claude_launch.rs", claudeLaunchTestsRaw], ["claude_backend.rs", claudeBackendTestsRaw], ["claude_app_death.rs", claudeDeathTestsRaw], ["supervisor_protocol.rs", supervisorProtocolTestsRaw]] as const) {
      expect(count(raw, "#[ignore"), `${name} has a test that is counted and does not run`).toBe(0);
      // and a test is a `#[test]` alone on a line at the start of it, with the `fn` on the next line, and no other attribute stands
      // at the start of a line in these files: a commented `#[test]`, a `#[cfg(..)]` or `#[cfg_attr(..)]` over a test, an attribute
      // between the two lines, or a test indented inside a module is not counted and so shows as a count that differs from the text's
      const lines = lf(raw).split("\n");
      const tests = lines.flatMap((l, i) => (l === "#[test]" ? [lines[i + 1]] : []));
      expect(tests.filter((next) => /^(async )?fn \w+\(/.test(next ?? "")).length, `${name}: a #[test] that is not followed by its fn`).toBe(count(raw, "#[test]"));
      expect(tests.length, `${name}: a #[test] that is commented, indented or not alone on its line`).toBe(count(raw, "#[test]"));
      // the two tests of `claude_app_death.rs` are Windows-only and the ADR says so: `#[cfg(windows)]` is allowed there, over a `#[test]`
      const windowsOnly = name === "claude_app_death.rs" ? lines.flatMap((l, i) => (l === "#[cfg(windows)]" && lines[i + 1] === "#[test]" ? [l] : [])) : [];
      expect(windowsOnly, `${name}: the tests the ADR gives as Windows-only`).toHaveLength(name === "claude_app_death.rs" ? 2 : 0);
      const others = lines.filter((l, i) => l.startsWith("#[") && l !== "#[test]" && !(name === "claude_app_death.rs" && l === "#[cfg(windows)]" && lines[i + 1] === "#[test]"));
      expect(others, `${name}: an attribute at the start of a line besides #[test]`).toEqual([]);
      // an attribute above a `#[test]` may be indented, so the line before each one is looked at too: it is no attribute (but the
      // allowed `#[cfg(windows)]`)
      const above = lines.flatMap((l, i) => (l === "#[test]" && lines[i - 1]?.trimStart().startsWith("#[") && !(name === "claude_app_death.rs" && lines[i - 1] === "#[cfg(windows)]") ? [lines[i - 1]] : []));
      expect(above, `${name}: an attribute above a #[test]`).toEqual([]);
      // a test is not put in a block that is never built (a `macro_rules!` never invoked, a raw string) by a line before it that opens one:
      // what stands above a `#[test]` is a blank line, a closing brace, a comment or the allowed `cfg(windows)`
      const opened = lines.flatMap((l, i) => (l === "#[test]" && !(lines[i - 1] === "" || lines[i - 1] === "}" || lines[i - 1].startsWith("//") || (name === "claude_app_death.rs" && lines[i - 1] === "#[cfg(windows)]")) ? [lines[i - 1]] : []));
      expect(opened, `${name}: a line above a #[test] that may open a block`).toEqual([]);
      expect(lf(raw), `${name}: a macro`).not.toContain("macro_rules!");
      // nor does a block comment take tests out, nor an inner attribute (`#![cfg(..)]`) take the whole file out: the only one is the
      // `allow` of `claude_app_death.rs`, which leaves what is compiled as it is
      expect(lf(raw), `${name}: a block comment`).not.toContain("/*");
      expect(lines.filter((l) => l.trimStart().startsWith("#!")), `${name}: an inner attribute`).toEqual(name === "claude_app_death.rs" ? ["#![allow(unused_imports, dead_code)] // the tests are Windows-only: on Unix nothing here is used"] : []);
    }
    expect(count(supervisorProtocolTestsRaw, "#[test]")).toBe(13);
    expect(count(supervisorCoreTestsRaw, "#[test]") - count(supervisorCoreTestsRaw, "#[ignore]")).toBe(55);
    for (const sentence of ["`claude_stream.rs` (36,", "`claude_launch.rs` (25 when this was written, 28 now: work order e65420ef added one and work order 9cb86e49 two;", "`claude_backend.rs` (73 when this was written, 77 now: work order 9cb86e49 added four;", "`claude_app_death.rs` (2,", "`claude_real.rs` (11 when this was written, 12 now: work order 9cb86e49 added one; ignored", "`supervisor_protocol.rs` had 11 tests when this was written (13 now: work order 8aba9518 added one and work order 46af24d5 another) and `supervisor_core.rs` has 55", "are what `cargo test` printed for each file at the commit the review last ran, on Windows and on Linux the same but for `claude_app_death.rs`, whose two tests run on Windows only", "the five files whose tests all run where they run", "and that is a tripwire and not a proof"]) {
      expect(adr, sentence).toContain(sentence);
    }
  });

  it("changes ADR 0017's rules where ADR 0017 says they changed", () => {
    expect(lf(supervisorProtocolRawAsIs)).toContain("(EventKind::MessageSent { .. }, Idle) => Some(Running),");
    expect(lf(supervisorProtocolRawAsIs)).toContain("(EventKind::TurnEnded { .. }, Running | WaitingApproval) => Some(Idle),");
    expect(adr).toContain("**only an idle session takes a message**");
    expect(adr).toContain("**A turn can end while an approval waits.**");
    expect(lf(adr17Raw)).toContain("**Only an idle session takes a message.**");
    expect(lf(adr17Raw)).toContain("which is why that file had 43 tests when it was made");
    expect(lf(adr17Raw)).toContain("`supervisor_core.rs` has 49 tests");
    expect(lf(supervisorProtocolRawAsIs)).toContain("(EventKind::AgentText { .. }, Running | WaitingApproval) => Some(Running),");
    expect(adr).toContain("**Words can follow a request.**");
    expect(lf(adr17Raw)).toContain("words that follow a request for an approval");
  });

  it("holds the limits it declares, word for word", () => {
    for (const hedge of [
      "Each scenario was run once, so each is one observation and not a distribution",
      "That is a fact about the process list on this machine, not about a contract the vendor has published",
      "which was **not recorded** (the reader's test of it uses a line the author wrote)",
      "one observation), so the backend was not seen to need to hold a request back",
      "The author ran nothing of the backend on Linux or macOS",
      "The job object's guarantee (death of the app) does not exist there",
      "a machine with only the shim gets",
      "Only the native `claude.exe` was run",
      "A grandchild that keeps the running CLI's output open",
      "**Seen from the real CLI by work order 60ef684a**",
      "What the CLI prints then was not recorded (work order d505509d)",
      "A tool result larger than 16 MiB",
      "The process group of a CLI that was reaped",
      "are still open (ADR 0017)",
      "A cap on warm sessions waits for a measurement under work",
      "which is after them",
      "is a limit and not a tested property",
      "it says nothing about whether that model is right, which only the real tests can",
      "a withdrawal that is not followed by the end of the turn was not seen from the real CLI either",
      "a withdrawal with no words after it has an event of its own, `approval_withdrawn`",
      "a second version replaced control characters after the cut",
      "A request withdrawn while another waits** is followed by the second, put to the owner at once",
      "It errs towards masking (the word after `key:` in a sentence is masked too, and so are the words after `Invalid token:` and the value of `TOKEN_LIMIT=4096`, and a `Bearer` at the end of a line masks the word on the next)",
      "a credential in a URL, Basic authorization, a JSON web token, a key that begins `sk_live_`, the body of a private key block, and a key broken in two by an escape sequence that is not colour or cursor movement (`ESC ] … BEL`) are not masked",
      "that partial first word is dropped, since at a cut it can be the end of a key whose prefix is gone and no match can see it",
      "so a window that begins cleanly loses its first word (`ROOTCAUSE: the disk is full` is shown as `the disk is full`)",
      "and one word with no gap in it that is longer than what is shown leaves nothing of stderr in the reason (the exit code is still in it)",
      "A name is read as a secret's name when one of its words is `key`, `token`, `secret`, `password`, `passwd`, `passphrase` or `credentials`.",
      "A spelling that is none of these is kept (`SIGNINGKEY`, `MASTERKEY`).",
      "(`sk-`, which is also Anthropic's `sk-ant-`, `ghp_`, `AKIA` and the other prefixes in `stream.rs`)",
      "and so does a flag with a secret's word in its name that is not one (`--key-file /tmp/x`, `--no-key foo`), as does `KeyError: 'x'`, and so are counts that have such a name (`input_tokens=100`, `max_tokens: 4096`, `keys=3`)",
      "and a name that is none of the listed words (`PASS`, `PWD`, a `Cookie` header) keeps its value, which the twelfth round named.",
      "a first version cut first and left 56 characters of a key in the log, which the review showed",
      "This is a list of shapes and not a promise: a secret of another shape is kept, and so are paths",
      "The agent's own words are not masked: the log keeps what the agent says",
      "so without a flag the CLI reads the folder's `.claude/settings.json`, its local settings and its `.mcp.json`",
      "The owner decided on 2026-11-24 that a session must not automatically read a folder they have not chosen to trust, so the default fails closed",
      "`user,project,local` for the owner's settings in a trusted folder, `user` in a folder that is not, `project` for `Settings::Isolated` in a trusted folder and nothing at all in one that is not",
      "a folder inside a trusted one is not trusted, and a folder that cannot be found is not",
      "with no flag both ran; with `--setting-sources user` and with an empty value neither did; with `project` both did",
      "nothing yet tells the owner that a folder's settings were left out",
      "**What `--setting-sources user` still lets a folder contribute** that is not a setting",
      "**The check and the start of a session are two steps.**",
      "on Windows, which folds `..` as text before it follows a link",
      "each start is given the flag once, with its value and no other, in the form with a space",
      "a limit chosen and not measured: a test holds that it does not wait longer",
      "a limit, held from above only",
      "a margin chosen to be longer than a key and not measured",
      "for the session's folder or for a folder on the list, is held by a test only on Unix",
      "`project` and the empty value were observed by hand once and are not in a test",
      "**An interrupt the CLI refuses fails the session.**",
      "The real CLI was not seen to refuse an interrupt, which it answered every time",
      "that is an error and not a success, so the session is failed, and the log reads the answer and then the reason",
      "What the CLI does with an error reply to a request of a kind this host does not handle.",
      "A request with no id fails the session each time one comes",
      "A request with no id cannot be answered at all, so it fails the session with that reason",
      "because a backend and a log that disagreed about it left a second request waiting for ever",
      "A log written before the first of these changes that holds a second message during a turn would now replay as a damaged session",
      "A withdrawal that is not followed by the end of the turn** was not seen from the real CLI; the `approval_withdrawn` event and the rule that takes words after a request are tested against the stand-in only",
      "which the review's third round showed with a one-line breakage that left the suite hung",
      "This is tested against the stand-in only.",
      "The resume question's process group.",
      "has a limit, so that a stalled writer or a backend that says nothing fails a test by assertion and does not hang the run",
      "Two tool requests outstanding at once** were not seen from the real CLI",
      "the queue that holds the second one back is tested against the stand-in only",
      "cannot be told from a lost conversation, and is refused as one",
      "which no test reaches: a refused job cannot be made to happen",
      "A first version removed every name that began with `CLAUDE`, which did exactly that, and the review showed it",
      "The list is exact names and prefixes, so a marker a later version adds passes until it is added",
      "The review found it by running the case through the supervisor, which no test had",
      "a first version kept 4 KiB and the supervisor cut the end off",
      "a first version assumed a folder layout that a newer cargo does not have",
      "and how much varies a great deal between runs",
      "This was a defect of the earlier work order's design that only a real backend could show",
      "The 112 breakages above were tried before the change and were not tried again for it"
    ]) {
      expect(adr + " " + lf(adr17Raw).replace(/\s+/g, " "), hedge).toContain(hedge);
    }
  });

  it("is listed in the index of decisions", () => {
    expect(adrIndexRaw).toContain("[0018](0018-claude-backend-over-stream-json.md)");
    expect(adr).toContain("Status: proposed (2026-11-23)");
  });
});

// ADR 0019 states constants, file and event names, the built-in profiles, the tools it places and the limits it declares. Each is
// held to the source it comes from, and the limits and the owner's decisions are held word for word so that none is dropped
// quietly. It is a tripwire on the text, not a proof that the code does what the sentences say: the tests of the gate, of the
// audit log's repair and of the supervisor are that.
describe("ADR 0019", () => {
  const adr = lf(adr19Raw).replace(/\s+/g, " ");
  const adr12 = lf(adr12Raw).replace(/\s+/g, " ");
  const adr15 = lf(adr15Raw).replace(/\s+/g, " ");
  const policy = lf(gatePolicySrcAsIs);
  const store = lf(gateStoreSrcAsIs);
  const gate = lf(gateModSrcAsIs);
  const audit = lf(auditLogSrcAsIs);
  const protocol = lf(supervisorProtocolRawAsIs);
  const engine = lf(supervisorEngineRawAsIs);

  it("is listed in the index of decisions, and amends ADR 0012's third decision as the owner decided, in both records", () => {
    expect(adrIndexRaw).toContain("[0019](0019-approval-gate-v1.md)");
    expect(adr).toContain("Status: proposed (2026-12-04)");
    for (const part of [
      "Rules and profiles are a file of Dream Command's own, and this changes ADR 0012's third decision for version 1.",
      "`gate/rules.json`",
      "the dependency of this work order on the Dream Studio change (4b83b742) was removed on this basis",
      "Dream Studio tables for policy may come later as a mirror",
      "the interface must not show it as Dream Studio's"
    ]) {
      expect(adr, part).toContain(part);
    }
    // ADR 0012 says it too, so that the two decisions do not contradict each other
    for (const part of [
      "Amended 2026-12-04, for version 1 of the approval gate (ADR 0019)",
      "`gate/rules.json` in the app's data directory beside the audit log",
      "Dream Studio tables for policy may come later as a mirror of the file",
      "The Context rows are unchanged by this amendment and stay Dream Studio tables",
      "For the policy rules, version 1 does exactly this, by the owner's decision of 2026-12-04",
      "must show policy as Dream Command's own file and not as Dream Studio's (ADR 0019)"
    ]) {
      expect(adr12, part).toContain(part);
    }
    // and the file is where the source says it is
    expect(store).toContain('app_data_dir.join("gate").join("rules.json")');
    expect(audit).toContain('app_data_dir.join("audit").join("audit.jsonl")');
  });

  it("holds the decisions of the owner of 2026-12-04, word for word", () => {
    for (const part of [
      "the rules live in a file of Dream Command's own, beside the audit log; \"allow always\" is in scope, with an explicit scope of session, project or user; and gating the merged Claude backend is correct for this work order",
      "the log needs a repair for a broken chain and for an unfinished last line, and that a field that is too long is handled by making more records",
      "A repair never makes a break disappear; it moves it into a file and says so in the chain."
    ]) {
      expect(adr, part).toContain(part);
    }
  });

  it("holds the constants and names to the source", () => {
    // the limits
    expect(audit).toContain("pub const MAX_DETAIL_PARTS: usize = 64;");
    expect(audit).toContain("pub const MAX_FIELD_CHARS: usize = 16 * 1024;");
    expect(adr).toContain("More than 64 parts (1 MiB of text) is refused whole and nothing is added");
    expect(store).toContain("pub const MAX_RULES_BYTES: u64 = 1024 * 1024;");
    expect(adr).toContain("is larger than 1 MiB");
    expect(store).toContain("pub const RULES_VERSION: u32 = 1;");
    // the files the repair makes, and the words of its record
    expect(audit).toContain('format!("audit.unfinished-{}.part", &sha[..16])');
    expect(audit).toContain('format!("audit.broken-{}.jsonl", &sha[..16])');
    expect(audit).toContain('format!("audit.full-{}.jsonl", &sha[..16])');
    expect(audit).toContain("pub const FULL_HEADROOM_BYTES: u64 = 1024 * 1024;");
    expect(audit).toContain("pub const MAX_LOG_BYTES: u64 = 64 * 1024 * 1024;");
    expect(adr).toContain("`audit.full-<first 16 hex digits of the sha-256>.jsonl`");
    expect(adr).toContain("less than 1 MiB of room left of the 64 MiB a log may have");
    expect(adr).toContain("A log is never made larger than 64 MiB: a write that would pass the limit is refused whole");
    expect(adr).toContain("A log that verifies and has room is not repaired.");
    expect(adr).toContain("so that the repair never makes the log larger than it can be read");
    expect(audit).toContain("if content.len() as u64 <= MAX_LOG_BYTES {");
    expect(adr15).toContain("never makes the log larger than `MAX_LOG_BYTES`");
    expect(adr).toContain("`audit.unfinished-<first 16 hex digits of the sha-256>.part`");
    expect(adr).toContain("`audit.broken-<first 16 hex digits of the sha-256>.jsonl`");
    expect(audit).toContain('pub const REPAIR_WHAT: &str = "audit log repaired";');
    expect(adr).toContain('who "owner", what "audit log repaired"');
    expect(audit).toContain('who: "owner".into(), what: REPAIR_WHAT.into()');
    // the parts of a split are numbered as the ADR says, and the decision is on the first
    expect(audit).toContain('format!("{} (part {} of {parts})", entry.what, index + 1)');
    expect(audit).toContain("decision: if index == 0 { entry.decision.clone() } else { None }");
    expect(adr).toContain('"what (part i of n)"');
    // the event the supervisor records, with the field that says the audit log is why
    expect(protocol).toContain("ApprovalDecided { request_id: String, allow: bool, by: String, audit_unavailable: bool }");
    expect(adr).toContain("`approval_decided` (request id, allow, who decided in words, and `audit_unavailable`)");
    expect(adr).toContain("`allow_always`");
    expect(protocol).toContain("AllowAlways { session_id: String, request_id: String, scope: AlwaysScope }");
  });

  it("holds the built-in profiles to the source, and the tools it places to the names the source matches", () => {
    const reviewer = policy.slice(policy.indexOf("pub fn reviewer()"), policy.indexOf("pub fn builder()"));
    const builder = policy.slice(policy.indexOf("pub fn builder()"), policy.indexOf("pub fn custom_default()"));
    expect(reviewer).toContain("[(ReadFiles, Allow), (EditFiles, Deny), (RunCommands, Ask), (Network, Deny), (GitCommit, Deny), (GitPush, Deny), (DreamStudio, Ask), (AgentTools, Allow), (Handoffs, Allow), (Connections, Deny)],\n        Deny,");
    expect(adr).toContain("Reviewer: read files, agent tools and hand-offs allow; run commands and Dream Studio ask; edit files, network, git commit and git push deny; a tool it does not know deny.");
    expect(builder).toContain("[(ReadFiles, Allow), (EditFiles, Allow), (RunCommands, Ask), (Network, Ask), (GitCommit, Ask), (GitPush, Deny), (DreamStudio, Ask), (AgentTools, Allow), (Handoffs, Allow), (Connections, Ask)],\n        Ask,");
    expect(adr).toContain("Builder: read files, edit files, agent tools and hand-offs allow; run commands, network, git commit and Dream Studio ask; git push deny; a tool it does not know ask.");
    expect(policy).toContain("(ReadFiles, Ask), (EditFiles, Ask), (RunCommands, Ask), (Network, Ask), (GitCommit, Ask), (GitPush, Ask), (DreamStudio, Ask), (AgentTools, Ask), (Handoffs, Ask), (Connections, Ask)],\n        Ask,");
    expect(adr).toContain("With no file the Reviewer applies and there are no rules");
    expect(store).toContain("profile: ProfileName::Reviewer, custom: custom_default(), rules: Vec::new()");
    expect(adr).toContain("These defaults are the author's proposal, not a decision recorded elsewhere.");
    // each tool the ADR names is a name the source matches, under the capability the ADR puts it in
    const arms = [...policy.matchAll(/^\s*((?:"[A-Za-z]+"\s*\|?\s*)+)=> Capability::(\w+),/gm)].map((m) => [[...m[1].matchAll(/"([A-Za-z]+)"/g)].map((n) => n[1]), m[2]] as const);
    expect(Object.fromEntries(arms.map(([names, capability]) => [capability, names]))).toEqual({
      ReadFiles: ["Read", "Glob", "Grep", "LS", "NotebookRead"],
      EditFiles: ["Edit", "Write", "MultiEdit", "NotebookEdit"],
      RunCommands: ["Bash", "BashOutput", "KillShell", "PowerShell"],
      Network: ["WebFetch", "WebSearch"],
      AgentTools: ["Task", "Agent", "Skill", "ToolSearch", "TodoWrite", "TaskCreate", "TaskUpdate", "TaskList", "TaskGet", "TaskOutput", "TaskStop"]
    });
    expect(adr).toContain("`Read`, `Glob`, `Grep`, `LS` and `NotebookRead` read files; `Edit`, `Write`, `MultiEdit` and `NotebookEdit` edit files; `Bash`, `BashOutput`, `KillShell` and `PowerShell` run commands; `WebFetch` and `WebSearch` use the network; `Task`, `Agent`, `Skill`, `ToolSearch`, `TodoWrite`, `TaskCreate`, `TaskUpdate`, `TaskList`, `TaskGet`, `TaskOutput` and `TaskStop` are the CLI's own working tools, the capability `agent_tools` (work order f8ee51bb");
    for (const left of ["`ExitPlanMode` (it is the owner's approval of a plan)", "`Monitor` (it runs a command)", "every connector tool (`mcp__claude_ai_*`)"]) {
      expect(adr, left).toContain(left);
    }
    expect(policy).toContain('tool.starts_with("mcp__dream-studio__") || tool.starts_with("mcp__dream_studio__")');
    expect(policy).toContain('tool.starts_with(SERVER_PREFIX) => Capability::Handoffs');
    expect(adr).toContain("tools whose names begin `mcp__dream-command__` are the hand-off tools Dream Command hosts for an agent's session, the capability `handoffs` (ADR 0022)");
    expect(adr).toContain("`mcp__dream-studio__` or `mcp__dream_studio__`");
  });

  it("holds the order of the decision and the refusals to the source", () => {
    // a deny rule first, then the profile, then ask rules tighten and allow rules loosen an ask only
    const decide = policy.slice(policy.indexOf("pub fn decide("));
    const order = ["// 1. a deny rule beats everything", "// 2. the profile is the envelope", "// 3. a rule that asks tightens an Allow"].map((marker) => decide.indexOf(marker));
    expect(order.every((at) => at > -1) && order[0] < order[1] && order[1] < order[2]).toBe(true);
    // an unknown decision word is a deny, and a capability not listed is a deny
    expect(policy).toContain("#[serde(other)]\n    Deny,");
    expect(policy).toContain("let unlisted = if capability == Capability::Connections { self.unknown_tools } else { Decision::Deny };");
    expect(policy).toContain("self.capabilities.get(&capability).copied().unwrap_or(unlisted)");
    // a record that cannot be written: a deny still refuses, anything else is refused
    expect(gate).toContain("(Decision::Deny, written) => GateOutcome::Answer { allow: false, by, audit_unavailable: written.err() },");
    expect(gate).toContain("(_, Err(why)) => GateOutcome::Answer { allow: false,");
    // the supervisor: a gate that leaves it, panics or is late approves nothing
    expect(engine).toContain("std::thread::Builder::new().name(\"approval-gate\".into())");
    expect(engine).toContain("l.generation == generation");
    expect(adr).toContain("a gate that panics leaves it waiting; a gate that answers for a session whose backend has been replaced or ended is not delivered");
    // the rule is recorded before it is kept
    const always = gate.slice(gate.indexOf("fn allow_always("));
    expect(always.indexOf("self.write(")).toBeGreaterThan(-1);
    expect(always.indexOf("self.write(")).toBeLessThan(always.indexOf("save(&self.rules_file"));
  });

  it("declares what is not built and what the gate cannot see, word for word", () => {
    for (const part of [
      "the shipped app creates a supervisor with the gate (decision 13) and the Sessions panel (work orders d6ab2673 and 8aeb4465) shows a session's chat",
      "no screen edits the rules file or chooses a profile",
      "the proof that each backend is held (spec SC-002 and SC-003) is `src-tauri/tests/enforcement_proof.rs` (work order b9e78b4d)",
      "what the gate cannot hold on a backend is said by that backend's factory (`BackendFactory::gate_limits`)",
      "**The profile sees a tool's name.**",
      "A force push, a push to main or master, a change of git remote, a pipe into a shell, a startup task, and a credential file are denied",
      "**A project rule matches the folder string the session was started with.**",
      "**The rules file is not signed or chained.**",
      "a change made that way is not in the audit log",
      "**Two writers are not handled.**",
      "two of them at the same moment could lose one",
      "**An allow always names a request, and the rule is for the tool pending under that id when the command arrives**",
      "a CLI that reused one after a withdrawal could make a rule for a different tool than the one on the screen",
      "**The repair's temporary files follow a link.**",
      "The temporary files are not made with `create_new`.",
      "no screen shows the gate's state (the chat reads the `audit_unavailable` field of the event, and no screen reads `Gate::status`)",
      "**The supervisor does not check who calls `handle_json`.**",
      "and a command that wrapped it would let a script in the webview send `allow_always` with the scope of the user, so none is written",
      "**A rule is recorded before it is kept.**",
      "the log shows a rule that is not in force",
      "**The gate's `status` is the last write's.**",
      "**A repaired log is a new beginning.**",
      "the new chain does not vouch for anything in the kept file",
      "The gate asks for a record on every request.",
      "so a long log makes every request slower"
    ]) {
      expect(adr, part).toContain(part);
    }
    // ADR 0015 no longer says there is no repair, or that `append` is the function: it points at this record
    expect(adr15).not.toContain("there is no repair tool yet");
    expect(adr15).toContain("the owner repairs it with the command of ADR 0019");
    expect(adr15).toContain("`append_many`, which `append` and `append_split` call");
  });

  it("holds the record of the breakages to the script that made it, row for row, and every row is KILLED", () => {
    const record = lf(gateMutantsRawAsIs);
    const script = lf(gateMutantScriptRawAsIs);
    const rows = record.split("\n").filter((l) => /^(KILLED|KILLED-TIMEOUT|SURVIVED|ERROR)\t/.test(l));
    // the script's rows: the name is the last string of each call of `m(`
    const names = [...script.matchAll(/^m\("[a-z]+", ".*", ".*", "([^"]+)"\)$/gm)].map((m) => m[1]);
    expect(names).toHaveLength(111);
    expect(rows).toHaveLength(111);
    expect(new Set(names).size).toBe(111);
    // every row is KILLED, and carries the name of one breakage of the script, once
    const labels = rows.map((row) => row.split("\t")[1].replace(/ \[first survived: .*\]$/, ""));
    expect([...labels].sort()).toEqual([...names].sort());
    expect(rows.every((row) => row.startsWith("KILLED\t"))).toBe(true);
    // the forty-four that were not caught or did not compile in a run, named as the header says: thirty-seven of them by the review
    const first = rows.filter((row) => row.includes("[first survived: "));
    expect(first).toHaveLength(46);
    expect(first.filter((row) => row.includes("found by the review's second round"))).toHaveLength(7);
    expect(first.filter((row) => row.includes("found by the review's fourth round"))).toHaveLength(8);
    expect(first.filter((row) => row.includes("found by the review's fifth round"))).toHaveLength(6);
    expect(first.filter((row) => row.includes("found by the review's sixth round"))).toHaveLength(1);
    expect(first.filter((row) => row.includes("found by the review's seventh round"))).toHaveLength(5);
    expect(first.filter((row) => row.includes("found by the review's eighth round"))).toHaveLength(6);
    expect(first.filter((row) => row.includes("found by the review's ninth round"))).toHaveLength(2);
    expect(first.filter((row) => row.includes("found by the review's tenth round"))).toHaveLength(2);
    expect(first.filter((row) => row.includes("found by the review's eleventh round"))).toHaveLength(2);
    const header = record.split("\n").filter((l) => l.startsWith("#")).join(" ").replace(/\s+/g, " ").replace(/# /g, "");
    expect(header).toContain("The list has 111 rows. Forty-six rows survived or did not compile in a run");
    expect(header).toContain("Thirty-nine of the forty-six were found by the review: seven by its second round, eight by its fourth, six by its fifth, one by its sixth, five by its seventh, six by its eighth, two by its ninth, two by its tenth and two by its eleventh");
    expect(header).toContain("The six rows of the eighth round (listed after the seventh round's) were tried against the commit 1062256, which differs from 542f1bc only in tests, the script and documents.");
    expect(header).toContain("The five rows of the seventh round (listed after the sixth round's) were tried against the commit 542f1bc, which differs from e135a83 only in tests, the script and documents.");
    expect(header).toContain("against the code committed as 34325a4");
    expect(header).toContain("differs from 34325a4 only in the script");
    expect(header).toContain("The eight rows of the fourth round were tried against the commit 79462c2");
    expect(header).toContain("The commits after 34325a4 change words and comments in the code");
    expect(header).toContain("until 18d2be8, which changes src-tauri/src/commands/audit_log.rs");
    expect(header).toContain("The 18 rows that break that file (three of them, listed after the fourth round's, came with that change) were tried against 18d2be8");
    expect(header).toContain("The six rows of the fifth round were tried against the commit 80cae34, which differs from 18d2be8 only in tests and the script.");
    expect(header).toContain("were tried against 45f870d, which changes that file again");
    expect(header).toContain("tried again against e135a83, which differs from 45f870d only in the script");
    expect(header).toContain("another was in the script twice and its second row is not kept");
    expect(header).toContain("by the run or the review named on the row");
    expect(header).toContain("The review's Linux lane ran the list of 63 rows once, all KILLED, and has not run the 111.");
    expect(adr).toContain("lists 111 deliberate breakages");
    expect(adr).toContain("Forty-six were not caught or did not compile in a first run");
    expect(adr).toContain("(a breakage that only did not compile was written again)");
    expect(adr).toContain("the review's Linux lane ran the first 63 and has not run the 111");
    // the script says what it breaks and where its tests are
    expect(script).toContain("TESTS = \"--test gate_policy --test gate_supervisor --test audit_log_repair --test audit_log --test supervisor_protocol --test supervisor_core\"");
    for (const file of ["gate\\policy.rs", "gate\\store.rs", "gate\\mod.rs", "commands\\audit_log.rs", "supervisor\\engine.rs", "supervisor\\protocol.rs"]) {
      expect(script).toContain(file);
    }
  });

  it("holds decisions 11 and 12, the owner's of 2026-12-11, to the engine and the gate, and says what they leave open", () => {
    for (const part of [
      "11. **An owner's allow is checked against the rules as they are when it arrives (decided by the owner 2026-12-11).**",
      "an allow is delivered only if that decision is not a deny",
      "An \"allow always\" that is refused this way keeps no rule.",
      "The owner answers a refused approval with a deny, which is delivered; the gate does not answer it for them",
      "It is `ApprovalGate::recheck`; a gate that has none says `Allowed`",
      "12. **One answer is recorded for one request",
      "a second answer or allow always to the same request is refused (WrongState) and is not recorded",
      "The claim (decision 12) closes the gap between two answers; it does not close this one.",
      "A refused allow leaves the approval waiting, and the Sessions panel says so in the supervisor's words (work order 8aeb4465)."
    ]) {
      expect(adr, part).toContain(part);
    }
    expect(adr).not.toContain("not built, and the engine delivers");
    expect(adr).not.toContain("Decision 11 is not built");
    // the code says what the ADR says
    const approval = lf(approvalSrcAsIs);
    expect(approval).toContain("pub enum Recheck {");
    expect(approval).toContain("fn recheck(&self, _request: &ApprovalRequest) -> Recheck {\n        Recheck::Allowed\n    }");
    expect(gate).toContain("fn recheck(&self, request: &ApprovalRequest) -> Recheck {");
    expect(gate).toContain('"approval.answer.refused"');
    expect(engine).toContain("the gate now denies this request ({why}), so the allow was not given and the approval keeps waiting; answer it with a deny to end it");
    expect(engine).toContain("the gate now denies this request ({why}), so no rule was kept, the allow was not given and the approval keeps waiting; answer it with a deny to end it");
    expect(engine).toContain("an answer to the approval {request_id} is already being recorded, so this one was not taken");
    // an allow is decided again; a deny is not
    const claimed = engine.slice(engine.indexOf("fn answer_claimed("), engine.indexOf("/// The owner's \"allow always\""));
    expect(claimed.indexOf("if allow {")).toBeGreaterThan(-1);
    expect(claimed.indexOf("gate.recheck(request)")).toBeLessThan(claimed.indexOf("gate.record_owner_answer(request, allow)"));
    // and in the allow always, before the rule is kept
    const always = engine.slice(engine.indexOf("fn allow_always_claimed("));
    expect(always.indexOf("gate.recheck(request)")).toBeLessThan(always.indexOf("gate.allow_always(request, scope)"));
  });
});

describe("ADR 0019, decision 13: the shipped app creates the supervisor", () => {
  const adr = lf(adr19Raw).replace(/\s+/g, " ");
  const commandsSrc = lf(sessionsCommandsRaw);
  const libSrc = lf(libRaw);

  it("names the ten commands the window has, as the code registers them, and says what none of them does", () => {
    const names = ["session_list", "session_start", "session_dispatch", "session_send", "session_interrupt", "session_answer", "session_end", "session_resume", "session_replay", "session_watch"];
    for (const name of names) {
      expect(adr, name).toContain(`\`${name}\``);
      expect(commandsSrc, name).toContain(`pub async fn ${name}(`);
      expect(libSrc, name).toContain(`${name},`);
    }
    // ADR 0019 records the original session commands; ADR 0025 adds the workspace thread commands.
    expect([...commandsSrc.matchAll(/pub async fn (\w+)\(/g)].map((m) => m[1]).filter((name) => name.startsWith("session_"))).toEqual(names);
    for (const part of [
      "13. **The shipped app creates the supervisor, and the window reaches it through typed commands only",
      "None takes a supervisor request as text and none gives an \"allow always\"",
      "no folder is trusted, so a session reads none of its folder's own settings",
      "If the sessions log cannot be opened the app still starts, and every session command says why.",
      "asking the host for each approval the CLI would otherwise put to a person",
      "At most 16 sessions may be live at once",
      "refused as `too_many_sessions`",
      "**A tool the owner's own settings allow is not gated (found in review 2026-12-13).**",
      "That was the state until work order e65420ef (2026-12-15, the remedy below).",
      "takes the owner's allow or deny for the request that waits, but it was tested over a stand-in of the commands and never seen in the running app"
    ]) {
      expect(adr, part).toContain(part);
    }
  });

  it("names how the window gets the events, as the code sends them", () => {
    expect(adr).toContain("down a channel the window opens with `session_watch`");
    expect(commandsSrc).toContain("pub async fn session_watch(");
    expect(commandsSrc).not.toContain("emit(");
  });

  it("states the limit of live sessions as the code holds it", () => {
    expect(adr).toContain("At most 16 sessions may be live at once");
    expect(lf(appSupervisorRaw)).toContain("pub const MAX_LIVE_SESSIONS: usize = 16;");
  });
});

// ADR 0020 states the names, the words of the protocol and the limits of the Codex backend. Each is held to the source it comes
// from, and the limits are held word for word so that none is dropped quietly. A tripwire on the text, not a proof that the code
// does what the sentences say: `codex_backend.rs` and `codex_protocol.rs` are that.
describe("ADR 0020", () => {
  const adr = lf(adr20Raw).replace(/\s+/g, " ");
  const backend = lf(codexBackendSrcAsIs);
  const launch = lf(codexLaunchSrcAsIs);
  const protocol = lf(codexProtocolSrcAsIs);

  it("is listed in the index of decisions and is proposed", () => {
    expect(adrIndexRaw).toContain("[0020](0020-codex-backend-over-app-server.md)");
    expect(adr).toContain("Status: proposed (2026-12-13)");
  });

  it("names what the source names", () => {
    expect(backend).toContain('pub const BACKEND_NAME: &str = "codex";');
    expect(backend).toContain('format!("codex-{s}")');
    expect(launch).toContain('Approvals::AskHost => "untrusted"');
    expect(launch).toContain('Approvals::Refuse => "never"');
    expect(launch).toContain('"read-only"');
    expect(launch).toContain("threads.json");
    expect(launch).toContain("mcp_servers.{name}.enabled=false");
    expect(protocol).toContain("pub const METHOD_NOT_FOUND: i64 = -32601;");
    expect(protocol).toContain('Asked::Command => Some("Bash")');
    expect(protocol).toContain('Asked::FileChange => Some("Edit")');
    for (const part of ["`untrusted`", "`never`", "`read-only`", "`threads.json`", "`codex-<the server's id>`", "`-32601`", "`-c mcp_servers.<name>.enabled=false`", "`decline`", "`acceptForSession` is never sent"]) {
      expect(adr, part).toContain(part);
    }
  });

  it("states the number of hand-made breakages the record and the script hold", () => {
    const script = lf(codexMutantScriptRawAsIs);
    const record = lf(codexMutantsRawAsIs);
    const listed = script.split("\n").filter((l) => /^ \("/.test(l)).length;
    const killed = record.split("\n").filter((l) => l.startsWith("killed")).length;
    const survived = record.split("\n").filter((l) => l.startsWith("SURVIVED")).length;
    expect(killed + survived).toBe(listed);
    expect(adr).toContain(`**Hand-made breakages:** ${listed} were tried`);
    expect(adr).toContain(`${killed} are caught by the tests`);
    expect(record).toContain(`${listed} breakages: ${killed} killed, ${survived} survived`);
  });

  it("states the number of hand-made breakages the enforcement record and script hold, and they are all caught", () => {
    const script = lf(enforcementMutantScriptRawAsIs);
    const record = lf(enforcementMutantsRawAsIs);
    const adr19 = lf(adr19Raw).replace(/\s+/g, " ");
    const listed = script.split("\n").filter((l) => /^ \("/.test(l)).length;
    const killed = record.split("\n").filter((l) => l.startsWith("killed")).length;
    const survived = record.split("\n").filter((l) => /^(SURVIVED|COMPILE|MISSING)/.test(l)).length;
    expect(killed + survived).toBe(listed);
    expect(record).toContain(`${listed} breakages: ${killed} killed, ${survived} survived`);
    expect(survived).toBe(0);
    expect(adr19).toContain("Twelve hand-made breakages");
    expect(listed).toBe(12);
  });

  it("says in the interface what the gate cannot hold, and the proof per backend names tests that exist", () => {
    const proof = lf(enforcementProofSrcAsIs);
    const trait = lf(backendTraitSrcAsIs);
    expect(adr).toContain("`CodexFactory::gate_limits` names the command the server judges safe as something the gate cannot hold");
    expect(adr).toContain("it was not observed from one");
    expect(trait).toContain("fn gate_limits(&self) -> Vec<GateLimit>");
    expect(trait).toContain('what: "anything"');
    expect(backend).toContain("fn gate_limits(&self) -> Vec<GateLimit>");
    expect(lf(claudeBackendSrcAsIs)).toContain("fn gate_limits(&self) -> Vec<GateLimit>");
    const adr19 = lf(adr19Raw).replace(/\s+/g, " ");
    for (const name of [
      "a_tool_that_is_denied_is_refused_and_logged",
      "the_audit_chain_of_each_backend_fails_when_a_middle_record_is_deleted_and_no_backend_allows_anything_after",
      "what_the_gate_cannot_hold_is_said_by_each_backend_and_is_so_for_what_the_server_does_not_ask"
    ]) {
      expect(proof, name).toContain(`fn ${name}()`);
    }
    expect(adr19).toContain("`src-tauri/tests/enforcement_proof.rs` (work order b9e78b4d)");
  });

  it("holds the hook findings of ADR 0018 and 0019 to the real-CLI tests that show them, each ignored, and to the work order that holds the remedy", () => {
    const adr18 = lf(adr18Raw).replace(/\s+/g, " ");
    const adr19 = lf(adr19Raw).replace(/\s+/g, " ");
    const tests = lf(claudeHooksRealRawAsIs);
    const count = (re: RegExp) => (tests.match(re) ?? []).length;
    expect(count(/^#\[test\]$/gm)).toBe(9);
    expect(count(/^#\[ignore = "starts the real claude CLI"\]$/gm)).toBe(9);
    for (const name of [
      "control_a_command_the_host_allows_runs_with_no_hook_after_the_host_was_asked",
      "a_folders_own_allow_rule_is_ignored_by_the_cli_until_the_cli_trusts_the_folder_and_a_hook_of_the_folder_still_runs",
      "a_hook_that_exits_with_two_stops_a_command_the_host_would_have_allowed_and_the_host_is_not_asked",
      "a_hook_that_says_deny_in_json_stops_a_command_the_host_would_have_allowed",
      "a_hook_that_says_allow_no_longer_takes_the_hosts_question_away_because_the_host_gives_the_cli_a_hook_that_says_ask",
      "a_hook_that_says_allow_does_not_stop_the_host_from_denying_the_tool",
      "a_tool_the_cli_runs_without_asking_is_put_to_the_host_when_the_host_asks_about_every_tool",
      "a_command_a_subagent_runs_is_put_to_the_host_like_one_the_session_runs",
      "a_hook_that_fails_in_any_way_lets_the_tool_go_on_to_the_hosts_question_and_run"
    ]) {
      expect(tests, name).toContain(`fn ${name}()`);
    }
    for (const part of [
      "**Seen from the real CLI by work order 60ef684a**",
      "**A hook that fails fails open:**",
      "**A hook that says `permissionDecision: allow` takes the host's question away (until work order e65420ef gave the CLI a hook of the host's own that says `ask`, ADR 0019):**",
      "**A folder's own `permissions.allow` was ignored**",
      "work order e65420ef holds that, and addresses it (PR 34, 2026-12-15; ADR 0019)"
    ]) {
      expect(adr18, part).toContain(part);
    }
    expect(adr19).toContain("**A hook that says allow does the same (found by work order 60ef684a against the real CLI, 2026-12-14):**");
    expect(adr19).toContain("**Remedy (work order e65420ef, 2026-12-15; the owner chose it from four: this, record only, both, document only):**");
    expect(adr19).not.toContain("Work order e65420ef decides the remedy.");
    // the older statements that an owner-allowed tool never reaches the gate are dated, not left as present tense
    expect(adr19).toContain("(until work order e65420ef a tool the owner's own settings already allowed never reached the gate");
    expect(adr19).not.toContain("(a tool the owner's own settings already allow never reaches the gate");
    expect(adr19).toContain("A cost the owner should know: a tool the gate does not know by name");
    expect(adr19).toContain("Work order f8ee51bb (2026-12-15) answered it for the CLI's own tools");
    expect(adr19).toContain("There is no rules-file version bump");
    expect(adr19).toContain("reading a profile fills in that one entry as an ask");
    expect(adr19).toContain("An entry the owner wrote is kept whatever it says");
    expect(adr19).not.toContain("so it keeps denying them until the owner edits it");
    expect(adr19).toContain("reading it fills in that one entry as an ask, what a fresh Custom profile says");
    expect(adr19).toContain("The second run kept the names: `Agent`, then `Bash`");
    expect(adr19).toContain("The request event does not say whether the subagent or the session asked for `Bash`");
  });

  it("holds the real-server tests it cites, each ignored, over the tape recorder, and the order of an interrupt in a test that runs", () => {
    const real = lf(codexRealTestsRawAsIs);
    const tests = real.split("\n").filter((l) => l.trim() === "#[test]").length;
    const ignored = real.split("\n").filter((l) => l.startsWith('#[ignore = "starts the real codex app-server')).length;
    expect(tests).toBe(9);
    expect(ignored).toBe(tests);
    for (const name of [
      "a_real_turn_streams_its_text_and_ends_and_the_same_server_takes_the_next",
      "a_real_command_asks_as_bash_and_a_decline_ends_it_without_running_it",
      "a_real_command_that_is_accepted_is_taken_by_the_server_and_what_it_then_did_is_recorded",
      "a_real_command_that_is_accepted_runs_in_a_session_started_with_full_access",
      "a_real_file_change_asks_as_edit_and_a_decline_and_an_accept_are_each_taken",
      "a_real_interrupt_ends_a_running_turn_and_the_session_takes_another",
      "a_real_interrupt_while_a_request_waits_ends_the_turn_and_the_session_takes_another",
      "a_real_command_the_server_judges_safe_is_recorded_as_asked_or_not_asked",
      "a_real_command_is_refused_by_the_gate_when_the_profile_denies_bash_and_the_audit_log_says_so"
    ]) {
      expect(real, name).toContain(`fn ${name}()`);
    }
    expect(lf(codexTeeRawAsIs)).toContain('"codex-traffic.jsonl"');
    expect(real).toContain('example("codex_tee")');
    // the test of the order is one that runs: `#[test]` and no `#[ignore` between it and its name
    expect(lf(codexBackendTestsRawAsIs)).toMatch(/#\[test\]\nfn an_interrupt_while_a_request_waits_ends_the_turn_before_the_server_resolves_the_request_/);
    expect(adr).toContain("codex-cli 0.154.0, Windows 11");
    expect(adr).toContain("only then `serverRequest/resolved` for the request that waited");
  });

  it("holds decisions 14 and 15 to the tests that run them, and to the real-server findings that led to them", () => {
    const backend = lf(codexBackendTestsRawAsIs);
    const adr = lf(adr20Raw).replace(/\s+/g, " ");
    for (const name of [
      "a_session_started_with_full_access_has_no_sandbox_on_its_thread_new_or_resumed_and_the_others_keep_theirs",
      "full_access_without_asking_the_owner_is_refused_before_any_process_is_started",
      "a_gate_that_is_told_what_it_cannot_see_is_told_that_a_session_without_a_sandbox_has_only_its_answer_in_front_of_a_command",
      "an_allowed_command_that_never_reports_its_end_makes_the_turn_a_failure_that_says_so_and_one_that_ends_or_was_declined_does_not",
      "an_allowed_file_change_that_never_reports_its_end_is_reported_like_a_command",
      "two_allowed_items_that_never_report_their_end_are_counted_in_the_words",
      "what_one_turn_left_unfinished_is_not_held_against_the_next_turn_of_the_session"
    ]) {
      // each is a test that runs: `#[test]` and nothing ignoring it between the attribute and the name
      expect(backend, name).toContain(`#[test]\nfn ${name}()`);
      expect(backend, `${name} is ignored`).not.toMatch(new RegExp(`#\\[ignore[^\\n]*\\n#\\[test\\]\\nfn ${name}\\(`));
    }
    for (const part of [
      "It is refused at the start (before any process) with `Approvals::Refuse`",
      "`gate_limits` says so",
      "never reported its end, so the command or change may not have run",
      "Not tested: an `item/completed` that arrives after `turn/completed`",
      "`workspace-write` under the configured `elevated` sandbox was not run",
      "the tapes of the four runs that named another sandbox show `read-only` in `thread/start`"
    ]) {
      expect(adr, part).toContain(part);
    }
    expect(lf(codexRealTestsRawAsIs)).toContain('r.contains("never reported")');
  });

  it("keeps its limits in the words that say them", () => {
    for (const part of [
      "**the gate never sees it**",
      "The gate is not a way to stop a session reading.",
      "**Seen from the real server by work order 8d77de87**",
      "**An accepted command did not run on this machine.**",
      "**`decline` is not listed, and the server took it all the same**",
      "**No command was judged safe.**",
      "**Seen from the real server by work order 76d12400**",
      "**No sandbox Codex offers ran a shell on this machine, in the app's way or in `codex exec`'s; no sandbox at all did.**",
      "**A session may be started with no sandbox, only by the owner's choice and only with the host asked about approvals**",
      "**An allowed command or file change that never reports its end makes the turn a failure that says so.**",
      "**Not established:** whether a command the owner accepts runs inside the read-only sandbox or outside it.",
      "At the time of this ADR, the app did not start Codex sessions.",
      "`codex_real.rs` holds the ignored tests",
      "The thread record is never pruned"
    ]) {
      expect(adr, part).toContain(part);
    }
  });
});

describe("ADR 0021: the agents of a project", () => {
  const adr = lf(adr21Raw).replace(/\s+/g, " ");

  it("is in the index and names the tests that hold it, which exist", () => {
    expect(adrIndexRaw).toContain("[0021](0021-agents-per-project.md)");
    const tests = lf(agentsTestsRawAsIs);
    for (const name of [
      "an_agent_is_stored_per_project_read_back_updated_and_removed",
      "a_name_is_taken_within_a_project_and_a_field_that_is_not_allowed_is_refused",
      "an_orchestrator_is_in_the_same_project_never_itself_never_a_cycle_and_is_not_removed_while_others_answer_to_it",
      "two_writers_each_making_a_link_that_is_fine_alone_do_not_make_a_ring",
      "a_file_from_a_newer_layout_or_made_by_something_else_is_refused_and_left_as_it_was",
    ]) {
      expect(tests, name).toContain(`fn ${name}(`);
    }
    expect(tests.split("\n#[test]\n").length - 1 + (tests.startsWith("#[test]\n") ? 1 : 0)).toBe(13);
    expect(adr).toContain("`agents_store.rs` (13 tests)");
    expect(lf(supervisorCoreTestsRaw)).toContain("fn a_resumed_session_starts_on_the_agent_and_model_it_was_started_with(");
    expect(lf(supervisorCoreTestsRaw)).toContain("fn a_router_starts_each_session_on_the_factory_its_backend_names_and_refuses_an_unregistered_one(");
    expect(lf(appSupervisorTestsRawAsIs)).toContain("fn a_session_started_as_an_agent_runs_on_that_agents_backend_and_model_and_an_unusable_provider_is_refused(");
    expect(lf(supervisorProtocolTestsRaw)).toContain("fn a_start_names_its_agent_and_model_and_leaves_them_out_when_there_are_none(");
  });

  it("says what the code does, and the code does it", () => {
    const agents = lf(agentsSrcAsIs);
    // the mark that tells the two files of Dream Command apart, in the record and in both files' code
    expect(adr).toContain("`application_id` 0x44434147");
    expect(agents).toContain("pub const APPLICATION_ID: i64 = 0x4443_4147;");
    expect(lf(eventLogSrcAsIs)).toContain("if application == crate::agents::APPLICATION_ID {");
    // the write transaction that holds the orchestrator rules
    expect(adr).toContain("Who answers to whom is held in one write transaction.");
    expect(agents).toContain("TransactionBehavior::Immediate");
    // the router, Claude registration, and conditional Codex registration
    expect(lf(routerSrcAsIs)).toContain("Some(factory) => factory.start(spec, sink),");
    expect(lf(appSupervisorRaw)).toContain("let mut claude = ClaudeFactory::new(options).with_instructions(instructions.clone());");
    expect(lf(appSupervisorRaw)).toContain("RouterFactory::new().with(BACKEND_NAME, Arc::new(claude))");
    expect(lf(appSupervisorRaw)).toContain("if let Some(codex) = codex {");
    expect(lf(appSupervisorRaw)).toContain("router.with(CODEX_BACKEND_NAME, Arc::new(CodexFactory::new(codex).with_instructions(instructions.clone())))");
    expect(adr).toContain("**The app registers Claude and Codex when its CLI reports signed in.**");
    // the seven commands the Agents panel calls, as the record says; the session commands are not the agents'
    expect(lf(sessionsCommandsRaw)).not.toMatch(/pub async fn agent_/);
    for (const name of ["agent_list", "agent_backends", "agent_create", "agent_update", "agent_set_orchestrator", "agent_remove", "agent_start"]) {
      expect(lf(agentsCommandsRaw)).toContain(`pub async fn ${name}(`);
      // in the handler list itself: the `use` line of lib.rs names them too
      expect(lf(libRaw).slice(lf(libRaw).indexOf("generate_handler![")).split("]")[0]).toContain(`${name},`);
      expect(adr).toContain(`\`${name}\``);
    }
    expect(adr).toContain("**The window reaches agents through seven commands, and the Agents panel calls each**");
    expect(adr).toContain("**the panel was not run against the real commands in a built app when this was written.**");
  });

  it("says what was and was not checked, in the words that say it", () => {
    for (const part of [
      "**No real Claude or Codex run was made with a model named by an agent when this was written.**",
      "**The orchestrator hands work to the agents that answer to it and a different provider reviews the edit.**",
      "**One gate profile still applies to every session**",
      "Removing an agent leaves the `agent_id` in the log of the sessions it ran",
      "**Seventy-six hand breakages** of the new code",
      "the first version of the race test did not catch that one",
      "The first version of the agents store accepted the session log as its own file",
    ]) {
      expect(adr, part).toContain(part);
    }
    // the record of the breakages is the one the script writes, and every row of it was caught
    const record = lf(agentsMutantsRawAsIs).trim().split("\n");
    expect(record[record.length - 1]).toBe("TOTAL 76: 76 killed, 0 not");
    expect(record.filter((l) => l.startsWith("KILLED ")).length).toBe(76);
    expect((lf(agentsMutantScriptRawAsIs).match(/^ \('/gm) ?? []).length).toBe(76);
  });

  it("is named by ADR 0017 where the contract gained the two fields", () => {
    expect(lf(adr17Raw)).toContain("**A start may name an agent and a model (work order 46af24d5, ADR 0021).**");
    expect(lf(supervisorProtocolRawAsIs)).toContain("agent_id: Option<String>,");
  });
});

describe("ADR 0022: hand-offs between agents", () => {
  const adr = lf(adr22Raw).replace(/\s+/g, " ");

  it("is in the index and fixes the store, the direction, the tools, the caller and what is not known", () => {
    expect(adrIndexRaw).toContain("[0022](0022-handoffs-between-agents.md)");
    for (const part of [
      "`handoffs.db`",
      "0x44434848",
      "`sent` (written) → `delivered`",
      "A hand-off goes down the tree and nowhere else.",
      "`send_task(agent, text)`",
      "`read_handoff(id)`",
      "`reply(id, text)`",
      "`check_replies()`",
      "The caller is the session, not an argument.",
      "The task text is never put into the target's input",
      "`mcp__dream-command__`",
      "**Claude: the way in was run on 2026-12-16**",
      "**Codex entirely**",
      "by a `ToolSearch` call first",
    ]) {
      expect(adr, part).toContain(part);
    }
  });

  it("says what was built and how it was checked, in words the code and the record bear out", () => {
    for (const part of [
      "**at its start delivery reads every open hand-off: a `sent` one is put to its agent, and a `delivered` one fails with \"the app was closed before the agent answered\"**",
      "a message the session refuses is tried again up to five times and then the hand-off fails",
      "a task that was answered or failed while it waited is not put to the agent",
      "**No real Claude was started by the app with the tools**",
      "**The panel was not run in a built app**",
      "The panel's tests were broken the same way, 22 breakages, all caught (`scripts/mutate-handoffs-panel.py`, record `docs/measurements/2026-12-17-handoffs-panel-mutants.txt`); three guards in its reads (the folder, the alive and the open-id checks) are equivalent breakages, because the round counter already drops a stale read, and are not counted.",
    ]) {
      expect(adr, part).toContain(part);
    }
    const delivery = lf(handoffDeliveryRaw);
    expect(delivery).toContain("the app was closed before the agent answered");
    expect(delivery).toContain("const MAX_SEND_TRIES: u32 = 5;");
    expect(delivery).toContain("const TICK: Duration = Duration::from_millis(100);");
    expect(delivery).toContain("if nudge.kind == Kind::Task && !h.status.is_open() {");
    // the number of breakages the record says is the number the record of the decision says, and none got through
    const total = /^TOTAL (\d+): (\d+) killed, 0 not$/m.exec(lf(handoffMutantsRaw));
    expect(total, "the record ends with its total, and none survived").not.toBeNull();
    expect(total![1]).toBe(total![2]);
    expect(adr).toContain(`**Hand breakages: ${total![1]}**`);
    expect(lf(handoffPanelMutantsRaw)).toMatch(/^TOTAL 22: 22 killed, 0 not$/m);
    expect(lf(handoffHostMutantsRaw)).toMatch(/^TOTAL 13: 13 killed, 0 not$/m);
    expect(adr).toContain("was broken the same way, 13 breakages, all caught (rows `host:` of `scripts/mutate-handoffs.py`");
    expect(lf(handoffMutantsRaw).split("\n").filter((l) => l.startsWith("KILLED ")).length).toBe(Number(total![1]));
  });
});

describe("ADR 0023: connections and the tool gateway", () => {
  const adr = lf(adr23Raw).replace(/\s+/g, " ");

  it("is in the index, is proposed, and says that nothing in it is built", () => {
    expect(adrIndexRaw).toContain("[0023](0023-connections-and-the-tool-gateway.md)");
    expect(adr).toContain("Status: proposed (2026-12-19).");
    expect(adr).toContain("Nothing in this record is built.");
  });

  it("keeps a reference to a secret and never the secret, and holds a value for one call", () => {
    expect(adr).toContain("**Dream Command stores a reference to a secret, never the secret.**");
    expect(adr).toContain("**A secret is held only for the call that needs it.**");
    expect(adr).toContain("A lookup that fails (no entry, a locked store, a manager signed out) fails the call with \"credential unavailable\" and no fallback");
  });

  it("offers an agent only the tools it was allowed, and not a tool whose hash changed", () => {
    expect(adr).toContain("The gateway offers an agent only the tools it has rows for");
    expect(adr).toContain("A tool whose hash has changed since the owner allowed it is **not offered** until the owner allows it again");
    expect(adr).toContain("A new tool of a connection is never allowed by default.");
  });

  it("has twelve decisions and records the owner's five answers, strict mode being a per-agent switch that is off by default", () => {
    expect(adr).toContain("**Strict mode is a per-agent switch, off by default (the owner's answer to question 1).**");
    const decisions = adr.split(" ## The five questions, as the owner answered them (2026-12-19) ")[0].split(" ## Decisions ")[1];
    expect((decisions.match(/ \d+\. \*\*/g) ?? []).length + (decisions.startsWith("1. **") ? 1 : 0)).toBe(12);
    const open = adr.split(" ## The five questions, as the owner answered them (2026-12-19) ")[1].split(" ## Checked and not checked ")[0];
    expect((open.match(/ \d+\. \*\*/g) ?? []).length + (open.startsWith("1. **") ? 1 : 0)).toBe(5);
    expect((open.match(/ Answer: /g) ?? []).length).toBe(5);
  });
});
