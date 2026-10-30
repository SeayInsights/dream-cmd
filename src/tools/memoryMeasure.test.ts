import { describe, expect, it } from "vitest";
import {
  appWebViewIsUp,
  checksOf,
  compareToBudget,
  conclude,
  exitCodeFor,
  formatReport,
  joinProcessData,
  resolveRoot,
  roleOf,
  selectTree,
  sharedWebViewInstances,
  summarize,
  summarizeSamples,
  waitUntil,
  webViewMissing,
  type ProcessInfo
} from "./memoryMeasure";

const MIB = 1024 * 1024;
const proc = (pid: number, ppid: number, name: string, privateMiB: number | null, commandLine = "", extra: Partial<ProcessInfo> = {}): ProcessInfo => ({
  pid,
  ppid,
  name,
  commandLine,
  privateWorkingSet: privateMiB === null ? null : privateMiB * MIB,
  workingSet: privateMiB === null ? null : privateMiB * 2 * MIB,
  privateBytes: privateMiB === null ? null : privateMiB * 3 * MIB,
  ...extra
});

// Command lines shaped like the real ones (taken from a measured run): every WebView2 process carries the app's
// --user-data-dir, quoted or not; most also carry --webview-exe-name, but the crash handler does NOT.
const host = "--webview-exe-name=dream-command.exe";
const dataDir = "C:\\Users\\x\\AppData\\Local\\com.example.app\\EBWebView";
const udd = `--user-data-dir="${dataDir}"`;
const crashpad = `"msedgewebview2.exe" --type=crashpad-handler --user-data-dir=${dataDir} --database=${dataDir}\\Crashpad`;
// the app, its WebView2 browser, gpu and renderer, a shell started from the terminal, and unrelated processes
const machine = (): ProcessInfo[] => [
  proc(1, 0, "System", 0),
  proc(100, 1, "dream-command.exe", 40, '"C:\\app\\dream-command.exe"'),
  proc(101, 100, "msedgewebview2.exe", 60, `"msedgewebview2.exe" --embedded-browser-webview=1 ${host} ${udd}`),
  proc(102, 101, "msedgewebview2.exe", 30, `"msedgewebview2.exe" --type=gpu-process ${udd} ${host} --embedded-browser-webview=1`),
  proc(103, 101, "msedgewebview2.exe", 80, `"msedgewebview2.exe" --type=renderer ${udd} ${host} --embedded-browser-webview=1`),
  proc(104, 101, "msedgewebview2.exe", 20, `"msedgewebview2.exe" --type=utility --utility-sub-type=network.mojom.NetworkService ${udd} ${host}`),
  proc(105, 101, "msedgewebview2.exe", 5, crashpad),
  proc(106, 100, "pwsh.exe", 70, '"pwsh.exe" -NoLogo'),
  proc(200, 1, "dream-command.exe", 999, '"C:\\other\\dream-command.exe"'),
  proc(201, 200, "msedgewebview2.exe", 999, `"msedgewebview2.exe" ${host} ${udd}`),
  proc(300, 1, "Code.exe", 500, '"Code.exe"')
];

describe("joinProcessData", () => {
  it("joins the counters and the process table by pid, reading numbers sent as text", () => {
    const rows = joinProcessData(
      [{ IDProcess: 7, WorkingSetPrivate: "1048576", WorkingSet: 2097152, PrivateBytes: "3145728" }],
      [{ ProcessId: 7, ParentProcessId: 3, Name: "x.exe", CommandLine: "x --flag" }]
    );
    expect(rows).toEqual([{ pid: 7, ppid: 3, name: "x.exe", commandLine: "x --flag", privateWorkingSet: 1048576, workingSet: 2097152, privateBytes: 3145728 }]);
  });

  it("keeps a process whose counters could not be read, with no figure, instead of dropping it or calling it zero", () => {
    const rows = joinProcessData([], [{ ProcessId: 9, ParentProcessId: 1, Name: "gone.exe", CommandLine: null }]);
    expect(rows).toHaveLength(1);
    expect(rows[0].privateWorkingSet).toBeNull();
    expect(rows[0].commandLine).toBe("");
  });

  it("drops a counter row whose process is not in the table (it exited between the two reads) and a row with no pid", () => {
    const rows = joinProcessData([{ IDProcess: 5, WorkingSetPrivate: 1 }, { WorkingSetPrivate: 2 }], [{ ProcessId: 6, ParentProcessId: 1, Name: "a", CommandLine: "" }]);
    expect(rows.map((r) => r.pid)).toEqual([6]);
  });
});

