import { describe, expect, it } from "vitest";
import {
  compareToBudget,
  formatReport,
  joinProcessData,
  resolveRoot,
  roleOf,
  selectTree,
  summarize,
  summarizeSamples,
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

const host = "--webview-exe-name=dream-command.exe";
// the app, its WebView2 browser, gpu and renderer, a shell started from the terminal, and unrelated processes
const machine = (): ProcessInfo[] => [
  proc(1, 0, "System", 0),
  proc(100, 1, "dream-command.exe", 40, '"C:\\app\\dream-command.exe"'),
  proc(101, 100, "msedgewebview2.exe", 60, `"msedgewebview2.exe" ${host} --embedded-browser-webview=1`),
  proc(102, 101, "msedgewebview2.exe", 30, `"msedgewebview2.exe" --type=gpu-process ${host}`),
  proc(103, 101, "msedgewebview2.exe", 80, `"msedgewebview2.exe" --type=renderer ${host}`),
  proc(104, 101, "msedgewebview2.exe", 20, `"msedgewebview2.exe" --type=utility --utility-sub-type=network.mojom.NetworkService ${host}`),
  proc(105, 101, "msedgewebview2.exe", 5, `"msedgewebview2.exe" --type=crashpad-handler ${host}`),
  proc(106, 100, "pwsh.exe", 70, '"pwsh.exe" -NoLogo'),
  proc(200, 1, "dream-command.exe", 999, '"C:\\other\\dream-command.exe"'),
  proc(201, 200, "msedgewebview2.exe", 999, `"msedgewebview2.exe" ${host}`),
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

  it("does not report a descendant as a stray, and not a stray of another program", () => {
    const all = [...machine(), proc(400, 1, "msedgewebview2.exe", 10, '"msedgewebview2.exe" --webview-exe-name=other.exe')];
    const { strays } = selectTree(all, 100);
    expect(strays.map((p) => p.pid)).toEqual([201]);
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

describe("formatReport", () => {
  const build = (all: ProcessInfo[] = machine()) => {
    const { members, strays } = selectTree(all, 100);
    const summary = summarize(members, 100);
    return formatReport({ label: "project open", rootPid: 100, summary, samples: summarizeSamples([summary.privateWorkingSet]), strays, budgetMiB: 600 });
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
