import type { SessionEvent } from "../SessionsPanel/sessions";

export type Answer =
  | { state: "waiting" }
  | { state: "done"; text: string }
  | { state: "failed"; reason: string };

/**
 * What an agent session has said so far about the one request, read from its events: the text it wrote, and whether its turn
 * has ended. A request for approval is a failure here: the agent was told to use no tool, and the owner's answer to an approval
 * belongs to the Work orders panel, not to this one.
 */
export function answerFrom(events: SessionEvent[]): Answer {
  let text = "";
  for (const event of [...events].sort((a, b) => a.seq - b.seq)) {
    const kind = event.kind;
    if (kind.type === "agent_text") text += (text === "" ? "" : "\n\n") + kind.text;
    else if (kind.type === "turn_ended") return kind.ok && text.trim() !== "" ? { state: "done", text: text.trim() } : { state: "failed", reason: kind.reason ?? "The agent ended its turn without an answer." };
    else if (kind.type === "backend_failed") return { state: "failed", reason: kind.reason };
    else if (kind.type === "approval_requested") return { state: "failed", reason: `The agent asked to use ${kind.tool}. Answer it in Work orders, or ask again.` };
    else if (kind.type === "session_ended") return { state: "failed", reason: `The session ended: ${kind.reason}` };
  }
  return { state: "waiting" };
}
