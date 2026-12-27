import type { SessionState, SessionSummary } from "../components/SessionsPanel/sessions";

export interface NeedsYou { id: string; label: string }

export interface Attention {
  /** Sessions working or ready for a message. A session waiting for an answer is not here: it is in `needsYou`. */
  running: number;
  needsYou: NeedsYou[];
}

export interface AttentionNotice { title: string; body: string }

const folderName = (cwd: string) => cwd.replace(/\\/g, "/").replace(/\/+$/, "").split("/").pop() || cwd;
const labelOf = (session: SessionSummary) => `${session.backend} in ${folderName(session.cwd)}`;

export function attentionOf(list: SessionSummary[]): Attention {
  const live = list.filter((item) => item.state !== "ended" && item.state !== "suspended");
  return {
    running: live.filter((item) => item.state !== "waiting_approval").length,
    needsYou: live.filter((item) => item.state === "waiting_approval").map((item) => ({ id: item.session_id, label: labelOf(item) }))
  };
}

/** The window title: a count in front when something needs the owner, so the taskbar says so too. */
export function titleFor(needsYou: number): string {
  return needsYou > 0 ? `(${needsYou}) Dream Command` : "Dream Command";
}

/**
 * What to tell the owner about what changed since the last read: a session that began waiting for an answer, and one whose turn ended.
 * `before` is what the last read held, by session id; the first read has none and tells nothing, so opening the app does not announce old news.
 */
export function noticesSince(before: Map<string, SessionState> | null, list: SessionSummary[]): AttentionNotice[] {
  if (before === null) return [];
  const notices: AttentionNotice[] = [];
  for (const session of list) {
    const was = before.get(session.session_id);
    if (session.state === "waiting_approval" && was !== "waiting_approval") {
      notices.push({ title: "Needs your approval", body: `${labelOf(session)} is waiting for you to allow or deny.` });
    } else if (was === "running" && (session.state === "idle" || session.state === "ended")) {
      notices.push({ title: session.state === "ended" ? "A session ended" : "Finished", body: `${labelOf(session)} ${session.state === "ended" ? "ended" : "finished its turn"}.` });
    }
  }
  return notices;
}
