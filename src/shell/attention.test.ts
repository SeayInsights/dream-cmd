import { describe, expect, it } from "vitest";
import type { SessionState, SessionSummary } from "../components/SessionsPanel/sessions";
import { attentionOf, noticesSince, titleFor } from "./attention";

const session = (id: string, state: SessionState, cwd = "C:\\work\\app"): SessionSummary => ({ session_id: id, backend: "claude", cwd, state, last_seq: 1 });

describe("what needs the owner", () => {
  it("counts a session waiting for an answer as needing the owner, not as running, and names it by provider and folder", () => {
    const a = attentionOf([session("a", "running"), session("b", "idle"), session("c", "waiting_approval"), session("d", "ended"), session("e", "suspended")]);
    expect(a.running).toBe(2);
    expect(a.needsYou).toEqual([{ id: "c", label: "claude in app" }]);
    expect(titleFor(1)).toBe("(1) Dream Command");
    expect(titleFor(0)).toBe("Dream Command");
  });

  it("says nothing on the first read, then once for a session that begins waiting and once for a turn that ends", () => {
    expect(noticesSince(null, [session("a", "waiting_approval")])).toEqual([]);
    const before = new Map<string, SessionState>([["a", "running"], ["b", "running"], ["c", "waiting_approval"]]);
    const notices = noticesSince(before, [session("a", "waiting_approval"), session("b", "idle"), session("c", "waiting_approval")]);
    expect(notices.map((n) => n.title)).toEqual(["Needs your approval", "Finished"]);
  });
});
