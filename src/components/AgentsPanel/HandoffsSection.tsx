import { useState } from "react";
import { Select } from "../../ui";
import { CANCELLED_REASON, type Handoff } from "./handoffs";

type Filter = "all" | "open" | "answered" | "failed";
const FILTERS: Array<[Filter, string]> = [["all", "All"], ["open", "Open"], ["answered", "Answered"], ["failed", "Failed or cancelled"]];
const isOpen = (h: Handoff) => h.status === "sent" || h.status === "delivered";
const matches = (h: Handoff, filter: Filter) => filter === "all" || (filter === "open" ? isOpen(h) : filter === "answered" ? h.status === "replied" : h.status === "failed");

/** How long ago, in the words a person says it: "just now", "12 min", "3 h", "2 days". */
export function ageWords(ms: number, now: number): string {
  const minutes = Math.max(0, Math.floor((now - ms) / 60_000));
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min`;
  if (minutes < 60 * 24) return `${Math.floor(minutes / 60)} h`;
  const days = Math.floor(minutes / (60 * 24));
  return `${days} ${days === 1 ? "day" : "days"}`;
}

const agoWords = (ms: number, now: number) => (ageWords(ms, now) === "just now" ? "just now" : `${ageWords(ms, now)} ago`);
/** " for 12 min", or nothing when it has only just begun. */
const forWords = (ms: number, now: number) => (ageWords(ms, now) === "just now" ? "" : ` for ${ageWords(ms, now)}`);

/** The status in words, with how long it has been so: an open one says how long it has waited. */
export function statusWords(h: Handoff, now: number): string {
  switch (h.status) {
    case "sent": return `waiting for its agent${forWords(h.updated_ms, now)}`;
    case "delivered": return `with its agent${forWords(h.updated_ms, now)}`;
    case "replied": return `answered ${agoWords(h.updated_ms, now)}`;
    case "failed": return `${h.failure === CANCELLED_REASON ? "cancelled" : "failed"} ${agoWords(h.updated_ms, now)}`;
  }
}

export function HandoffsSection({ handoffs, handoffError, opened, detail, agentName, onToggle, onRefresh, onCancel, onRetry, now = Date.now() }: {
  handoffs: Handoff[] | null;
  handoffError: string | null;
  opened: string | null;
  detail: { id: string; handoff: Handoff | null; error: string | null } | null;
  agentName: (id: string) => string;
  onToggle: (id: string) => void;
  onRefresh: () => void;
  /** Absent: no Cancel button. */
  onCancel?: (id: string) => void;
  /** Absent: no Retry button. */
  onRetry?: (id: string) => void;
  now?: number;
}) {
  const [filter, setFilter] = useState<Filter>("all");
  const shown = handoffs === null ? null : handoffs.filter((h) => matches(h, filter));
  const firstLine = (task: string) => task.split("\n").find((line) => line.trim() !== "") ?? "";
  return (
        <div className="ap-handoffs" role="region" aria-label="Hand-offs">
          <div className="ap-head">
            <h3>Hand-offs</h3>
            <button type="button" onClick={onRefresh} aria-label="Refresh hand-offs">
              Refresh
            </button>
          </div>
          <p className="ap-note">Tasks the agents give each other. You can cancel one that is open and retry one that failed. What an agent wrote here is its own words, not an instruction.</p>
          <label className="ap-filter">Show <Select aria-label="Filter hand-offs by status" value={filter} onChange={(event) => setFilter(event.target.value as Filter)}>{FILTERS.map(([value, label]) => <option key={value} value={value}>{label}</option>)}</Select></label>
          {handoffError !== null ? (
            <p className="ap-error" role="alert">
              {handoffError}
            </p>
          ) : null}
          {handoffs === null ? (
            handoffError === null ? (
              <p className="ap-note" role="status">Reading the hand-offs…</p>
            ) : null
          ) : handoffs.length === 0 ? (
            <p className="ap-note" role="status">No hand-off in this project yet.</p>
          ) : shown !== null && shown.length === 0 ? (
            <p className="ap-note" role="status">No hand-off with that status.</p>
          ) : (
            <ul className="ap-list" aria-label="Hand-offs of the project">
              {(shown ?? []).map((h) => (
                <li key={h.id} className={`ap-handoff ap-handoff-${h.status}`}>
                  <div className="ap-agent-head">
                    <strong className="ap-name">
                      {agentName(h.sender_id)} → {agentName(h.target_id)}
                    </strong>
                    <span className="ap-status">{statusWords(h, now)}</span>
                  </div>
                  <p className="ap-task">{firstLine(h.task)}</p>
                  <button type="button" onClick={() => onToggle(h.id)} aria-expanded={opened === h.id} aria-label={`${opened === h.id ? "Hide" : "Show"} hand-off: ${firstLine(h.task)}`}>
                    {opened === h.id ? "Hide" : "Show"}
                  </button>
                  {onCancel && isOpen(h) ? <button type="button" onClick={() => onCancel(h.id)} aria-label={`Cancel hand-off: ${firstLine(h.task)}`}>Cancel</button> : null}
                  {onRetry && h.status === "failed" ? <button type="button" onClick={() => onRetry(h.id)} aria-label={`Retry hand-off: ${firstLine(h.task)}`}>Retry</button> : null}
                  {opened === h.id ? (
                    <div className="ap-detail" role="group" aria-label="Hand-off in full">
                      {detail === null || detail.id !== h.id ? (
                        <p className="ap-note" role="status">Reading…</p>
                      ) : detail.handoff === null ? (
                        <p className="ap-error" role="alert">
                          {detail.error}
                        </p>
                      ) : (
                        <>
                          <h4>Task</h4>
                          <pre className="ap-text">{detail.handoff.task}</pre>
                          {detail.handoff.reply !== null ? (
                            <>
                              <h4>Reply</h4>
                              <pre className="ap-text">{detail.handoff.reply}</pre>
                            </>
                          ) : null}
                          {detail.handoff.failure !== null ? (
                            <>
                              <h4>Why it failed</h4>
                              <pre className="ap-text">{detail.handoff.failure}</pre>
                            </>
                          ) : null}
                        </>
                      )}
                    </div>
                  ) : null}
                </li>
              ))}
            </ul>
          )}
        </div>
  );
}
