import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { spread } from "./agentSpike.ts";

// Holds ADR 0016's figures and the numbers in its prose to the committed record they come from
// (docs/measurements/2026-11-19-agent-backends.json, appended to by scripts/measure-agent-backends.mjs), recomputing every
// number from the raw runs by code other than the one that wrote the ADR. It cannot say the measurement was done honestly;
// it says the ADR and the record agree, that each claim the ADR makes follows from the runs, and that the ADR says what the
// record leaves out.
const read = (relative: string) => readFileSync(new URL(relative, import.meta.url), "utf8");
const adr = read("../../docs/adr/0016-agent-backend-spike.md");
const index = read("../../docs/adr/README.md");

interface Turn {
  firstTokenMs: number;
  resultMs: number;
  costUsd?: number;
}
interface Memory {
  mib: number;
  processes: number;
  unreadable: number;
  names: string[];
}
interface ClaudeRun {
  ok: boolean;
  spawnToInitMs: number;
  cold: Turn;
  warm: Turn[];
  memoryAfterWarmTurns: Memory;
  exitedOnStdinClose: boolean;
  exitMs: number;
  systemSubtypes: string[];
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
  results?: Array<{ scenario: string; hooksThatRan: string[]; toolRan: boolean; toolUseSeen: boolean; toolResultWasError: boolean }>;
  models?: Array<{ id: string; isDefault: boolean }>;
  minutes?: number;
  everySeconds?: number;
  ok?: boolean;
  stillRunningAtEnd?: boolean;
  turns?: Array<{ firstTokenMs?: number; error?: string }>;
  memory?: Array<{ atMinute: number; mib: number }>;
  summary?: Record<string, unknown> | null;
}
const record = JSON.parse(read("../../docs/measurements/2026-11-19-agent-backends.json")) as { notes: { omittedAttempts: string }; runs: Run[] };

