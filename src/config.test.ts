import { describe, expect, it } from "vitest";
import capabilitiesRaw from "../src-tauri/capabilities/default.json?raw";
import clientRaw from "./api/TauriDreamCommandClient.ts?raw";
import analyticsClientRaw from "./api/analytics.ts?raw";
import analyticsRaw from "../src-tauri/src/commands/analytics.rs?raw";
import auditLogRaw from "../src-tauri/src/commands/audit_log.rs?raw";
import sessionsRaw from "../src-tauri/src/commands/sessions.rs?raw";
import agentsRaw from "../src-tauri/src/commands/agents.rs?raw";
import tauriAgentsRaw from "./components/AgentsPanel/tauriAgents.ts?raw";
import handoffsCommandsRaw from "../src-tauri/src/commands/handoffs.rs?raw";
import connectionsCommandsRaw from "../src-tauri/src/commands/connections.rs?raw";
import profilesCommandsRaw from "../src-tauri/src/commands/profiles.rs?raw";
import skillsCommandsRaw from "../src-tauri/src/commands/skills.rs?raw";
import tauriSkillsRaw from "./components/AgentsPanel/tauriSkills.ts?raw";
import tauriProfilesRaw from "./components/AgentsPanel/tauriProfiles.ts?raw";
import tauriHandoffsRaw from "./components/AgentsPanel/tauriHandoffs.ts?raw";
import tauriConnectionsRaw from "./components/ConnectionsPanel/tauriConnections.ts?raw";
import tauriAuditLogRaw from "./components/AuditLogPanel/tauriAuditLog.ts?raw";
import tauriSessionsRaw from "./components/SessionsPanel/tauriSessions.ts?raw";
import tauriThreadsRaw from "./components/SessionsPanel/tauriThreads.ts?raw";
import dbRaw from "../src-tauri/src/commands/db.rs?raw";
import dsWriteRaw from "../src-tauri/src/commands/ds_write.rs?raw";
import libRaw from "../src-tauri/src/lib.rs?raw";
import cargoRaw from "../src-tauri/Cargo.toml?raw";
import ptyCommandsRaw from "../src-tauri/src/pty/commands.rs?raw";
import tauriPtyRaw from "./components/Terminal/tauriPty.ts?raw";
import fsRaw from "../src-tauri/src/commands/fs.rs?raw";
import fsOpsRaw from "../src-tauri/src/commands/fs_ops.rs?raw";
import fsSearchRaw from "../src-tauri/src/commands/fs_search.rs?raw";
import repoMapRaw from "../src-tauri/src/commands/repo_map.rs?raw";
import tauriMapRaw from "./components/MapPanel/tauriMap.ts?raw";
import tauriFsRaw from "./fs/tauriFs.ts?raw";
import unsavedWorkRaw from "./api/unsavedWork.ts?raw";
import gateRaw from "../src-tauri/src/commands/gate.rs?raw";
import tauriGateRaw from "./components/GatePanel/tauriGate.ts?raw";
import dialogRaw from "../src-tauri/src/commands/dialog.rs?raw";
import diagnosticsRaw from "../src-tauri/src/commands/diagnostics.rs?raw";
import pickFolderRaw from "./api/pickFolder.ts?raw";
import notifyOwnerRaw from "./api/notifyOwner.ts?raw";
import gitRaw from "../src-tauri/src/commands/git.rs?raw";
import gitWatchRaw from "../src-tauri/src/commands/git_watch.rs?raw";
import reviewRaw from "../src-tauri/src/commands/git/review.rs?raw";
import gitWriteRaw from "../src-tauri/src/commands/git/write.rs?raw";
import tauriGitRaw from "./components/GitPanel/tauriGit.ts?raw";
import tauriReviewRaw from "./components/ReviewPanel/tauriReview.ts?raw";
import pullRequestsRaw from "../src-tauri/src/commands/pull_requests.rs?raw";
import verifiedRunRaw from "../src-tauri/src/commands/verified_run.rs?raw";
import tauriPullRequestsRaw from "./components/SessionsPanel/tauriPullRequests.ts?raw";
import workOrdersRaw from "../src-tauri/src/commands/work_orders.rs?raw";
import tauriWorkOrdersRaw from "./components/TasksPanel/tauriWorkOrders.ts?raw";
import boardWriteRaw from "../src-tauri/src/commands/board_write.rs?raw";
import boardClientRaw from "./components/Board/boardWrites.ts?raw";
import projectWriteRaw from "../src-tauri/src/commands/project_write.rs?raw";
import projectClientRaw from "./api/projectWrite.ts?raw";
import tauriConfRaw from "../src-tauri/tauri.conf.json?raw";
import viteConfigRaw from "../vite.config.ts?raw";

