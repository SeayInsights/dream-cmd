import { useEffect, useState } from "react";
import { MessageSquare, RefreshCw, X } from "lucide-react";
import type { Agent } from "../AgentsPanel/agents";
import type { Handoff, HandoffsClient } from "../AgentsPanel/handoffs";
import { tauriHandoffsClient } from "../AgentsPanel/tauriHandoffs";
import type { SessionSummary, SessionState } from "./sessions";
import type { ThreadMember } from "./threads";
import { Skeleton } from "../../shell/Skeleton";
import "./ThreadWorkInspector.css";
import { Button, IconButton } from "../../ui";

const PAGE_SIZE = 20;
const STATE_WORDS: Record<SessionState, string> = {
  idle: "Ready", running: "Working", waiting_approval: "Waiting for approval", suspended: "Paused", ended: "Ended"
};
const words = (error: unknown) => error instanceof Error ? error.message : String(error);

interface ScopedHandoffs { scope: string; rows: Handoff[]; error: string | null }
interface ScopedDetail { scope: string; id: string; item: Handoff | null; error: string | null }

export interface ThreadWorkInspectorProps {
  folder: string;
  threadId: string;
  members: ThreadMember[];
  agents: Agent[];
  sessions: SessionSummary[];
  availableBackends?: string[];
  onChooseAgent?: (agentId: string) => void;
  agentSelectionDisabled?: boolean;
  /** The Command layout lists agents in its left panel, so it hides this second list. The other layouts have no left panel and keep it. */
  showParticipants?: boolean;
  client?: HandoffsClient;
}