const whole = (n: number) => String(Math.round(n));
const triple = (values: number[], format: (n: number) => string) => {
  const s = spread(values);
  return `${format(s.min)} / ${format(s.median)} / ${format(s.max)}`;
};
const ms = (values: number[]) => triple(values, whole);
const mib = (values: number[]) => triple(values, (n) => n.toFixed(1));
const median = (values: number[]) => spread(values).median;
const one = <T,>(items: T[], what: string): T => {
  expect(items.length, what).toBe(1);
  return items[0];
};
const flat = (text: string) => text.replace(/\s+/g, " ");
const adrText = flat(adr);
const claude = (settings: string) => one(record.runs.filter((r) => r.mode === "claude-cold" && r.settings === settings), `a claude-cold run with ${settings} settings`).runs!;
const codex = (mcp: string) => one(record.runs.filter((r) => r.mode === "codex-cold" && r.mcp === mcp), `a codex-cold run with mcp ${mcp}`).runs!;
const coldFirst = (settings: string) => median(claude(settings).map((r) => r.cold.firstTokenMs));
const warmFirst = (settings: string) => median(claude(settings).flatMap((r) => r.warm.map((w) => w.firstTokenMs)));
const warmEnd = (settings: string) => median(claude(settings).flatMap((r) => r.warm.map((w) => w.resultMs)));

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

  it("gives the Claude table's figures as the raw runs give them, and every run in the record completed", () => {
    for (const settings of ["isolated", "user-no-hooks", "user"]) {
      const good = claude(settings).filter((r) => r.ok);
      expect(good.length).toBe(claude(settings).length);
      expect(good.length).toBe(3);
      for (const r of good) {
        // "2 processes" are the CLI and the console host Windows gives it, and every counter was read
        expect(r.memoryAfterWarmTurns.names).toEqual(["claude.exe", "conhost.exe"]);
        expect(r.memoryAfterWarmTurns.processes).toBe(2);
        expect(r.memoryAfterWarmTurns.unreadable).toBe(0);
        // "in every run the process ended by itself when its input was closed, in under a second"
        expect(r.exitedOnStdinClose).toBe(true);
        expect(r.exitMs).toBeLessThan(1000);
      }
      const cells = [
        String(good.length),
        ms(good.map((r) => r.spawnToInitMs)),
        ms(good.map((r) => r.cold.firstTokenMs)),
        ms(good.flatMap((r) => r.warm.map((w) => w.firstTokenMs))),
        ms(good.flatMap((r) => r.warm.map((w) => w.resultMs))),
        mib(good.map((r) => r.memoryAfterWarmTurns.mib)),
        "2"
      ];
      expect(adrText, settings).toContain(`| ${cells.join(" | ")} |`);
    }
    expect(adrText).toContain("For Claude the \"2 processes\" are `claude.exe` and the `conhost.exe` Windows gives it.");
  });

  it("attributes the owner's latency to the hooks, and to nothing else, as the record's three settings do", () => {
    const sentence =
      `against the same settings with every hook switched off they add about ${whole(coldFirst("user") - coldFirst("user-no-hooks"))} ms to the cold first token, ` +
      `about ${whole(warmFirst("user") - warmFirst("user-no-hooks"))} ms to a warm first token, and about ${whole(warmEnd("user") - warmEnd("user-no-hooks"))} ms to the end of a warm turn`;
    expect(adrText).toContain(sentence);
    // the owner's other settings: no measurable time, said with their numbers, and the memory they hold
    const settingsMib = median(claude("user-no-hooks").map((r) => r.memoryAfterWarmTurns.mib)) - median(claude("isolated").map((r) => r.memoryAfterWarmTurns.mib));
    expect(adrText).toContain(
      `added no measurable time to the first text: ${whole(coldFirst("user-no-hooks") - coldFirst("isolated"))} ms cold and ${whole(warmFirst("user-no-hooks") - warmFirst("isolated"))} ms warm against isolated, inside the spread between runs, and about ${settingsMib.toFixed(0)} MiB of memory`
    );
    // "inside the spread between runs": the difference is smaller than the spread of the runs it is a difference of
    const coldSpread = (s: string) => spread(claude(s).map((r) => r.cold.firstTokenMs));
    const gap = Math.abs(coldFirst("user-no-hooks") - coldFirst("isolated"));
    expect(gap).toBeLessThan(coldSpread("isolated").max - coldSpread("isolated").min + coldSpread("user-no-hooks").max - coldSpread("user-no-hooks").min);
    // the hooks' share is real: well outside that spread, and the end of a turn is later than its first text only with them on
    expect(coldFirst("user") - coldFirst("user-no-hooks")).toBeGreaterThan(spread(claude("user").map((r) => r.cold.firstTokenMs)).max - spread(claude("user").map((r) => r.cold.firstTokenMs)).min);
    expect(warmEnd("user") - warmFirst("user")).toBeGreaterThan(1000);
    expect(warmEnd("user-no-hooks") - warmFirst("user-no-hooks")).toBeLessThan(100);
    expect(warmEnd("isolated") - warmFirst("isolated")).toBeLessThan(100);
    // the slowest cold turn with the owner's hooks is named, and it is the highest in the record
    const slowest = Math.max(...claude("user").map((r) => r.cold.resultMs));
    expect(adrText).toContain(`The slowest cold turn with the owner's hooks took ${whole(slowest)} ms to end, and the record keeps it.`);
    expect(slowest).toBe(Math.max(...record.runs.filter((r) => r.mode === "claude-cold").flatMap((r) => r.runs!.map((x) => x.cold.resultMs))));
    // "the record has no hook events for the runs with the owner's hooks"
    for (const r of claude("user")) expect(r.systemSubtypes.filter((s) => s.startsWith("hook"))).toEqual([]);
    expect(adrText).toContain("The record has no hook events for the runs with the owner's hooks");
  });

  it("states what a Claude turn cost, as the record's costs give it", () => {
    const costs = ["isolated", "user-no-hooks", "user"].flatMap((s) => claude(s).map((r) => r.cold.costUsd!));
    expect(adrText).toContain(`The first turn of a Claude session cost between ${(Math.min(...costs) * 100).toFixed(1)} and ${(Math.max(...costs) * 100).toFixed(1)} cents`);
  });

  it("says what the hooks did in stream-json mode, and what the record shows they did, in both scenarios", () => {
    const results = one(record.runs.filter((r) => r.mode === "claude-hooks"), "a claude-hooks run").results!;
    expect(results.length).toBe(2);
    const by = Object.fromEntries(results.map((r) => [r.scenario, r]));
    // all five hooks ran when the tool was allowed, and the tool ran
    expect([...by.allow.hooksThatRan].sort()).toEqual(["PostToolUse", "PreToolUse", "SessionStart", "Stop", "UserPromptSubmit"]);
    expect(by.allow.toolRan).toBe(true);
    // a hook that denied stopped the tool, and the result was an error: and the model did try the tool in both, or "a deny stops the tool" means nothing
    expect(by.deny.hooksThatRan).toContain("PreToolUse");
    expect(by.deny.toolRan).toBe(false);
    expect(by.deny.toolResultWasError).toBe(true);
    expect(by.allow.toolUseSeen).toBe(true);
    expect(by.deny.toolUseSeen).toBe(true);
    for (const name of ["allow", "deny"]) {
      const r = by[name];
      expect(adrText).toContain(`| ${name} | ${[...r.hooksThatRan].sort().join(", ")} | ${r.toolRan ? "yes" : "no"} | ${r.toolResultWasError ? "yes" : "no"} |`);
    }
    expect(adrText).toContain("All five fired, and a `PreToolUse` hook that denies stops the tool from running");
    expect(adrText).toContain("in both scenarios the model did attempt the tool");
    expect(adrText).toContain("One run of each scenario.");
  });

  it("gives the Codex table's figures as the raw runs give them, and the sentences about the MCP servers", () => {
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
    // the owner's servers are everything the server started, less Codex's own; which of them failed is named
    const owner = codex("user")[0].mcpServers;
    expect(Object.keys(owner)).toContain("codex_apps");
    expect(adrText).toContain(`the owner's ${Object.keys(owner).length - 1} MCP servers`);
    const failed = Object.entries(owner).filter(([, s]) => s === "failed").map(([name]) => name).sort();
    expect(failed.length).toBeGreaterThan(0);
    expect(adrText).toContain(`The ones that failed to start: ${failed.join(", ")}.`);
    // with none of the owner's servers only Codex's own started
    expect(Object.keys(codex("none")[0].mcpServers)).toEqual(["codex_apps"]);
    // "about N MiB more and about M ms slower to the first token", from the middle values
    const memoryExtra = median(codex("user").map((r) => r.memoryAfterWarmTurns.mib)) - median(codex("none").map((r) => r.memoryAfterWarmTurns.mib));
    const timeExtra = median(codex("user").map((r) => r.coldFirstTokenFromStartMs)) - median(codex("none").map((r) => r.coldFirstTokenFromStartMs));
    expect(adrText).toContain(`${whole(memoryExtra)} MiB more and about ${whole(timeExtra)} ms slower to the first token`);
    expect(adrText).toContain(`it is about ${mib(codex("user").map((r) => r.memoryAfterWarmTurns.mib)).split(" / ")[1]} MiB in ${codex("user")[0].memoryAfterWarmTurns.processes} processes`);
    expect(adrText).toContain(`Without them a session is about ${mib(codex("none").map((r) => r.memoryAfterWarmTurns.mib)).split(" / ")[1]} MiB in ${codex("none")[0].memoryAfterWarmTurns.processes} processes`);
  });

  it("states the model the account refused and the ones it offers, as the record lists them", () => {
    const models = one(record.runs.filter((r) => r.mode === "codex-models"), "a codex-models run").models!;
    expect(adrText).toContain(models.map((m) => m.id).join(", "));
    expect(adrText).toContain(`(default \`${one(models.filter((m) => m.isDefault), "default").id}\`)`);
    // the owner's configured default is not among them: that is what made every turn fail
    expect(models.map((m) => m.id)).not.toContain("gpt-6-sol");
  });

  it("gives the half hour as the record gives it: the table, and that idle memory rose, by how much and how fast", () => {
    const run = one(record.runs.filter((r) => r.mode === "codex-stability"), "a codex-stability run");
    const turns = run.turns!;
    const good = turns.filter((t) => t.error === undefined);
    const samples = run.memory!;
    const points = samples.filter((m) => m.atMinute > 2);
    const idle = points.map((m) => m.mib);
    expect(run.ok).toBe(true);
    expect(run.stillRunningAtEnd).toBe(true);
    const rows = [
      `| minutes the session ran | ${run.minutes} |`,
      `| turns sent (one every ${run.everySeconds} seconds) | ${turns.length} |`,
      `| turns that failed | ${turns.length - good.length} |`,
      `| server still running at the end | yes |`,
      `| first token per turn, ms (lowest / middle / highest) | ${ms(good.map((t) => t.firstTokenMs!))} |`,
      `| memory samples taken | ${samples.length} |`,
      `| memory after the first two minutes, MiB (lowest / middle / highest) | ${mib(idle)} |`,
      `| memory at the last sample, MiB | ${samples[samples.length - 1].mib.toFixed(1)} |`,
      `| highest memory at any sample, MiB (all in the first two minutes) | ${Math.max(...samples.map((m) => m.mib)).toFixed(1)} |`
    ];
    for (const row of rows) expect(adrText).toContain(row);
    // "all in the first two minutes": the highest sample is one of the first samples, and later ones are all lower
    const highest = Math.max(...samples.map((m) => m.mib));
    expect(samples.filter((m) => m.mib === highest).every((m) => m.atMinute <= 2)).toBe(true);
    expect(Math.max(...idle)).toBeLessThan(highest);
    expect(run.minutes).toBe(30);
    // "rose": the least-squares slope of the idle samples over the half hour, by a fit written out here
    const n = points.length;
    const meanX = points.reduce((a, p) => a + p.atMinute, 0) / n;
    const meanY = idle.reduce((a, b) => a + b, 0) / n;
    const slope = points.reduce((a, p) => a + (p.atMinute - meanX) * (p.mib - meanY), 0) / points.reduce((a, p) => a + (p.atMinute - meanX) ** 2, 0);
    expect(slope).toBeGreaterThan(0.1);
    const highestIdle = Math.max(...idle);
    const atHighest = points.filter((p) => p.mib === highestIdle).map((p) => p.atMinute).pop()!;
    const last = samples[samples.length - 1];
    const beforeLast = samples[samples.length - 2];
    expect(adrText).toContain(`Idle memory **rose**: from ${idle[0].toFixed(1)} MiB just after the first two minutes to ${highestIdle.toFixed(1)} MiB at minute ${atHighest}, about ${slope.toFixed(2)} MiB a minute by a straight-line fit`);
    expect(adrText).toContain(`The last sample, taken at ${last.atMinute} minutes, was ${last.mib.toFixed(1)} MiB, ${(beforeLast.mib - last.mib).toFixed(1)} MiB lower than the one before it, for a reason that was not investigated.`);
    expect(adrText).toContain(`it rose about ${(highestIdle - idle[0]).toFixed(0)} MiB over the half hour`);
    // the ADR does not claim what the record contradicts
    expect(adr).not.toMatch(/no steady climb|did not climb|stable memory/i);
  });

  it("says what the record leaves out, what the script leaves on the machine, and how Codex was started", () => {
    expect(record.notes.omittedAttempts.length).toBeGreaterThan(50);
    expect(adrText).toContain(`**The record keeps the runs that completed**: ${record.notes.omittedAttempts}`);
    expect(adrText).toContain("rows in Codex's own log database");
    expect(adrText).toContain("an empty folder per run that Claude makes for its working directory under `~/.claude/projects`");
    expect(adrText).toContain("**Codex is started as the native `codex.exe`**");
    expect(adrText).toContain("starting it through the shim was not measured here");
  });

  it("is listed in the index of decisions, as proposed, and says what it did not measure", () => {
    expect(index).toContain("(0016-agent-backend-spike.md)");
    expect(adr).toMatch(/^Status: proposed/m);
    for (const missing of [
      "Work.",
      "Several sessions at once",
      "Permission prompts answered by the host",
      "How a hook fails.",
      "Claude's MCP servers:",
      "Codex's own hooks",
      "Claude over a long session"
    ]) {
      expect(adr).toContain(`**${missing}`);
    }
  });
});

