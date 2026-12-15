// Drives ONE build of the real Dream Command window through the scenarios and records what it saw.
//
//   npx tauri build --no-bundle --config behavior/tauri.behavior.conf.json      (a build made for the harness)
//   node behavior/run.ts --exe src-tauri/target/release/dream-command.exe --out <folder> [--scenarios files,audit]
//        [--sha <commit the build was made from>] [--port 9222] [--identifier <...>.behavior] [--keep-work]
//
// The build runs under its own identifier, so its app data and its webview profile are not yours; both are deleted before
// and after the run, and the identifier is refused unless it ends in ".behavior". The build is refused too unless it
// carries that identifier. Windows only. See behavior/README.md.
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { collectProcesses } from "../src/tools/collectProcesses.ts";
import { summarize } from "../src/tools/memoryMeasure.ts";
import { BEHAVIOR_IDENTIFIER, cleanData, dataDirsFor, guardExe, guardIdentifier, leftoverCheck, ownTree, portIsBusy, readCreationTimes, startApp } from "./lib/app.ts";
import type { StopResult } from "./lib/app.ts";
import { connectToPage, type Cdp } from "./lib/cdp.ts";
import { createRecorder, type CheckResult, type Run } from "./lib/evidence.ts";
import { VOLATILE_MASKS, capturePage, drainCalls, installInstruments, listDir, pathMasks, readCalls } from "./lib/page.ts";
import { sleep, until } from "./lib/wait.ts";
import { scenarioIds, scenarios, type ScenarioId } from "./scenarios/index.ts";
import type { ScenarioContext } from "./scenarios/types.ts";

export interface RunOptions {
  exe: string;
  out: string;
  identifier: string;
  port: number;
  scenarios: ScenarioId[];
  /** The commit the build was made from, if the caller knows it. Never guessed. */
  sha: string | null;
  keepWork: boolean;
  /** How many times to run (the stability command uses it). */
  runs: number;
}

export function parseArgs(argv: string[]): RunOptions {
  const values = new Map<string, string>();
  let keepWork = false;
  const known = new Set(["exe", "out", "identifier", "port", "scenarios", "sha", "runs"]);
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]!;
    if (!arg.startsWith("--")) throw new Error(`unexpected argument ${arg}`);
    const name = arg.slice(2);
    if (name === "keep-work") {
      keepWork = true;
      continue;
    }
    if (!known.has(name)) throw new Error(`unknown option --${name}`);
    const value = argv[i + 1];
    if (value === undefined || value.startsWith("--")) throw new Error(`--${name} needs a value`);
    values.set(name, value);
    i += 1;
  }
  const exe = values.get("exe");
  const out = values.get("out");
  if (!exe) throw new Error("--exe is required");
  if (!out) throw new Error("--out is required");
  const port = Number(values.get("port") ?? 9222);
  if (!Number.isInteger(port) || port < 1 || port > 65535) throw new Error("--port must be a number");
  const runs = Number(values.get("runs") ?? 1);
  if (!Number.isInteger(runs) || runs < 1) throw new Error("--runs must be a whole number of at least 1");
  const chosen = (values.get("scenarios") ?? scenarioIds.join(",")).split(",").map((s) => s.trim()).filter(Boolean);
  for (const id of chosen) {
    if (!(scenarioIds as readonly string[]).includes(id)) throw new Error(`no scenario "${id}"; the scenarios are ${scenarioIds.join(", ")}`);
  }
  return {
    exe,
    out,
    identifier: values.get("identifier") ?? BEHAVIOR_IDENTIFIER,
    port,
    scenarios: chosen as ScenarioId[],
    sha: values.get("sha") ?? null,
    keepWork,
    runs
  };
}

export interface RunResult {
  run: Run;
  failed: CheckResult[];
  /** Pids of the app's processes still alive after it was stopped. Empty when it is really gone. */
  leftover: number[];
}

function memoryOf(pid: number) {
  const all = collectProcesses();
  // By start time as well as by parent pid: a pid Windows gave out again must not bring an earlier parent's orphans in.
  const { members, strays } = ownTree(all, readCreationTimes(), pid);
  const s = summarize(members, pid);
  return { processes: s.count, privateWorkingSet: s.privateWorkingSet, workingSet: s.workingSet, privateBytes: s.privateBytes, byRole: s.byRole, unreadable: s.incomplete.length, strays: strays.length };
}

