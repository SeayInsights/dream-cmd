import type { SessionEvent, SessionState } from "./sessions";

/** One line of the chat. Nothing here is made up: each comes from one or more events of the session's log. */
export type TranscriptItem =
  | { kind: "message"; who: string; text: string; seq: number }
  /** The agent's words: the events of one stretch of reply put together in the order they came. */
  | { kind: "agent"; text: string; seq: number }
  | { kind: "notice"; text: string; seq: number; tone: "plain" | "warn" };

/** What each state is called on screen. */
export const STATE_WORDS: Record<SessionState, string> = {
  idle: "Idle",
  running: "Working",
  waiting_approval: "Waiting for an approval",
  suspended: "Suspended",
  ended: "Ended"
};

/**
 * Adds events to what a session already holds, in order and once each: an event that comes by two ways (a reply to a call and
 * the live feed) is kept once, and the result is sorted by number. Returns the same array when nothing was new.
 */
export function mergeEvents(held: SessionEvent[], incoming: SessionEvent[]): SessionEvent[] {
  if (incoming.length === 0) return held;
  const known = new Set(held.map((event) => event.seq));
  const fresh = incoming.filter((event, index) => !known.has(event.seq) && incoming.findIndex((other) => other.seq === event.seq) === index);
  if (fresh.length === 0) return held;
  return [...held, ...fresh].sort((a, b) => a.seq - b.seq);
}

/** The number of the last event of an unbroken run from 1: where a replay should start from. 0 for none. */
export function contiguousThrough(events: SessionEvent[]): number {
  let through = 0;
  for (const event of events) {
    if (event.seq !== through + 1) break;
    through = event.seq;
  }
  return through;
}

/** The request for an approval a session waits on, found in its events: the latest one with nothing after it that ended the wait. */
export function pendingApproval(events: SessionEvent[]): { requestId: string; tool: string; detail?: string } | null {
  for (let i = events.length - 1; i >= 0; i--) {
    const { kind } = events[i];
    switch (kind.type) {
      case "approval_requested":
        return kind.detail ? { requestId: kind.request_id, tool: kind.tool, detail: kind.detail } : { requestId: kind.request_id, tool: kind.tool };
      // whatever ends the wait. The supervisor ends it by a rule on the state (engine.rs: any event that leaves waiting_approval, protocol.rs
      // `next_state`), and these are the events that leave it: an answer, the gate's decision, a withdrawal, words of the agent, the end of a
      // turn, a suspension, a failure or the end. An interruption does NOT: the state stays waiting_approval, the request stays answerable,
      // and it ends with the turn_ended that follows. (A message cannot be sent, nor a session resumed, while one waits: they are harmless here.)
      case "approval_answered":
      case "agent_text":
      case "message_sent":
      case "resumed":
      case "approval_decided":
      case "approval_withdrawn":
      case "turn_ended":
      case "suspended":
      case "backend_failed":
      case "session_ended":
        return null;
      default:
        break;
    }
  }
  return null;
}

const allowed = (allow: boolean) => (allow ? "allowed" : "denied");

/** The chat a session's events make, oldest first. Words of the agent that follow one another are one entry. */
export function transcript(events: SessionEvent[]): TranscriptItem[] {
  const items: TranscriptItem[] = [];
  const tools = new Map<string, string>();
  const toolOf = (requestId: string) => tools.get(requestId) ?? "a tool";
  for (const { seq, kind } of events) {
    switch (kind.type) {
      case "session_started":
        items.push({ kind: "notice", seq, tone: "plain", text: `Session started with ${kind.backend} in ${kind.cwd}.` });
        break;
      case "message_sent":
        items.push({ kind: "message", seq, who: kind.from, text: kind.text });
        break;
      case "agent_text": {
        const last = items[items.length - 1];
        if (last?.kind === "agent") last.text += kind.text;
        else items.push({ kind: "agent", seq, text: kind.text });
        break;
      }
      case "tool_used":
        items.push({ kind: "notice", seq, tone: "plain", text: kind.summary ? `Used ${kind.tool}: ${kind.summary}` : `Used ${kind.tool}.` });
        break;
      case "turn_ended":
        items.push(kind.ok ? { kind: "notice", seq, tone: "plain", text: "The reply is finished." } : { kind: "notice", seq, tone: "warn", text: `The reply ended with a failure${kind.reason ? `: ${kind.reason}` : "."}` });
        break;
      case "check_ran":
        items.push({
          kind: "notice",
          seq,
          tone: kind.timed_out || kind.exit_code !== 0 ? "warn" : "plain",
          text: kind.timed_out ? "The project's check timed out." : `The project's check exited ${kind.exit_code}.`
        });
        break;
      case "approval_requested":
        tools.set(kind.request_id, kind.tool);
        items.push({
          kind: "notice",
          seq,
          tone: "warn",
          text: kind.detail ? `The agent asks to use ${kind.tool}: ${kind.detail}` : `The agent asks to use ${kind.tool}.`
        });
        break;
      case "approval_answered":
        items.push({ kind: "notice", seq, tone: "plain", text: `You ${allowed(kind.allow)} ${toolOf(kind.request_id)}.` });
        break;
      case "approval_decided":
        items.push(
          kind.audit_unavailable
            ? { kind: "notice", seq, tone: "warn", text: `${toolOf(kind.request_id)} was refused, and the decision could not be recorded in the audit log.` }
            : { kind: "notice", seq, tone: "plain", text: `The gate ${allowed(kind.allow)} ${toolOf(kind.request_id)}: ${kind.by}.` }
        );
        break;
      case "approval_withdrawn":
        items.push({ kind: "notice", seq, tone: "plain", text: `The request to use ${toolOf(kind.request_id)} was withdrawn by the agent.` });
        break;
      case "interrupted":
        items.push({ kind: "notice", seq, tone: "plain", text: "Interrupted." });
        break;
      case "suspended":
        items.push({ kind: "notice", seq, tone: "warn", text: `Suspended: ${kind.reason}` });
        break;
      case "resumed":
        items.push({ kind: "notice", seq, tone: "plain", text: "Resumed." });
        break;
      case "backend_failed":
        items.push({ kind: "notice", seq, tone: "warn", text: `The agent's process failed: ${kind.reason}` });
        break;
      case "session_ended":
        items.push({ kind: "notice", seq, tone: "plain", text: `Session ended: ${kind.reason}` });
        break;
    }
  }
  return items;
}
