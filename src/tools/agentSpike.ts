// The parts of the agent-backend spike (work order 8245b799, ADR 0009 and ADR 0016) that need no process and no clock:
// reading a stream of JSON lines as it arrives, summarising measured times, and judging what a run showed. The script
// that starts the real CLIs (`scripts/measure-agent-backends.mjs`) does the input and output and calls these.

/** A line of output that was complete and JSON, or complete and not. */
export type Line = { ok: true; value: unknown; raw: string } | { ok: false; raw: string };

/**
 * Reads the JSON lines of a program's output as chunks arrive. A chunk can end in the middle of a line (and in the middle
 * of a character: bytes are decoded as they come), so a line is only taken once its line ending has arrived. `finish`
 * returns what was left without a line ending, as a line of its own, so that nothing a program printed is lost.
 */
export class JsonLineReader {
  private pending = "";
  private decoder = new TextDecoder("utf-8");

  push(chunk: Uint8Array | string): Line[] {
    this.pending += typeof chunk === "string" ? chunk : this.decoder.decode(chunk, { stream: true });
    const lines: Line[] = [];
    for (;;) {
      const at = this.pending.indexOf("\n");
      if (at < 0) break;
      const raw = this.pending.slice(0, at).replace(/\r$/, "");
      this.pending = this.pending.slice(at + 1);
      if (raw.trim() !== "") lines.push(parseLine(raw));
    }
    return lines;
  }

  finish(): Line[] {
    const rest = (this.pending + this.decoder.decode()).replace(/\r$/, "");
    this.pending = "";
    return rest.trim() === "" ? [] : [parseLine(rest)];
  }
}

function parseLine(raw: string): Line {
  try {
    return { ok: true, value: JSON.parse(raw), raw };
  } catch {
    return { ok: false, raw };
  }
}

export interface Spread {
  n: number;
  min: number;
  median: number;
  max: number;
}

/** The smallest, middle and largest of some measured values. The median of an even count is the mean of the middle two. */
export function spread(values: number[]): Spread {
  if (values.length === 0) throw new Error("there is nothing to summarise");
  if (values.some((v) => !Number.isFinite(v))) throw new Error("a measured value is not a number");
  const sorted = [...values].sort((a, b) => a - b);
  const mid = sorted.length / 2;
  const median = sorted.length % 2 === 1 ? sorted[Math.floor(mid)] : (sorted[mid - 1] + sorted[mid]) / 2;
  return { n: sorted.length, min: sorted[0], median, max: sorted[sorted.length - 1] };
}

/** The private working set of a process tree in MiB, and how many processes are in it and how many had no counter. */
export interface TreeMemory {
  mib: number;
  processes: number;
  unreadable: number;
  /** The distinct names of the processes, lower case and sorted: what the count is made of. */
  names: string[];
}

interface Measured {
  privateWorkingSet: number | null;
  name?: string;
}

/**
 * The sum over a tree's processes. A process whose counter could not be read counts as unreadable and adds nothing: the
 * figure is then a lower bound, and the caller is told, never given a smaller number without a word.
 */
export function treeMemory(members: Measured[]): TreeMemory {
  let bytes = 0;
  let unreadable = 0;
  const names = new Set<string>();
  for (const m of members) {
    if (m.privateWorkingSet === null) unreadable++;
    else bytes += m.privateWorkingSet;
    if (m.name !== undefined) names.add(m.name.toLowerCase());
  }
  return { mib: Math.round((bytes / (1024 * 1024)) * 10) / 10, processes: members.length, unreadable, names: [...names].sort() };
}

/**
 * The environment a child CLI is given: the parent's, without the variables that say "this is inside a Claude Code
 * session" (every name that begins with CLAUDE, except `CLAUDE_CONFIG_DIR`, which says where the configuration is and is
 * the owner's). A CLI started with them behaves as a child of that session; the supervisor must start its own without.
 */
export function scrubbedEnvironment(env: Record<string, string | undefined>): { env: Record<string, string>; removed: string[] } {
  const kept: Record<string, string> = {};
  const removed: string[] = [];
  for (const [name, value] of Object.entries(env)) {
    if (value === undefined) continue;
    if (/^CLAUDE/i.test(name) && name.toUpperCase() !== "CLAUDE_CONFIG_DIR") removed.push(name);
    else kept[name] = value;
  }
  return { env: kept, removed: removed.sort() };
}

/** What a `stream-json` event from Claude is, as far as this spike cares. */
export type ClaudeEventKind = "init" | "first-token" | "assistant" | "tool-use" | "tool-result" | "result" | "other";

interface Json {
  [key: string]: unknown;
}

const isObject = (v: unknown): v is Json => typeof v === "object" && v !== null && !Array.isArray(v);

/** Classifies one parsed `claude -p --output-format stream-json` event. Text arriving is the first token. */
export function classifyClaudeEvent(value: unknown): ClaudeEventKind {
  if (!isObject(value)) return "other";
  if (value.type === "system" && value.subtype === "init") return "init";
  if (value.type === "result") return "result";
  if (value.type === "stream_event" && isObject(value.event)) {
    const event = value.event;
    if (event.type === "content_block_delta" && isObject(event.delta) && event.delta.type === "text_delta" && typeof event.delta.text === "string" && event.delta.text !== "") return "first-token";
    return "other";
  }
  if (value.type === "assistant" && isObject(value.message) && Array.isArray(value.message.content)) {
    if (value.message.content.some((c) => isObject(c) && c.type === "tool_use")) return "tool-use";
    return "assistant";
  }
  if (value.type === "user" && isObject(value.message) && Array.isArray(value.message.content)) {
    if (value.message.content.some((c) => isObject(c) && c.type === "tool_result")) return "tool-result";
  }
  return "other";
}

/** True for a tool result that says the tool was refused or failed. */
export function toolResultIsError(value: unknown): boolean {
  if (!isObject(value) || value.type !== "user" || !isObject(value.message) || !Array.isArray(value.message.content)) return false;
  return value.message.content.some((c) => isObject(c) && c.type === "tool_result" && c.is_error === true);
}

/** The JSON-RPC messages of Codex's app server, as far as this spike cares. */
export type CodexMessageKind = "response" | "error" | "notification" | "server-request" | "other";

export function classifyCodexMessage(value: unknown): { kind: CodexMessageKind; method?: string; id?: number | string } {
  if (!isObject(value)) return { kind: "other" };
  const id = typeof value.id === "number" || typeof value.id === "string" ? value.id : undefined;
  const method = typeof value.method === "string" ? value.method : undefined;
  if (method !== undefined && id !== undefined) return { kind: "server-request", method, id };
  if (method !== undefined) return { kind: "notification", method };
  if (id !== undefined && "error" in value) return { kind: "error", id };
  if (id !== undefined && "result" in value) return { kind: "response", id };
  return { kind: "other" };
}
