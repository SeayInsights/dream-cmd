// Starting the app under a name of its own, and stopping it for certain. The harness deletes the data folders of the
// identifier it runs under before each run, so the identifier is guarded: it must end in ".behavior", which no real
// build of Dream Command uses, or nothing is deleted and nothing is started. The build itself is guarded too: it must
// carry that identifier, or it is not run.
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, readFileSync, rmSync } from "node:fs";
import { join } from "node:path";
import { collectProcesses } from "../../src/tools/collectProcesses.ts";
import { selectTree, type ProcessInfo } from "../../src/tools/memoryMeasure.ts";
import { sleep } from "./wait.ts";

export const BEHAVIOR_IDENTIFIER = "com.twinrootsllc.dreamcommand.behavior";

/** Throws unless this is an identifier only the harness uses. The one thing standing between a run and a real profile. */
export function guardIdentifier(identifier: string): void {
  if (!/^[a-z0-9]+(\.[a-z0-9-]+)+\.behavior$/.test(identifier)) {
    throw new Error(`the identifier "${identifier}" does not end in .behavior; the harness only deletes the data of a build made for it (see behavior/tauri.behavior.conf.json)`);
  }
}

/**
 * Whether the build holds the identifier's bytes. Tauri bakes the identifier into the exe as plain UTF-8 text: measured
 * 2026-12-15, a build made with behavior/tauri.behavior.conf.json holds "com.twinrootsllc.dreamcommand.behavior" and a
 * normal debug build holds only "com.twinrootsllc.dreamcommand", so the test tells them apart. It is a strong sign and
 * not a proof (text elsewhere in a file could match), and it is the check the identifier argument alone could not make.
 */
export function exeCarriesIdentifier(exe: string, identifier: string): boolean {
  return readFileSync(exe).includes(Buffer.from(identifier, "utf8"));
}

/** Throws unless the file exists and carries the identifier: a normal build would run on, and be driven in, a real profile. */
export function guardExe(exe: string, identifier: string): void {
  if (!existsSync(exe)) throw new Error(`no such executable: ${exe} (build one: npm run behavior:build)`);
  if (!exeCarriesIdentifier(exe, identifier)) {
    throw new Error(`the executable ${exe} does not carry the identifier ${identifier}, so it was not built for the harness and would run on a real profile; build one with npm run behavior:build`);
  }
}

/** Where Tauri keeps the app data (Roaming) and where WebView2 keeps its profile (Local) for an identifier. */
export function dataDirsFor(identifier: string, env: Record<string, string | undefined> = process.env): { appData: string; local: string } {
  guardIdentifier(identifier);
  if (!env.APPDATA || !env.LOCALAPPDATA) throw new Error("APPDATA and LOCALAPPDATA are not set");
  return { appData: join(env.APPDATA, identifier), local: join(env.LOCALAPPDATA, identifier) };
}

/** Deletes both folders so a run starts from nothing. Returns what it was asked to remove. */
export function cleanData(identifier: string, env: Record<string, string | undefined> = process.env): string[] {
  const dirs = dataDirsFor(identifier, env);
  for (const dir of [dirs.appData, dirs.local]) rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  return [dirs.appData, dirs.local];
}

/** Whether something already answers on the remote debugging port, which would make a run drive the wrong window. */
export async function portIsBusy(port: number): Promise<boolean> {
  try {
    await fetch(`http://127.0.0.1:${port}/json/version`, { signal: AbortSignal.timeout(1500) });
    return true;
  } catch {
    return false;
  }
}

export interface RunningApp {
  pid: number;
  /**
   * Ends the app and everything it started, then checks they are gone. `leftover` is the pids still alive; `treeRead` is
   * false when the process table could not be read, in which case only the app's own pid was watched.
   */
  stop(): Promise<StopResult>;
}

export interface StopResult {
  leftover: number[];
  treeRead: boolean;
}

/**
 * What to watch when the app is stopped: its processes with their start times, read from the process table. When the table
 * cannot be read the app's own pid is all there is, and `treeRead` says so.
 */
export function watchedProcesses(
  rootPid: number,
  read: { processes(): ProcessInfo[]; creationTimes(): Map<number, number> } = { processes: collectProcesses, creationTimes: readCreationTimes }
): { known: { pid: number; created: number | null }[]; treeRead: boolean } {
  try {
    const created = read.creationTimes();
    return { known: processesStartedWith(read.processes(), created, rootPid).map((p) => ({ pid: p.pid, created: created.get(p.pid) ?? null })), treeRead: true };
  } catch {
    return { known: [{ pid: rootPid, created: null }], treeRead: false };
  }
}

/** The run's check that nothing is left: a read that failed is not a pass, since "nothing left" then covers only the app itself. */
export function leftoverCheck(result: StopResult): { ok: boolean; detail: string } {
  if (!result.treeRead) {
    return { ok: false, detail: `could not read the process table, so only the app itself was checked${result.leftover.length > 0 ? `; left: ${result.leftover.join(",")}` : ""}` };
  }
  return { ok: result.leftover.length === 0, detail: result.leftover.join(",") };
}

/**
 * What the webview is started with: the debugging port, and grayscale text only. With sub-pixel (LCD) text, two runs of
 * the same build drew the same text with slightly different edge pixels depending on when the compositor promoted a
 * layer, so screenshots of one build differed from run to run (measured 2026-12-15, behavior/README.md).
 */