const commandSources = import.meta.glob("../src-tauri/src/commands/*.rs", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const capabilityFiles = import.meta.glob("../src-tauri/capabilities/*.json", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
// The git commands are not database commands: they live beside them in commands/ and are held to their own rules below.
const gitModuleFiles = Object.keys(import.meta.glob("../src-tauri/src/commands/git/*.rs", { query: "?raw", import: "default", eager: true }));
const fsModuleFiles = Object.keys(import.meta.glob("../src-tauri/src/commands/fs/*.rs", { query: "?raw", import: "default", eager: true }));
// The app's own source (not its tests, the editor benchmark spike or the test setup): what could put markup in the page.
const appSources = import.meta.glob(["./**/*.ts", "./**/*.tsx", "!./**/*.test.ts", "!./**/*.test.tsx", "!./spikes/**", "!./test/**"], { query: "?raw", import: "default", eager: true }) as Record<string, string>;

// What a Rust source may mention of starting programs and of other files. Whitespace is folded first, so a call
// split across lines is read as one; the only spans allowed are the ones that start git; anything left that names
// `Command`, a `process` path, an included file, a `#[path]` or a module other than `tests` is reported. Aliases
// (`use ... as`, `type`), full paths and extra module files all leave something behind.
const fold = (source: string) => source.replace(/\s+/g, " ").replace(/ ?:: ?/g, "::");
const GIT_ONLY_SPANS = [
  "use std::process::{Command, Stdio};",
  "use std::os::windows::process::CommandExt;",
  "-> Command",
  "mut command: Command",
  'Command::new("git")'
];
function otherProgramsOrFiles(source: string): string[] {
  let rest = fold(source);
  for (const span of GIT_ONLY_SPANS) rest = rest.split(fold(span)).join(" ");
  const found = [...rest.matchAll(/\bCommand\b|process::|::process\b|\binclude!|\binclude_str!|\binclude_bytes!|#\[path|\bextern crate\b/g)].map((m) => m[0]);
  const modules = [...rest.matchAll(/\bmod\s+(\w+)/g)].map((m) => m[1]).filter((name) => name !== "tests" && name !== "review" && name !== "write");
  return [...found, ...modules.map((name) => `mod ${name}`)];
}

const databaseSources = Object.fromEntries(Object.entries(commandSources).filter(([file]) => !/\/(analytics|dialog|diagnostics|git(_watch)?|fs(_ops|_search)?|repo_map|work_orders|board_write|project_write|ds_write|verified_run|audit_log|gate|sessions|agents|skills|handoffs|connections|profiles|pull_requests)\.rs$/.test(file)));
import packageRaw from "../package.json?raw";

const tauriConf = JSON.parse(tauriConfRaw) as { app: { security: { csp: string | null } } };
const capabilities = JSON.parse(capabilitiesRaw) as { permissions: string[] };
const pkg = JSON.parse(packageRaw) as { dependencies: Record<string, string>; devDependencies: Record<string, string> };

function directives(policy: string): Record<string, string[]> {
  return Object.fromEntries(
    policy
      .split(";")
      .map((part) => part.trim())
      .filter(Boolean)
      .map((part) => {
        const [name, ...values] = part.split(/\s+/);
        return [name, values];
      })
  );
}

const ALLOWED_PROD: Record<string, string[]> = {
  "default-src": ["'self'"],
  "script-src": ["'self'"],
  "style-src": ["'self'", "'unsafe-inline'"],
  "img-src": ["'self'", "data:"],
  "connect-src": ["'self'", "ipc:", "http://ipc.localhost"],
  "base-uri": ["'self'"],
  "form-action": ["'none'"],
  // the Files viewer shows a PDF in the window's own PDF viewer from a blob the app made itself; no other origin may be framed
  "frame-src": ["'self'", "blob:"],
  "object-src": ["blob:"]
};

describe("Tauri hardening", () => {
  it("allows exactly the production policy and nothing more", () => {
    const d = directives(tauriConf.app.security.csp ?? "");
    expect(Object.keys(d).sort()).toEqual(Object.keys(ALLOWED_PROD).sort());
    for (const [name, allowed] of Object.entries(ALLOWED_PROD)) {
      expect([...d[name]].sort(), name).toEqual([...allowed].sort());
    }
  });

  it("keeps the development policy to the same shape plus the local dev server", () => {
    const dev = directives((tauriConf.app.security as { devCsp?: string }).devCsp ?? "");
    expect(Object.keys(dev).length).toBeGreaterThan(0);
    for (const [name, values] of Object.entries(dev)) {
      const extra = values.filter((v) => !(ALLOWED_PROD[name] ?? []).includes(v));
      const permittedExtra = ["'unsafe-inline'", "http://localhost:5173", "ws://localhost:5173"];
      expect(extra.filter((v) => !permittedExtra.includes(v)), `${name} (dev) adds only the dev server`).toEqual([]);
      expect(values).not.toContain("'unsafe-eval'");
      expect(values).not.toContain("*");
    }
  });

  it("grants the webview no permissions at all, in every capability file", () => {
    expect(Object.keys(capabilityFiles).length).toBeGreaterThan(0);
    for (const [file, raw] of Object.entries(capabilityFiles)) {
      const parsed = JSON.parse(raw) as { permissions?: string[]; windows?: string[]; remote?: unknown };
      expect(parsed.permissions, file).toEqual([]);
      expect(parsed.windows ?? [], file).not.toContain("*");
      expect(parsed.remote, file).toBeUndefined();
    }
    expect(capabilities.permissions).toEqual([]);
    expect(libRaw).not.toContain("tauri_plugin_fs");
  });

  it("logs to a size-capped rolling file in every build and to stdout only when developing, clearing the default targets first", () => {
    const clear = libRaw.indexOf(".clear_targets()");
    const file = libRaw.indexOf("TargetKind::LogDir");
    const stdout = libRaw.indexOf("TargetKind::Stdout");
    expect(clear).toBeGreaterThan(-1);
    expect(file).toBeGreaterThan(clear);
    expect(stdout).toBeGreaterThan(file);
    expect(libRaw).toMatch(/\.max_file_size\(/);
    expect(libRaw).toMatch(/RotationStrategy::KeepSome\(/);
    // the console target sits behind the debug check; the file target does not
    expect(libRaw.slice(libRaw.lastIndexOf("if cfg!(debug_assertions)"), stdout)).toContain("cfg!(debug_assertions)");
    expect(libRaw.lastIndexOf("if cfg!(debug_assertions)")).toBeGreaterThan(file);
  });

  it("declares no inline capabilities in the Tauri config", () => {
    const app = tauriConf.app as { security: Record<string, unknown> } & Record<string, unknown>;
    expect(app.capabilities).toBeUndefined();
    expect(app.security.capabilities).toBeUndefined();
  });

  it("opens the database only through open_db, in every command, and nowhere else", () => {
    for (const [file, source] of Object.entries(databaseSources)) {
      if (!file.endsWith("/db.rs")) expect(source, file).not.toMatch(/Connection::open/);
      for (const match of source.matchAll(/#\[tauri::command\]\s*pub (?:async )?fn ([a-z_]+)\([^)]*\)[^{]*\{([\s\S]*?)\n\}/g)) {
        expect(match[2], `${file}: ${match[1]} must open the database through open_db()`).toContain("open_db()");
      }
    }
  });

  it("leaves the asset protocol off", () => {
    const security = tauriConf.app.security as { assetProtocol?: { enable?: boolean } };
    expect(security.assetProtocol?.enable ?? false).toBe(false);
  });

  it("does not expose the Tauri global, disable CSP asset rewriting, or open a remote capability", () => {
    const app = tauriConf.app as { withGlobalTauri?: boolean; security: { dangerousDisableAssetCspModification?: unknown } };
    expect(app.withGlobalTauri ?? false).toBe(false);
    expect(app.security.dangerousDisableAssetCspModification ?? false).toBe(false);
    expect(Object.keys(capabilities)).not.toContain("remote");
  });

  it("keeps remote origins and injected markup out of the webview, which the terminal and file commands rest on", () => {
    // ADR 0013 and 0014 accept that a script in the webview can run commands and read and write files as the user,
    // and make the webview's own content the boundary. This holds that boundary to the real configuration and source.
    // No setting anywhere in the Tauri config opens the app's commands to a remote origin.
    expect(tauriConfRaw).not.toMatch(/dangerousRemoteDomainIpcAccess|dangerous_remote_domain_ipc_access/);
    const keysOf = (value: unknown): string[] =>
      typeof value === "object" && value !== null ? Object.entries(value).flatMap(([key, inner]) => [key, ...keysOf(inner)]) : [];
    expect(keysOf(JSON.parse(tauriConfRaw)).filter((key) => /^remote/i.test(key))).toEqual([]);
    for (const [file, raw] of Object.entries(capabilityFiles)) {
      expect(keysOf(JSON.parse(raw)).filter((key) => /^remote/i.test(key)), file).toEqual([]);
      expect((JSON.parse(raw) as { windows?: string[] }).windows, file).toEqual(["main"]);
    }
    // The one window loads the app itself, not a page from somewhere else.
    for (const window of (tauriConf.app as unknown as { windows: Array<{ url?: string }> }).windows) {
      expect(window.url === undefined || !/^[a-z][a-z0-9+.-]*:/i.test(window.url), `window url ${window.url}`).toBe(true);
    }
    // Scripts come from the app only: nothing inline, no eval, no other origin, in the policy that ships.
    const production = directives(tauriConf.app.security.csp ?? "");
    expect(production["script-src"]).toEqual(["'self'"]);
    expect(production["default-src"]).toEqual(["'self'"]);
    expect(JSON.stringify(production)).not.toMatch(/unsafe-eval|https?:\/\/(?!ipc\.localhost)|\*/);
    // And the app's own code never turns text into markup: what an agent, a file or a diff says is shown as text.
    const sinks = /dangerouslySetInnerHTML|\.innerHTML\s*[+]?=|\[\s*["'`](?:inner|outer)HTML["'`]\s*\]|\.outerHTML\s*[+]?=|insertAdjacentHTML|createContextualFragment|document\.write\s*\(|\beval\s*\(|(?<![\w.$])Function\s*\(|set(?:Timeout|Interval)\s*\(\s*["'`]|srcdoc/i;
    // One file is allowed a sink on purpose: the Files preview shows a Markdown or HTML file in a frame whose sandbox has no
    // allowance (no script, form, popup or same-origin) and whose own policy fetches nothing. It may hold nothing else.
    const PREVIEW = "./components/Editor/Preview.tsx";
    const preview = appSources[PREVIEW] ?? "";
    expect(preview.match(/srcDoc=/g)?.length, "one frame in the preview file").toBe(1);
    expect(preview).toContain('sandbox=""');
    expect(preview).not.toMatch(/allow-|dangerouslySetInnerHTML|\.innerHTML|insertAdjacentHTML|document\.write|\beval\s*\(/);
    expect(preview).toContain("default-src 'none'");
    const offenders = Object.entries(appSources).filter(([file, source]) => file !== PREVIEW && sinks.test(source)).map(([file]) => file);
    expect(Object.keys(appSources).length, "the source scan found the app's files").toBeGreaterThan(20);
    expect(offenders, "source that turns text into markup or code").toEqual([]);
  });

  it("registers exactly the commands the Rust sources declare and the frontend clients call", () => {
    const names = (source: string) => [...source.matchAll(/#\[tauri::command\]\s*pub (?:async )?fn ([a-z_]+)/g)].map((m) => m[1]).sort();
    const dashboard = Object.values(databaseSources).flatMap(names).sort();
    const analytics = names(analyticsRaw);
    const terminal = names(ptyCommandsRaw);
    const git = [...names(gitRaw), ...names(gitWatchRaw), ...names(reviewRaw), ...names(gitWriteRaw)].sort();
    const files = [...names(fsRaw), ...names(fsOpsRaw), ...names(fsSearchRaw)].sort();
    const dialog = names(dialogRaw);
    const diagnostics = names(diagnosticsRaw);
    const workOrders = names(workOrdersRaw);
    const board = names(boardWriteRaw);
    const projectWrites = names(projectWriteRaw);
    const audit = names(auditLogRaw);
    const gate = names(gateRaw);
    const sessions = names(sessionsRaw);
    const agents = names(agentsRaw);
    const handoffs = names(handoffsCommandsRaw);
    const connections = names(connectionsCommandsRaw);
    const accountProfiles = names(profilesCommandsRaw);
    const skills = names(skillsCommandsRaw);
    const pullRequests = names(pullRequestsRaw);
    const repoMap = names(repoMapRaw);
    const verifiedRun = names(verifiedRunRaw);
    const registered = [...(libRaw.match(/generate_handler!\[([\s\S]*?)\]/)?.[1] ?? "").matchAll(/([a-z_:]+),/g)]
      .map((m) => m[1].split("::").pop() as string)
      .sort();
    const calledDashboard = [...clientRaw.matchAll(/this\.call\("([a-z_]+)"/g)].map((m) => m[1]).sort();
    const calledAnalytics = [...analyticsClientRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]).sort();
    const calledTerminal = [...tauriPtyRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    const calledGit = [...tauriGitRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g), ...tauriReviewRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]).filter((name) => name !== "repo_pull_request_create");
    const calledFiles = [...tauriFsRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    const calledWorkOrders = [...tauriWorkOrdersRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    const calledBoard = [...boardClientRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]).sort();
    const calledProjectWrites = [...projectClientRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]).sort();
    const calledAudit = [...tauriAuditLogRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    expect(dashboard.length).toBe(10);
    expect(analytics).toEqual(["get_analytics", "get_analytics_work"]);
    expect(terminal).toEqual(["pty_ack", "pty_kill", "pty_resize", "pty_spawn", "pty_write"]);
    expect(git).toEqual(["git_branch_create", "git_commit", "git_diff", "git_discard", "git_history", "git_push", "git_review_changes", "git_review_diff", "git_stage", "git_status", "git_unstage", "git_unwatch", "git_watch", "git_worktree_add", "git_worktree_prune", "git_worktree_remove", "git_worktree_states", "git_worktrees"]);
    expect(files).toEqual(["fs_create", "fs_delete", "fs_find", "fs_list", "fs_read", "fs_read_image", "fs_read_office", "fs_read_pdf", "fs_rename", "fs_search", "fs_write"]);
    // the folder dialog is opened by the Rust side; the window needs no permission for it and gets back only the chosen path
    expect(dialog).toEqual(["notify_owner", "pick_folder", "set_unsaved_work"]);
    // the Data and privacy page: the sizes of the folders Dream Command writes, and a file of the report and the end of the log, saved where the owner chooses
    expect(diagnostics).toEqual(["diagnostics_export", "diagnostics_report"]);
    expect(workOrders).toEqual(["get_work_order_graph"]);
    expect(board).toEqual(["board_capabilities", "board_change", "board_pending", "board_recover", "board_transition"]);
    expect(projectWrites).toEqual(["project_add"]);
    expect(audit).toEqual(["audit_log_read", "audit_log_repair"]);
    // the Gate page and the approval card: read the rules, take an allow rule away, say why a request was asked; none grants anything (ADR 0019 decision 13)
    expect(gate).toEqual(["approval_why", "gate_overview", "gate_rule_remove"]);
    // the agent sessions (work order 2e5a9944): the Sessions panel (work orders d6ab2673 and 8aeb4465) calls every one of them
    const threadCommands = ["thread_attach", "thread_create", "thread_delete", "thread_events", "thread_list", "thread_members", "thread_send"];
    expect(sessions).toEqual(["session_answer", "session_dispatch", "session_end", "session_interrupt", "session_list", "session_replay", "session_resume", "session_send", "session_start", "session_watch", ...threadCommands]);
    // the agents of a project (work order b50b027b): the Agents panel calls every one of them
    expect(agents).toEqual(["agent_backends", "agent_create", "agent_list", "agent_models", "agent_remove", "agent_set_orchestrator", "agent_signed_in", "agent_start", "agent_update"]);
    // the hand-offs of a project (work order b11768fb, ADR 0022): read only, and the Agents panel calls both
    expect(handoffs).toEqual(["handoff_cancel", "handoff_list", "handoff_read", "handoff_retry"]);
    // the connections of ADR 0023 (work order 9b95afbf): they open connections.db and the agents file, never the Dream Studio database,
    // and the Connections panel calls every one of them
    expect(connections).toEqual(["connection_add", "connection_allow", "connection_disallow", "connection_list", "connection_refresh", "connection_remove", "connection_secret_exists", "connection_secret_remove", "connection_secret_set", "connection_secret_unlock", "connection_set_strict", "connection_strict", "connection_tools"]);
    expect(accountProfiles).toEqual(["profile_create", "profile_github_status", "profile_list", "profile_select", "profile_sign_in", "profile_sign_in_open", "profile_sign_in_read", "profile_sign_in_submit", "profile_tool_status"]);
    expect(skills).toEqual(["skill_list", "skill_save"]);
    expect(pullRequests).toEqual(["repo_pull_request", "repo_pull_request_create", "repo_pull_requests"]);
    // the Map tab (work orders 93936b51, 4266599a and 200a98cb): counts the files of the open folder, reads its source files for their imports, and saves a PNG of the diagram where the owner chooses in the system's save dialog; reads only, starts no program and opens no database
    expect(repoMap).toEqual(["map_files", "map_imports", "map_save_png"]);
    expect(verifiedRun).toEqual(["verified_run_approve", "verified_run_capabilities", "verified_run_list", "verified_run_marker", "verified_run_promote", "verified_run_show", "verified_run_start"]);
    expect(registered).toEqual([...dashboard, ...analytics, ...terminal, ...git, ...files, ...dialog, ...diagnostics, ...workOrders, ...board, ...projectWrites, ...audit, ...gate, ...sessions, ...agents, ...skills, ...handoffs, ...connections, ...accountProfiles, ...pullRequests, ...repoMap, ...verifiedRun].sort());
    expect(calledDashboard).toEqual(dashboard);
    expect(calledAnalytics).toEqual(analytics);
    expect([...new Set(calledTerminal)].sort()).toEqual(terminal);
    expect([...new Set(calledGit)].sort()).toEqual(git);
    expect([...new Set(calledFiles)].sort()).toEqual(files);
    expect([...pickFolderRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g), ...notifyOwnerRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g), ...unsavedWorkRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]).sort()).toEqual(dialog);
    expect([...new Set(calledWorkOrders)].sort()).toEqual(workOrders);
    expect([...new Set(calledBoard)].sort()).toEqual(board);
    expect([...new Set(calledProjectWrites)].sort()).toEqual(projectWrites);
    expect([...new Set(calledAudit)].sort()).toEqual(audit);
    expect([...tauriGateRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g), ...tauriSessionsRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"(approval_why)"/g)].map((m) => m[1]).sort()).toEqual(gate);
    // the window has no permission to listen to a Tauri event, so no page may: the feed is a channel (a listen is refused in the real app, as a review found)
    expect(tauriSessionsRaw).not.toMatch(/api\/event/);
    const calledSessions = [...tauriSessionsRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    // Sessions reads the same registered provider roster as Agents; it does not keep a second list.
    expect([...new Set(calledSessions)].sort()).toEqual([...sessions.filter((name) => name.startsWith("session_")), "agent_backends", "approval_why"].sort());
    const calledThreads = [...tauriThreadsRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    expect([...new Set(calledThreads)].sort()).toEqual(threadCommands);
    const calledAgents = [...tauriAgentsRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    expect([...new Set(calledAgents)].sort()).toEqual(agents);
    // the window has no permission to listen to a Tauri event; the agent commands carry the fields of an agent and an id, never request text
    expect(tauriAgentsRaw).not.toMatch(/api\/event/);
    const calledHandoffs = [...tauriHandoffsRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    expect([...new Set(calledHandoffs)].sort()).toEqual(handoffs);
    expect(tauriHandoffsRaw).not.toMatch(/api\/event/);
    const calledConnections = [...tauriConnectionsRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    expect([...new Set(calledConnections)].sort()).toEqual(connections);
    const calledSkills = [...tauriSkillsRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    expect([...new Set(calledSkills)].sort()).toEqual(skills);
    const calledProfiles = [...tauriProfilesRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    expect([...new Set(calledProfiles)].sort()).toEqual([...accountProfiles, "connection_secret_set"].sort());
    const calledPullRequests = [...tauriPullRequestsRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g), ...tauriGitRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"(repo_pull_request_create)"/g)].map((m) => m[1]);
    expect([...new Set(calledPullRequests)].sort()).toEqual(pullRequests);
    expect([...tauriMapRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1])).toEqual(repoMap);
    expect(tauriConnectionsRaw).not.toMatch(/api\/event/);
    // the parameter of the feed command: a rename on one side (Rust `on_event`, the page's `onEvent`) leaves the feed with no channel
    expect(sessionsRaw).toMatch(/pub async fn session_watch\(state: State<'_, SessionsState>, on_event: Channel<Event>\)[^{]*\{\s*watch_into\(&state, on_event\)\s*\}/);
    expect(tauriSessionsRaw).toMatch(/invoke<void>\("session_watch", \{ onEvent: channel \}\)/);
  });

  it("keeps the work-order graph command to reading Dream Studio through the read-only bridge, with one argument", () => {
    // It only reads: no statement that writes or changes the database, the database is opened only through the
    // read-only bridge, it starts no program, and the webview sends it nothing but a project id.
    // the SQL it sends is in its string literals; a write keyword there, in any case, is a write (a Rust call such as
    // `set.insert(..)` is not SQL and is not looked at here)
    const literals = [...workOrdersRaw.matchAll(/"((?:[^"\\]|\\.)*)"/g)].map((m) => m[1]);
    expect(literals.length, "the scan found the command's SQL").toBeGreaterThan(5);
    expect(literals.join("\n")).not.toMatch(/\b(?:insert|update|delete|drop|alter|create|replace|pragma|attach|vacuum)\b/i);
    expect(workOrdersRaw).toContain("open_db()?");
    expect(workOrdersRaw).not.toMatch(/Connection::open|open_db_at|OpenFlags|execute\(|execute_batch\(/);
    expect(otherProgramsOrFiles(workOrdersRaw)).toEqual([]);
    const signatures = [...workOrdersRaw.matchAll(/#\[tauri::command\]\s*pub (?:async )?fn ([a-z_]+)\(([^)]*)\)/g)];
    const namesOf = (params: string) => [...params.matchAll(/\b([a-z_]+)\s*:(?!:)/g)].map((m) => m[1]);
    expect(Object.fromEntries(signatures.map(([, name, list]) => [name, namesOf(list)]))).toEqual({ get_work_order_graph: ["project_id"] });
    // and the frontend client sends only that
    expect(tauriWorkOrdersRaw).toMatch(/invoke\("get_work_order_graph", \{ projectId \}\)/);
    expect(tauriWorkOrdersRaw).not.toMatch(/@tauri-apps\/api\/event/);
  });

  it("keeps the write path to Dream Studio to one program, run without a shell, that is never reached by the webview, and to a result that is confirmed only by a read-back (ADR 0012)", () => {
    // It starts a program, so what the webview can choose of that is held here: nothing. It is not a Tauri command, no
    // client calls it, and it is not in the list of handlers.
    // what is scanned is the code: a comment may say what the code must not do
    const code = dsWriteRaw.split("\n").filter((line) => !/^\s*\/\//.test(line)).join("\n");
    expect(code).not.toMatch(/#\[tauri::command\]/);
    expect(libRaw).not.toMatch(/ds_write/);
    expect(clientRaw + tauriGitRaw + tauriFsRaw + tauriWorkOrdersRaw + tauriPtyRaw).not.toMatch(/ds_write|write_confirmed/);
    // it starts exactly one program: Dream Studio's own command line, at the path it was located at, with Dream Studio's
    // home first and the caller's arguments after it, one each (never a command line for a shell to read)
    const starts = [...fold(code).matchAll(/Command::new\(([^)]*)\)/g)].map((m) => m[1]);
    expect(starts).toEqual(["&ds.program"]);
    expect(fold(code)).toContain('command.arg("--home").arg(&ds.home).args(args)');
    expect(code).not.toMatch(/\.arg\(&?format!|\.args\(&?format!|\bsh\b|\bcmd\b|powershell|bash|\/C\b|-c"/);
    // the program is the one in Dream Studio's own installation, not whatever is first on the PATH
    expect(fold(code)).toContain('home.join("app").join("current").join("venv").join(scripts)');
    expect(code).not.toMatch(/PATH|which\(/);
    // it never writes with SQL: it opens a database only through the read-only bridge, and has no statement that changes one
    expect(code).toContain("super::db::open_db_at(database)?");
    expect(code).not.toMatch(/Connection::open|OpenFlags|execute\(|execute_batch\(|\b(?:insert|update|delete|drop|alter|create)\b/i);
    // a write is confirmed in one place, and only after the command succeeded and a read-back said yes; a command that failed
    // returns before any read-back is made
    expect(code.match(/Ok\(Confirmed \{/g)?.length, "Confirmed is built in one place").toBe(1);
    expect(code).toMatch(/Ok\(true\) => return Ok\(Confirmed \{/);
    const failedAt = code.indexOf("if ran.code != Some(0) {");
    expect(failedAt).toBeGreaterThan(-1);
    expect(failedAt).toBeLessThan(code.indexOf("read_back(&token)"));
    // a program that runs too long is ended with everything it started, and its output is read to the end and kept short
    expect(code).toMatch(/tree\.kill\(\);[\s\S]*?WriteFailure::TimedOut/);
    expect(code).toContain("let tree = ProcessTree::adopt(&child);");
    // `ds` gets no input (a prompt could never be answered), and a write that does not carry its own token is refused before
    // `ds` is started, so a read-back can be made specific to it (an earlier record must not confirm this write)
    expect(fold(code)).toContain(".stdin(Stdio::null())");
    expect(code).toMatch(/args\.iter\(\)\.any\(\|arg\| arg\.contains\(token\.as_str\(\)\)\)/);
    // one token is one write: the function makes it and lends it to the two closures it is given, it is not `Clone`, and
    // it has no public constructor and no `Default`, so a caller can neither choose a token nor keep one for another write
    expect(code).not.toMatch(/derive\([^)]*Clone[^)]*\)\]\s*pub struct Token/);
    expect(code).not.toMatch(/impl\s+(?:std::clone::|core::clone::)?Clone\s+for\s+Token/);
    expect(fold(code)).toContain("build_args: impl FnOnce(&Token) -> Vec<String>, mut read_back: impl FnMut(&Token) -> Result<bool, String>,");
    expect(code).toMatch(/\n    fn new\(\) -> Token \{/);
    expect(code).not.toMatch(/pub fn new\(\) -> Token|impl Default for Token/);
    expect(code).toContain("let token = Token::new();");
    // everything that can be done with a token is in two impl blocks: the private constructor and `as_str`, and `Display`; a
    // function that makes one from text, a `From` for it or any other way to make one is a failure until it is looked at
    const tokenImpls = [...code.matchAll(/\bimpl\b[^{;()]*\bToken\s*\{/g)].map((m) => m[0].replace(/\s*\{$/, "").replace(/\s+/g, " ").trim());
    expect(tokenImpls).toEqual(["impl Token", "impl std::fmt::Display for Token"]);
    // and nothing else in the file returns one: the private constructor is the only function with `-> Token`
    expect(code.match(/->\s*Token\b/g)?.length).toBe(1);
    const tokenImpl = code.slice(code.indexOf("impl Token {"), code.indexOf("impl std::fmt::Display for Token"));
    expect([...tokenImpl.matchAll(/pub fn (\w+)/g)].map((m) => m[1])).toEqual(["as_str"]);
    expect(code.search(/arg\.contains\(token\.as_str\(\)\)/)).toBeLessThan(code.indexOf("run_ds(ds, &args"));
    // a read-back through `row_exists` gives up on a locked database in about a second, not in the dashboard's ten
    expect(code).toContain("connection.busy_timeout(ROW_EXISTS_BUSY_WAIT)");
    // (reading the process id, for the token, is the one other use of the `process` module, and starts nothing)
    expect(code.match(/std::process::id\(\)/g)?.length).toBe(1);
    expect(otherProgramsOrFiles(code.replace(/Command::new\(&ds\.program\)/g, 'Command::new("git")').replace("std::process::id()", "pid()"))).toEqual([]);
  });

  it("keeps the audit read command to reading one file Rust names, with a search text, and the log to appending and to the owner's repair (ADR 0015 and 0019)", () => {
    // Through this command the webview can read the audit log and can do nothing else to it: it sends a search text, and
    // where the log is, is the app's data directory and nothing the webview names. The only code that writes the file is
    // `append_many` (which `append` and `append_split` call), which adds lines, and the owner's repair, which a command of its own
    // reaches and which takes no path. What this does NOT hold: the file commands and the terminal
    // (ADR 0013 and 0014) reach any file the user can, this one included, so a script in the webview could rewrite the log
    // and its chain; ADR 0015 says so, and the page does not claim otherwise.
    const signatures = [...auditLogRaw.matchAll(/#\[tauri::command\]\s*pub (?:async )?fn ([a-z_]+)\(([^)]*)\)/g)];
    const namesOf = (params: string) => [...params.matchAll(/\b([a-z_]+)\s*:(?!:)/g)].map((m) => m[1]);
    expect(Object.fromEntries(signatures.map(([, name, list]) => [name, namesOf(list)]))).toEqual({ audit_log_read: ["app", "query"], audit_log_repair: ["app"] });
    expect(tauriAuditLogRaw).toMatch(/invoke\("audit_log_read", \{ query \}\)/);
    // the repair is sent nothing at all: not a path and not a time
    expect(tauriAuditLogRaw).toMatch(/invoke\("audit_log_repair"\)/);
    // the path is the app's data directory's, on a worker thread, and `append` is not reachable from the command
    expect(auditLogRaw).toContain("app.path().app_data_dir()");
    expect(auditLogRaw).toContain("read_log(&log_path(&dir), query.as_deref())");
    expect(auditLogRaw).toMatch(/pub async fn audit_log_read[\s\S]*?spawn_blocking/);
    const readCommand = auditLogRaw.slice(auditLogRaw.indexOf("pub async fn audit_log_read"), auditLogRaw.indexOf("pub async fn audit_log_repair"));
    expect(readCommand).not.toMatch(/\bappend\w*\(|\brepair\(/);
    // the repair command takes the data directory and the time from Rust, on a worker thread, and calls nothing but `repair`
    const repairCommand = auditLogRaw.slice(auditLogRaw.indexOf("pub async fn audit_log_repair"));
    expect(repairCommand).toContain("app.path().app_data_dir()");
    expect(repairCommand).toContain("repair(&log_path(&dir), &at)");
    expect(repairCommand).toContain("let at = now_rfc3339();");
    expect(repairCommand).toMatch(/spawn_blocking/);
    expect(repairCommand).not.toMatch(/\bappend\w*\(/);
    // what is scanned is the code: a comment may name the product or say what the code must not do
    const code = auditLogRaw.split("\n").filter((line) => !/^\s*\/\//.test(line)).join("\n");
    // it starts no program and reaches no database
    expect(otherProgramsOrFiles(code)).toEqual([]);
    expect(code).not.toMatch(/open_db|Connection::open|rusqlite/);
    // the log is written in two places: by appending lines (`append_many`), and by the owner's repair, which writes a file
    // beside it that is not there yet (`keep_file`, written beside and renamed into place) and puts a new log in place of the old
    // one in one step (`replace_log`). Nothing cuts the log in place, copies it or removes a folder; the removals are the
    // repair's own half-made files.
    expect(code.match(/OpenOptions::new\(\)/g)?.length).toBe(1);
    expect(code).toContain(".create(true).append(true).open(path)");
    // both are written beside and renamed into place, and each removes its own half-made file if it fails
    expect(code.match(/File::create\(/g)?.length).toBe(2);
    expect(code.match(/std::fs::rename\b/g)?.length).toBe(2);
    expect(code.match(/remove_file\(/g)?.length).toBe(2);
    expect(code).not.toMatch(/fs::write\(|remove_dir|set_len|truncate\(true\)|copy\(/);
    // a log that is larger than the limit is refused before it is read, and the read itself stops one byte past the limit
    // (a file can grow after its size was read, and some files report a length that is not their content)
    expect(code.indexOf("meta.len() > MAX_LOG_BYTES")).toBeGreaterThan(-1);
    expect(code.indexOf("meta.len() > MAX_LOG_BYTES")).toBeLessThan(code.indexOf("read_limited(file, MAX_LOG_BYTES)"));
    expect(code).toContain("source.take(limit.saturating_add(1)).read_to_end(&mut bytes)");
    // the one other read of a file is the repair's comparison of a file that is already there with the same length, and it is that file's
    // and not the log's
    expect(code.match(/std::fs::read\(/g)?.length).toBe(1);
    expect(code.indexOf("std::fs::read(")).toBeGreaterThan(code.indexOf("fn keep_file"));
    expect(code.indexOf("std::fs::read(")).toBeLessThan(code.indexOf("fn replace_log"));
    // a log that does not verify is not added to
    expect(code).toMatch(/if let Some\(broken\) = &verification\.broken \{\s*return Err/);
    // a log that verifies and has room is not repaired, and a log is never made larger than it can be read
    expect(code).toContain("the audit log verifies and has room, so there is nothing to repair");
    expect(code).toMatch(/if bytes\.len\(\) as u64 \+ buffer\.len\(\) as u64 > MAX_LOG_BYTES \{\s*return Err/);
    // the hash is the one the independent script computes: a fixed tag and the fields as lengths and bytes
    expect(code).toContain('hasher.update(b"dream-command-audit-v1\\n");');
    expect(libRaw).toMatch(/use commands::audit_log::\{audit_log_read, audit_log_repair\};/);
  });

  it("keeps the file commands to reading and writing files, on the folder's terms", () => {
    // A script in the webview can read and write any file the user can, through these commands or through a
    // terminal (ADR 0014); what is held here is narrower. They start no program and reach no database, the
    // webview sends no option or command line, and the path checks that keep a mistake inside the folder are there.
    expect(fsRaw.match(/#\[cfg\(test\)\]/g)?.length, "fs.rs has one test item: the declaration of its tests module").toBe(1);
    expect(fsRaw).toMatch(/#\[cfg\(test\)\]\s*mod tests;/);
    expect(otherProgramsOrFiles(fsRaw)).toEqual([]);
    expect(fsModuleFiles.map((file) => file.split("/").pop())).toEqual(["tests.rs"]);
    expect(fsRaw).not.toMatch(/open_db|Connection::open|rusqlite/);
    // the commands are async, so a slow disk runs on a worker thread and never on the thread that draws the window
    for (const command of ["fs_list", "fs_read", "fs_read_image", "fs_read_office", "fs_read_pdf", "fs_write"]) {
      expect(fsRaw, command).toMatch(new RegExp(`#\\[tauri::command\\]\\s*pub async fn ${command}\\(`));
    }
    expect(fsRaw).toMatch(/spawn_blocking/);
    const signatures = [...fsRaw.matchAll(/#\[tauri::command\]\s*pub (?:async )?fn ([a-z_]+)\(([^)]*)\)/g)];
    expect(signatures).toHaveLength(6);
    const namesOf = (params: string) => [...params.matchAll(/\b([a-z_]+)\s*:(?!:)/g)].map((m) => m[1]);
    for (const [, name, list] of signatures) {
      for (const forbidden of ["program", "command", "cmd", "args", "argv", "shell", "exe", "executable", "env", "environment", "envs"]) {
        expect(namesOf(list), `${name} must not accept ${forbidden}`).not.toContain(forbidden);
      }
    }
    expect(Object.fromEntries(signatures.map(([, name, list]) => [name, namesOf(list)]))).toEqual({
      fs_list: ["root", "dir", "all"],
      fs_read: ["root", "path"],
      fs_read_image: ["root", "path"],
      fs_read_office: ["root", "path"],
      fs_read_pdf: ["root", "path"],
      fs_write: ["root", "path", "text", "bom", "expected_version"]
    });
    // the checks that keep a path inside the folder, and the save that cannot lose a file
    for (const part of ["canonicalize()", "starts_with(&root)", '"it leaves the folder"', "is_windows_device(part)", "create_new(true)", "fs::rename(&temp, &full)", "FsError::Conflict"]) {
      expect(fsRaw, part).toContain(part);
    }
    // the webview learns why a call failed from a kind it can match on
    expect(fsRaw).toMatch(/impl Serialize for FsError/);
    // and the frontend client reaches the commands only by name
    expect(tauriFsRaw).not.toMatch(/@tauri-apps\/api\/event/);
  });

  it("keeps the git commands to running git itself, on the repository's own terms", () => {
    // git is the only program they start, and it is never given what the webview sent as an option or a pattern.
    // The whole of both files is read, with nothing cut out: git.rs's unit tests start programs of their own, so
    // they live in git/tests.rs, and git.rs only declares that module. Any other test code written inline would
    // show up here as a program that is not git.
    expect(gitRaw.match(/#\[cfg\(test\)\]/g)?.length, "git.rs has one test item: the declaration of its tests module").toBe(1);
    expect(gitRaw).toMatch(/#\[cfg\(test\)\]\s*mod tests;/);
    // What starts a program is named on a few exact lines; anything else that mentions `Command` or a process path,
    // however it is spelled, and any module or included file besides the tests, is reported.
    expect(otherProgramsOrFiles(gitRaw)).toEqual([]);
    expect(otherProgramsOrFiles(gitWatchRaw)).toEqual([]);
    expect(gitRaw).toContain('Command::new("git")');
    // and the only files under commands/git/ are the tests module and the review module, which runs no program of its
    // own: it starts git only through the functions in git.rs, so the same flags and limits apply to it
    expect(gitModuleFiles.map((file) => file.split("/").pop())).toEqual(["review.rs", "tests.rs", "write.rs"]);
    expect(gitRaw).toMatch(/\r?\nmod review;\r?\npub use review::\*;\r?\n/);
    expect(otherProgramsOrFiles(reviewRaw)).toEqual([]);
    expect(reviewRaw).not.toContain("Command::new");
    expect(reviewRaw).not.toMatch(/#\[cfg\(test\)\]/);
    // The write module (work order 32f45a11) starts git only through base_command, so it has every protection the reads have, and the one
    // thing it changes is in push: the transport allow-list is lifted there and nowhere else, because a push is the one command that needs one.
    expect(gitRaw).toMatch(/\r?\nmod write;\r?\npub use write::\*;\r?\n/);
    expect(otherProgramsOrFiles(gitWriteRaw)).toEqual([]);
    expect(gitWriteRaw).not.toContain("Command::new");
    expect(gitWriteRaw).not.toMatch(/#\[cfg\(test\)\]/);
    expect(gitWriteRaw.match(/env_remove\("GIT_ALLOW_PROTOCOL"\)/g)?.length, "only push lifts the transport allow-list").toBe(1);
    expect(gitWriteRaw.slice(gitWriteRaw.indexOf("pub fn push("), gitWriteRaw.indexOf("// ---- the commands")), "and it is inside push").toContain("env_remove(\"GIT_ALLOW_PROTOCOL\")");
    // nothing in it forces, and every path from the window goes after a `--`
    expect(gitWriteRaw).not.toMatch(/--force|--force-with-lease|"-f"\s*,\s*"-d"[^\n]*push/);
    for (const command of ["git_stage", "git_unstage", "git_discard", "git_commit", "git_branch_create", "git_history", "git_push"]) {
      expect(gitWriteRaw, command).toMatch(new RegExp(`#\\[tauri::command\\]\\s*pub async fn ${command}\\(`));
    }
    expect(gitWriteRaw).toMatch(/spawn_blocking/);
    // GIT_ALLOW_PROTOCOL=none leaves git no transport to fetch with, whatever the repository's configuration says
    for (const flag of ["--no-optional-locks", "--literal-pathspecs", "core.fsmonitor=false", "core.hooksPath=/dev/null", "--no-ext-diff", "--no-textconv", "GIT_ALLOW_PROTOCOL"]) {
      expect(gitRaw, flag).toContain(flag);
    }
    // the panel's diffs show a submodule as the two commits it moved between, never by diffing inside it (work order f97bbd79)
    expect(gitRaw).toMatch(/let common = \["--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "--submodule=short"\];/);
    // and its value: "none" allows no transport at all; any other value allows the ones it names
    expect(gitRaw).toMatch(/\.env\("GIT_ALLOW_PROTOCOL", "none"\)/);
    // every path from the webview goes after a `--`: the staged and unstaged diffs, the untracked list and the untracked diff
    expect(gitRaw.match(/\["--", path\]/g)?.length).toBe(2);
    expect(gitRaw).toMatch(/"-z", "--", path\]/);
    expect(gitRaw).toMatch(/\["--", null, path\]/);
    // the commands are async, so a slow git runs on a worker thread and never on the thread that draws the window
    for (const command of ["git_status", "git_diff", "git_watch", "git_worktrees", "git_review_changes", "git_review_diff"]) {
      expect(`${gitRaw}${gitWatchRaw}${reviewRaw}`, command).toMatch(new RegExp(`#\\[tauri::command\\]\\s*pub async fn ${command}\\(`));
    }
    expect(gitRaw).toMatch(/spawn_blocking/);
    expect(reviewRaw.match(/spawn_blocking/g)?.length, "each of the three review commands runs on a worker thread").toBe(3);
    // The review reads two commits, so it can only be given what names a branch of the repository: the base is resolved
    // against the repository's own branch list before git sees it (an option, a revision expression or a path is
    // refused), the diff is for the head the list was made at, and the file goes after a `--`.
    expect(reviewRaw.match(/resolve_base\(&root, base\)\?/g)?.length, "both reads that take a base resolve it first").toBe(2);
    // a base is checked against the repository's own refs, exactly, and not against the (cut) list the panel shows
    expect(reviewRaw).toMatch(/"show-ref", "--verify", "--quiet", full/);
    // every read of one review is made at the one commit it was given, never at the worktree's HEAD of the moment
    expect(reviewRaw).toMatch(/format!\("\{base_ref\}\.\.\.\{head\}"\)/);
    expect(reviewRaw).toMatch(/base\.starts_with\('-'\)/);
    expect(reviewRaw).toMatch(/now != head/);
    expect(reviewRaw.match(/"--", path\]/g)?.length, "the path from the webview goes after a --").toBe(1);
    expect(reviewRaw).toMatch(/check_path\(path\)\?/);
    // `--submodule=short` keeps git from looking inside a submodule (under the submodule's own configuration, which can
    // name a program) when `diff.submodule=diff` is set, in the repository's configuration or the owner's own
    // `--no-replace-objects` and `--ignore-submodules=none` keep a replace ref and an ignore-submodules setting from
    // changing what the person reads
    // `core.attributesFile` and `core.bigFileThreshold` are overridden for the review's diffs: the owner's and the repository's
    // settings for them decide whether a text file reads as binary
    for (const flag of ["--no-ext-diff", "--no-textconv", "--no-renames", "--no-color", "--submodule=short", "--ignore-submodules=none", "--no-replace-objects", "core.attributesFile=/dev/null", "core.bigFileThreshold=512m"]) {
      expect(reviewRaw, flag).toContain(flag);
    }
    // no command takes a program, arguments or an environment; `path` is allowed here (it is the file to diff)
    const signatures = [...`${gitRaw}${gitWatchRaw}${reviewRaw}`.matchAll(/#\[tauri::command\]\s*pub (?:async )?fn ([a-z_]+)\(([^)]*)\)/g)];
    expect(signatures).toHaveLength(7);
    const namesOf = (params: string) => [...params.matchAll(/\b([a-z_]+)\s*:(?!:)/g)].map((m) => m[1]);
    for (const [, name, params] of signatures) {
      for (const forbidden of ["program", "command", "cmd", "args", "argv", "shell", "exe", "executable", "env", "environment", "envs"]) {
        expect(namesOf(params), `${name} must not accept ${forbidden}`).not.toContain(forbidden);
      }
    }
    // The exact parameters of every git command, so that nothing the webview sends can become a git option.
    const params = Object.fromEntries(signatures.map(([, name, list]) => [name, namesOf(list)]));
    expect(params).toEqual({
      git_status: ["repo", "trust_filters"],
      git_diff: ["repo", "path", "area", "trust_filters"],
      git_watch: ["state", "webview", "repo", "on_change"],
      git_unwatch: ["state", "id"],
      git_worktrees: ["repo"],
      git_review_changes: ["repo", "base"],
      git_review_diff: ["repo", "base", "head", "path"]
    });
    // and none of them reaches the Dream Studio database
    expect(`${gitRaw}${gitWatchRaw}${reviewRaw}`).not.toMatch(/open_db|Connection::open|rusqlite/);
  });

  it("ends a page's repository watchers when the page reloads, and every watcher when the window closes", () => {
    expect(libRaw).toMatch(/stop_owned_by\(webview\.label\(\)\)/);
    expect(libRaw).toMatch(/WindowEvent::Destroyed[\s\S]*stop_all\(\)/);
    expect(gitWatchRaw).toMatch(/webview\.label\(\)/);
    // watch messages reach the webview over a channel, which needs no event permission
    expect(tauriGitRaw).not.toMatch(/@tauri-apps\/api\/event/);
    expect(gitWatchRaw).toMatch(/Channel<InvokeResponseBody>/);
    expect(capabilities.permissions).toEqual([]);
  });

  it("lets the webview open a terminal but never choose what runs in it", () => {
    // The default shell is already a way to run anything as the user, so a script in the webview has that
    // authority whatever is checked here (commands.rs says so). What this test holds is narrower: there is
    // no second way in. The webview may only ask for the user's default shell, in a directory, at a size,
    // and be sent the output; it cannot name a program, arguments or an environment.
    const signatures = [...ptyCommandsRaw.matchAll(/#\[tauri::command\]\s*pub fn ([a-z_]+)\(([^)]*)\)/g)];
    expect(signatures).toHaveLength(5);
    // Names are read by their "name:" shape, because a type such as State<'_, PtyState> has a comma in it.
    const namesOf = (params: string) => [...params.matchAll(/\b([a-z_]+)\s*:(?!:)/g)].map((m) => m[1]);
    for (const [, name, params] of signatures) {
      const paramNames = namesOf(params);
      expect(paramNames.length, `${name} must have parameters to check`).toBeGreaterThan(0);
      for (const forbidden of ["program", "command", "cmd", "args", "argv", "shell", "exe", "executable", "env", "environment", "envs", "path"]) {
        expect(paramNames, `${name} must not accept ${forbidden}`).not.toContain(forbidden);
      }
    }
    const spawn = signatures.find(([, name]) => name === "pty_spawn");
    // `webview` is filled in by Tauri (it is how a session knows which page opened it), not sent by the page.
    expect(namesOf(spawn?.[2] ?? "")).toEqual(["state", "webview", "cwd", "rows", "cols", "on_event"]);
  });

  it("ends a page's terminals when the page reloads, and every terminal when the window closes", () => {
    // Without this a reload leaves shells running with no way to reach them again.
    expect(libRaw).toMatch(/\.on_page_load\(/);
    expect(libRaw).toMatch(/PageLoadEvent::Started/);
    expect(libRaw).toMatch(/kill_owned_by\(webview\.label\(\)\)/);
    expect(libRaw).toMatch(/WindowEvent::Destroyed[\s\S]*kill_all\(\)/);
    expect(ptyCommandsRaw).toMatch(/spawn_owned\(webview\.label\(\)/);
  });

  it("still uses no shell or process plugin and gives the webview no permission for the terminal", () => {
    expect(cargoRaw).not.toMatch(/tauri-plugin-shell|tauri-plugin-process|tauri-plugin-pty/);
    expect(libRaw).not.toMatch(/tauri_plugin_shell|tauri_plugin_process/);
    expect(capabilities.permissions).toEqual([]);
    // Output reaches the webview over a channel passed to the command, which needs no event permission.
    expect(tauriPtyRaw).not.toMatch(/@tauri-apps\/api\/event/);
    expect(ptyCommandsRaw).toMatch(/Channel<InvokeResponseBody>/);
  });

  it("opens the Dream Studio database read-only and nowhere read-write", () => {
    expect(dbRaw).toContain("SQLITE_OPEN_READ_ONLY");
    expect(dbRaw).not.toMatch(/READ_WRITE|SQLITE_OPEN_CREATE/);
  });
});

describe("otherProgramsOrFiles (the guard that git.rs starts only git)", () => {
  const clean = 'use std::process::{Command, Stdio};\nfn base() -> Command {\n    let mut command = Command::new("git");\n    command\n}\nfn run(mut command: Command) {}\n#[cfg(test)]\nmod tests;';

  it("finds nothing in code that starts only git", () => {
    expect(otherProgramsOrFiles(clean)).toEqual([]);
  });

  it.each([
    ["a plain call to another program", 'fn a() { let _ = Command::new("sh"); }'],
    ["a full path", 'fn a() { let _ = std::process::Command::new("sh"); }'],
    ["an alias with use", "use std::process::Command as Prog;\nfn a() { let _ = Prog::new(\"sh\"); }"],
    ["a type alias", 'type Prog = Command;\nfn a() { let _ = Prog::new("sh"); }'],
    ["a call split across lines", 'fn a() { let _ = Command::\n        new("sh"); }'],
    ["a call with the program on its own line", 'fn a() { let _ = Command::new(\n        "sh"); }'],
    ["an extra module file", "pub mod helper;"],
    ["an included file", 'include!("helper.rs");'],
    ["a module at another path", '#[path = "elsewhere.rs"]\nmod sneaky;'],
    ["a process path under another prefix", "use std::os::windows::process::ExitStatusExt;"]
  ])("reports %s", (_what, extra) => {
    expect(otherProgramsOrFiles(`${clean}\n${extra}`).length).toBeGreaterThan(0);
  });

  it("does not mind how the allowed lines are spaced", () => {
    expect(otherProgramsOrFiles('use std::process::{Command, Stdio};\nfn base()\n    -> Command\n{\n    Command ::new("git")\n}')).toEqual([]);
  });
});

describe("dependency hygiene", () => {
  it("keeps build tooling out of production dependencies", () => {
    for (const tool of ["vite", "typescript", "@vitejs/plugin-react"]) {
      expect(pkg.dependencies[tool], `${tool} belongs in devDependencies`).toBeUndefined();
      expect(pkg.devDependencies[tool], `${tool} should be a devDependency`).toBeDefined();
    }
  });
});

describe("Tauri config, exactly", () => {
  it("has exactly the reviewed app section: one local window, and the reviewed policies, nothing else", () => {
    expect(tauriConf.app).toEqual({
      windows: [{ title: "Dream Command", width: 1280, height: 800, minWidth: 640, minHeight: 480, resizable: true, fullscreen: false, dragDropEnabled: false }],
      security: {
        csp: "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self' ipc: http://ipc.localhost; base-uri 'self'; form-action 'none'; frame-src 'self' blob:; object-src blob:",
        devCsp:
          "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self' ipc: http://ipc.localhost http://localhost:5173 ws://localhost:5173; base-uri 'self'; form-action 'none'; frame-src 'self' blob:; object-src blob:"
      }
    });
  });

  it("has exactly the reviewed capability file", () => {
    expect(JSON.parse(capabilitiesRaw)).toEqual({
      $schema: "../gen/schemas/desktop-schema.json",
      identifier: "default",
      description: "No webview permissions: the app's own commands need none and nothing uses a core API.",
      windows: ["main"],
      permissions: []
    });
  });

  it("serves the built frontend from disk and the dev server from localhost only", () => {
    const full = JSON.parse(tauriConfRaw) as Record<string, unknown>;
    expect(full.identifier).toBe("com.twinrootsllc.dreamcommand");
    expect(full.build).toEqual({
      frontendDist: "../dist",
      devUrl: "http://localhost:5173",
      beforeDevCommand: "npm run dev",
      beforeBuildCommand: "npm run build"
    });
    expect(Object.keys(full).sort()).toEqual(["$schema", "app", "build", "bundle", "identifier", "productName", "version"]);
    const bundle = full.bundle as { active: boolean; targets: string; icon: string[]; android?: unknown };
    expect(bundle.active).toBe(true);
    expect(bundle.icon.every((icon) => icon.startsWith("icons/"))).toBe(true);
  });

  it("keeps the dev server bound to localhost", () => {
    expect(viteConfigRaw).toMatch(/host:\s*false/);
    expect(viteConfigRaw).toMatch(/strictPort:\s*true/);
    expect(viteConfigRaw).toMatch(/port:\s*5173/);
  });
});
