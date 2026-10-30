import { execFileSync } from "node:child_process";
import { joinProcessData, type ProcessInfo } from "./memoryMeasure.ts";

// Reads the Windows process table and the per-process memory counters in one PowerShell run, and joins them.
// WorkingSetPrivate is the private working set in bytes (what Task Manager calls "active private working set");
// the counters are an instant's value, so a total is best taken as the median of several reads.
const SCRIPT = `
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$perf = @(Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Select-Object IDProcess, WorkingSetPrivate, WorkingSet, PrivateBytes)
$procs = @(Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CommandLine)
@{ perf = $perf; procs = $procs } | ConvertTo-Json -Depth 4 -Compress
`;

export function collectProcesses(): ProcessInfo[] {
  if (process.platform !== "win32") throw new Error("collecting process memory is implemented for Windows only");
  const out = execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", SCRIPT], {
    encoding: "utf8",
    maxBuffer: 256 * 1024 * 1024,
    windowsHide: true
  });
  const parsed = JSON.parse(out) as { perf: unknown[]; procs: unknown[] };
  return joinProcessData(parsed.perf ?? [], parsed.procs ?? []);
}
