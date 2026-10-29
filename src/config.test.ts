import { describe, expect, it } from "vitest";
import capabilitiesRaw from "../src-tauri/capabilities/default.json?raw";
import clientRaw from "./api/TauriDreamCommandClient.ts?raw";
import dbRaw from "../src-tauri/src/commands/db.rs?raw";
import libRaw from "../src-tauri/src/lib.rs?raw";
import cargoRaw from "../src-tauri/Cargo.toml?raw";
import ptyCommandsRaw from "../src-tauri/src/pty/commands.rs?raw";
import tauriPtyRaw from "./components/Terminal/tauriPty.ts?raw";
import gitRaw from "../src-tauri/src/commands/git.rs?raw";
import gitWatchRaw from "../src-tauri/src/commands/git_watch.rs?raw";
import tauriGitRaw from "./components/GitPanel/tauriGit.ts?raw";
import tauriConfRaw from "../src-tauri/tauri.conf.json?raw";
import viteConfigRaw from "../vite.config.ts?raw";

const commandSources = import.meta.glob("../src-tauri/src/commands/*.rs", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
const capabilityFiles = import.meta.glob("../src-tauri/capabilities/*.json", { query: "?raw", import: "default", eager: true }) as Record<string, string>;
// The git commands are not database commands: they live beside them in commands/ and are held to their own rules below.
// The Rust source without its `#[cfg(test)]` items (a unit test module may start programs of its own); everything
// else in the file, before or after, is production code. An item is cut from its attribute to its closing brace.
export function productionRust(source: string): string {
  let kept = "";
  let from = 0;
  for (;;) {
    const at = source.indexOf("#[cfg(test)]", from);
    if (at === -1) return kept + source.slice(from);
    kept += source.slice(from, at);
    let depth = 0;
    let end = source.indexOf("{", at);
    if (end === -1) return kept; // an attribute with no body: nothing after it can be told apart
    for (; end < source.length; end++) {
      if (source[end] === "{") depth++;
      else if (source[end] === "}" && --depth === 0) {
        end++;
        break;
      }
    }
    from = end;
  }
}

const databaseSources = Object.fromEntries(Object.entries(commandSources).filter(([file]) => !/\/git(_watch)?\.rs$/.test(file)));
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
  "form-action": ["'none'"]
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

  it("keeps debug logging on stdout only, clearing the default targets first", () => {
    const clear = libRaw.indexOf(".clear_targets()");
    const stdout = libRaw.indexOf("TargetKind::Stdout");
    expect(clear).toBeGreaterThan(-1);
    expect(stdout).toBeGreaterThan(clear);
    expect(libRaw).not.toContain("LogDir");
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

  it("registers exactly the commands the Rust sources declare and the frontend clients call", () => {
    const names = (source: string) => [...source.matchAll(/#\[tauri::command\]\s*pub (?:async )?fn ([a-z_]+)/g)].map((m) => m[1]).sort();
    const dashboard = Object.values(databaseSources).flatMap(names).sort();
    const terminal = names(ptyCommandsRaw);
    const git = [...names(gitRaw), ...names(gitWatchRaw)].sort();
    const registered = [...(libRaw.match(/generate_handler!\[([\s\S]*?)\]/)?.[1] ?? "").matchAll(/([a-z_:]+),/g)]
      .map((m) => m[1].split("::").pop() as string)
      .sort();
    const calledDashboard = [...clientRaw.matchAll(/this\.call\("([a-z_]+)"\)/g)].map((m) => m[1]).sort();
    const calledTerminal = [...tauriPtyRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    const calledGit = [...tauriGitRaw.matchAll(/invoke(?:<[^>]*>)?\(\s*"([a-z_]+)"/g)].map((m) => m[1]);
    expect(dashboard.length).toBe(9);
    expect(terminal).toEqual(["pty_ack", "pty_kill", "pty_resize", "pty_spawn", "pty_write"]);
    expect(git).toEqual(["git_diff", "git_status", "git_unwatch", "git_watch"]);
    expect(registered).toEqual([...dashboard, ...terminal, ...git].sort());
    expect(calledDashboard).toEqual(dashboard);
    expect([...new Set(calledTerminal)].sort()).toEqual(terminal);
    expect([...new Set(calledGit)].sort()).toEqual(git);
  });

  it("keeps the git commands to running git itself, on the repository's own terms", () => {
    // git is the only program they start, and it is never given what the webview sent as an option or a pattern.
    // Only the production code counts: unit tests (`#[cfg(test)]` items) start small programs of their own.
    const gitProduction = productionRust(gitRaw);
    const watchProduction = productionRust(gitWatchRaw);
    expect(gitRaw.includes("#[cfg(test)]") && gitProduction.length < gitRaw.length, "the unit tests are cut away").toBe(true);
    expect([...gitProduction.matchAll(/Command::new\(([^)]*)\)/g)].map((m) => m[1])).toEqual(['"git"']);
    expect(watchProduction).not.toMatch(/Command::new|std::process/);
    for (const flag of ["--no-optional-locks", "--literal-pathspecs", "core.fsmonitor=false", "--no-ext-diff", "--no-textconv"]) {
      expect(gitRaw, flag).toContain(flag);
    }
    // every path from the webview goes after a `--`: the staged and unstaged diffs, the untracked list and the untracked diff
    expect(gitRaw.match(/\["--", path\]/g)?.length).toBe(2);
    expect(gitRaw).toMatch(/"-z", "--", path\]/);
    expect(gitRaw).toMatch(/\["--", null, path\]/);
    // the commands are async, so a slow git runs on a worker thread and never on the thread that draws the window
    for (const command of ["git_status", "git_diff", "git_watch"]) {
      expect(`${gitRaw}${gitWatchRaw}`, command).toMatch(new RegExp(`#\\[tauri::command\\]\\s*pub async fn ${command}\\(`));
    }
    expect(gitRaw).toMatch(/spawn_blocking/);
    // no command takes a program, arguments or an environment; `path` is allowed here (it is the file to diff)
    const signatures = [...`${gitRaw}${gitWatchRaw}`.matchAll(/#\[tauri::command\]\s*pub (?:async )?fn ([a-z_]+)\(([^)]*)\)/g)];
    expect(signatures).toHaveLength(4);
    const namesOf = (params: string) => [...params.matchAll(/\b([a-z_]+)\s*:(?!:)/g)].map((m) => m[1]);
    for (const [, name, params] of signatures) {
      for (const forbidden of ["program", "command", "cmd", "args", "argv", "shell", "exe", "executable", "env", "environment", "envs"]) {
        expect(namesOf(params), `${name} must not accept ${forbidden}`).not.toContain(forbidden);
      }
    }
    // The exact parameters of every git command, so that nothing the webview sends can become a git option.
    const params = Object.fromEntries(signatures.map(([, name, list]) => [name, namesOf(list)]));
    expect(params).toEqual({
      git_status: ["repo"],
      git_diff: ["repo", "path", "area"],
      git_watch: ["state", "webview", "repo", "on_change"],
      git_unwatch: ["state", "id"]
    });
    // and none of them reaches the Dream Studio database
    expect(`${gitRaw}${gitWatchRaw}`).not.toMatch(/open_db|Connection::open|rusqlite/);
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

describe("productionRust", () => {
  const fixture = (before: string, test: string, after: string) => `${before}\n#[cfg(test)]\n${test}\n${after}`;

  it("removes a test module and keeps the code on both sides of it", () => {
    const out = productionRust(fixture("fn before() {}", "mod tests { fn t() { let x = Command::new(\"sh\"); } }", "fn after() { Command::new(\"git\"); }"));
    expect(out).toContain("fn before()");
    expect(out).toContain("fn after()");
    expect(out).not.toContain("sh");
  });

  it("keeps production code that comes after the test module, so that a program started there is seen", () => {
    const out = productionRust(fixture("", "mod tests { fn t() {} }", "fn sneaky() { Command::new(\"sh\"); }"));
    expect(out).toMatch(/Command::new\("sh"\)/);
  });

  it("removes every test item, not only the first, and keeps what lies between them", () => {
    const source = "fn a() {}\n#[cfg(test)]\nfn helper() { Command::new(\"cmd\"); }\nfn middle() { Command::new(\"sh\"); }\n#[cfg(test)]\nmod tests { fn t() {} }\nfn z() {}";
    const out = productionRust(source);
    expect(out).toContain("fn middle()");
    expect(out).toMatch(/Command::new\("sh"\)/);
    expect(out).not.toMatch(/Command::new\("cmd"\)/);
    expect(out).toContain("fn z()");
  });

  it("copes with braces nested inside the test module", () => {
    const out = productionRust(fixture("fn a() {}", "mod tests { fn t() { if true { let v = vec![1]; } } }", "fn b() {}"));
    expect(out).toContain("fn a()");
    expect(out).toContain("fn b()");
    expect(out).not.toContain("vec!");
  });

  it("returns the whole source when there is no test item", () => {
    expect(productionRust("fn only() {}")).toBe("fn only() {}");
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
      windows: [{ title: "Dream Command", width: 1280, height: 800, resizable: true, fullscreen: false }],
      security: {
        csp: "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self' ipc: http://ipc.localhost; base-uri 'self'; form-action 'none'",
        devCsp:
          "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self' ipc: http://ipc.localhost http://localhost:5173 ws://localhost:5173; base-uri 'self'; form-action 'none'"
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
