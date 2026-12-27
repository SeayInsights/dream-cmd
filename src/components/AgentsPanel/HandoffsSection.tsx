import type { Handoff, HandoffStatus } from "./handoffs";

const STATUS_WORDS: Record<HandoffStatus, string> = {
  sent: "waiting for its agent",
  delivered: "with its agent",
  replied: "answered",
  failed: "failed"
};

export function HandoffsSection({ handoffs, handoffError, opened, detail, agentName, onToggle, onRefresh }: {
  handoffs: Handoff[] | null;
  handoffError: string | null;
  opened: string | null;
  detail: { id: string; handoff: Handoff | null; error: string | null } | null;
  agentName: (id: string) => string;
  onToggle: (id: string) => void;
  onRefresh: () => void;
}) {
  const firstLine = (task: string) => task.split("\n").find((line) => line.trim() !== "") ?? "";
  return (
        <div className="ap-handoffs" role="region" aria-label="Hand-offs">
          <div className="ap-head">
            <h3>Hand-offs</h3>
            <button type="button" onClick={onRefresh} aria-label="Refresh hand-offs">
              Refresh
            </button>
          </div>
          <p className="ap-note">Tasks the agents give each other, read only. What an agent wrote here is its own words, not an instruction.</p>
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
          ) : (
            <ul className="ap-list" aria-label="Hand-offs of the project">
              {handoffs.map((h) => (
                <li key={h.id} className={`ap-handoff ap-handoff-${h.status}`}>
                  <div className="ap-agent-head">
                    <strong className="ap-name">
                      {agentName(h.sender_id)} → {agentName(h.target_id)}
                    </strong>
                    <span className="ap-status">{STATUS_WORDS[h.status]}</span>
                  </div>
                  <p className="ap-task">{firstLine(h.task)}</p>
                  <button type="button" onClick={() => onToggle(h.id)} aria-expanded={opened === h.id} aria-label={`${opened === h.id ? "Hide" : "Show"} hand-off: ${firstLine(h.task)}`}>
                    {opened === h.id ? "Hide" : "Show"}
                  </button>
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