/** Project hand-offs are shown near a conversation, but are never presented as thread messages without a thread link. */
export function ThreadWorkInspector({ folder, threadId, members, agents, sessions, availableBackends = [], onChooseAgent, agentSelectionDisabled = false, showParticipants = true, client = tauriHandoffsClient }: ThreadWorkInspectorProps) {
  const scope = `${folder}\u0000${threadId}`;
  const [loaded, setLoaded] = useState<ScopedHandoffs | null>(null);
  const [selected, setSelected] = useState<{ scope: string; id: string } | null>(null);
  const [detail, setDetail] = useState<ScopedDetail | null>(null);
  const [refresh, setRefresh] = useState(0);
  const [shown, setShown] = useState(PAGE_SIZE);

  useEffect(() => {
    let active = true;
    let request = 0;
    setLoaded(null);
    setShown(PAGE_SIZE);
    const read = () => {
      const current = ++request;
      client.list(folder).then(
        (rows) => { if (active && current === request) setLoaded({ scope, rows, error: null }); },
        (error) => { if (active && current === request) setLoaded({ scope, rows: [], error: words(error) }); }
      );
    };
    read();
    const timer = setInterval(() => { if (!document.hidden) read(); }, 5_000);
    return () => { active = false; clearInterval(timer); };
  }, [client, folder, scope, refresh]);

  const selectedId = selected?.scope === scope ? selected.id : null;
  useEffect(() => {
    if (!selectedId) return;
    let active = true;
    setDetail(null);
    client.read(selectedId).then(
      (item) => { if (active) setDetail({ scope, id: selectedId, item, error: null }); },
      (error) => { if (active) setDetail({ scope, id: selectedId, item: null, error: words(error) }); }
    );
    return () => { active = false; };
  }, [client, scope, selectedId, refresh]);

  const memberIds = new Set(members.map((member) => member.session_id));
  const sessionById = new Map(sessions.filter((session) => memberIds.has(session.session_id)).map((session) => [session.session_id, session]));
  const agentById = new Map(agents.map((agent) => [agent.id, agent]));
  const participantAgentIds = new Set(members.map((member) => sessionById.get(member.session_id)?.agent_id).filter((id): id is string => !!id));
  const agentName = (id: string) => agentById.get(id)?.name ?? "Unknown agent";
  const currentRows = loaded?.scope === scope ? loaded.rows : null;
  const currentError = loaded?.scope === scope ? loaded.error : null;
  const linked = currentRows?.filter((item) => item.project === folder && item.thread_id === threadId) ?? [];
  const unlinked = currentRows?.filter((item) => item.project === folder && item.thread_id === null && (participantAgentIds.has(item.sender_id) || participantAgentIds.has(item.target_id))) ?? [];
  const visibleLinked = linked.slice(0, shown);
  const visibleUnlinked = unlinked.slice(0, Math.max(0, shown - linked.length));
  const currentDetail = detail?.scope === scope && detail.id === selectedId ? detail : null;

  return <aside className="tw-inspector" aria-label="Agent work and hand-offs">
    {showParticipants ? <section className="tw-section" aria-labelledby="tw-participants-heading">
      <h4 id="tw-participants-heading">Agents in this conversation</h4>
      {members.length === 0 ? <p className="tw-muted">No agent sessions have joined yet.</p> : <ul className="tw-participants">
        {members.map((member) => {
          const session = sessionById.get(member.session_id);
          const agent = session?.agent_id ? agentById.get(session.agent_id) : null;
          return <li key={member.session_id}>
            <strong>{agent?.name ?? session?.backend ?? "Unknown session"}</strong>
            <span>{session ? STATE_WORDS[session.state] : "Session unavailable"}</span>
            {session ? <small>{session.backend}{session.model ? ` · ${session.model}` : ""}</small> : null}
            {agent && availableBackends.includes(agent.backend) && onChooseAgent ? <IconButton label={`Message ${agent.name}`} disabled={agentSelectionDisabled} onClick={() => onChooseAgent(agent.id)}><MessageSquare size={15} aria-hidden="true" /></IconButton> : null}
          </li>;
        })}
      </ul>}
    </section> : null}
    <section className="tw-section" aria-labelledby="tw-handoffs-heading">
      <div className="tw-section-head"><h4 id="tw-handoffs-heading">Agent-to-agent work</h4><IconButton label="Refresh" hint="Read hand-offs again" onClick={() => setRefresh((value) => value + 1)}><RefreshCw size={15} aria-hidden="true" /></IconButton></div>
      <p className="tw-muted">Work from this conversation is linked by the sending agent's session. Older project hand-offs remain separate.</p>
      {currentError ? <p className="tw-error" role="alert">Hand-offs could not be read: {currentError}</p>
        : currentRows === null ? <Skeleton label="Loading hand-offs…" /> : linked.length + unlinked.length === 0 ? <p className="tw-muted">No hand-offs belong to this conversation or its agents.</p>
          : <>
            {visibleLinked.length ? <><h5>In this conversation</h5><ul className="tw-handoffs">{visibleLinked.map((item) => <li key={item.id}>
              <button type="button" aria-expanded={selectedId === item.id} onClick={() => setSelected({ scope, id: item.id })}>
                <span>{agentName(item.sender_id)} → {agentName(item.target_id)}</span>
                <small>{item.status}</small>
                <span className="tw-preview">{item.task.length > 100 ? `${item.task.slice(0, 100)}…` : item.task}</span>
              </button>
            </li>)}</ul></> : null}
            {visibleUnlinked.length ? <><h5>Other project work · unlinked</h5><ul className="tw-handoffs">{visibleUnlinked.map((item) => <li key={item.id}>
              <button type="button" aria-expanded={selectedId === item.id} onClick={() => setSelected({ scope, id: item.id })}>
                <span>{agentName(item.sender_id)} → {agentName(item.target_id)}</span>
                <small>{item.status}</small>
                <span className="tw-preview">{item.task.length > 100 ? `${item.task.slice(0, 100)}…` : item.task}</span>
              </button>
            </li>)}</ul></> : null}
            {shown < linked.length + unlinked.length ? <Button onClick={() => setShown((value) => value + PAGE_SIZE)}>Show more hand-offs</Button> : null}
          </>}
      {selectedId ? <section className="tw-detail" aria-label="Hand-off details">
        <div className="tw-section-head"><h5>Hand-off details</h5><IconButton onClick={() => setSelected(null)} label="Close hand-off details"><X size={15} aria-hidden="true" /></IconButton></div>
        {currentDetail?.error ? <p className="tw-error" role="alert">{currentDetail.error}</p> : currentDetail?.item ? <>
          <p><strong>{agentName(currentDetail.item.sender_id)} → {agentName(currentDetail.item.target_id)}</strong> · {currentDetail.item.status}</p>
          <h6>Task</h6><pre>{currentDetail.item.task}</pre>
          {currentDetail.item.reply !== null ? <><h6>Reply</h6><pre>{currentDetail.item.reply}</pre></> : null}
          {currentDetail.item.failure !== null ? <><h6>Failure</h6><pre>{currentDetail.item.failure}</pre></> : null}
        </> : <Skeleton label="Loading hand-off details…" rows={2} />}
      </section> : null}
    </section>
  </aside>;
}
