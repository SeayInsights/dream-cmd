import { describe, expect, it } from "vitest";
import { classifyClaudeEvent, classifyCodexMessage, JsonLineReader, scrubbedEnvironment, spread, toolResultIsError, treeMemory } from "./agentSpike.ts";

const bytes = (text: string) => new TextEncoder().encode(text);

describe("JsonLineReader", () => {
  it("takes a line only when its line ending has arrived, however the chunks cut it", () => {
    const reader = new JsonLineReader();
    expect(reader.push('{"a":1')).toEqual([]);
    expect(reader.push('}\n{"b"')).toEqual([{ ok: true, value: { a: 1 }, raw: '{"a":1}' }]);
    expect(reader.push(":2}\n")).toEqual([{ ok: true, value: { b: 2 }, raw: '{"b":2}' }]);
    expect(reader.finish()).toEqual([]);
  });

  it("reads several lines from one chunk, in order, and ignores blank lines and carriage returns", () => {
    const lines = new JsonLineReader().push('{"n":1}\r\n\r\n   \n{"n":2}\n');
    expect(lines.map((l) => (l.ok ? (l.value as { n: number }).n : null))).toEqual([1, 2]);
  });

  it("keeps a character that a chunk cut in the middle", () => {
    const whole = bytes('{"text":"é — 日本語"}\n');
    for (let cut = 1; cut < whole.length; cut++) {
      const reader = new JsonLineReader();
      const got = [...reader.push(whole.slice(0, cut)), ...reader.push(whole.slice(cut))];
      expect(got, `cut at ${cut}`).toEqual([{ ok: true, value: { text: "é — 日本語" }, raw: '{"text":"é — 日本語"}' }]);
    }
  });

  it("reports a line that is not JSON as one that is not, with what it said, and goes on", () => {
    const lines = new JsonLineReader().push('not json\n{"ok":true}\n{"cut":\n');
    expect(lines.map((l) => l.ok)).toEqual([false, true, false]);
    expect(lines[0].raw).toBe("not json");
  });

  it("gives back at the end what had no line ending, so nothing a program printed is lost", () => {
    const reader = new JsonLineReader();
    expect(reader.push('{"last":true}')).toEqual([]);
    expect(reader.finish()).toEqual([{ ok: true, value: { last: true }, raw: '{"last":true}' }]);
    expect(reader.finish()).toEqual([]);
    const half = new JsonLineReader();
    half.push('{"half":');
    expect(half.finish()).toEqual([{ ok: false, raw: '{"half":' }]);
  });
});

describe("spread", () => {
  it("gives the smallest, middle and largest, and the middle of an even count is the mean of the middle two", () => {
    expect(spread([5, 1, 3])).toEqual({ n: 3, min: 1, median: 3, max: 5 });
    expect(spread([4, 1, 3, 2])).toEqual({ n: 4, min: 1, median: 2.5, max: 4 });
    expect(spread([7])).toEqual({ n: 1, min: 7, median: 7, max: 7 });
  });
  it("refuses nothing to summarise and values that are not numbers, instead of answering", () => {
    expect(() => spread([])).toThrow(/nothing to summarise/);
    expect(() => spread([1, Number.NaN])).toThrow(/not a number/);
    expect(() => spread([1, Number.POSITIVE_INFINITY])).toThrow(/not a number/);
  });
  it("does not change the list it is given", () => {
    const values = [3, 1, 2];
    spread(values);
    expect(values).toEqual([3, 1, 2]);
  });
});

describe("treeMemory", () => {
  it("sums the private working set in MiB and counts the processes, rounded to a tenth", () => {
    const mib = 1024 * 1024;
    expect(treeMemory([{ privateWorkingSet: 100 * mib }, { privateWorkingSet: 50.55 * mib }])).toEqual({ mib: 150.6, processes: 2, unreadable: 0, names: [] });
  });
  it("counts a process it could not read as unreadable and adds nothing for it: a lower bound, said", () => {
    const mib = 1024 * 1024;
    expect(treeMemory([{ privateWorkingSet: 10 * mib }, { privateWorkingSet: null }, { privateWorkingSet: null }])).toEqual({ mib: 10, processes: 3, unreadable: 2, names: [] });
  });
  it("is zero for no processes", () => {
    expect(treeMemory([])).toEqual({ mib: 0, processes: 0, unreadable: 0, names: [] });
  });
  it("says what the processes are: their distinct names, lower case and sorted, with the count of all of them", () => {
    const mib = 1024 * 1024;
    const tree = treeMemory([
      { privateWorkingSet: mib, name: "claude.exe" },
      { privateWorkingSet: mib, name: "conhost.exe" },
      { privateWorkingSet: null, name: "Conhost.exe" }
    ]);
    expect(tree.names).toEqual(["claude.exe", "conhost.exe"]);
    expect(tree.processes).toBe(3);
  });
});

