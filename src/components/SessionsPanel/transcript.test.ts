import { describe, expect, it } from "vitest";
import type { EventKind, SessionEvent } from "./sessions";
import { contiguousThrough, mergeEvents, pendingApproval, STATE_WORDS, transcript } from "./transcript";

const ev = (seq: number, kind: EventKind, session = "s1"): SessionEvent => ({ v: 1, session_id: session, seq, at_ms: 1000 * seq, kind });
const text = (seq: number, t: string) => ev(seq, { type: "agent_text", text: t });

describe("pendingApproval", () => {
  const asked = (seq: number, id: string, tool: string) => ev(seq, { type: "approval_requested", request_id: id, tool });

  it("finds the request a session waits on and none after it was answered, decided, withdrawn or the turn or session ended", () => {
    expect(pendingApproval([])).toBeNull();
    expect(pendingApproval([text(1, "hi")])).toBeNull();
    expect(pendingApproval([asked(1, "r1", "Bash")])).toEqual({ requestId: "r1", tool: "Bash" });
    // the latest one, with whatever is not an ending after it
    expect(pendingApproval([asked(1, "r1", "Read"), ev(2, { type: "approval_answered", request_id: "r1", allow: true }), asked(3, "r2", "Edit")])).toEqual({ requestId: "r2", tool: "Edit" });
    const ends: EventKind[] = [
      { type: "approval_answered", request_id: "r1", allow: true },
      { type: "approval_decided", request_id: "r1", allow: false, by: "the profile", audit_unavailable: false },
      { type: "approval_withdrawn", request_id: "r1" },
      { type: "agent_text", text: "go on" },
      { type: "turn_ended", ok: true, reason: null },
      { type: "suspended", reason: "the app closed" },
      { type: "resumed" },
      { type: "backend_failed", reason: "exited" },
      { type: "session_ended", reason: "ended by the owner" }
    ];
    for (const kind of ends) expect(pendingApproval([asked(1, "r1", "Bash"), ev(2, kind)]), kind.type).toBeNull();
    // an interruption leaves the session waiting (protocol.rs: Interrupted keeps the state), so the request stays open to answer
    expect(pendingApproval([asked(1, "r1", "Bash"), ev(2, { type: "interrupted" })])).toEqual({ requestId: "r1", tool: "Bash" });
    // tool detail is preserved when present
    expect(pendingApproval([ev(1, { type: "approval_requested", request_id: "r3", tool: "Bash", detail: "git status" })])).toEqual({ requestId: "r3", tool: "Bash", detail: "git status" });
  });
});

describe("transcript", () => {
  it("puts the agent's words that follow one another into one entry, in order, and starts another after anything else", () => {
    const items = transcript([ev(1, { type: "message_sent", from: "owner", text: "hi" }), text(2, "Hel"), text(3, "lo, "), text(4, "world"), ev(5, { type: "turn_ended", ok: true, reason: null }), text(6, "again")]);
    expect(items.map((i) => [i.kind, "text" in i ? i.text : ""])).toEqual([
      ["message", "hi"],
      ["agent", "Hello, world"],
      ["notice", "The reply is finished."],
      ["agent", "again"]
    ]);
  });

  it("keeps who sent a message", () => {
    const [item] = transcript([ev(1, { type: "message_sent", from: "orchestrator", text: "go" })]);
    expect(item).toMatchObject({ kind: "message", who: "orchestrator", text: "go" });
  });

  it("says a failed turn failed, with the reason when there is one, and as a warning", () => {
    const [withReason, without] = transcript([ev(1, { type: "turn_ended", ok: false, reason: "out of credit" }), ev(2, { type: "turn_ended", ok: false, reason: null })]);
    expect(withReason).toMatchObject({ tone: "warn", text: "The reply ended with a failure: out of credit" });
    expect(without).toMatchObject({ tone: "warn", text: "The reply ended with a failure." });
  });

  it("names the tool in what follows a request for an approval, and the gate's reason, and says when the decision could not be recorded", () => {
    const items = transcript([
      ev(1, { type: "approval_requested", request_id: "r1", tool: "Bash" }),
      ev(2, { type: "approval_answered", request_id: "r1", allow: false }),
      ev(3, { type: "approval_requested", request_id: "r2", tool: "Edit" }),
      ev(4, { type: "approval_decided", request_id: "r2", allow: false, by: "the profile Reviewer denies Edit", audit_unavailable: false }),
      ev(5, { type: "approval_requested", request_id: "r3", tool: "Write" }),
      ev(6, { type: "approval_decided", request_id: "r3", allow: false, by: "audit log unavailable", audit_unavailable: true }),
      ev(7, { type: "approval_requested", request_id: "r4", tool: "Read" }),
      ev(8, { type: "approval_withdrawn", request_id: "r4" })
    ]);
    expect(items.map((i) => ("text" in i ? i.text : ""))).toEqual([
      "The agent asks to use Bash.",
      "You denied Bash.",
      "The agent asks to use Edit.",
      "The gate denied Edit: the profile Reviewer denies Edit.",
      "The agent asks to use Write.",
      "Write was refused, and the decision could not be recorded in the audit log.",
      "The agent asks to use Read.",
      "The request to use Read was withdrawn by the agent."
    ]);
  });

  it("does not make up a tool for an answer whose request it has not seen", () => {
    const [item] = transcript([ev(5, { type: "approval_answered", request_id: "r9", allow: true })]);
    expect(item).toMatchObject({ text: "You allowed a tool." });
  });

  it("says each thing that happens to the session in words", () => {
    const items = transcript([
      ev(1, { type: "session_started", backend: "claude", cwd: "C:\\work" }),
      ev(2, { type: "interrupted" }),
      ev(3, { type: "suspended", reason: "the app closed" }),
      ev(4, { type: "resumed" }),
      ev(5, { type: "backend_failed", reason: "the process died" }),
      ev(6, { type: "session_ended", reason: "ended by the owner" })
    ]);
    expect(items.map((i) => ("text" in i ? i.text : ""))).toEqual([
      "Session started with claude in C:\\work.",
      "Interrupted.",
      "Suspended: the app closed",
      "Resumed.",
      "The agent's process failed: the process died",
      "Session ended: ended by the owner"
    ]);
  });

  it("is empty for no events", () => {
    expect(transcript([])).toEqual([]);
  });
});

describe("mergeEvents", () => {
  it("keeps each number once and sorts by number, however the events came", () => {
    const held = [text(1, "a"), text(3, "c")];
    const merged = mergeEvents(held, [text(2, "b"), text(3, "c"), text(2, "b")]);
    expect(merged.map((e) => e.seq)).toEqual([1, 2, 3]);
  });

  it("gives back the same array when nothing was new, so nothing is shown again", () => {
    const held = [text(1, "a")];
    expect(mergeEvents(held, [text(1, "a")])).toBe(held);
    expect(mergeEvents(held, [])).toBe(held);
  });
});

describe("contiguousThrough", () => {
  it("is the last number of the unbroken run from 1", () => {
    expect(contiguousThrough([])).toBe(0);
    expect(contiguousThrough([text(1, "a"), text(2, "b"), text(3, "c")])).toBe(3);
    expect(contiguousThrough([text(1, "a"), text(2, "b"), text(4, "d")])).toBe(2);
    expect(contiguousThrough([text(2, "b")])).toBe(0);
  });
});

describe("STATE_WORDS", () => {
  it("has words for every state the supervisor has", () => {
    expect(Object.keys(STATE_WORDS).sort()).toEqual(["ended", "idle", "running", "suspended", "waiting_approval"]);
  });
});