export function webViewArguments(port: number): string {
  return `--remote-debugging-port=${port} --disable-lcd-text`;
}

// A name that holds a credential, or one of the prefixes of the tools that keep theirs in the environment. A pattern, not
// a list of every name: a commit under test is built and run with whatever is left, so leaving a secret out matters more
// than keeping a harmless variable.
const SECRET_NAME = /(TOKEN|SECRET|PASSWORD|PASSWD|CREDENTIAL|API_?KEY|ACCESS_?KEY|PRIVATE_?KEY|AUTH_SOCK)/i;
const SECRET_PREFIX = /^(ANTHROPIC_|OPENAI_|CLAUDE_CODE_|AWS_|AZURE_)/i;

/** The environment a commit under test is given: this one without the variables that carry a credential. Not a sandbox. */
export function childEnvironment(env: Record<string, string | undefined> = process.env): Record<string, string | undefined> {
  return Object.fromEntries(Object.entries(env).filter(([name]) => !SECRET_NAME.test(name) && !SECRET_PREFIX.test(name)));
}

/** What the app is started with: the cleaned environment and the webview's arguments (the debugging port). */
export function launchEnvironment(port: number, env: Record<string, string | undefined> = process.env): Record<string, string | undefined> {
  return { ...childEnvironment(env), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: webViewArguments(port) };
}

/** When each process started, in ms since the epoch, by pid. A pid Windows gave out again has a later start time. */
export function readCreationTimes(): Map<number, number> {
  const script =
    "$ErrorActionPreference='Stop'; Get-CimInstance Win32_Process | ForEach-Object { '{0} {1}' -f $_.ProcessId, ([DateTimeOffset]$_.CreationDate).ToUnixTimeMilliseconds() }";
  const out = execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", script], { encoding: "utf8", maxBuffer: 64 * 1024 * 1024, windowsHide: true });
  const times = new Map<number, number>();
  for (const line of out.split(/\r?\n/)) {
    const m = /^(\d+) (-?\d+)$/.exec(line.trim());
    if (m) times.set(Number(m[1]), Number(m[2]));
  }
  return times;
}

/**
 * The app's processes: its tree and its stray WebView2 processes, without any that started before the app did. The
 * process table names a parent by pid only, and Windows gives a pid out again, so a long-running process can show as the
 * app's child (measured 2026-12-15: OneDrive.Sync.Service.exe, started a day earlier, was reported as left behind by a
 * run that had cleaned up; and ten orphans of an earlier holder of the app's pid were counted in its memory).
 */
export function ownTree(all: ProcessInfo[], created: Map<number, number>, rootPid: number): { members: ProcessInfo[]; strays: ProcessInfo[] } {
  const rootStart = created.get(rootPid);
  // A process that started before the app cannot be its child, and nothing that process started can be the app's either,
  // so those are taken out of the table before the tree is walked. A start time that is unknown keeps the process: leaving
  // a real child out would hide a leak or an undercount.
  const candidates = all.filter((p) => {
    const started = created.get(p.pid);
    return p.pid === rootPid || rootStart === undefined || started === undefined || started >= rootStart;
  });
  return selectTree(candidates, rootPid);
}

export function processesStartedWith(all: ProcessInfo[], created: Map<number, number>, rootPid: number): ProcessInfo[] {
  const tree = ownTree(all, created, rootPid);
  return [...tree.members, ...tree.strays];
}

/** The pids of `known` that are still the same process: there, and with the start time they had when they were read. */
export function stillAlive(known: { pid: number; created: number | null }[], createdNow: Map<number, number>, alivePids: Set<number>): number[] {
  return known
    .filter((k) => alivePids.has(k.pid) && (k.created === null || createdNow.get(k.pid) === undefined || createdNow.get(k.pid) === k.created))
    .map((k) => k.pid);
}

export function startApp(options: { exe: string; port: number }, start: typeof spawn = spawn, env: Record<string, string | undefined> = process.env): RunningApp {
  const child = start(options.exe, [], { env: launchEnvironment(options.port, env), stdio: "ignore", detached: false, windowsHide: false });
  if (child.pid === undefined) throw new Error(`could not start ${options.exe}`);
  const pid = child.pid;
  let stopped: Promise<StopResult> | null = null;

  return {
    pid,
    stop() {
      stopped ??= (async () => {
        // The tree is read first: after the kill there is nothing left to read it from. Strays are the app's own
        // WebView2 processes that Windows did not parent to it.
        // Each is kept with its start time, so a pid Windows hands to an unrelated process later is not taken for it.
        const { known, treeRead } = watchedProcesses(pid);
        spawnSync("taskkill", ["/T", "/F", "/PID", String(pid)], { stdio: "ignore", windowsHide: true });
        let leftover = known.map((k) => k.pid);
        for (let attempt = 0; attempt < 30 && leftover.length > 0; attempt++) {
          await sleep(500);
          let createdNow = new Map<number, number>();
          try {
            createdNow = readCreationTimes();
          } catch {
            // a failed read leaves the start times unknown; the pids alone decide
          }
          const alive = new Set(collectProcesses().map((p) => p.pid));
          leftover = stillAlive(known, createdNow, alive);
        }
        return { leftover, treeRead };
      })();
      return stopped;
    }
  };
}