describe("selectTree", () => {
  it("takes the root and every descendant, children and grandchildren, and nothing else", () => {
    const { members } = selectTree(machine(), 100);
    expect(members.map((p) => p.pid).sort((a, b) => a - b)).toEqual([100, 101, 102, 103, 104, 105, 106]);
  });

  it("does not take another instance of the same program, or its WebView2 processes, or an unrelated big process", () => {
    const { members } = selectTree(machine(), 100);
    const pids = members.map((p) => p.pid);
    for (const other of [200, 201, 300]) expect(pids).not.toContain(other);
  });

  it("reports a WebView2 process of the same host program that is not under the root, so an orphan is seen rather than uncounted silently", () => {
    const { strays } = selectTree(machine(), 100);
    expect(strays.map((p) => p.pid)).toEqual([201]);
  });

  it("reports an orphaned crash handler too: it names no host program, only the app's data folder", () => {
    const all = [...machine(), proc(202, 1, "msedgewebview2.exe", 4, crashpad)];
    expect(selectTree(all, 100).strays.map((p) => p.pid)).toEqual([201, 202]);
  });

  it("recognises the data folder however it is written: quoted or not, other case, forward slashes, a trailing slash", () => {
    for (const written of [`--user-data-dir="${dataDir.toUpperCase()}"`, `--user-data-dir=${dataDir.replace(/\\/g, "/")}`, `--user-data-dir=${dataDir}\\`]) {
      const all = [...machine(), proc(203, 1, "msedgewebview2.exe", 4, `"msedgewebview2.exe" --type=utility ${written}`)];
      expect(selectTree(all, 100).strays.map((p) => p.pid), written).toContain(203);
    }
  });

  it("reads a quoted data folder that has spaces in its path", () => {
    const spaced = 'C:\\Users\\Some One\\AppData\\Local\\com.example.spaced app\\EBWebView';
    const all = [
      proc(1, 0, "System", 0),
      proc(10, 1, "app.exe", 5, '"app.exe"'),
      proc(11, 10, "msedgewebview2.exe", 5, `"msedgewebview2.exe" --user-data-dir="${spaced}" --embedded-browser-webview=1`),
      proc(12, 1, "msedgewebview2.exe", 5, `"msedgewebview2.exe" --type=utility --user-data-dir="${spaced}"`)
    ];
    expect(selectTree(all, 10).strays.map((p) => p.pid)).toEqual([12]);
  });

  it("does not report a descendant as a stray, nor a process of another program or another data folder", () => {
    const other = "--user-data-dir=C:\\Users\\x\\AppData\\Local\\com.other.app\\EBWebView";
    const all = [
      ...machine(),
      proc(400, 1, "msedgewebview2.exe", 10, `"msedgewebview2.exe" --webview-exe-name=other.exe ${other}`),
      proc(401, 1, "msedgewebview2.exe", 10, `"msedgewebview2.exe" --type=crashpad-handler ${other}`),
      proc(402, 1, "msedgewebview2.exe", 10, '"msedgewebview2.exe" --type=renderer')
    ];
    expect(selectTree(all, 100).strays.map((p) => p.pid)).toEqual([201]);
  });

  it("does not take a non-WebView2 process for a stray just because it mentions the data folder", () => {
    const all = [...machine(), proc(500, 1, "notepad.exe", 10, `"notepad.exe" --user-data-dir=${dataDir}`)];
    expect(selectTree(all, 100).strays.map((p) => p.pid)).toEqual([201]);
  });

  it("stops on a loop in the parent links instead of running forever", () => {
    const loop = [proc(1, 2, "a.exe", 1), proc(2, 1, "b.exe", 1), proc(3, 2, "c.exe", 1)];
    expect(selectTree(loop, 1).members.map((p) => p.pid).sort()).toEqual([1, 2, 3]);
  });

  it("fails naming the pid when the root is not running", () => {
    expect(() => selectTree(machine(), 4242)).toThrow(/4242/);
  });
});