export async function runBuild(options: RunOptions): Promise<RunResult> {
  guardIdentifier(options.identifier);
  const exe = resolve(options.exe);
  const out = resolve(options.out);
  // before anything is deleted, started or asked of the port: the build must be one made for the harness
  guardExe(exe, options.identifier);
  if (await portIsBusy(options.port)) throw new Error(`something already answers on port ${options.port}; stop it or pass --port, so the run does not drive another window`);

  const dirs = dataDirsFor(options.identifier);
  cleanData(options.identifier);
  // A folder with a fixed name, emptied first: its path appears in screenshots, so a name that changed every run
  // would make every screenshot differ. Two runs at once are not possible anyway (one port, one identifier).
  const workDir = join(tmpdir(), "behavior-work");
  rmSync(workDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  mkdirSync(workDir, { recursive: true });
  const rec = createRecorder(out, [...pathMasks(workDir, "<work>"), ...pathMasks(dirs.appData, "<appdata>"), ...pathMasks(dirs.local, "<localdata>"), ...VOLATILE_MASKS]);
  const startedAt = new Date().toISOString();
  const app = startApp({ exe, port: options.port });
  let cdp: Cdp | null = null;
  let failure: unknown = null;
  let leftover: number[] = [];
  let stopResult: StopResult = { leftover: [], treeRead: false };

  try {
    const page = await until(
      "the window",
      async (): Promise<Cdp | null> => {
        const candidate = await connectToPage(options.port);
        try {
          if (await candidate.evaluate<boolean>(`!!document.querySelector(".app-shell")`)) return candidate;
        } catch {
          // not ready: close and look again
        }
        candidate.close();
        return null;
      },
      { timeoutMs: 120_000, intervalMs: 300 }
    );
    cdp = page;
    const collector = await installInstruments(page);

    const freshPage = async () => {
      collector.drain();
      await page.evaluate(`localStorage.removeItem("dream-command.workspace-root"), true`);
      const loaded = new Promise<void>((resolveLoaded) => {
        const off = page.on("Page.loadEventFired", () => {
          off();
          resolveLoaded();
        });
      });
      await page.send("Page.reload");
      await Promise.race([loaded, sleep(20_000)]);
      await until("the shell on a fresh page", () => page.evaluate<boolean>(`!!document.querySelector(".app-shell") && !!document.querySelector(".top-bar") && !!window.__behavior`), { timeoutMs: 60_000 });
      const wrapped = await page.evaluate<boolean>(`window.__behavior.bridge === true`);
      if (!wrapped) throw new Error("the page's Tauri invoke bridge could not be wrapped, so the commands it calls cannot be recorded");
      await drainCalls(page);
    };

    for (const id of options.scenarios) {
      const scenario = scenarios[id];
      const ctx: ScenarioContext = {
        id,
        cdp: page,
        rec,
        console: collector,
        workDir,
        appDataDir: dirs.appData,
        pid: app.pid,
        freshPage,
        capture: (label, kinds, scope) => capturePage(page, rec, id, label, kinds, scope, collector),
        peekCalls: () => readCalls(page, { drain: false }),
        captureDataDir: (label) => void rec.record(id, `${label}-datadir`, "datadir", listDir(dirs.appData, (path) => /^(audit|gate)\//.test(path))),
        captureMemory: (label) => void rec.record(id, `${label}-memory`, "memory", memoryOf(app.pid)),
        check: (name, ok, detail) => void rec.check(id, name, ok, detail)
      };
      try {
        await scenario.run(ctx);
        rec.check(id, "the scenario ran to its end", true);
      } catch (error) {
        rec.check(id, "the scenario ran to its end", false, error instanceof Error ? error.message : String(error));
        try {
          const shot = await page.send<{ data: string }>("Page.captureScreenshot", { format: "png" });
          rec.record(id, "failure-shot", "screenshot", Buffer.from(shot.data, "base64"));
        } catch {
          // no picture of the failure: the check above already says what failed
        }
      }
    }
  } catch (error) {
    failure = error;
  } finally {
    cdp?.close();
    stopResult = await app.stop();
    leftover = stopResult.leftover;
  }

  try {
    if (failure) throw failure;
    {
      const gone = leftoverCheck(stopResult);
      rec.check("runner", "the app and everything it started is gone after the run", gone.ok, gone.detail);
    }
    const run = rec.finish({
      build: { sha: options.sha, identifier: options.identifier, exeSha256: createHash("sha256").update(readFileSync(exe)).digest("hex") },
      scenarios: options.scenarios,
      volatile: { startedAt, finishedAt: new Date().toISOString(), outDir: out, exe }
    });
    return { run, failed: rec.failed(), leftover };
  } finally {
    cleanData(options.identifier);
    if (!options.keepWork) rmSync(workDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
  }
}

async function main(): Promise<void> {
  const options = parseArgs(process.argv.slice(2));
  const { run, failed, leftover } = await runBuild(options);
  for (const check of run.checks) console.log(`${check.ok ? "PASS" : "FAIL"}  ${check.scenario}: ${check.name}${check.ok ? "" : `  -- ${check.detail.slice(0, 300)}`}`);
  console.log(`${run.entries.length} pieces of evidence in ${options.out}; ${failed.length} checks failed; ${leftover.length} processes left`);
  process.exitCode = failed.length === 0 && leftover.length === 0 ? 0 : 1;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((error) => {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(2);
  });
}
