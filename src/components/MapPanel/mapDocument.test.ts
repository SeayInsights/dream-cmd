import { describe, expect, it } from "vitest";
import { IMPORTS } from "./fakeMap";
import { mapJson, mapMarkdown, mermaidOf, summaryPrompt, SUMMARY_PROMPT_LIMIT } from "./mapDocument";
import { answerFrom } from "./summarize";
import type { MapFiles } from "./mapClient";
import type { SessionEvent } from "../SessionsPanel/sessions";

const FILES: MapFiles = { total: 12, layers: [{ name: "app", files: 7, inside: [{ name: "ui", files: 3 }] }, { name: "", files: 5, inside: [] }], types: [{ name: "ts", files: 9 }], truncated: false, notices: [] };

describe("the saved map and its Mermaid source", () => {
  it("writes folders, rows, links with a file:line example, and a diagram an agent or a renderer can read", () => {
    const text = mapMarkdown(FILES, IMPORTS);
    expect(text).toContain("- app: 7 (ui 3)");
    expect(text).toContain("- (top level): 5");
    expect(text).toContain("1. app (2)");
    expect(text).toContain("- app → ui (2 file pairs), for example app/main.ts:12 → ui/index.tsx; app/other.ts:3 → ui/button.tsx");
    expect(text).toContain("- lib/core.ts: imported by 4 files");
    expect(text).toContain("```mermaid\nflowchart TD");
    expect(JSON.parse(mapJson(FILES, IMPORTS)).imports.links).toHaveLength(3);
  });

  it("makes one node per folder and one arrow per link, dotted when the link points back up, and quotes a name safely", () => {
    const source = mermaidOf({ ...IMPORTS, layers: [...IMPORTS.layers.slice(0, 2), { name: 'we"ird', files: 1, rank: 2 }], links: [IMPORTS.links[0], { from: 'we"ird', to: "app", pairs: 3, examples: [] }] });
    expect(source.split("\n")).toEqual([
      "flowchart TD",
      '  n0["app (2)"]',
      '  n1["ui (3)"]',
      '  n2["we#quot;ird (1)"]',
      "  n0 -->|2| n1",
      "  n2 -.->|3| n0"
    ]);
  });

  it("cuts what is sent to an agent at the limit and tells the agent to use no tool", () => {
    const prompt = summaryPrompt("x".repeat(SUMMARY_PROMPT_LIMIT * 2));
    expect(prompt.length).toBeLessThan(SUMMARY_PROMPT_LIMIT + 600);
    expect(prompt).toContain("do not use any tool or read any file");
    expect(prompt).toContain("the rest of the map was left out");
  });
});

describe("reading an agent's answer", () => {
  const at = (seq: number, kind: SessionEvent["kind"]): SessionEvent => ({ v: 1, session_id: "s", seq, at_ms: seq, kind });
  it("is the text it wrote once its turn has ended, and nothing before", () => {
    expect(answerFrom([at(1, { type: "agent_text", text: "Part one." })]).state).toBe("waiting");
    expect(answerFrom([at(2, { type: "turn_ended", ok: true, reason: null }), at(1, { type: "agent_text", text: "Part one." })])).toEqual({ state: "done", text: "Part one." });
  });
  it("is a failure when the agent fails, asks to use a tool, or ends without saying anything", () => {
    expect(answerFrom([at(1, { type: "backend_failed", reason: "not signed in" })])).toEqual({ state: "failed", reason: "not signed in" });
    expect(answerFrom([at(1, { type: "approval_requested", request_id: "r", tool: "Bash" })])).toMatchObject({ state: "failed" });
    expect(answerFrom([at(1, { type: "turn_ended", ok: true, reason: null })])).toMatchObject({ state: "failed" });
  });
});