describe("resolveRoot", () => {
  it("returns the pid it was given, if that process exists", () => {
    expect(resolveRoot(machine(), { pid: 100 }).pid).toBe(100);
    expect(() => resolveRoot(machine(), { pid: 5 })).toThrow(/5/);
  });

  it("finds a program by name when exactly one is running", () => {
    expect(resolveRoot(machine(), { exeName: "pwsh.exe" }).pid).toBe(106);
    expect(resolveRoot(machine(), { exeName: "PWSH.EXE" }).pid).toBe(106);
  });

  it("refuses to choose between two processes of the same name, and names them, because a guess would measure the wrong app", () => {
    expect(() => resolveRoot(machine(), { exeName: "dream-command.exe" })).toThrow(/100.*200|200.*100/);
  });

  it("fails when nothing has that name, and when it is given neither a pid nor a name", () => {
    expect(() => resolveRoot(machine(), { exeName: "nothing.exe" })).toThrow(/nothing\.exe/);
    expect(() => resolveRoot(machine(), {})).toThrow(/pid|name/i);
  });
});

describe("roleOf", () => {
  const by = (pid: number) => roleOf(machine().find((p) => p.pid === pid)!, machine().find((p) => p.pid === 100)!);
  it("names what each process is, from its command line, for the report", () => {
    expect(by(100)).toBe("app");
    expect(by(101)).toBe("webview-browser");
    expect(by(102)).toBe("webview-gpu");
    expect(by(103)).toBe("webview-renderer");
    expect(by(104)).toBe("webview-utility");
    expect(by(105)).toBe("webview-crashpad");
    expect(by(106)).toBe("child");
  });
});

describe("summarize", () => {
  it("adds up the private working set of the tree, and the other two measures beside it", () => {
    const { members } = selectTree(machine(), 100);
    const s = summarize(members, 100);
    expect(s.count).toBe(7);
    expect(s.privateWorkingSet).toBe((40 + 60 + 30 + 80 + 20 + 5 + 70) * MIB);
    expect(s.workingSet).toBe((40 + 60 + 30 + 80 + 20 + 5 + 70) * 2 * MIB);
    expect(s.privateBytes).toBe((40 + 60 + 30 + 80 + 20 + 5 + 70) * 3 * MIB);
    expect(s.incomplete).toEqual([]);
  });

  it("breaks the total down by role, so the report shows where the memory is", () => {
    const { members } = selectTree(machine(), 100);
    const s = summarize(members, 100);
    expect(s.byRole["webview-renderer"]).toEqual({ count: 1, privateWorkingSet: 80 * MIB });
    expect(s.byRole["app"]).toEqual({ count: 1, privateWorkingSet: 40 * MIB });
    expect(s.byRole["child"]).toEqual({ count: 1, privateWorkingSet: 70 * MIB });
  });

  it("lists a member with no figure as incomplete: the total is then a lower bound, not a total", () => {
    const all = machine();
    all[3] = proc(102, 101, "msedgewebview2.exe", null, `"msedgewebview2.exe" --type=gpu-process ${host}`);
    const s = summarize(selectTree(all, 100).members, 100);
    expect(s.incomplete).toEqual([102]);
    expect(s.privateWorkingSet).toBe((40 + 60 + 80 + 20 + 5 + 70) * MIB);
  });
});

describe("summarizeSamples", () => {
  it("gives the lowest, the median and the highest of the totals, with how many there were", () => {
    expect(summarizeSamples([300, 100, 200])).toEqual({ samples: 3, min: 100, median: 200, max: 300 });
    expect(summarizeSamples([100, 200, 300, 400])).toEqual({ samples: 4, min: 100, median: 250, max: 400 });
    expect(summarizeSamples([7])).toEqual({ samples: 1, min: 7, median: 7, max: 7 });
  });

  it("refuses an empty list, because no samples is not zero bytes", () => {
    expect(() => summarizeSamples([])).toThrow(/sample/i);
  });
});

describe("compareToBudget", () => {
  it("says whether a total is under the budget, in MiB (the unit Task Manager calls MB), and by how much", () => {
    expect(compareToBudget(500 * MIB, 600)).toEqual({ budgetMiB: 600, totalMiB: 500, within: true, marginMiB: 100 });
    expect(compareToBudget(650 * MIB, 600)).toEqual({ budgetMiB: 600, totalMiB: 650, within: false, marginMiB: -50 });
  });

  it("does not call a total equal to the budget under it: the target is 'under'", () => {
    expect(compareToBudget(600 * MIB, 600).within).toBe(false);
  });
});