describe("ADR 0016: the words that carry a verdict or a hedge, and the record's own summaries", () => {
  const stability = () => one(record.runs.filter((r) => r.mode === "codex-stability"), "a codex-stability run");

  it("says the owner's other settings made Claude report ready later, by the number the record gives, and that it is not added to the first text", () => {
    const init = (settings: string) => median(claude(settings).map((r) => r.spawnToInitMs));
    const extra = Math.round(init("user-no-hooks") - init("isolated"));
    expect(adrText).toContain(`start to init is about ${extra} ms later than isolated, and the ranges do not overlap, but that time is not added to the first text`);
    const range = (settings: string) => spread(claude(settings).map((r) => r.spawnToInitMs));
    expect(range("user-no-hooks").min).toBeGreaterThan(range("isolated").max);
    expect(adrText).toContain("added no measurable time to the first text");
  });

  it("holds the hedges the ADR makes on purpose, each word for word", () => {
    for (const hedge of [
      "**this is a bounded measurement, not the week**",
      "perhaps the Stop hooks: which one was not separated out",
      "shown once, and it contradicts the third-party guide for this version in this mode",
      "and why none started here (a lazy connection, or a setting that was not read) was not investigated",
      "four isolated idle sessions would be about four times the Claude figure above, and that is arithmetic, not a measurement",
      "is not reproduced or refuted here",
      "That is thirty minutes of one idle-ish session: whether the rise continues is not known, and it is not stability over days.",
      "for a reason that was not investigated",
      "starting it through the shim was not measured here",
      "(the review of this record counted 207)",
      "are not distinguishable from noise",
      "for the warm cells, of the six warm turns of the three runs"
    ]) {
      expect(adrText, hedge).toContain(hedge);
    }
    // "of the six warm turns of the three runs": three runs of two warm turns each
    for (const settings of ["isolated", "user-no-hooks", "user"]) expect(claude(settings).flatMap((r) => r.warm).length).toBe(6);
  });

  it("holds each verdict to the data it rests on", () => {
    // "Both backends work": every run completed, and the half hour had no failed turn and the server was still up
    expect(adrText).toContain("**Both backends work as ADR 0009 assumed.**");
    for (const settings of ["isolated", "user-no-hooks", "user"]) expect(claude(settings).every((r) => r.ok)).toBe(true);
    for (const mcp of ["none", "user"]) expect(codex(mcp).every((r) => r.ok)).toBe(true);
    expect(stability().stillRunningAtEnd).toBe(true);
    expect(stability().turns!.every((t) => t.error === undefined)).toBe(true);
    // "a working way to enforce a Deny on Claude": the deny scenario's tool did not run
    expect(adrText).toContain("That is a working way to enforce a Deny on Claude (ADR 0007)");
    const deny = one(one(record.runs.filter((r) => r.mode === "claude-hooks"), "hooks").results!.filter((r) => r.scenario === "deny"), "deny");
    expect(deny.toolRan).toBe(false);
    // "the owner's configured Codex default model is refused for the account": it is not among the account's models
    expect(adrText).toContain("**The owner's configured Codex default model is refused for the account.**");
    expect(one(record.runs.filter((r) => r.mode === "codex-models"), "models").models!.map((m) => m.id)).not.toContain("gpt-6-sol");
    // "Codex's memory is its MCP servers": the memory with them is several times the memory without
    expect(adrText).toContain("**Codex's memory is its MCP servers.**");
    expect(median(codex("user").map((r) => r.memoryAfterWarmTurns.mib))).toBeGreaterThan(3 * median(codex("none").map((r) => r.memoryAfterWarmTurns.mib)));
  });

  it("gives the prose numbers the record gives: idle memory, the turns answered, and a second turn in under a second", () => {
    expect(adrText).toContain(`stays at about ${mib(claude("isolated").map((r) => r.memoryAfterWarmTurns.mib)).split(" / ")[1]} MiB idle (isolated)`);
    expect(adrText).toContain(`answered all ${stability().turns!.length} turns`);
    expect(adrText).toContain("answers a second turn in well under a second");
    expect(Math.max(...claude("isolated").flatMap((r) => r.warm.map((w) => w.resultMs)))).toBeLessThan(1000);
  });

  it("agrees with the record's own summaries, which the script computed from the same runs", () => {
    const same = (summary: unknown, values: number[]) => expect(summary).toEqual(spread(values));
    for (const settings of ["isolated", "user-no-hooks", "user"]) {
      const run = one(record.runs.filter((r) => r.mode === "claude-cold" && r.settings === settings), settings);
      const s = run.summary as Record<string, unknown>;
      same(s.coldFirstTokenMs, claude(settings).map((r) => r.cold.firstTokenMs));
      same(s.warmFirstTokenMs, claude(settings).flatMap((r) => r.warm.map((w) => w.firstTokenMs)));
      same(s.memoryMiB, claude(settings).map((r) => r.memoryAfterWarmTurns.mib));
    }
    for (const mcp of ["none", "user"]) {
      const run = one(record.runs.filter((r) => r.mode === "codex-cold" && r.mcp === mcp), mcp);
      const s = run.summary as Record<string, unknown>;
      same(s.initializeMs, codex(mcp).map((r) => r.initializeMs));
      same(s.coldFirstTokenFromStartMs, codex(mcp).map((r) => r.coldFirstTokenFromStartMs));
      same(s.warmFirstTokenMs, codex(mcp).flatMap((r) => r.warm.map((w) => w.firstTokenMs)));
      same(s.memoryMiB, codex(mcp).map((r) => r.memoryAfterWarmTurns.mib));
    }
    const long = stability();
    const s = long.summary as { turns: number; failedTurns: number; firstTokenMs: unknown; memoryMiB: unknown };
    expect(s.turns).toBe(long.turns!.length);
    expect(s.failedTurns).toBe(0);
    same(s.firstTokenMs, long.turns!.map((t) => t.firstTokenMs!));
    same(s.memoryMiB, long.memory!.map((m) => m.mib));
  });
});
