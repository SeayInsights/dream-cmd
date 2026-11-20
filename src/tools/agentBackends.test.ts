import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { spread } from "./agentSpike.ts";

// Holds ADR 0016's figures to the committed record they come from (docs/measurements/2026-11-19-agent-backends.json,
// appended to by scripts/measure-agent-backends.mjs), recomputing every number from the raw runs by code other than the one
// that wrote the ADR. It cannot say the measurement was done honestly; it says the ADR and the record agree, that each claim
// the ADR makes follows from the runs, and that nothing in the record is a failed run the ADR does not mention.
const read = (relative: string) => readFileSync(new URL(relative, import.meta.url), "utf8");
const adr = read("../../docs/adr/0016-agent-backend-spike.md");
const index = read("../../docs/adr/README.md");

interface Turn {
  firstTokenMs: number;
  isError?: boolean;
}
interface Memory {
  mib: number;
  processes: number;
  unreadable: number;
}
interface ClaudeRun {
  ok: boolean;
  spawnToInitMs: number;
  cold: Turn;
  warm: Turn[];
  memoryAfterWarmTurns: Memory;
  exitedOnStdinClose: boolean;
  exitMs: number;
}
interface CodexRun {
  ok: boolean;
  initializeMs: number;
  threadStartMs: number;
  coldFirstTokenFromStartMs: number;
  warm: Turn[];
  memoryAfterWarmTurns: Memory;
  mcpServers: Record<string, string>;
}
interface Run {
  mode: string;
  versions: { claude: string; codex: string; node: string };
  scrubbedVariables: string[];
  settings?: string;
  mcp?: string;
  model?: string | null;
  runs?: Array<ClaudeRun & CodexRun>;
  results?: Array<{ scenario: string; hooksThatRan: string[]; toolRan: boolean; toolResultWasError: boolean }>;
  models?: Array<{ id: string; isDefault: boolean }>;
  minutes?: number;
  everySeconds?: number;
  ok?: boolean;
  stillRunningAtEnd?: boolean;
  turns?: Array<{ firstTokenMs?: number; error?: string }>;
  memory?: Array<{ atMinute: number; mib: number }>;
}
const record = JSON.parse(read("../../docs/measurements/2026-11-19-agent-backends.json")) as { runs: Run[] };

const whole = (n: number) => String(Math.round(n));
const triple = (values: number[], format: (n: number) => string) => {
  const s = spread(values);
  return `${format(s.min)} / ${format(s.median)} / ${format(s.max)}`;
};
const ms = (values: number[]) => triple(values, whole);
const mib = (values: number[]) => triple(values, (n) => n.toFixed(1));
const one = <T,>(items: T[], what: string): T => {
  expect(items.length, what).toBe(1);
  return items[0];
};
const flat = (text: string) => text.replace(/\s+/g, " ");
const adrText = flat(adr);