describe("sharedWebViewInstances", () => {
  // Windows gives a second instance of a WebView2 app the first instance's browser process, so the second instance's
  // renderer is a child of the FIRST instance's tree, and the second's own tree is nearly empty.
  const twoInstances = (): ProcessInfo[] => [
    ...machine().filter((p) => p.pid < 200 || p.pid === 300),
    proc(200, 1, "dream-command.exe", 40, '"C:\\other\\dream-command.exe"'),
    proc(210, 101, "msedgewebview2.exe", 90, `"msedgewebview2.exe" --type=renderer ${udd} ${host}`)
  ];

  it("names another process of the same program when the root is a WebView2 app, because their memory cannot be told apart", () => {
    const all = twoInstances();
    const { members } = selectTree(all, 100);
    expect(sharedWebViewInstances(all, members, 100).map((p) => p.pid)).toEqual([200]);
    expect(members.map((p) => p.pid)).toContain(210);
    const other = selectTree(all, 200);
    expect(sharedWebViewInstances(all, other.members, 200).map((p) => p.pid)).toEqual([100]);
  });

  it("compares the program name without regard to case", () => {
    const all = [...twoInstances().filter((p) => p.pid !== 200), proc(200, 1, "Dream-Command.EXE", 40, '"C:\\other\\Dream-Command.EXE"')];
    expect(sharedWebViewInstances(all, selectTree(all, 100).members, 100).map((p) => p.pid)).toEqual([200]);
  });

  it("names nothing when the program is alone, or is not a WebView2 app, even if other programs share its name elsewhere", () => {
    const alone = machine().filter((p) => p.pid < 200 || p.pid === 300);
    expect(sharedWebViewInstances(alone, selectTree(alone, 100).members, 100)).toEqual([]);
    const plain = [proc(1, 0, "System", 0), proc(20, 1, "node.exe", 30, "node a"), proc(21, 1, "node.exe", 30, "node b")];
    expect(sharedWebViewInstances(plain, selectTree(plain, 20).members, 20)).toEqual([]);
  });
});

describe("webViewMissing", () => {
  const tree = (all: ProcessInfo[]) => summarize(selectTree(all, 100).members, 100);

  it("is false when the tree holds a WebView2 browser and a renderer", () => {
    expect(webViewMissing(tree(machine()))).toBe(false);
  });

  it("is true when there is no renderer, as before the window exists, or when the app's WebView2 belongs to another instance", () => {
    const noRenderer = machine().filter((p) => p.pid !== 103);
    expect(webViewMissing(tree(noRenderer))).toBe(true);
    const bare = machine().filter((p) => p.pid === 100 || p.pid === 106);
    expect(webViewMissing(tree(bare))).toBe(true);
  });

  it("is true when there is a renderer but no WebView2 browser process in the tree: a renderer started by the app itself is not enough", () => {
    // the renderer hangs directly under the app, so it is in the tree, and there is no browser process
    const all = [proc(1, 0, "System", 0), proc(100, 1, "dream-command.exe", 40, '"app.exe"'), proc(103, 100, "msedgewebview2.exe", 80, `"msedgewebview2.exe" --type=renderer ${udd} ${host}`)];
    const s = tree(all);
    expect(s.byRole["webview-renderer"]?.count).toBe(1);
    expect(s.byRole["webview-browser"]).toBeUndefined();
    expect(webViewMissing(s)).toBe(true);
  });

  it("is true when there is a browser but no renderer: the window has not drawn anything yet", () => {
    const all = [proc(1, 0, "System", 0), proc(100, 1, "dream-command.exe", 40, '"app.exe"'), proc(101, 100, "msedgewebview2.exe", 60, `"msedgewebview2.exe" --embedded-browser-webview=1 ${host} ${udd}`)];
    const s = tree(all);
    expect(s.byRole["webview-browser"]?.count).toBe(1);
    expect(s.byRole["webview-renderer"]).toBeUndefined();
    expect(webViewMissing(s)).toBe(true);
  });
});

describe("appWebViewIsUp", () => {
  it("is true for a process table in which the app's tree has a WebView2 browser and a renderer, false otherwise, false for a missing app", () => {
    expect(appWebViewIsUp(machine(), 100)).toBe(true);
    expect(appWebViewIsUp(machine().filter((p) => p.pid !== 103), 100)).toBe(false);
    expect(appWebViewIsUp(machine().filter((p) => p.pid === 100), 100)).toBe(false);
    expect(appWebViewIsUp(machine(), 4242)).toBe(false);
  });
});

