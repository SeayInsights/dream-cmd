import { describe, expect, it } from "vitest";
import { groupRows } from "./threadRows";
import type { ThreadEvent } from "./threads";

let id = 0;
const row = (session: string, kind: ThreadEvent["event"]["kind"]): ThreadEvent => ({ id: ++id, event: { v: 1, session_id: session, seq: id, at_ms: id, kind } });
const text = (session: string, value: string) => row(session, { type: "agent_text", text: value });
const tool = (session: string, name: string) => row(session, { type: "tool_used", tool: name });

describe("the rows the chat draws", () => {
  it("joins the fragments of one reply into one message, as the orchestrator's reply arrived in the running app", () => {
    const groups = groupRows(["Some of these look like leftover", " test fixtures. I can nar", "row the list by milestone or", " priority."].map((part) => text("s1", part)));
    expect(groups).toHaveLength(1);
    expect(groups[0].type === "row" && groups[0].row.event.kind.type === "agent_text" && groups[0].row.event.kind.text).toBe("Some of these look like leftover test fixtures. I can narrow the list by milestone or priority.");
  });

  it("keeps two sessions' words apart, and a message from the owner between replies", () => {
    const owner = row("s1", { type: "message_sent", from: "owner", text: "hi" });
    expect(groupRows([text("s1", "a"), text("s2", "b"), owner, text("s1", "c")])).toHaveLength(4);
  });

  it("makes a run of tool calls one group, and starts another after words", () => {
    const groups = groupRows([tool("s1", "Read"), tool("s1", "Edit"), tool("s1", "Write"), text("s1", "done"), tool("s1", "Read")]);
    expect(groups.map((group) => (group.type === "tools" ? group.rows.length : "row"))).toEqual([3, "row", 1]);
  });
});