describe("scrubbedEnvironment", () => {
  it("removes every CLAUDE variable but the configuration directory, says which, and keeps the rest", () => {
    const { env, removed } = scrubbedEnvironment({
      PATH: "p",
      CLAUDECODE: "1",
      CLAUDE_CODE_SESSION_ID: "s",
      CLAUDE_PID: "9",
      CLAUDE_CONFIG_DIR: "c",
      claude_lower: "x",
      ANTHROPIC_API_KEY: "k",
      HOME: "h",
      UNSET: undefined
    });
    expect(Object.keys(env).sort()).toEqual(["ANTHROPIC_API_KEY", "CLAUDE_CONFIG_DIR", "HOME", "PATH"]);
    expect(removed).toEqual(["CLAUDECODE", "CLAUDE_CODE_SESSION_ID", "CLAUDE_PID", "claude_lower"]);
  });
});

describe("classifyClaudeEvent", () => {
  const delta = (text: string) => ({ type: "stream_event", event: { type: "content_block_delta", delta: { type: "text_delta", text } } });
  it("knows the init event, text arriving, a whole assistant message, a tool use, a tool result and the result", () => {
    expect(classifyClaudeEvent({ type: "system", subtype: "init" })).toBe("init");
    expect(classifyClaudeEvent(delta("O"))).toBe("first-token");
    expect(classifyClaudeEvent({ type: "assistant", message: { content: [{ type: "text", text: "OK" }] } })).toBe("assistant");
    expect(classifyClaudeEvent({ type: "assistant", message: { content: [{ type: "tool_use", name: "Bash" }] } })).toBe("tool-use");
    expect(classifyClaudeEvent({ type: "user", message: { content: [{ type: "tool_result", is_error: true }] } })).toBe("tool-result");
    expect(classifyClaudeEvent({ type: "result", subtype: "success" })).toBe("result");
  });
  it("does not take an empty delta, a delta that is not text, or anything else for text arriving", () => {
    expect(classifyClaudeEvent(delta(""))).toBe("other");
    expect(classifyClaudeEvent({ type: "stream_event", event: { type: "content_block_delta", delta: { type: "input_json_delta", partial_json: "{" } } })).toBe("other");
    expect(classifyClaudeEvent({ type: "stream_event", event: { type: "message_start" } })).toBe("other");
    expect(classifyClaudeEvent({ type: "system", subtype: "hook_started" })).toBe("other");
    for (const odd of [null, 3, "x", [], {}]) expect(classifyClaudeEvent(odd)).toBe("other");
  });
  it("says whether a tool result is an error", () => {
    expect(toolResultIsError({ type: "user", message: { content: [{ type: "tool_result", is_error: true }] } })).toBe(true);
    expect(toolResultIsError({ type: "user", message: { content: [{ type: "tool_result", is_error: false }] } })).toBe(false);
    expect(toolResultIsError({ type: "user", message: { content: [{ type: "tool_result" }] } })).toBe(false);
    expect(toolResultIsError({ type: "assistant" })).toBe(false);
    expect(toolResultIsError(null)).toBe(false);
  });
});

describe("classifyCodexMessage", () => {
  it("tells a response from an error, a notification and a request the server makes of the client", () => {
    expect(classifyCodexMessage({ jsonrpc: "2.0", id: 1, result: {} })).toEqual({ kind: "response", id: 1 });
    expect(classifyCodexMessage({ id: 2, error: { code: -1, message: "no" } })).toEqual({ kind: "error", id: 2 });
    expect(classifyCodexMessage({ method: "turn/completed", params: {} })).toEqual({ kind: "notification", method: "turn/completed" });
    expect(classifyCodexMessage({ id: "a", method: "item/commandExecution/requestApproval", params: {} })).toEqual({ kind: "server-request", method: "item/commandExecution/requestApproval", id: "a" });
  });
  it("calls anything else other", () => {
    for (const odd of [null, 1, "x", [], {}, { id: {} }, { result: 1 }]) expect(classifyCodexMessage(odd).kind).toBe("other");
  });
});