describe("waitUntil", () => {
  // a clock that only moves when the code sleeps, so the loop can be run without waiting
  const clock = () => {
    let t = 0;
    const slept: number[] = [];
    return { now: () => t, sleep: async (ms: number) => void (t += ms, slept.push(ms)), slept };
  };

  it("returns at once, without sleeping, when the condition is already true", async () => {
    const c = clock();
    let checks = 0;
    await waitUntil(() => (checks++, true), { timeoutMs: 1000, intervalMs: 250, what: "x", ...c });
    expect(checks).toBe(1);
    expect(c.slept).toEqual([]);
  });

  it("checks again after each interval until the condition is true, and then stops", async () => {
    const c = clock();
    let checks = 0;
    await waitUntil(() => ++checks === 3, { timeoutMs: 10_000, intervalMs: 250, what: "x", ...c });
    expect(checks).toBe(3);
    expect(c.slept).toEqual([250, 250]);
  });

  it("gives up with an error naming what it waited for once the timeout has passed, after checking at the deadline too", async () => {
    const c = clock();
    let checks = 0;
    await expect(waitUntil(() => (checks++, false), { timeoutMs: 1000, intervalMs: 250, what: "the app's WebView2", ...c })).rejects.toThrow(/timed out waiting for the app's WebView2/);
    expect(checks).toBe(5);
    expect(c.slept).toEqual([250, 250, 250, 250]);
  });

  it("accepts a condition that becomes true exactly at the deadline", async () => {
    const c = clock();
    await waitUntil(() => c.now() >= 1000, { timeoutMs: 1000, intervalMs: 250, what: "x", ...c });
    expect(c.now()).toBe(1000);
  });

  it("checks once even with no time allowed, and then throws", async () => {
    const c = clock();
    let checks = 0;
    await expect(waitUntil(() => (checks++, false), { timeoutMs: 0, intervalMs: 250, what: "x", ...c })).rejects.toThrow(/timed out/);
    expect(checks).toBe(1);
  });
});

describe("checksOf", () => {
  it("lists the members with no figure and the strays of one sample, by pid, and whether the WebView2 browser and renderer were there", () => {
    const all = machine();
    all[3] = proc(102, 101, "msedgewebview2.exe", null, `"msedgewebview2.exe" --type=gpu-process ${udd} ${host}`);
    const { members, strays } = selectTree(all, 100);
    expect(checksOf(summarize(members, 100), strays)).toEqual({ incomplete: [102], strays: [201], webViewMissing: false });
  });

  it("is empty for a clean sample", () => {
    const all = machine().filter((p) => p.pid < 200 || p.pid === 300);
    const { members, strays } = selectTree(all, 100);
    expect(checksOf(summarize(members, 100), strays)).toEqual({ incomplete: [], strays: [], webViewMissing: false });
  });

  it("says the WebView2 was missing when the tree has no renderer", () => {
    const all = machine().filter((p) => p.pid !== 103 && (p.pid < 200 || p.pid === 300));
    const { members, strays } = selectTree(all, 100);
    expect(checksOf(summarize(members, 100), strays).webViewMissing).toBe(true);
  });
});

describe("conclude", () => {
  const clean = { incomplete: [] as number[], strays: [] as number[] };
  const totals = (...mib: number[]) => mib.map((n) => n * MIB);

  it("is valid, exit 0, when the median is under the budget and every sample is clean", () => {
    const c = conclude({ totals: totals(100, 110, 120), perSample: [clean, clean, clean], sharedInstances: [], budgetMiB: 600 });
    expect(c).toMatchObject({ valid: true, exitCode: 0, reasons: [] });
    expect(c.samples.median).toBe(110 * MIB);
  });

  it("is exit 3 when the median is not under the budget, by the median and not the highest sample", () => {
    expect(conclude({ totals: totals(500, 700, 800), perSample: [clean, clean, clean], sharedInstances: [], budgetMiB: 600 }).exitCode).toBe(3);
    expect(conclude({ totals: totals(500, 550, 900), perSample: [clean, clean, clean], sharedInstances: [], budgetMiB: 600 }).exitCode).toBe(0);
  });

  it("is NOT a valid measurement, exit 2, when any sample had a stray, however low the total", () => {
    const c = conclude({ totals: totals(4, 4, 4), perSample: [clean, { incomplete: [], strays: [5, 6] }, clean], sharedInstances: [], budgetMiB: 600 });
    expect(c.valid).toBe(false);
    expect(c.exitCode).toBe(2);
    expect(c.reasons.join(" ")).toMatch(/stray/i);
    expect(c.reasons.join(" ")).toContain("5, 6");
  });

  it("is NOT a valid measurement, exit 2, when a WebView2 app was expected and a sample's tree had no WebView2 browser and renderer", () => {
    const c = conclude({ totals: totals(4, 4, 4), perSample: [clean, { ...clean, webViewMissing: true }, clean], sharedInstances: [], expectWebView: true, budgetMiB: 600 });
    expect(c.valid).toBe(false);
    expect(c.exitCode).toBe(2);
    expect(c.reasons.join(" ")).toMatch(/no WebView2 browser and renderer/i);
    expect(c.reasons.join(" ")).toMatch(/sample 2 of 3/);
  });

  it("does not ask for WebView2 unless it was expected: a plain program is measured as it is", () => {
    const c = conclude({ totals: totals(4, 4, 4), perSample: [{ ...clean, webViewMissing: true }, clean, clean], sharedInstances: [], budgetMiB: 600 });
    expect(c.valid).toBe(true);
    expect(c.exitCode).toBe(0);
  });

  it("is NOT a valid measurement, exit 2, when another instance of the program is running, however low the total", () => {
    const c = conclude({ totals: totals(140, 140, 140), perSample: [clean, clean, clean], sharedInstances: [200], budgetMiB: 600 });
    expect(c.valid).toBe(false);
    expect(c.exitCode).toBe(2);
    expect(c.reasons.join(" ")).toMatch(/another instance/i);
    expect(c.reasons.join(" ")).toContain("200");
  });

  it("gives no 'under budget' verdict for a lower bound: a total that leaves a member out cannot show the app is under the budget", () => {
    const c = conclude({ totals: totals(100, 100, 100), perSample: [clean, { incomplete: [7], strays: [] }, clean], sharedInstances: [], budgetMiB: 600 });
    expect(c.lowerBound).toBe(true);
    expect(c.valid).toBe(false);
    expect(c.exitCode).toBe(2);
    expect(c.reasons.join(" ")).toMatch(/lower bound/i);
    expect(c.reasons.join(" ")).toMatch(/no figure/i);
    expect(c.reasons.join(" ")).toContain("7");
    expect(c.reasons.join(" ")).toMatch(/sample 2 of 3/);
  });

  it("still says OVER for a lower bound that is already over the budget: leaving a member out can only make the true total higher", () => {
    const c = conclude({ totals: totals(700, 700, 700), perSample: [{ incomplete: [7], strays: [] }, clean, clean], sharedInstances: [], budgetMiB: 600 });
    expect(c.lowerBound).toBe(true);
    expect(c.valid).toBe(true);
    expect(c.exitCode).toBe(3);
  });

});

describe("exitCodeFor", () => {
  const samples = (min: number, median: number, max: number) => ({ samples: 5, min: min * MIB, median: median * MIB, max: max * MIB });

  it("is 0 when the median is under the budget and 3 when it is not", () => {
    expect(exitCodeFor(samples(100, 200, 300), 600)).toBe(0);
    expect(exitCodeFor(samples(700, 800, 900), 600)).toBe(3);
  });

  it("goes by the median, not the lowest or the highest sample", () => {
    expect(exitCodeFor(samples(100, 700, 800), 600)).toBe(3);
    expect(exitCodeFor(samples(500, 550, 900), 600)).toBe(0);
  });

  it("is 3 when the median equals the budget: the target is 'under'", () => {
    expect(exitCodeFor(samples(600, 600, 600), 600)).toBe(3);
  });
});

describe("formatReport", () => {
  const build = (all: ProcessInfo[] = machine()) => {
    const { members, strays } = selectTree(all, 100);
    const summary = summarize(members, 100);
    return formatReport({
      label: "project open",
      rootPid: 100,
      summary,
      samples: summarizeSamples([summary.privateWorkingSet]),
      strays,
      perSample: [{ incomplete: summary.incomplete, strays: strays.map((p) => p.pid) }],
      budgetMiB: 600
    });
  };

  it("headlines the private working set total against the budget and says what the unit is", () => {
    const text = build();
    expect(text).toContain("project open");
    expect(text).toContain("305.0 MiB");
    expect(text).toMatch(/under the 600 MiB target by 295\.0 MiB/);
    expect(text).toMatch(/private working set/i);
  });

  it("lists every role with its count and size", () => {
    const text = build();
    expect(text).toMatch(/webview-renderer\s+1\s+80\.0 MiB/);
    expect(text).toMatch(/app\s+1\s+40\.0 MiB/);
  });

  it("says over the target, not under it, when it is over", () => {
    const text = build([...machine().slice(0, 3), proc(103, 101, "msedgewebview2.exe", 900, `"msedgewebview2.exe" --type=renderer ${host}`)]);
    expect(text).toMatch(/OVER the 600 MiB target by/);
    expect(text).not.toMatch(/under the 600/);
  });

  it("warns when ANY sample had a stray or a member with no figure, not only the last one, and says which samples", () => {
    const { members } = selectTree(machine(), 100);
    const clean = { incomplete: [] as number[], strays: [] as number[] };
    const text = formatReport({
      label: "x",
      rootPid: 100,
      summary: summarize(members, 100),
      samples: summarizeSamples([1, 2, 3, 4, 5].map((n) => n * MIB)),
      strays: [],
      perSample: [clean, { incomplete: [102], strays: [] }, clean, { incomplete: [], strays: [201] }, clean],
      budgetMiB: 600
    });
    expect(text).toMatch(/samples 2 and 4 of 5/);
    expect(text).toContain("102");
    expect(text).toContain("201");
  });

  it("says nothing alarming when every sample was clean, and says how many it checked", () => {
    const { members } = selectTree(machine(), 100);
    const clean = { incomplete: [] as number[], strays: [] as number[] };
    const text = formatReport({
      label: "x",
      rootPid: 100,
      summary: summarize(members, 100),
      samples: summarizeSamples([1, 2, 3].map((n) => n * MIB)),
      strays: [],
      perSample: [clean, clean, clean],
      budgetMiB: 600
    });
    expect(text).not.toMatch(/WARNING/);
    expect(text).toMatch(/all 3 samples checked: no stray process and no member without a figure/i);
  });

  it("describes a stray as belonging to the app by host or by data folder, not only by host", () => {
    const text = build();
    expect(text).toMatch(/host program or its WebView2 data folder/i);
    expect(text).not.toMatch(/name this app as their host but/i);
  });

  it("says where the process table came from: the machine, or a file it must not be taken for a measurement of the machine", () => {
    expect(build()).toMatch(/Process table: read from the machine\./);
    const { members } = selectTree(machine(), 100);
    const text = formatReport({
      label: "x",
      rootPid: 100,
      summary: summarize(members, 100),
      samples: summarizeSamples([1 * MIB]),
      strays: [],
      perSample: [{ incomplete: [], strays: [] }],
      budgetMiB: 600,
      source: "file C:/tables/replay.json"
    });
    expect(text).toMatch(/Process table: read from file C:\/tables\/replay\.json, NOT from the machine/);
    expect(text).not.toMatch(/read from the machine\./);
  });

  it("says in capitals that it is not a valid measurement, with the reasons, when it is given any", () => {
    const { members } = selectTree(machine(), 100);
    const text = formatReport({
      label: "x",
      rootPid: 100,
      summary: summarize(members, 100),
      samples: summarizeSamples([1 * MIB]),
      strays: [],
      perSample: [{ incomplete: [], strays: [] }],
      budgetMiB: 600,
      invalidReasons: ["another instance of dream-command.exe is running (pid 200)"]
    });
    expect(text).toMatch(/NOT A VALID MEASUREMENT/);
    expect(text).toContain("pid 200");
    expect(text).not.toMatch(/under the 600 MiB target/);
  });

  it("warns about strays and about members with no figure, so a low total is not trusted blindly", () => {
    const all = machine();
    all[3] = proc(102, 101, "msedgewebview2.exe", null, `"msedgewebview2.exe" --type=gpu-process ${host}`);
    const text = build(all);
    expect(text).toMatch(/stray/i);
    expect(text).toContain("201");
    expect(text).toMatch(/no figure/i);
    expect(text).toContain("102");
    expect(text).toMatch(/lower bound/i);
  });
});