describe("ADR 0016 and the record of the agent-backend spike", () => {
  it("states the versions and the number of variables the record says it measured with and removed", () => {
    const v = record.runs[0].versions;
    expect(adr).toContain(`Claude ${v.claude}`);
    expect(adr).toContain(v.codex);
    expect(adr).toContain(`Node ${v.node}`);
    for (const run of record.runs) expect(run.versions).toEqual(v);
    expect(adr).toContain(`without the ${record.runs[0].scrubbedVariables.length} variables that begin with \`CLAUDE\``);
    // none of them is the configuration directory, which the scrub keeps
    expect(record.runs[0].scrubbedVariables.every((name) => /^CLAUDE/i.test(name) && name.toUpperCase() !== "CLAUDE_CONFIG_DIR")).toBe(true);
  });

  it("gives the Claude table's figures as the raw runs give them, and every run in the record succeeded", () => {
    for (const settings of ["isolated", "user"]) {
      const run = one(record.runs.filter((r) => r.mode === "claude-cold" && r.settings === settings), `a claude-cold run with ${settings} settings`);
      const good = run.runs!.filter((r) => r.ok);
      expect(good.length).toBe(run.runs!.length);
      expect(good.length).toBe(3);
      const processes = new Set(good.map((r) => r.memoryAfterWarmTurns.processes));
      expect(processes.size).toBe(1);
      for (const r of good) expect(r.memoryAfterWarmTurns.unreadable).toBe(0);
      const cells = [
        String(good.length),
        ms(good.map((r) => r.spawnToInitMs)),
        ms(good.map((r) => r.cold.firstTokenMs)),
        ms(good.flatMap((r) => r.warm.map((w) => w.firstTokenMs))),
        mib(good.map((r) => r.memoryAfterWarmTurns.mib)),
        String([...processes][0])
      ];
      expect(adrText, settings).toContain(`| ${cells.join(" | ")} |`);
      // "in every run the process ended by itself when its input was closed, in under a second"
      for (const r of good) {
        expect(r.exitedOnStdinClose).toBe(true);
        expect(r.exitMs).toBeLessThan(1000);
      }
    }
  });

  it("gives the cost of the owner's hooks as the difference of the middle values, as the record gives them", () => {
    const by = (settings: string) => one(record.runs.filter((r) => r.mode === "claude-cold" && r.settings === settings), settings).runs!;
    const cold = (settings: string) => spread(by(settings).map((r) => r.cold.firstTokenMs)).median;
    const warm = (settings: string) => spread(by(settings).flatMap((r) => r.warm.map((w) => w.firstTokenMs))).median;
    expect(adrText).toContain(`The owner's hooks add about ${whole(cold("user") - cold("isolated"))} ms to the cold first token and about ${whole(warm("user") - warm("isolated"))} ms to a warm turn`);
    // and they add something: the claim is not about nothing
    expect(cold("user")).toBeGreaterThan(cold("isolated"));
    expect(warm("user")).toBeGreaterThan(warm("isolated"));
  });

  it("says what the hooks did in stream-json mode, and what the record shows they did", () => {
    const results = one(record.runs.filter((r) => r.mode === "claude-hooks"), "a claude-hooks run").results!;
    const by = Object.fromEntries(results.map((r) => [r.scenario, r]));
    // all five hooks ran when the tool was allowed, and the tool ran
    expect([...by.allow.hooksThatRan].sort()).toEqual(["PostToolUse", "PreToolUse", "SessionStart", "Stop", "UserPromptSubmit"]);
    expect(by.allow.toolRan).toBe(true);
    // a hook that denied stopped the tool, and the result was an error
    expect(by.deny.hooksThatRan).toContain("PreToolUse");
    expect(by.deny.toolRan).toBe(false);
    expect(by.deny.toolResultWasError).toBe(true);
    for (const name of ["allow", "deny"]) {
      const r = by[name];
      expect(adrText).toContain(`| ${name} | ${[...r.hooksThatRan].sort().join(", ")} | ${r.toolRan ? "yes" : "no"} | ${r.toolResultWasError ? "yes" : "no"} |`);
    }
    expect(adrText).toContain("All five fired, and a `PreToolUse` hook that denies stops the tool from running");
  });

  it("gives the Codex table's figures as the raw runs give them", () => {
    const models = one(record.runs.filter((r) => r.mode === "codex-models"), "a codex-models run").models!;
    const defaultModel = one(models.filter((m) => m.isDefault), "the account's default model").id;
    for (const mcp of ["none", "user"]) {
      const run = one(record.runs.filter((r) => r.mode === "codex-cold" && r.mcp === mcp), `a codex-cold run with mcp ${mcp}`);
      expect(run.model).toBe(defaultModel);
      const good = run.runs!.filter((r) => r.ok);
      expect(good.length).toBe(run.runs!.length);
      expect(good.length).toBe(3);
      const processes = new Set(good.map((r) => r.memoryAfterWarmTurns.processes));
      expect(processes.size).toBe(1);
      const started = Object.values(good[0].mcpServers);
      const cells = [
        String(good.length),
        ms(good.map((r) => r.initializeMs)),
        ms(good.map((r) => r.threadStartMs)),
        ms(good.map((r) => r.coldFirstTokenFromStartMs)),
        ms(good.flatMap((r) => r.warm.map((w) => w.firstTokenMs))),
        mib(good.map((r) => r.memoryAfterWarmTurns.mib)),
        String([...processes][0]),
        `${started.filter((s) => s === "ready").length} ready, ${started.filter((s) => s === "failed").length} failed`
      ];
      expect(adrText, mcp).toContain(`| ${cells.join(" | ")} |`);
    }
    // the owner's servers are everything the server started, less Codex's own
    const owner = one(record.runs.filter((r) => r.mode === "codex-cold" && r.mcp === "user"), "user mcp run").runs![0].mcpServers;
    expect(Object.keys(owner)).toContain("codex_apps");
    expect(adrText).toContain(`the owner's ${Object.keys(owner).length - 1} MCP servers`);
    // with none of the owner's servers only Codex's own started
    expect(Object.keys(one(record.runs.filter((r) => r.mode === "codex-cold" && r.mcp === "none"), "none mcp run").runs![0].mcpServers)).toEqual(["codex_apps"]);
  });

  it("states the model the account refused and the ones it offers, as the record lists them", () => {
    const models = one(record.runs.filter((r) => r.mode === "codex-models"), "a codex-models run").models!;
    expect(adrText).toContain(models.map((m) => m.id).join(", "));
    expect(adrText).toContain(`(default \`${one(models.filter((m) => m.isDefault), "default").id}\`)`);
    // the owner's configured default is not among them: that is what made every turn fail
    expect(models.map((m) => m.id)).not.toContain("gpt-6-sol");
  });

  it("gives the half hour as the record gives it, with a record of every turn", () => {
    const run = one(record.runs.filter((r) => r.mode === "codex-stability"), "a codex-stability run");
    const turns = run.turns!;
    const good = turns.filter((t) => t.error === undefined);
    const idle = run.memory!.filter((m) => m.atMinute > 2).map((m) => m.mib);
    expect(run.ok).toBe(true);
    expect(run.stillRunningAtEnd).toBe(true);
    const rows = [
      `| minutes the session ran | ${run.minutes} |`,
      `| turns sent (one every ${run.everySeconds} seconds) | ${turns.length} |`,
      `| turns that failed | ${turns.length - good.length} |`,
      `| server still running at the end | yes |`,
      `| first token per turn, ms (lowest / middle / highest) | ${ms(good.map((t) => t.firstTokenMs!))} |`,
      `| memory samples taken | ${run.memory!.length} |`,
      `| memory after the first two minutes, MiB (lowest / middle / highest) | ${mib(idle)} |`,
      `| memory at the last sample, MiB | ${run.memory![run.memory!.length - 1].mib.toFixed(1)} |`,
      `| highest memory at any sample, MiB (all in the first two minutes) | ${Math.max(...run.memory!.map((m) => m.mib)).toFixed(1)} |`
    ];
    for (const row of rows) expect(adrText).toContain(row);
    // "all in the first two minutes": the highest sample is one of the first samples, and later ones are all lower
    const highest = Math.max(...run.memory!.map((m) => m.mib));
    expect(run.memory!.filter((m) => m.mib === highest).every((m) => m.atMinute <= 2)).toBe(true);
    expect(Math.max(...idle)).toBeLessThan(highest);
    // "a bounded measurement, not the week": it ran for the time the ADR says
    expect(run.minutes).toBe(30);
  });

  it("is listed in the index of decisions, as proposed, and says what it did not measure", () => {
    expect(index).toContain("(0016-agent-backend-spike.md)");
    expect(adr).toMatch(/^Status: proposed/m);
    for (const missing of ["Work.", "Several sessions at once", "Permission prompts answered by the host", "How a hook fails.", "Claude over a long session"]) expect(adr).toContain(`**${missing}`);
  });
});
